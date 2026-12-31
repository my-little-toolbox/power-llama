//! What is added to the program on demand, from <https://github.com/power-llama/plugins>.
//!
//! The catalog and the plugins are in a folder of the program. A file is only written once it is complete:
//! an error leaves what was there. A plugin that cannot be read is ignored.

pub mod catalog;
pub mod package;
#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use catalog::Entry;
use package::{Description, Plugin};

use crate::update::files;

const SOURCE: &str = "https://raw.githubusercontent.com/power-llama/plugins/main";
/// There, and in the folder of the program.
const CATALOG: &str = "catalog.json";
/// Of the catalog, in bytes.
const LARGEST: u64 = 1 << 20;
/// A newer catalog can wait for so long.
const FRESH: Duration = Duration::from_secs(24 * 3600);
/// How much of a file is read to recognize it. The mark of the oldest modules is at 1080.
const START: u64 = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Damaged,
    /// It needs this version of the interface, which the program does not have.
    Interface(u32),
    /// The file, and why.
    Write(String),
}

#[derive(Default)]
struct Shared {
    catalog: Vec<Entry>,
    /// Sorted by identifier.
    installed: Vec<Arc<Plugin>>,
    refreshing: bool,
    /// Plugins came or went.
    changed: bool,
}

pub struct Plugins {
    folder: PathBuf,
    shared: Arc<Mutex<Shared>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Plugins {
    /// `wake` is called when a new catalog is there, from another thread.
    pub fn new(folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let catalog = fs::read(folder.join(CATALOG)).ok();
        let shared = Shared {
            catalog: catalog
                .and_then(|bytes| catalog::read(&bytes))
                .unwrap_or_default(),
            installed: installed(&folder),
            ..Shared::default()
        };
        Self {
            folder,
            shared: Arc::new(Mutex::new(shared)),
            wake: Arc::new(wake),
        }
    }

    /// The plugins that can be downloaded, as far as we know.
    pub fn catalog(&self) -> Vec<Entry> {
        self.shared.lock().unwrap().catalog.clone()
    }

    /// Those that work with this version of the program. Ask again rather than keep the list: they come and
    /// go while the program runs.
    pub fn installed(&self) -> Vec<Arc<Plugin>> {
        self.shared.lock().unwrap().installed.clone()
    }

    /// Whether plugins came or went since the last call.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut self.shared.lock().unwrap().changed)
    }

    /// The plugin of the catalog that plays a file. It reads the start of the file.
    pub fn which_plays(&self, path: &Path) -> Option<Entry> {
        let mut start = Vec::new();
        // Without it, the name of the file can still tell.
        let _ = File::open(path).and_then(|file| file.take(START).read_to_end(&mut start));
        let shared = self.shared.lock().unwrap();
        catalog::which_plays(&shared.catalog, path, &start).cloned()
    }

    /// Downloads the catalog behind the program, unless it is recent. After an error, the old one stays, and
    /// the next launch tries again.
    pub fn refresh(&self) {
        let mut shared = self.shared.lock().unwrap();
        if shared.refreshing || is_fresh(&self.folder.join(CATALOG)) {
            return;
        }
        shared.refreshing = true;
        drop(shared);
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            let received = files::receive(&format!("{SOURCE}/{CATALOG}"), LARGEST).ok();
            let catalog = received.and_then(|bytes| {
                let catalog = catalog::read(&bytes)?;
                // Without room on the disk, it still serves until the end.
                let _ = files::write(&folder, CATALOG, &bytes);
                Some(catalog)
            });
            let mut shared = shared.lock().unwrap();
            shared.refreshing = false;
            if let Some(catalog) = catalog {
                shared.catalog = catalog;
                drop(shared);
                wake();
            }
        });
    }

    /// Installs a plugin that the user opened.
    pub fn add_file(&self, path: &Path) -> Result<Description, Error> {
        let mut bytes = Vec::new();
        let file = File::open(path).map_err(|_| Error::Damaged)?;
        let read = file.take(package::LARGEST).read_to_end(&mut bytes);
        read.map_err(|_| Error::Damaged)?;
        self.add(&bytes)
    }

    /// Installs a plugin, in the place of its other version.
    pub fn add(&self, bytes: &[u8]) -> Result<Description, Error> {
        let description = package::check(bytes)?;
        let name = file_name(&description.id);
        let mut shared = self.shared.lock().unwrap();
        files::write(&self.folder, &name, bytes)
            .map_err(|error| Error::Write(error.message().1))?;
        let plugin = Plugin::open(&self.folder.join(name))?;
        let others = &mut shared.installed;
        others.retain(|other| other.description.id != description.id);
        others.push(Arc::new(plugin));
        others.sort_by(|a, b| a.description.id.cmp(&b.description.id));
        shared.changed = true;
        Ok(description)
    }

    /// One that is not there is not an error.
    pub fn remove(&self, id: &str) -> Result<(), Error> {
        if !package::is_id(id) {
            return Ok(());
        }
        let path = self.folder.join(file_name(id));
        let mut shared = self.shared.lock().unwrap();
        match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                Err(Error::Write(format!("{} ({e})", path.display())))
            }
            _ => {
                shared
                    .installed
                    .retain(|plugin| plugin.description.id != id);
                shared.changed = true;
                Ok(())
            }
        }
    }
}

fn file_name(id: &str) -> String {
    format!("{id}.{}", package::EXTENSION)
}

fn installed(folder: &Path) -> Vec<Arc<Plugin>> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut plugins: Vec<_> = files
        .map(|file| file.path())
        .filter(|path| package::is_plugin(path))
        .filter_map(|path| Plugin::open(&path).ok().map(Arc::new))
        .collect();
    plugins.sort_by(|a, b| a.description.id.cmp(&b.description.id));
    plugins
}

/// A date in the future is that of a clock which was wrong.
fn is_fresh(path: &Path) -> bool {
    let written = path.metadata().and_then(|file| file.modified());
    written.is_ok_and(|written| written.elapsed().is_ok_and(|age| age < FRESH))
}
