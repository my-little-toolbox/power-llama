//! A plugin: a `.llama` file, which is a .zip one with its description, `plugin.json`, and what its kind
//! needs. The name is ours for the desktop to open it with the program, which installs it.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};

use semver::Version;
use serde::Deserialize;
use zip::ZipArchive;

use super::Error;
use super::machine::{self, Code};
use crate::i18n;

/// What plugins may ask of the program. It grows by one when they get something that the program did not
/// give before: they name the first one that suits them.
///
/// 1: effects of the visualization window. 2: decoders. 3: sources. 4: effects applied to the sound.
/// 5: files with several songs. 6: pictures of the splash screen, and the call of `_initialize`.
pub const INTERFACE: u32 = 6;
/// Plugins made for an older one no longer work.
const OLDEST: u32 = 1;

/// Of the files.
pub const EXTENSION: &str = "llama";

/// Where the code that was compiled is, in the folder of the plugins.
const COMPILED: &str = "compiled";

pub const DESCRIPTION: &str = "plugin.json";
/// In bytes, once unpacked: damaged files may claim anything.
pub const LARGEST: u64 = 64 << 20;
const LONGEST_DESCRIPTION: u64 = 64 << 10;
const LONGEST_ID: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Of the window that has nothing else.
    Visualizations,
    Formats,
    /// Where the sound comes from, besides files and addresses.
    Sources,
    /// Applied to the sound.
    Effects,
    /// Of the splash screen.
    Pictures,
}

impl Kind {
    /// The file with its code, in WebAssembly.
    fn code(self) -> Option<&'static str> {
        match self {
            Self::Formats => Some("decoder.wasm"),
            Self::Sources => Some("source.wasm"),
            Self::Effects => Some("effects.wasm"),
            Self::Pictures => Some("pictures.wasm"),
            Self::Visualizations => None,
        }
    }
}

/// Also what the catalog says of a plugin. Fields that are not known are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Description {
    /// Lower case letters, digits and dashes: also the name of its file.
    pub id: String,
    pub kind: Kind,
    /// In English, as the rest: see `texts`.
    pub name: String,
    pub description: String,
    pub version: Version,
    /// Of the interface that it needs.
    pub interface: u32,
    pub license: String,
    /// The files that it plays.
    #[serde(default)]
    pub formats: Vec<Format>,
    /// Names of its effects, sources or pictures.
    #[serde(default)]
    pub offers: Vec<String>,
    /// Those that the program asks for it: `example.com`, or `*.example.com` for all that is below.
    #[serde(default)]
    pub servers: Vec<String>,
    /// By code of the language.
    #[serde(default)]
    pub translations: BTreeMap<String, Texts>,
}

/// What is said of a plugin in a language.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Texts {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub offers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Format {
    pub name: String,
    /// In lower case, without a dot.
    pub extensions: Vec<String>,
    /// For the desktop to open them with the program: MIME types.
    #[serde(default)]
    pub types: Vec<String>,
    /// One is enough. None: only the extension tells.
    #[serde(default)]
    pub signatures: Vec<Signature>,
}

/// Bytes that are always at the same place of a file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Signature {
    pub at: usize,
    /// In hexadecimal.
    pub bytes: String,
}

impl Signature {
    fn is_in(&self, start: &[u8]) -> bool {
        let length = self.bytes.len() / 2;
        let end = self.at.saturating_add(length);
        let Some(found) = start.get(self.at..end).filter(|found| !found.is_empty()) else {
            return false;
        };
        let found: String = found.iter().map(|byte| format!("{byte:02x}")).collect();
        found.eq_ignore_ascii_case(&self.bytes)
    }
}

impl Description {
    /// Whether this version of the program can use it.
    pub fn fits(&self) -> bool {
        fits(self.interface)
    }

    /// `code`: that of the language of the interface.
    pub fn texts(&self, code: &str) -> Texts {
        let codes = self.translations.keys().map(String::as_str);
        let found = i18n::closest(code, codes).and_then(|code| self.translations.get(code));
        found.cloned().unwrap_or_else(|| Texts {
            name: self.name.clone(),
            description: self.description.clone(),
            offers: self.offers.clone(),
        })
    }

    /// `start`: the first bytes of the file.
    pub fn recognizes(&self, start: &[u8]) -> bool {
        let mut signatures = self.formats.iter().flat_map(|format| &format.signatures);
        signatures.any(|signature| signature.is_in(start))
    }

