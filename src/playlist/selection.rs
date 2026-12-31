//! The selected entries, and how they move together.

use std::collections::HashSet;

use super::{Entry, Playlist};

impl Playlist {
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
}

#[cfg(test)]
mod tests {

    use super::super::tests::{ids, list};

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
}
