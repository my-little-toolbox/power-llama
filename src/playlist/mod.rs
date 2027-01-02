//! The list of files to play.

mod arrange;
pub mod bookmarks;
pub mod cover;
mod folder;
pub mod formats;
pub mod html;
pub mod metadata;
mod order;
pub mod search;
mod selection;
pub mod tags;
mod undo;

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::audio::song;
use crate::audio::stream::is_address;
use folder::files_in;
use metadata::Job;
pub use order::Step;
pub(crate) use order::shuffle;
use undo::Before;

/// What a path leads to: itself, all that a folder contains, or the content of a playlist. Slow for a large folder.
pub fn items_of(path: &Path) -> Vec<formats::Item> {
    let item = |path| formats::Item {
        path,
        title: None,
        seconds: None,
    };
    if !is_address(path) {
        if path.is_dir() {
            return files_in(path).into_iter().map(item).collect();
        }
        if formats::is_playlist(path) {
            return formats::read(path).unwrap_or_default();
        }
    }
    vec![item(path.to_owned())]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    /// Once the file was read.
    pub album: Option<String>,
    pub seconds: Option<u64>,
    /// Its file was read, since the program started. Always for an address, which has none.
    pub read: bool,
}

impl Entry {
    fn new(id: u64, path: PathBuf) -> Self {
        Self {
            id,
            title: metadata::file_title(&path),
            album: None,
            seconds: None,
            read: is_address(&path),
            path,
        }
    }

    /// To read its file.
    pub fn job(&self) -> Job {
        (self.id, self.path.clone())
    }

    /// Many albums have the same name: those of a same one are in the same folder.
    pub fn same_album(&self, other: &Self) -> bool {
        self.album.is_some()
            && self.album == other.album
            && self.path.parent() == other.path.parent()
    }
}

#[derive(Debug, Default)]
pub struct Playlist {
    entries: Vec<Entry>,
    last_id: u64,
    current: Option<u64>,
    /// What the current entry plays now, when it is a radio.
    playing: Option<String>,
    selected: HashSet<u64>,
    /// Where a selection with Shift starts.
    anchor: Option<usize>,
    /// Entries in the order of the shuffle.
    shuffled: Vec<u64>,
    /// The order that comes after, when the list repeats.
    shuffled_next: Vec<u64>,
    /// What plays before the rest, in this order.
    queue: Vec<u64>,
    /// Changes with the entries and their titles.
    version: u64,
    /// The last change is at the end.
    undo: Vec<Before>,
    /// As they were, the entries removed or modified by the change in progress.
    changed: Vec<Entry>,
}

