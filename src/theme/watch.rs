//! Follows the files of a theme while someone makes it: each change is shown as soon as it is saved.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime};

use super::package::{Error, Package};

const PERIOD: Duration = Duration::from_millis(250);

/// Only of a folder: the other themes do not change. It stops once this is dropped.
pub struct Watch {
    changed: Receiver<Result<Package, Error>>,
    _alive: Sender<()>,
}

type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;

fn stamp(folder: &Path) -> Stamp {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut stamp: Stamp = files
        .filter_map(|file| {
            let known = fs::metadata(file.path()).ok()?;
            Some((file.path(), known.modified().ok(), known.len()))
        })
        .collect();
    stamp.sort();
    stamp
}

impl Watch {
    /// `wake` is called after each change, from another thread.
    pub fn new(folder: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (sender, changed) = channel();
        let (alive, dropped) = channel::<()>();
        let mut shown = stamp(&folder);
        std::thread::spawn(move || {
            let mut before = shown.clone();
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = dropped.recv_timeout(PERIOD)
            {
                let now = stamp(&folder);
                // Once it stays the same: some programs write a file in several times.
                if now != shown && now == before {
                    shown.clone_from(&now);
                    if sender.send(Package::read(&folder)).is_err() {
                        return;
                    }
                    wake();
                }
                before = now;
            }
        });
        Self {
            changed,
            _alive: alive,
        }
    }

    pub fn next(&self) -> Option<Result<Package, Error>> {
        self.changed.try_iter().last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_seen_once() {
        let folder =
            std::env::temp_dir().join(format!("power-llama-theme-watch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("theme.toml"), "name = \"One\"").unwrap();
        let (sender, woken) = channel();
        let watch = Watch::new(folder.clone(), move || _ = sender.send(()));
        fs::write(folder.join("theme.toml"), "name = \"Another\"").unwrap();
        woken.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(watch.next().unwrap().unwrap().name, "Another");
        assert!(woken.recv_timeout(PERIOD * 4).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
