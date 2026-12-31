//! Reads the files of a skin from a .wsz archive (a zip) or a folder, always in memory.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::Path;

use super::SkinError;

/// Far more than any real skin needs, and safe with a hostile archive.
const MAX_FILE: u64 = 16 * 1024 * 1024;
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
const MAX_FILES: usize = 2000;

/// Files of a skin by lower case name, without their folder.
#[derive(Debug, Default)]
pub struct Archive(HashMap<String, Vec<u8>>);

impl Archive {
    pub fn open(path: &Path) -> Result<Self, SkinError> {
        if path.is_dir() {
            Self::from_folder(path)
        } else {
            Self::from_zip(File::open(path)?)
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SkinError> {
        Self::from_zip(Cursor::new(bytes))
    }

    fn from_folder(path: &Path) -> Result<Self, SkinError> {
        let mut archive = Self::default();
        let mut total = 0;
        for entry in fs::read_dir(path)?.take(MAX_FILES) {
            // A file that cannot be read must not hide the others.
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            let name = path.to_string_lossy();
            if path.is_file()
                && is_wanted(&name)
                && let Ok(file) = File::open(&path)
            {
                archive.add(&name, file, &mut total)?;
            }
        }
        Ok(archive)
    }

    fn from_zip(reader: impl Read + Seek) -> Result<Self, SkinError> {
        let unreadable = |e: zip::result::ZipError| SkinError::Archive(e.to_string());
        let mut zip = zip::ZipArchive::new(reader).map_err(unreadable)?;
        let mut archive = Self::default();
        let mut total = 0;
        for i in 0..zip.len().min(MAX_FILES) {
            // A damaged file must not hide the others.
            let Ok(file) = zip.by_index(i) else { continue };
            let Ok(name) = file.name().map(|name| name.into_owned()) else {
                continue;
            };
            if is_wanted(&name) {
                archive.add(&name, file, &mut total)?;
            }
        }
        Ok(archive)
    }

    fn add(&mut self, name: &str, file: impl Read, total: &mut u64) -> Result<(), SkinError> {
        let mut bytes = Vec::new();
        let read = file.take(MAX_FILE + 1).read_to_end(&mut bytes);
        // The start of a damaged file is better than nothing.
        if bytes.is_empty() && read.is_err() {
            return Ok(());
        }
        *total += bytes.len() as u64;
        if bytes.len() as u64 > MAX_FILE || *total > MAX_TOTAL {
            return Err(SkinError::TooLarge);
        }
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        self.0.entry(base.to_lowercase()).or_insert(bytes);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.0.get(name).map(Vec::as_slice)
    }

    /// A text file. Those of the time are not in UTF-8, but what matters in them is ASCII. Some are
    /// in UTF-16, which Windows reads too.
    pub fn text(&self, name: &str) -> Option<String> {
        let bytes = self.get(name)?;
        let read: fn([u8; 2]) -> u16 = match bytes {
            [0xff, 0xfe, ..] => u16::from_le_bytes,
            [0xfe, 0xff, ..] => u16::from_be_bytes,
            _ => return Some(String::from_utf8_lossy(bytes).into_owned()),
        };
        let units: Vec<u16> = bytes[2..].as_chunks().0.iter().map(|&b| read(b)).collect();
        Some(String::from_utf16_lossy(&units))
    }
}

fn is_wanted(name: &str) -> bool {
    let name = name.to_lowercase();
    [".bmp", ".cur", ".png", ".txt"]
        .iter()
        .any(|e| name.ends_with(e))
}
