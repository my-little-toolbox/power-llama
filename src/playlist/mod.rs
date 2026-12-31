//! The list of files to play, its selection, and what comes next.

pub mod bookmarks;
pub mod formats;
pub mod html;
pub mod metadata;
pub mod search;
pub mod tags;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::audio::stream::is_address;
use crate::audio::{is_audio, song};
use metadata::Job;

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

/// Changes that can be undone.
const UNDO_LEVELS: usize = 100;

/// What the list was before a change.
#[derive(Debug)]
struct Before {
    order: Vec<u64>,
    /// Entries that the change removed or modified.
    changed: Vec<Entry>,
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

/// Direction in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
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

    /// Adds an entry to the queue, or removes it.
    pub fn toggle_queued(&mut self, id: u64) {
        match self.queued(id) {
            Some(place) => _ = self.queue.remove(place),
            None => self.queue.push(id),
        }
    }

    /// Place of an entry in the queue.
    pub fn queued(&self, id: u64) -> Option<usize> {
        self.queue.iter().position(|queued| *queued == id)
    }

    /// The selection joins the queue, or leaves it when it is already all there.
    pub fn toggle_selected_queued(&mut self) {
        let selected = self.entries.iter().map(|entry| entry.id);
        let selected: Vec<u64> = selected.filter(|id| self.is_selected(*id)).collect();
        let all = selected.iter().all(|id| self.queued(*id).is_some());
        for id in selected {
            if all || self.queued(id).is_none() {
                self.toggle_queued(id);
            }
        }
    }

