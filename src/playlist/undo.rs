//! Changes of the list that can be taken back.

use std::collections::{HashMap, HashSet};

use super::{Entry, Playlist};

/// Changes that can be undone.
const UNDO_LEVELS: usize = 100;

/// What the list was before a change.
#[derive(Debug)]
pub(super) struct Before {
    pub(super) order: Vec<u64>,
    /// Entries that the change removed or modified.
    changed: Vec<Entry>,
}

impl Playlist {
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
        let left: HashSet<u64> = self.entries.iter().map(|entry| entry.id).collect();
        if back.is_empty() {
            self.selected.retain(|id| left.contains(id));
        } else {
            self.selected = back;
        }
        self.queue.retain(|id| left.contains(id));
        self.version += 1;
        self.anchor = None;
        self.forget_order();
        Some(places)
    }

    /// Nothing can be undone anymore.
    pub fn forget_changes(&mut self) {
        self.undo.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    use super::super::tests::{ids, list};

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
}
