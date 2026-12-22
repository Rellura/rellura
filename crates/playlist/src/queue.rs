// SPDX-License-Identifier: GPL-3.0-or-later

/// Play order. It owns its items, so filtering a list on screen cannot change
/// what plays next. Generic because playlists hold entries and the window holds
/// library tracks; the order rules are the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queue<T> {
    items: Vec<T>,
    cursor: Option<usize>,
}

// Written by hand: `derive(Default)` would demand `T: Default` for an empty queue.
impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            cursor: None,
        }
    }
}

impl<T> Queue<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the order. A cursor past the end selects nothing.
    pub fn from_items(items: Vec<T>, cursor: usize) -> Self {
        let cursor = (cursor < items.len()).then_some(cursor);
        Self { items, cursor }
    }

    pub fn push(&mut self, item: T) {
        self.items.push(item);
        if self.cursor.is_none() {
            self.cursor = Some(0);
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn position(&self) -> Option<usize> {
        self.cursor
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }

    pub fn current(&self) -> Option<&T> {
        self.cursor.and_then(|index| self.items.get(index))
    }

    /// Moves the cursor. An index past the end leaves it where it is.
    pub fn jump(&mut self, index: usize) -> Option<&T> {
        if index < self.items.len() {
            self.cursor = Some(index);
        }
        self.items.get(index)
    }

    pub fn forward(&mut self) -> Option<&T> {
        let next = self.cursor?.checked_add(1)?;
        self.jump(next)
    }

    pub fn back(&mut self) -> Option<&T> {
        let previous = self.cursor?.checked_sub(1)?;
        self.jump(previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m3u::{parse_m3u, Entry, Location};
    use std::path::Path;

    fn queue_from(text: &str) -> Queue<Entry> {
        let mut queue = Queue::new();
        for entry in parse_m3u(text, Path::new("/music")) {
            queue.push(entry);
        }
        queue
    }

    #[test]
    fn next_and_previous_walk_the_parsed_order() {
        let mut queue = queue_from("#EXTINF:1,A - One\na.flac\n# comment\nb.flac\n");
        assert_eq!(queue.len(), 2);
        match queue.current().map(|entry| &entry.location) {
            Some(Location::Path(path)) => assert_eq!(path, Path::new("/music/a.flac")),
            other => panic!("expected the first path, got {other:?}"),
        }
        assert!(queue.forward().is_some());
        match queue.current().map(|entry| &entry.location) {
            Some(Location::Path(path)) => assert_eq!(path, Path::new("/music/b.flac")),
            other => panic!("expected the second path, got {other:?}"),
        }
        assert!(queue.forward().is_none());
        assert!(queue.back().is_some());
        match queue.current().map(|entry| &entry.location) {
            Some(Location::Path(path)) => assert_eq!(path, Path::new("/music/a.flac")),
            other => panic!("expected to step back, got {other:?}"),
        }
    }

    #[test]
    fn a_jump_past_the_end_keeps_the_cursor() {
        let mut queue = Queue::from_items(vec!['a', 'b'], 1);
        assert_eq!(queue.jump(7), None);
        assert_eq!(queue.current(), Some(&'b'));
        assert_eq!(Queue::from_items(vec!['a'], 3).current(), None);
    }
}