    /// From the name of the file, which may be wrong.
    pub fn has_extension(&self, path: &Path) -> bool {
        let extension = path.extension().and_then(|e| e.to_str());
        extension.is_some_and(|extension| {
            let extension = extension.to_lowercase();
            let mut formats = self.formats.iter();
            formats.any(|format| format.extensions.contains(&extension))
        })
    }
}

pub fn is_plugin(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

fn fits(interface: u32) -> bool {
    (OLDEST..=INTERFACE).contains(&interface)
}

pub fn is_id(text: &str) -> bool {
    let is_allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    text.starts_with(|c: char| c.is_ascii_lowercase())
        && text.len() <= LONGEST_ID
        && text.chars().all(is_allowed)
}

/// One that is installed. Its content stays on the disk until it serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    pub description: Description,
    /// Of its file, in bytes.
    pub size: u64,
    path: PathBuf,
}

impl Plugin {
    /// It may not fit this version of the program.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let file = File::open(path).map_err(|_| Error::Damaged)?;
        let size = file.metadata().map_err(|_| Error::Damaged)?.len();
        let text = unpack(&mut archive(file)?, DESCRIPTION, LONGEST_DESCRIPTION)?;
        let description = describe(&text)?;
        // Otherwise two files could be the same plugin.
        if path.file_stem().and_then(|name| name.to_str()) != Some(&description.id) {
            return Err(Error::Damaged);
        }
        Ok(Self {
            description,
            size,
            path: path.to_owned(),
        })
    }

    /// What it runs, compiled if it is not yet.
    pub fn code(&self) -> Result<Code, String> {
        let damaged = || "the plugin is damaged".to_owned();
        let file = self.description.kind.code().ok_or_else(damaged)?;
        let code = self.file(file).map_err(|_| damaged())?;
        let folder = self.path.parent().ok_or_else(damaged)?;
        Code::load(&code, &folder.join(COMPILED), &self.description.id)
    }

    /// Reads one of its files. It fails once the plugin is removed.
    pub fn file(&self, name: &str) -> Result<Vec<u8>, Error> {
        let file = File::open(&self.path).map_err(|_| Error::Damaged)?;
        unpack(&mut archive(file)?, name, LARGEST)
    }
}

/// Compiles the code of a plugin before it is installed in `folder`: a plugin that has none, or a wrong one, is
/// damaged.
pub fn compile(folder: &Path, description: &Description, bytes: &[u8]) -> Result<(), Error> {
    let Some(file) = description.kind.code() else {
        return Ok(());
    };
    let code = unpack(&mut archive(Cursor::new(bytes))?, file, LARGEST)?;
    let code = Code::load(&code, &folder.join(COMPILED), &description.id);
    code.map(|_| ()).map_err(|_| Error::Damaged)
}

/// Removes what `compile` left.
pub fn forget(folder: &Path, id: &str) {
    machine::forget(&folder.join(COMPILED), id);
}

/// Checks a plugin before it is installed.
pub fn check(bytes: &[u8]) -> Result<Description, Error> {
    let text = unpack(
        &mut archive(Cursor::new(bytes))?,
        DESCRIPTION,
        LONGEST_DESCRIPTION,
    )?;
    // First: the rest may have changed since.
    #[derive(Deserialize)]
    struct Needs {
        interface: u32,
    }
    let needs: Needs = serde_json::from_slice(&text).map_err(|_| Error::Damaged)?;
    if !fits(needs.interface) {
        return Err(Error::Interface(needs.interface));
    }
    describe(&text)
}

fn describe(text: &[u8]) -> Result<Description, Error> {
    let description: Description = serde_json::from_slice(text).map_err(|_| Error::Damaged)?;
    is_id(&description.id)
        .then_some(description)
        .ok_or(Error::Damaged)
}

fn archive<F: Read + Seek>(file: F) -> Result<ZipArchive<F>, Error> {
    ZipArchive::new(file).map_err(|_| Error::Damaged)
}

fn unpack<F: Read + Seek>(
    archive: &mut ZipArchive<F>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>, Error> {
    let file = archive.by_name(name).map_err(|_| Error::Damaged)?;
    let mut bytes = Vec::new();
    // One more byte than allowed is enough to tell that it is too long.
    let read = file.take(limit + 1).read_to_end(&mut bytes);
    match read {
        Ok(length) if length as u64 <= limit => Ok(bytes),
        _ => Err(Error::Damaged),
    }
}
