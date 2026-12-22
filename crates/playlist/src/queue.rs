// SPDX-License-Identifier: GPL-3.0-or-later

use crate::m3u::Entry;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Queue {
    items: Vec<Entry>,
    cursor: Option<usize>,
}

impl Queue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, entry: Entry) {
        self.items.push(entry);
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

    pub fn current(&self) -> Option<&Entry> {
        self.cursor.and_then(|index| self.items.get(index))
    }

    pub fn forward(&mut self) -> Option<&Entry> {
        let index = self.cursor?;
        let next = index.checked_add(1)?;
        if next >= self.items.len() {
            return None;
        }
        self.cursor = Some(next);
        self.items.get(next)
    }

    pub fn back(&mut self) -> Option<&Entry> {
        let index = self.cursor?;
        let previous = index.checked_sub(1)?;
        self.cursor = Some(previous);
        self.items.get(previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m3u::{parse_m3u, Location};
    use std::path::Path;

    fn queue_from(text: &str) -> Queue {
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
}
