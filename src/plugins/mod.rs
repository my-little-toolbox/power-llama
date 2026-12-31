//! What is added to the program on demand, from <https://github.com/power-llama/plugins>.
//!
//! The catalog and the plugins are in a folder of the program. A file is only written once it is complete:
//! an error leaves what was there. A plugin that cannot be read is ignored.

pub mod catalog;
pub mod machine;
pub mod package;
#[cfg(test)]
pub mod tests;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use catalog::Entry;
use package::{Description, Plugin};
use semver::Version;

use crate::update::{self, files};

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

impl From<Error> for update::Error {
    fn from(error: Error) -> Self {
        match error {
            Error::Write(detail) => Self::Write(detail),
            // The catalog said that it fits.
            Error::Damaged | Error::Interface(_) => Self::Damaged,
        }
    }
}

/// The files that plugins play.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Files {
    pub extensions: Vec<String>,
    /// MIME types.
    pub types: Vec<String>,
}

impl Files {
    pub fn of<'a>(plugins: impl Iterator<Item = &'a Description>) -> Self {
        let mut files = Self::default();
        for format in plugins.flat_map(|plugin| &plugin.formats) {
            files.extensions.extend_from_slice(&format.extensions);
            // They go in files of the system.
            let is_allowed = |c: char| c.is_ascii_alphanumeric() || "/.+-".contains(c);
            let types = format.types.iter();
            let types = types.filter(|kind| kind.chars().all(is_allowed));
            files.types.extend(types.cloned());
        }
        files
            .extensions
            .retain(|e| e.chars().all(|c| c.is_ascii_alphanumeric()));
        files
    }
}

/// The first bytes of a file, to recognize it. Empty when it cannot be read: its name can still tell.
pub fn start_of(path: &Path) -> Vec<u8> {
    let mut start = Vec::new();
    let _ = File::open(path).and_then(|file| file.take(START).read_to_end(&mut start));
    start
}

/// What becomes of a plugin that the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// In percents.
    Downloading(u8),
    Failed(update::Error),
}

/// A plugin that is installed, or that can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Of the one that is installed, or else of the catalog.
    pub description: Description,
    /// In bytes.
    pub size: u64,
    pub installed: bool,
    pub job: Option<Job>,
}

/// Of the plugins that are installed.
#[derive(Default)]
struct Updates {
    working: bool,
    /// The user asked for the last search: its result is told.
    asked: bool,
    /// The plugin that is being replaced.
    current: Option<Description>,
    /// Of the last search: whether it changed something.
    result: Option<Result<bool, update::Error>>,
}

#[derive(Default)]
struct Shared {
    catalog: Vec<Entry>,
    /// It was received since the program started.
    fresh: bool,
    /// Why the last request for it failed.
    trouble: Option<update::Error>,
    /// By identifier.
    jobs: BTreeMap<String, Job>,
    updates: Updates,
    /// Sorted by identifier. Some may not fit this version of the program.
    installed: Vec<Arc<Plugin>>,
    refreshing: bool,
    /// Plugins came or went, or the catalog did.
    changed: bool,
    /// What became of those that the user opened.
    opened: Vec<Result<Description, Error>>,
}

