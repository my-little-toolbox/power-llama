//! The files and addresses that the user wants to find again. They are in a playlist file, that other
//! players can read.

use std::path::{Path, PathBuf};
use std::{fs, io};

use super::formats::{self, Item};
use super::{Entry, metadata};

#[derive(Debug, Default)]
pub struct Bookmarks {
    entries: Vec<Entry>,
}

impl Bookmarks {
    /// Empty when there is no file yet.
    pub fn load(path: &Path) -> io::Result<Self> {
        let items = match formats::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            items => items?,
        };
        let mut bookmarks = Self::default();
        for item in items {
            bookmarks.add(item);
        }
        Ok(bookmarks)
    }

    /// A crash never leaves half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = path.with_extension("part");
        formats::write(&part, &self.entries)?;
        fs::rename(part, path)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Returns whether it was not there yet.
    pub fn add(&mut self, item: Item) -> bool {
        if self.position(&item.path).is_some() {
            return false;
        }
        let entry = Entry::new(0, item.path);
        self.entries.push(Entry {
            title: item.title.unwrap_or_else(|| entry.title.clone()),
            seconds: item.seconds,
            ..entry
        });
        true
    }

    pub fn position(&self, path: &Path) -> Option<usize> {
        self.entries.iter().position(|entry| entry.path == path)
    }

    pub fn remove(&mut self, path: &Path) {
        self.entries.retain(|entry| entry.path != path);
    }

    /// Without a name, it takes that of its file.
    pub fn rename(&mut self, path: &Path, name: &str) {
        if let Some(index) = self.position(path) {
            self.entries[index].title = match name.trim() {
                "" => metadata::file_title(path),
                name => name.to_owned(),
            };
        }
    }

    /// By a number of lines, within the list.
    pub fn shift(&mut self, path: &Path, by: isize) {
        if let Some(from) = self.position(path) {
            let to = from.saturating_add_signed(by).min(self.entries.len() - 1);
            let entry = self.entries.remove(from);
            self.entries.insert(to, entry);
        }
    }
}

impl From<&Entry> for Item {
    fn from(entry: &Entry) -> Self {
        Self {
            path: PathBuf::from(&entry.path),
            title: Some(entry.title.clone()),
            seconds: entry.seconds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, title: &str) -> Item {
        Item {
            path: path.into(),
            title: Some(title.to_owned()),
            seconds: None,
        }
    }

    #[test]
    fn come_back_as_they_were() {
        let folder = std::env::temp_dir().join(format!("power-llama-marks-{}", std::process::id()));
        let path = folder.join("data/bookmarks.m3u8");
        let mut bookmarks = Bookmarks::load(&path).unwrap();
        assert!(bookmarks.entries().is_empty());
        let song = folder.join("song.mp3");
        assert!(bookmarks.add(item("http://a/b", "A radio")));
        assert!(bookmarks.add(item(song.to_str().unwrap(), "Artist - Song")));
        assert!(!bookmarks.add(item("http://a/b", "Again")));
        bookmarks.save(&path).unwrap();

        let mut found = Bookmarks::load(&path).unwrap();
        assert_eq!(found.entries(), bookmarks.entries());
        found.shift(&song, -5);
        found.rename(&song, " Mine ");
        let titles = |list: &Bookmarks| -> Vec<_> {
            let entries = list.entries().iter();
            entries.map(|entry| entry.title.clone()).collect()
        };
        assert_eq!(titles(&found), ["Mine", "A radio"]);
        found.rename(&song, "");
        found.shift(&song, 1);
        assert_eq!(titles(&found), ["A radio", "song"]);
        found.remove(&song);
        assert_eq!(titles(&found), ["A radio"]);
        let _ = fs::remove_dir_all(&folder);
    }
}
