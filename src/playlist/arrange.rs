//! Removes and sorts entries.

use std::collections::HashSet;

use super::order::shuffle;
use super::{Entry, Playlist};
use crate::audio::song;
use crate::audio::stream::is_address;

impl Playlist {
    pub fn clear(&mut self) {
        self.retain(|_, _| false);
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&Entry, bool) -> bool) {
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
        self.forget_order();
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

    /// Moves the `count` last entries before the one at `index`.
    pub fn move_last(&mut self, count: usize, index: usize) {
        self.entries[index..].rotate_right(count);
        self.anchor = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use super::super::tests::{ids, list};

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
    fn takes_back_the_list_that_another_replaced() {
        let mut list = list(2);
        list.edit(|list| {
            list.clear();
            list.add(Path::new("new.mp3"));
        });
        assert_eq!(ids(&list), [3]);
        list.undo();
        assert_eq!(ids(&list), [1, 2]);
    }

    #[test]
    fn puts_new_entries_inside() {
        let mut list = list(5);
        list.move_last(2, 1);
        assert_eq!(ids(&list), [1, 4, 5, 2, 3]);
    }
}