#[derive(Clone)]
pub struct Plugins {
    folder: PathBuf,
    shared: Arc<Mutex<Shared>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Plugins {
    /// `wake` is called after each change, from another thread.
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

    /// Those that are installed and those that can be, by name. Without a network, the first ones are there.
    pub fn known(&self) -> Vec<Known> {
        let shared = self.shared.lock().unwrap();
        let job = |id: &str| shared.jobs.get(id).cloned();
        let installed = shared.installed.iter().map(|plugin| Known {
            description: plugin.description.clone(),
            size: plugin.size,
            installed: true,
            job: job(&plugin.description.id),
        });
        let is_there = |id: &str| shared.installed.iter().any(|p| p.description.id == id);
        let others = shared.catalog.iter();
        let others = others.filter(|entry| !is_there(&entry.description.id));
        let others = others.map(|entry| Known {
            description: entry.description.clone(),
            size: entry.size,
            installed: false,
            job: job(&entry.description.id),
        });
        let mut known: Vec<_> = installed.chain(others).collect();
        known.sort_by_cached_key(|plugin| plugin.description.name.to_lowercase());
        known
    }

    /// Whether the catalog is being downloaded, and why it could not be the last time.
    pub fn catalog_state(&self) -> (bool, Option<update::Error>) {
        let shared = self.shared.lock().unwrap();
        (shared.refreshing, shared.trouble.clone())
    }

    /// Those that work with this version of the program. Ask again rather than keep the list: they come and
    /// go while the program runs.
    pub fn installed(&self) -> Vec<Arc<Plugin>> {
        let mut plugins = self.shared.lock().unwrap().installed.clone();
        plugins.retain(|plugin| plugin.description.fits());
        plugins
    }

    /// Those that wait for another version of the program, or of themselves.
    pub fn unfit(&self) -> Vec<Arc<Plugin>> {
        let mut plugins = self.shared.lock().unwrap().installed.clone();
        plugins.retain(|plugin| !plugin.description.fits());
        plugins
    }

    /// Whether plugins came or went since the last call, or the catalog did.
    pub fn take_changed(&self) -> bool {
        std::mem::take(&mut self.shared.lock().unwrap().changed)
    }

    /// The plugin of the catalog that plays a file. It reads the start of the file.
    pub fn which_plays(&self, path: &Path) -> Option<Entry> {
        let start = start_of(path);
        let shared = self.shared.lock().unwrap();
        catalog::which_plays(&shared.catalog, path, &start).cloned()
    }

    /// Downloads the catalog behind the program, unless it is recent. After an error, the old one stays, and
    /// the next launch tries again.
    pub fn refresh(&self) {
        if !is_fresh(&self.folder.join(CATALOG)) {
            self.request_catalog();
        }
    }

    /// The same for someone who looks at the list: once, even if it is recent.
    pub fn list(&self) {
        if !self.shared.lock().unwrap().fresh {
            self.request_catalog();
        }
    }

    fn request_catalog(&self) {
        let mut shared = self.shared.lock().unwrap();
        if shared.refreshing {
            return;
        }
        shared.refreshing = true;
        shared.trouble = None;
        drop(shared);
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            let catalog = receive_catalog(&folder);
            let mut shared = shared.lock().unwrap();
            shared.refreshing = false;
            match catalog {
                Ok(catalog) => {
                    shared.catalog = catalog;
                    shared.fresh = true;
                    shared.changed = true;
                }
                Err(error) => shared.trouble = Some(error),
            }
            drop(shared);
            wake();
        });
    }

    /// Downloads a plugin of the catalog behind the program, and installs it. `known` follows it.
    pub fn install(&self, id: &str) {
        let mut shared = self.shared.lock().unwrap();
        let entry = shared.catalog.iter().find(|e| e.description.id == id);
        let Some(entry) = entry.filter(|entry| entry.description.fits()).cloned() else {
            return;
        };
        if matches!(shared.jobs.get(id), Some(Job::Downloading(_))) {
            return;
        }
        shared.jobs.insert(id.to_owned(), Job::Downloading(0));
        drop(shared);
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            let id = &entry.description.id;
            let shown = std::cell::Cell::new(0);
            let result = fetch(&entry, |percent| {
                if shown.replace(percent) != percent {
                    let job = Job::Downloading(percent);
                    shared.lock().unwrap().jobs.insert(id.clone(), job);
                    wake();
                }
            });
            let result = result.and_then(|bytes| Ok(put(&folder, &shared, &bytes)?));
            let mut shared = shared.lock().unwrap();
            match result {
                Ok(_) => shared.jobs.remove(id),
                Err(error) => shared.jobs.insert(id.clone(), Job::Failed(error)),
            };
            drop(shared);
            wake();
        });
    }

    /// Downloads the new versions of what is installed behind the program, and puts them in place.
    /// `asked`: by the user. Without plugins, it only keeps the catalog recent.
    pub fn update(&self, asked: bool) {
        let mut shared = self.shared.lock().unwrap();
        if shared.installed.is_empty() && !asked {
            drop(shared);
            return self.refresh();
        }
        shared.updates.asked |= asked;
        if shared.updates.working {
            return;
        }
        shared.updates = Updates {
            working: true,
            asked,
            ..Updates::default()
        };
        drop(shared);
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        let folder = self.folder.clone();
        std::thread::spawn(move || {
            let result = update_all(&folder, &shared, &*wake);
            let mut shared = shared.lock().unwrap();
            shared.updates.working = false;
            shared.updates.current = None;
            shared.updates.result = Some(result);
            drop(shared);
            wake();
        });
    }

    pub fn is_updating(&self) -> bool {
        self.shared.lock().unwrap().updates.working
    }

    /// The plugin that is being replaced.
    pub fn current_update(&self) -> Option<Description> {
        self.shared.lock().unwrap().updates.current.clone()
    }

    /// What to tell about the last search for updates: key of the text, and its detail.
    pub fn update_message(&self) -> Option<(&'static str, String)> {
        let updates = &self.shared.lock().unwrap().updates;
        if !updates.asked {
            return None;
        }
        let key = match &updates.result {
            Some(Err(error)) => return Some(error.message()),
            None => "update-checking",
            Some(Ok(true)) => "prefs-plugins-updated",
            Some(Ok(false)) => "prefs-plugins-current",
        };
        Some((key, String::new()))
    }

    /// Installs a plugin behind the program: its code takes a while to prepare. `take_opened` tells the result.
    pub fn open(&self, plugin: impl FnOnce(&Self) -> Result<Description, Error> + Send + 'static) {
        let plugins = self.clone();
        std::thread::spawn(move || {
            let result = plugin(&plugins);
            plugins.shared.lock().unwrap().opened.push(result);
            (plugins.wake)();
        });
    }

    pub fn take_opened(&self) -> Vec<Result<Description, Error>> {
        std::mem::take(&mut self.shared.lock().unwrap().opened)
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
        put(&self.folder, &self.shared, bytes)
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
                shared.jobs.remove(id);
                package::forget(&self.folder, id);
                shared.changed = true;
                Ok(())
            }
        }
    }
}

