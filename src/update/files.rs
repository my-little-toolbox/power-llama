//! What the program downloads for itself, besides its new versions: texts, plugins and their list.

use std::path::Path;
use std::time::Duration;
use std::{fs, io};

use super::Error;
use super::install;
use super::release::get;

pub const PATIENCE: Duration = Duration::from_secs(30);
/// For large files and slow connections.
pub const LONG_PATIENCE: Duration = Duration::from_secs(3600);

/// `limit`: in bytes. Longer answers are errors. `patience`: until all of it is there.
pub fn receive(url: &str, limit: u64, patience: Duration) -> Result<Vec<u8>, Error> {
    let mut response = get(url, "*/*", patience)?;
    match response.status().as_u16() {
        200 => {}
        code => return Err(Error::Status(code)),
    }
    let body = response.body_mut().with_config().limit(limit);
    body.read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))
}

/// Receives a file of which the size and the SHA-256 are known. `progress` gets percents.
pub fn download(
    url: &str,
    size: u64,
    sha256: &str,
    progress: impl Fn(u8),
) -> Result<Vec<u8>, Error> {
    let response = get(url, "*/*", LONG_PATIENCE)?;
    match response.status().as_u16() {
        200 => {}
        code => return Err(Error::Status(code)),
    }
    // One more byte than expected is enough to tell that the file is wrong.
    let body = response.into_body().into_with_config().limit(size + 1);
    let bytes = install::receive(body.reader(), size, progress)?;
    is_right(&bytes, size, sha256)
        .then_some(bytes)
        .ok_or(Error::Damaged)
}

pub fn is_right(bytes: &[u8], size: u64, sha256: &str) -> bool {
    bytes.len() as u64 == size && install::sha256(bytes) == sha256
}

/// The file is only replaced once the new one is complete.
pub fn write(folder: &Path, name: &str, bytes: &[u8]) -> Result<(), Error> {
    let path = folder.join(name);
    // Two downloads may write at the same time.
    let part = folder.join(format!("{name}.{:?}.part", std::thread::current().id()));
    let result: io::Result<()> = (|| {
        fs::create_dir_all(folder)?;
        fs::write(&part, bytes)?;
        fs::rename(&part, &path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&part);
        Error::Write(format!("{} ({e})", path.display()))
    })
}