    pub fn set_current(&mut self, id: u64) {
        if let Some(place) = self.queued(id) {
            self.queue.remove(place);
            self.bring_forward(id);
        }
        let ended = self.current.is_some() && self.shuffled.last() == self.current.as_ref();
        if ended && self.shuffled_next.first() == Some(&id) {
            self.shuffled = std::mem::take(&mut self.shuffled_next);
        }
        self.current = Some(id);
        self.set_playing(None);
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

    /// Puts an entry just after the current one in the order of the shuffle: those that it jumps over
    /// still come.
    fn bring_forward(&mut self, id: u64) {
        if self.current == Some(id) {
            return;
        }
        let place = |list: &Self, id| list.shuffled.iter().position(|other| *other == id);
        if let Some(from) = place(self, id) {
            self.shuffled.remove(from);
            let after = self.current.and_then(|current| place(self, current));
            self.shuffled.insert(after.map_or(0, |at| at + 1), id);
        }
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    /// Makes a change that `undo` takes back as a whole.
    pub fn edit<T>(&mut self, change: impl FnOnce(&mut Self) -> T) -> T {
        let order: Vec<u64> = self.entries.iter().map(|entry| entry.id).collect();
        self.changed.clear();
        let result = change(self);
        let changed = std::mem::take(&mut self.changed);
        let order_now = self.entries.iter().map(|entry| entry.id);
        if !changed.is_empty() || !order_now.eq(order.iter().copied()) {
            if self.undo.len() == UNDO_LEVELS {
                self.undo.remove(0);
            }
            self.undo.push(Before { order, changed });
            self.version += 1;
        }
        result
    }

    /// Takes back the last change. Entries that come back are selected: this returns their place.
    /// `None` when there is nothing to undo.
    pub fn undo(&mut self) -> Option<Vec<usize>> {
        let before = self.undo.pop()?;
        let back: HashSet<u64> = before.changed.iter().map(|entry| entry.id).collect();
        let entries = std::mem::take(&mut self.entries).into_iter();
        let mut known: HashMap<u64, Entry> = entries
            // After the others: what they were replaces what they are.
            .chain(before.changed)
            .map(|entry| (entry.id, entry))
            .collect();
        let order = before.order.iter();
        self.entries = order.filter_map(|id| known.remove(id)).collect();
        let places = self.entries.iter().enumerate();
        let places: Vec<usize> = places
            .filter(|(_, entry)| back.contains(&entry.id))
            .map(|(index, _)| index)
            .collect();
        if back.is_empty() {
            let left: HashSet<u64> = self.entries.iter().map(|entry| entry.id).collect();
            self.selected.retain(|id| left.contains(id));
        } else {
            self.selected = back;
        }
        let left: HashSet<u64> = self.entries.iter().map(|entry| entry.id).collect();
        self.queue.retain(|id| left.contains(id));
        self.version += 1;
        self.anchor = None;
        self.shuffled.clear();
        self.shuffled_next.clear();
        Some(places)
    }

    /// Nothing can be undone anymore.
    pub fn forget_changes(&mut self) {
        self.undo.clear();
    }

    /// Adds files, folders with all they contain, and the content of playlists. Returns the
    /// number of new entries, which are the last ones.
    pub fn add(&mut self, path: &Path) -> usize {
        let before = self.entries.len();
        if is_address(path) {
            self.push(path.to_owned(), None, None);
        } else if path.is_dir() {
            for file in files_in(path) {
                self.push(file, None, None);
            }
        } else if formats::is_playlist(path) {
            for item in formats::read(path).unwrap_or_default() {
                self.push(item.path, item.title, item.seconds);
            }
        } else {
            self.push(path.to_owned(), None, None);
        }
        self.shuffled.clear();
        self.shuffled_next.clear();
        self.entries.len() - before
    }

    /// At the end. Returns the entry.
    pub fn add_item(&mut self, item: formats::Item) -> u64 {
        self.push(item.path, item.title, item.seconds);
        self.shuffled.clear();
        self.shuffled_next.clear();
        self.last_id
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
        self.shuffled.clear();
        self.shuffled_next.clear();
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
        self.shuffled.clear();
        self.shuffled_next.clear();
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

    pub fn clear(&mut self) {
        self.retain(|_, _| false);
    }

    fn retain(&mut self, keep: impl Fn(&Entry, bool) -> bool) {
        let entries = std::mem::take(&mut self.entries).into_iter();
        let (kept, removed): (Vec<_>, Vec<_>) =
            entries.partition(|entry| keep(entry, self.selected.contains(&entry.id)));
        for entry in &removed {
            self.selected.remove(&entry.id);
        }
        let gone: HashSet<u64> = removed.iter().map(|entry| entry.id).collect();
        self.queue.retain(|id| !gone.contains(id));
        self.entries = kept;
        self.changed.extend(removed);
        self.anchor = None;
        self.shuffled.clear();
        self.shuffled_next.clear();
    }

    pub fn remove_selected(&mut self) {
        self.retain(|_, selected| !selected);
    }

    pub fn crop_to_selected(&mut self) {
        self.retain(|_, selected| selected);
    }

    pub fn remove_missing(&mut self) {
        self.retain(|entry, _| is_address(&entry.path) || song::file(&entry.path).exists());
    }

    /// Keeps a single entry for each file: the current one, or else the first.
    pub fn remove_duplicates(&mut self) {
        let current = self.current().cloned();
        let mut seen = HashSet::new();
        let twice: HashSet<u64> = self
            .entries
            .iter()
            .filter(|entry| match &current {
                Some(current) if current.path == entry.path => current.id != entry.id,
                _ => !seen.insert(&entry.path),
            })
            .map(|entry| entry.id)
            .collect();
        self.retain(|entry, _| !twice.contains(&entry.id));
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

    /// The first selected entry.
    pub fn selected(&self) -> Option<&Entry> {
        self.entries.iter().find(|entry| self.is_selected(entry.id))
    }

    pub fn is_selected(&self, id: u64) -> bool {
        self.selected.contains(&id)
    }

    /// A click on a line: alone, with Ctrl or with Shift.
    pub fn click(&mut self, index: usize, toggle: bool, extend: bool) {
        let Some(entry) = self.entries.get(index) else {
            if !toggle && !extend {
                self.selected.clear();
            }
            return;
        };
        let id = entry.id;
        if extend {
            let anchor = self.anchor.unwrap_or(index).min(self.entries.len() - 1);
            let range = anchor.min(index)..=anchor.max(index);
            self.selected = self.entries[range].iter().map(|e| e.id).collect();
            self.anchor = Some(anchor);
            return;
        }
        if !toggle {
            self.selected = HashSet::from([id]);
        } else if !self.selected.remove(&id) {
            self.selected.insert(id);
        }
        self.anchor = Some(index);
    }

    pub fn select_all(&mut self) {
        self.selected = self.entries.iter().map(|entry| entry.id).collect();
    }

    pub fn select_none(&mut self) {
        self.selected.clear();
    }

    pub fn invert_selection(&mut self) {
        let ids = self.entries.iter().map(|entry| entry.id);
        self.selected = ids.filter(|id| !self.selected.contains(id)).collect();
    }

    pub fn sort_by_title(&mut self) {
        self.entries.sort_by_cached_key(|e| e.title.to_lowercase());
        self.anchor = None;
    }

    pub fn sort_by_path(&mut self) {
        self.entries
            .sort_by(|a, b| song::split(&a.path).cmp(&song::split(&b.path)));
        self.anchor = None;
    }

    pub fn reverse(&mut self) {
        self.entries.reverse();
        self.anchor = None;
    }

    pub fn randomize(&mut self) {
        shuffle(&mut self.entries);
        self.anchor = None;
    }

    /// Moves the selected entries by a number of lines, together: none passes the ends of the list.
    /// Returns how far they went.
    pub fn move_selected(&mut self, by: isize) -> isize {
        let is_selected = |entry: &Entry| self.selected.contains(&entry.id);
        let first = self.entries.iter().position(is_selected);
        let last = self.entries.iter().rposition(is_selected);
        let Some((first, last)) = first.zip(last) else {
            return 0;
        };
        let count = self.entries.len();
        let by = by.clamp(-(first as isize), (count - 1 - last) as isize);
        if by == 0 {
            return 0;
        }
        let mut places: Vec<Option<Entry>> = Vec::new();
        places.resize_with(count, || None);
        let mut others = Vec::new();
        for (index, entry) in std::mem::take(&mut self.entries).into_iter().enumerate() {
            if self.selected.contains(&entry.id) {
                places[index.saturating_add_signed(by)] = Some(entry);
            } else {
                others.push(entry);
            }
        }
        let mut others = others.into_iter();
        let filled = places
            .into_iter()
            .map(|place| place.or_else(|| others.next()));
        self.entries = filled.flatten().collect();
        let anchor = self.anchor.map(|at| at.saturating_add_signed(by));
        self.anchor = anchor.map(|at| at.min(count - 1));
        by
    }

    /// Moves the `count` last entries before the one at `index`.
    pub fn move_last(&mut self, count: usize, index: usize) {
        self.entries[index..].rotate_right(count);
        self.anchor = None;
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

    /// The entry before or after the current one. `None` at the end, unless `repeat`. It stays the
    /// same until the list or the current entry changes.
    pub fn neighbor(&mut self, step: Step, random: bool, repeat: bool) -> Option<u64> {
        if self.entries.is_empty() {
            return None;
        }
        if step == Step::Next
            && let Some(id) = self.queue.first()
        {
            return Some(*id);
        }
        if random && self.shuffled.len() != self.entries.len() {
            self.shuffled = self.entries.iter().map(|entry| entry.id).collect();
            shuffle(&mut self.shuffled);
            // What plays now opens the order, or some entries would never come.
            if let Some(at) = self
                .shuffled
                .iter()
                .position(|id| Some(*id) == self.current)
            {
                self.shuffled.swap(0, at);
            }
        }
        let count = self.entries.len();
        let at = if random {
            self.shuffled
                .iter()
                .position(|id| Some(*id) == self.current)
        } else {
            self.current_index()
        };
        let index = match (at, step) {
            (None, _) => 0,
            (Some(at), Step::Next) if at + 1 < count => at + 1,
            (Some(at), Step::Previous) if at > 0 => at - 1,
            (Some(_), Step::Next) if repeat && random => {
                if self.shuffled_next.is_empty() {
                    self.shuffled_next = self.shuffled.clone();
                    shuffle(&mut self.shuffled_next);
                    // Not the same one twice in a row.
                    if self.shuffled_next.first() == self.current.as_ref() {
                        self.shuffled_next.swap(0, count - 1);
                    }
                }
                return self.shuffled_next.first().copied();
            }
            (Some(_), Step::Next) if repeat => 0,
            (Some(_), Step::Previous) if repeat => count - 1,
            _ => return None,
        };
        Some(if random {
            self.shuffled[index]
        } else {
            self.entries[index].id
        })
    }
}

/// Audio files of a folder and of those inside, in order.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    // Links to folders may loop.
    fn visit(folder: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        // Asking about each file would be slow on a network. The folder knows, but for links.
        let is_folder = |entry: &fs::DirEntry| match entry.file_type() {
            Ok(kind) if !kind.is_symlink() => kind.is_dir(),
            _ => entry.path().is_dir(),
        };
        let mut paths: Vec<(PathBuf, bool)> = entries
            .flatten()
            .map(|entry| (entry.path(), is_folder(&entry)))
            .collect();
        paths.sort();
        for (path, is_folder) in paths {
            if is_folder {
                if depth < 16 {
                    visit(&path, depth + 1, files);
                }
            } else if is_audio(&path) {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    visit(folder, 0, &mut files);
    files
}

/// Fisher-Yates, with a small generator (xorshift): nothing here has to be unpredictable.
pub(crate) fn shuffle<T>(items: &mut [T]) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let mut state = now.map_or(1, |d| d.as_nanos() as u64) | 1;
    for i in (1..items.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(i, (state >> 16) as usize % (i + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(count: usize) -> Playlist {
        let mut list = Playlist::default();
        for i in 0..count {
            list.add(Path::new(&format!("{i}.mp3")));
        }
        list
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
    fn goes_through_the_list() {
        let mut list = list(3);
        assert_eq!(list.neighbor(Step::Next, false, false), Some(1));
        list.set_current(2);
        assert_eq!(list.neighbor(Step::Previous, false, false), Some(1));
        list.set_current(3);
        assert_eq!(list.neighbor(Step::Next, false, false), None);
        assert_eq!(list.neighbor(Step::Next, false, true), Some(1));
    }

    #[test]
    fn shuffle_plays_everything_once() {
        let mut list = list(20);
        list.set_current(7);
        let mut played = HashSet::from([7]);
        while let Some(id) = list.neighbor(Step::Next, true, false) {
            assert!(played.insert(id));
            list.set_current(id);
        }
        assert_eq!(played.len(), 20);
    }

    #[test]
    fn shuffle_repeats_in_another_order() {
        let mut list = list(20);
        list.set_current(7);
        let mut played = vec![7];
        while played.len() < 60 {
            let next = list.neighbor(Step::Next, true, true).unwrap();
            // Asking does not change what comes.
            assert_eq!(list.neighbor(Step::Next, true, true), Some(next));
            assert_ne!(played.last(), Some(&next));
            played.push(next);
            list.set_current(next);
        }
        for round in played.chunks(20) {
            assert_eq!(round.iter().collect::<HashSet<_>>().len(), 20);
        }
    }

    #[test]
    fn the_queue_plays_first() {
        let mut list = list(5);
        list.set_current(1);
        list.click(3, false, false);
        list.click(1, true, false);
        list.toggle_selected_queued();
        list.toggle_queued(5);
        list.toggle_queued(4);
        assert_eq!(
            [2, 5, 4, 3].map(|id| list.queued(id)),
            [Some(0), Some(1), None, None]
        );
        for id in [2, 5] {
            assert_eq!(list.neighbor(Step::Next, false, false), Some(id));
            list.set_current(id);
        }
        // Then the list goes on from there.
        assert_eq!(list.neighbor(Step::Next, false, false), None);
        list.toggle_queued(3);
        list.click(2, false, false);
        list.remove_selected();
        assert_eq!(list.neighbor(Step::Next, false, false), None);
    }

    #[test]
    fn shuffle_plays_everything_once_with_a_queue() {
        let mut list = list(20);
        list.set_current(7);
        list.neighbor(Step::Next, true, false);
        let mut played = vec![7];
        while let Some(id) = list.neighbor(Step::Next, true, false) {
            played.push(id);
            list.set_current(id);
            if played.len() == 5 {
                let left: Vec<u64> = (1..=20).filter(|id| !played.contains(id)).collect();
                list.toggle_queued(left[3]);
                list.toggle_queued(left[9]);
            }
        }
        assert_eq!(played.len(), 20);
        assert_eq!(played.iter().collect::<HashSet<_>>().len(), 20);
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
    fn selects() {
        let mut list = list(5);
        list.click(1, false, false);
        list.click(3, false, true);
        assert_eq!(list.selected.len(), 3);
        list.click(2, true, false);
        assert!(!list.is_selected(3));
        list.invert_selection();
        assert!(list.is_selected(1) && list.is_selected(3) && list.is_selected(5));
        list.remove_selected();
        assert_eq!(list.entries().len(), 2);
        assert!(list.selected.is_empty());
    }

    fn ids(list: &Playlist) -> Vec<u64> {
        list.entries().iter().map(|entry| entry.id).collect()
    }

    #[test]
    fn undoes_changes_one_by_one() {
        let mut list = list(4);
        assert_eq!(list.undo(), None);
        list.set_current(2);
        list.click(1, false, false);
        list.click(2, false, true);
        list.edit(Playlist::remove_selected);
        list.edit(Playlist::reverse);
        // Nothing changes: this is not a level.
        list.edit(Playlist::remove_selected);
        list.edit(|list| {
            list.clear();
            list.add(Path::new("new.mp3"))
        });
        assert_eq!(ids(&list), [5]);
        assert_eq!(list.undo(), Some(vec![0, 1]));
        assert_eq!(ids(&list), [4, 1]);
        assert_eq!(list.undo(), Some(vec![]));
        assert_eq!(ids(&list), [1, 4]);
        assert!(list.current().is_none());
        assert_eq!(list.undo(), Some(vec![1, 2]));
        assert_eq!(ids(&list), [1, 2, 3, 4]);
        assert_eq!(list.current_index(), Some(1));
        assert!(list.is_selected(2) && list.is_selected(3) && !list.is_selected(1));
        assert_eq!(list.undo(), None);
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
    fn removes_duplicates_but_not_what_plays() {
        let mut list = Playlist::default();
        for path in ["a", "b", "a", "b", "c", "b"] {
            list.add(Path::new(path));
        }
        list.set_current(4);
        list.edit(Playlist::remove_duplicates);
        assert_eq!(ids(&list), [1, 4, 5]);
        list.undo();
        assert_eq!(ids(&list), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn moves_the_selection_together() {
        let mut list = list(6);
        for index in [1, 3] {
            list.click(index, true, false);
        }
        assert_eq!(list.move_selected(1), 1);
        assert_eq!(ids(&list), [1, 3, 2, 5, 4, 6]);
        // Up to the end, with the same space between them.
        assert_eq!(list.move_selected(5), 1);
        assert_eq!(ids(&list), [1, 3, 5, 2, 6, 4]);
        assert_eq!(list.move_selected(1), 0);
        assert_eq!(list.move_selected(-9), -3);
        assert_eq!(ids(&list), [2, 1, 4, 3, 5, 6]);
        list.select_none();
        assert_eq!(list.move_selected(1), 0);
    }

    #[test]
    fn puts_new_entries_inside() {
        let mut list = list(5);
        list.move_last(2, 1);
        assert_eq!(ids(&list), [1, 4, 5, 2, 3]);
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

    #[test]
    fn next_after_removing_the_current_entry() {
        let mut list = list(3);
        list.set_current(2);
        list.click(1, false, false);
        list.remove_selected();
        assert!(list.current().is_none());
        assert_eq!(list.neighbor(Step::Next, false, false), Some(1));
    }
}
