//! What plays next: the queue, then the list or its shuffled order.

use std::time::{SystemTime, UNIX_EPOCH};

use super::Playlist;

/// Direction in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Next,
    Previous,
}

impl Playlist {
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

    /// Puts an entry that the user chose just after the current one in the order of the shuffle: those that it
    /// jumps over still come.
    pub fn bring_forward(&mut self, id: u64) {
        if self.current == Some(id) {
            return;
        }
        let place = |list: &Self, id| list.shuffled.iter().position(|other| *other == id);
        if let Some(from) = place(self, id) {
            self.shuffled.remove(from);
            let after = self.current.and_then(|current| place(self, current));
            self.shuffled.insert(after.map_or(0, |at| at + 1), id);
            // It could start with this entry, which would play twice in a row.
            self.shuffled_next.clear();
        }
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

    /// The next shuffle starts from the list as it is now.
    pub(super) fn forget_order(&mut self) {
        self.shuffled.clear();
        self.shuffled_next.clear();
    }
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
    use std::collections::HashSet;

    use super::super::tests::list;
    use super::*;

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
    fn shuffle_plays_the_rest_after_a_chosen_entry() {
        let mut list = list(20);
        list.set_current(7);
        list.neighbor(Step::Next, true, false);
        let mut played = vec![7];
        for _ in 0..4 {
            // The last one, after which nothing would come.
            let last = *list.shuffled.last().unwrap();
            list.bring_forward(last);
            list.set_current(last);
            assert_eq!(
                list.neighbor(Step::Previous, true, false),
                played.last().copied()
            );
            played.push(last);
        }
        // One that has already played does not take the others back.
        list.bring_forward(7);
        list.set_current(7);
        while let Some(id) = list.neighbor(Step::Next, true, false) {
            played.push(id);
            list.set_current(id);
        }
        assert_eq!(played.len(), 20);
        assert_eq!(played.iter().collect::<HashSet<_>>().len(), 20);
    }

    #[test]
    fn a_chosen_entry_does_not_play_twice_in_a_row() {
        for _ in 0..20 {
            let mut list = list(3);
            list.set_current(1);
            for _ in 0..2 {
                let next = list.neighbor(Step::Next, true, true).unwrap();
                list.set_current(next);
            }
            // The first one of the next round.
            let next = list.neighbor(Step::Next, true, true).unwrap();
            list.bring_forward(next);
            list.set_current(next);
            assert_ne!(list.neighbor(Step::Next, true, true), Some(next));
        }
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