impl Playlist {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entry(self.current?)
    }

    pub fn current_index(&self) -> Option<usize> {
        self.index(self.current?)
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// `title`: of what the current entry plays, when it is a radio.
    pub fn set_playing(&mut self, title: Option<String>) {
        let title = title.filter(|title| !title.is_empty());
        self.version += u64::from(self.playing != title);
        self.playing = title;
    }

    /// The title of an entry, with that of what a radio plays: `Artist - Title (Radio)`.
    pub fn title(&self, entry: &Entry) -> String {
        let playing = self.playing.as_ref();
        match playing.filter(|_| self.current == Some(entry.id)) {
            // An address is too long to be with it.
            Some(playing) if entry.title == metadata::file_title(&entry.path) => playing.clone(),
            Some(playing) => format!("{playing} ({})", entry.title),
            None => entry.title.clone(),
        }
    }

    /// Gives its name to a radio, unless it already has one. Returns whether its line changes.
    pub fn name_stream(&mut self, id: u64, name: &str) -> bool {
        let entry = self.entries.iter_mut().find(|entry| entry.id == id);
        let entry = entry.filter(|entry| entry.title == metadata::file_title(&entry.path));
        let Some(entry) = entry else {
            return false;
        };
        entry.title = name.to_owned();
        self.version += 1;
        true
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    /// Adds what a path leads to. Returns the number of new entries, which are the last ones.
    #[cfg(test)]
    pub fn add(&mut self, path: &Path) -> usize {
        self.add_items(items_of(path)).count()
    }

    /// At the end. Returns the entries.
    pub fn add_items(&mut self, items: Vec<formats::Item>) -> Range<u64> {
        let first = self.last_id + 1;
        for item in items {
            self.push(item.path, item.title, item.seconds);
        }
        self.forget_order();
        first..self.last_id + 1
    }

    fn push(&mut self, path: PathBuf, title: Option<String>, seconds: Option<u64>) {
        self.last_id += 1;
        let entry = Entry::new(self.last_id, path);
        self.entries.push(Entry {
            title: title.unwrap_or_else(|| entry.title.clone()),
            seconds,
            ..entry
        });
    }

    /// Puts the content of a playlist in the place of the entry that led to it. Returns its first entry.
    pub fn replace(&mut self, id: u64, items: Vec<formats::Item>) -> Option<u64> {
        let index = self.index(id)?;
        let count = items.len();
        let first = self.last_id + 1;
        for item in items {
            self.push(item.path, item.title, item.seconds);
        }
        let old = self.entries.remove(index);
        // The name that the user knows.
        if count == 1
            && old.title != metadata::file_title(&old.path)
            && let Some(new) = self.entries.last_mut()
        {
            new.title.clone_from(&old.title);
        }
        self.entries[index..].rotate_right(count);
        self.selected.remove(&id);
        self.queue.retain(|queued| *queued != id);
        self.changed.push(old);
        self.anchor = None;
        self.forget_order();
        (count > 0).then_some(first)
    }

    /// Gives a line to each song of a file, whose entry becomes that of the song `number`. This is not a change of
    /// the user: undoing the one that brought the entry takes all of them back. Returns the new entries.
    pub fn split_songs(&mut self, id: u64, number: u32, count: u32) -> Vec<Job> {
        let Some(index) = self.index(id) else {
            return Vec::new();
        };
        let file = self.entries[index].path.clone();
        let paths: Option<Vec<_>> = (1..=count).map(|song| song::of(&file, song)).collect();
        // Its path cannot be written with a number.
        let Some(paths) = paths else {
            return Vec::new();
        };
        let own = number as usize - 1;
        let mut songs = Vec::new();
        for (place, path) in paths.into_iter().enumerate() {
            if place == own {
                self.entries[index].path = path;
            } else {
                self.last_id += 1;
                songs.push(Entry::new(self.last_id, path));
            }
        }
        let jobs = songs.iter().map(Entry::job).collect();
        let ids: Vec<u64> = songs.iter().map(|entry| entry.id).collect();
        for before in &mut self.undo {
            if let Some(at) = before.order.iter().position(|other| *other == id) {
                before.order.splice(at + 1..at + 1, ids[own..].to_vec());
                before.order.splice(at..at, ids[..own].to_vec());
            }
        }
        let after = songs.split_off(own);
        self.entries.splice(index + 1..index + 1, after);
        self.entries.splice(index..index, songs);
        self.anchor = None;
        self.forget_order();
        self.version += 1;
        jobs
    }

    /// What a file says. Returns whether its line changes.
    pub fn set_metadata(&mut self, id: u64, metadata: &metadata::Metadata) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        let before = (entry.title.clone(), entry.seconds);
        entry.read = true;
        entry.seconds = metadata.seconds.or(entry.seconds);
        entry.album.clone_from(&metadata.album);
        if metadata.title.is_some() {
            entry.title = metadata.display_title(&entry.path);
        }
        let changed = before != (entry.title.clone(), entry.seconds);
        self.version += u64::from(changed);
        changed
    }

    /// The title of an entry is that of its file again, until its tags are read.
    pub fn forget_title(&mut self, id: u64) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) {
            entry.title = metadata::file_title(&entry.path);
            self.version += 1;
        }
    }

    /// Entries of which nothing is known. For the others, what the playlist file said is enough
    /// until they are on the screen.
    pub fn unknown(&self) -> Vec<Job> {
        let entries = self.entries.iter();
        entries
            .filter(|entry| !entry.read && entry.seconds.is_none())
            .map(Entry::job)
            .collect()
    }

    /// Asks again about files of which nothing is known.
    pub fn read_again(&mut self, is_wanted: impl Fn(&Path) -> bool) {
        for entry in &mut self.entries {
            if entry.seconds.is_none() && is_wanted(&entry.path) {
                entry.read = false;
            }
        }
    }

    /// Gives another file, or an address, to an entry. A relative path starts from the folder of the
    /// old one.
    pub fn set_path(&mut self, id: u64, path: &Path) {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        let folder = entry.path.parent().unwrap_or(Path::new(""));
        let path = if is_address(path) || is_address(&entry.path) {
            path.to_owned()
        } else {
            folder.join(path)
        };
        if path == entry.path {
            return;
        }
        let new = Entry::new(id, path);
        self.changed.push(std::mem::replace(entry, new));
    }

    /// Duration of the selection and of the whole list, in seconds.
    pub fn durations(&self) -> (u64, u64) {
        let total = |only_selected: bool| {
            self.entries
                .iter()
                .filter(|entry| !only_selected || self.is_selected(entry.id))
                .filter_map(|entry| entry.seconds)
                .sum()
        };
        (total(true), total(false))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    pub fn list(count: usize) -> Playlist {
        let mut list = Playlist::default();
        for i in 0..count {
            list.add(Path::new(&format!("{i}.mp3")));
        }
        list
    }

    pub fn ids(list: &Playlist) -> Vec<u64> {
        list.entries().iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn replaces_an_entry_with_a_list() {
        let mut list = Playlist::default();
        for path in ["http://a/1", "http://a/list.pls", "http://a/2"] {
            list.add(Path::new(path));
        }
        list.forget_changes();
        let item = |path: &str| formats::Item {
            path: path.into(),
            title: None,
            seconds: None,
        };
        let paths = |list: &Playlist| -> Vec<String> {
            let entries = list.entries().iter();
            entries.map(|e| e.path.display().to_string()).collect()
        };
        let id = list.entries()[1].id;
        let items = vec![item("http://b/1"), item("http://b/2")];
        let first = list.edit(|list| list.replace(id, items));
        assert_eq!(first, Some(list.entries()[1].id));
        let expected = ["http://a/1", "http://b/1", "http://b/2", "http://a/2"];
        assert_eq!(paths(&list), expected);
        list.undo();
        assert_eq!(
            paths(&list),
            ["http://a/1", "http://a/list.pls", "http://a/2"]
        );
        // A single one keeps the name of the list.
        list.name_stream(id, "Radio");
        list.edit(|list| list.replace(id, vec![item("http://b/1")]));
        assert_eq!(list.entries()[1].title, "Radio");
    }

    #[test]
    fn shows_what_radios_play() {
        let mut list = Playlist::default();
        list.add(Path::new("http://a/b"));
        let id = list.entries()[0].id;
        list.set_current(id);
        let title = |list: &Playlist| list.title(&list.entries()[0]);
        list.set_playing(Some("Song".to_owned()));
        assert_eq!(title(&list), "Song");
        assert!(list.name_stream(id, "Radio"));
        assert!(!list.name_stream(id, "Other"));
        assert_eq!(title(&list), "Song (Radio)");
        assert_eq!(list.entries()[0].title, "Radio");
        list.set_playing(Some(String::new()));
        assert_eq!(title(&list), "Radio");
    }

    #[test]
    fn knows_the_files_of_an_album() {
        let mut list = Playlist::default();
        for path in ["a/1.mp3", "a/2.mp3", "b/1.mp3"] {
            list.add(Path::new(path));
        }
        let same = |list: &Playlist, i: usize| list.entries[0].same_album(&list.entries[i]);
        assert!(!same(&list, 1));
        for id in 1..=3 {
            let album = Some("Greatest Hits".to_owned());
            list.set_metadata(
                id,
                &metadata::Metadata {
                    album,
                    ..Default::default()
                },
            );
        }
        assert!(same(&list, 1));
        assert!(!same(&list, 2));
    }

    #[test]
    fn only_reads_what_the_playlist_does_not_say() {
        let mut list = Playlist::default();
        list.push("a.mp3".into(), Some("A".to_owned()), Some(60));
        list.push("b.mp3".into(), Some("b".to_owned()), None);
        list.push("c.mp3".into(), None, None);
        assert_eq!(list.unknown(), [(2, "b.mp3".into()), (3, "c.mp3".into())]);
        let metadata = metadata::Metadata {
            title: Some("B".to_owned()),
            ..Default::default()
        };
        assert!(list.set_metadata(2, &metadata));
        assert!(!list.set_metadata(2, &metadata));
        // Nothing to learn from it: not read again.
        assert!(!list.set_metadata(3, &metadata::Metadata::default()));
        assert_eq!(list.unknown(), []);
    }

    #[test]
    fn changes_the_file_of_an_entry() {
        let mut list = Playlist::default();
        list.add(Path::new("music/a.mp3"));
        list.edit(|list| list.set_path(1, Path::new("a.mp3")));
        assert_eq!(list.undo(), None);
        list.edit(|list| list.set_path(1, Path::new("b.mp3")));
        assert_eq!(list.entries()[0].path, Path::new("music/b.mp3"));
        assert_eq!(list.entries()[0].title, "b");
        assert_eq!(list.undo(), Some(vec![0]));
        assert_eq!(list.entries()[0].path, Path::new("music/a.mp3"));
    }

    #[test]
    fn songs_of_a_file_have_their_lines() {
        let paths = |list: &Playlist| -> Vec<String> {
            let entries = list.entries().iter();
            entries.map(|e| e.path.display().to_string()).collect()
        };
        let mut list = Playlist::default();
        list.edit(|list| list.add(Path::new("a.mp3")));
        list.edit(|list| list.add(Path::new("b.sid")) + list.add(Path::new("c.mp3")));
        list.set_current(2);
        list.click(2, false, false);
        list.edit(Playlist::remove_selected);
        let jobs = list.split_songs(2, 2, 3);
        assert_eq!(jobs, [(4, "b.sid#1".into()), (5, "b.sid#3".into())]);
        let split = ["a.mp3", "b.sid#1", "b.sid#2", "b.sid#3"];
        assert_eq!(paths(&list), split);
        // What plays goes on.
        assert_eq!(list.current_index(), Some(2));
        assert_eq!(list.neighbor(Step::Next, false, false), Some(5));
        // They stay when the change after them is undone, and leave with the file.
        list.undo();
        assert_eq!(paths(&list), [&split[..], &["c.mp3"]].concat());
        list.undo();
        assert_eq!(paths(&list), ["a.mp3"]);
        assert!(list.split_songs(2, 1, 3).is_empty());

        for song in ["x.sid#10", "x.sid#9", "x.sid"] {
            list.add(Path::new(song));
        }
        list.sort_by_path();
        assert_eq!(paths(&list), ["a.mp3", "x.sid", "x.sid#9", "x.sid#10"]);
        assert_eq!(list.entries()[3].title, "x (10)");
    }
}
