//! Small files that the program downloads for itself: texts, and what is known of the plugins.

use std::path::Path;
use std::time::Duration;
use std::{fs, io};

use super::Error;
use super::release::get;

const PATIENCE: Duration = Duration::from_secs(30);

/// `limit`: in bytes. Longer answers are errors.
pub fn receive(url: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let mut response = get(url, "*/*", PATIENCE)?;
    match response.status().as_u16() {
        200 => {}
        code => return Err(Error::Status(code)),
    }
    let body = response.body_mut().with_config().limit(limit);
    body.read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))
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