fn receive_catalog(folder: &Path) -> Result<Vec<Entry>, update::Error> {
    let bytes = files::receive(&format!("{SOURCE}/{CATALOG}"), LARGEST, files::PATIENCE)?;
    let catalog = catalog::read(&bytes).ok_or(update::Error::Answer)?;
    // Without room on the disk, it still serves until the end.
    let _ = files::write(folder, CATALOG, &bytes);
    Ok(catalog)
}

/// Whether something changed. An error leaves the old plugin, and does not stop the others.
fn update_all(
    folder: &Path,
    shared: &Mutex<Shared>,
    wake: &dyn Fn(),
) -> Result<bool, update::Error> {
    let catalog = receive_catalog(folder)?;
    let entries = {
        let mut shared = shared.lock().unwrap();
        shared.catalog = catalog;
        shared.fresh = true;
        shared.changed = true;
        shared.trouble = None;
        newer(&shared)
    };
    let mut result = Ok(false);
    for entry in entries {
        shared.lock().unwrap().updates.current = Some(entry.description.clone());
        wake();
        let replaced = fetch(&entry, |_| ()).and_then(|bytes| Ok(replace(folder, shared, &bytes)?));
        match replaced {
            Ok(replaced) => result = result.map(|changed| changed || replaced),
            Err(error) => result = Err(error),
        }
        wake();
    }
    result
}

/// What the catalog has for the plugins that are installed: only what fits this version of the program.
fn newer(shared: &Shared) -> Vec<Entry> {
    let is_newer = |entry: &&Entry| {
        let new = &entry.description;
        let mut others = shared.installed.iter().map(|plugin| &plugin.description);
        let old = others.find(|old| old.id == new.id);
        // An older one is better than one that does not work.
        new.fits() && old.is_some_and(|old| new.version > old.version || !old.fits())
    };
    shared.catalog.iter().filter(is_newer).cloned().collect()
}

/// Receives a plugin of the catalog, and checks it.
fn fetch(entry: &Entry, progress: impl Fn(u8)) -> Result<Vec<u8>, update::Error> {
    let (id, version) = (&entry.description.id, &entry.description.version);
    if entry.size > package::LARGEST {
        return Err(update::Error::Damaged);
    }
    let url = format!("{SOURCE}/packages/{}", package_name(id, version));
    let bytes = files::download(&url, entry.size, &entry.sha256, progress)?;
    is_the_one(entry, &bytes)
        .then_some(bytes)
        .ok_or(update::Error::Damaged)
}

fn is_the_one(entry: &Entry, bytes: &[u8]) -> bool {
    package::check(bytes).is_ok_and(|found| {
        found.id == entry.description.id && found.version == entry.description.version
    })
}

fn put(folder: &Path, shared: &Mutex<Shared>, bytes: &[u8]) -> Result<Description, Error> {
    let description = package::check(bytes)?;
    package::compile(folder, &description, bytes)?;
    put_checked(folder, &mut shared.lock().unwrap(), description, bytes)
}

/// Does nothing when the plugin was removed in the meantime.
fn replace(folder: &Path, shared: &Mutex<Shared>, bytes: &[u8]) -> Result<bool, Error> {
    let description = package::check(bytes)?;
    package::compile(folder, &description, bytes)?;
    let mut shared = shared.lock().unwrap();
    let mut others = shared.installed.iter();
    if !others.any(|other| other.description.id == description.id) {
        package::forget(folder, &description.id);
        return Ok(false);
    }
    put_checked(folder, &mut shared, description, bytes)?;
    Ok(true)
}

fn put_checked(
    folder: &Path,
    shared: &mut Shared,
    description: Description,
    bytes: &[u8],
) -> Result<Description, Error> {
    let name = file_name(&description.id);
    files::write(folder, &name, bytes).map_err(|error| Error::Write(error.message().1))?;
    let plugin = Plugin::open(&folder.join(name))?;
    let others = &mut shared.installed;
    others.retain(|other| other.description.id != description.id);
    others.push(Arc::new(plugin));
    others.sort_by(|a, b| a.description.id.cmp(&b.description.id));
    shared.changed = true;
    Ok(description)
}

/// In the repository.
fn package_name(id: &str, version: &Version) -> String {
    format!("{id}-{version}.{}", package::EXTENSION)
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
