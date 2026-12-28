// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Which rows are selected, and which one the keyboard is on.
//!
//! Rows are known by their id, not by their number. So a selection survives a
//! search, which hides some of them, and a scan, which moves them. Every method
//! gets the ids on screen in their order.

use std::collections::HashSet;

/// What choosing a row does to the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choose {
    /// Only this row.
    Only,
    /// This row changes sides, the others stay (Ctrl).
    Toggle,
    /// Everything from the row chosen before up to this one (Shift).
    Range,
    /// The same, in addition to what is selected (Ctrl and Shift).
    AddRange,
    /// Only the keyboard moves, the selection stays (Ctrl and an arrow).
    Nothing,
}

impl Choose {
    /// For a click.
    pub fn by_mouse(control: bool, shift: bool) -> Self {
        match (control, shift) {
            (false, false) => Self::Only,
            (true, false) => Self::Toggle,
            (false, true) => Self::Range,
            (true, true) => Self::AddRange,
        }
    }

    /// For an arrow key.
    pub fn by_key(control: bool, shift: bool) -> Self {
        match (control, shift) {
            (true, false) => Self::Nothing,
            _ => Self::by_mouse(control, shift),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    ids: HashSet<i64>,
    /// The row the keyboard is on. It can be hidden by a search.
    cursor: Option<i64>,
    /// Where a range begins.
    anchor: Option<i64>,
}

impl Selection {
    pub fn contains(&self, id: i64) -> bool {
        self.ids.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// The row the keyboard is on. The first one while its own is hidden, so Enter
    /// after a search plays the best match.
    pub fn cursor_row(&self, rows: &[i64]) -> usize {
        self.cursor.and_then(|id| row_of(rows, id)).unwrap_or(0)
    }

    pub fn choose(&mut self, rows: &[i64], row: usize, how: Choose) {
        let Some(&id) = rows.get(row) else {
            return;
        };
        match how {
            Choose::Only => {
                self.ids.clear();
                self.ids.insert(id);
                self.anchor = Some(id);
            }
            Choose::Toggle => {
                if !self.ids.remove(&id) {
                    self.ids.insert(id);
                }
                self.anchor = Some(id);
            }
            Choose::Range | Choose::AddRange => {
                let from = self
                    .anchor
                    .and_then(|id| row_of(rows, id))
                    .unwrap_or_else(|| self.cursor_row(rows));
                if how == Choose::Range {
                    self.ids.clear();
                }
                self.ids.extend(&rows[from.min(row)..=from.max(row)]);
                self.anchor = Some(rows[from]);
            }
            Choose::Nothing => {}
        }
        self.cursor = Some(id);
    }

    /// Moves the keyboard by a number of rows and stops at both ends.
    pub fn step(&mut self, rows: &[i64], delta: isize, how: Choose) {
        if let Some(last) = rows.len().checked_sub(1) {
            let row = self.cursor_row(rows).saturating_add_signed(delta).min(last);
            self.choose(rows, row, how);
        }
    }

    pub fn all(&mut self, rows: &[i64]) {
        self.ids.extend(rows);
    }

    /// Prepares a menu for this row. One of several keeps them all, any other row
    /// becomes the only one.
    pub fn aim(&mut self, rows: &[i64], row: usize) {
        let among = rows.get(row).is_some_and(|id| self.contains(*id));
        let how = if among { Choose::Nothing } else { Choose::Only };
        self.choose(rows, row, how);
    }

    /// Forgets rows that are gone for good.
    pub fn retain(&mut self, exists: impl Fn(i64) -> bool) {
        self.ids.retain(|id| exists(*id));
        self.cursor = self.cursor.filter(|id| exists(*id));
        self.anchor = self.anchor.filter(|id| exists(*id));
    }
}

fn row_of(rows: &[i64], id: i64) -> Option<usize> {
    rows.iter().position(|known| *known == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [i64; 6] = [10, 20, 30, 40, 50, 60];

    fn ids(selection: &Selection) -> Vec<i64> {
        let mut ids: Vec<i64> = selection.ids.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    fn chosen(steps: &[(usize, Choose)]) -> Selection {
        let mut selection = Selection::default();
        for (row, how) in steps {
            selection.choose(&ROWS, *row, *how);
        }
        selection
    }

    #[test]
    fn a_click_selects_one_and_control_adds_or_removes_one() {
        assert_eq!(ids(&chosen(&[(1, Choose::Only), (3, Choose::Only)])), [40]);
        let two = [(1, Choose::Only), (3, Choose::Toggle)];
        assert_eq!(ids(&chosen(&two)), [20, 40]);
        let back = [(1, Choose::Only), (3, Choose::Toggle), (1, Choose::Toggle)];
        assert_eq!(ids(&chosen(&back)), [40]);
    }

    #[test]
    fn shift_selects_from_the_first_click_in_both_directions() {
        let mut selection = chosen(&[(3, Choose::Only), (5, Choose::Range)]);
        assert_eq!(ids(&selection), [40, 50, 60]);
        // The start stays where it was, so the range turns around it.
        selection.choose(&ROWS, 1, Choose::Range);
        assert_eq!(ids(&selection), [20, 30, 40]);
        selection.choose(&ROWS, 5, Choose::Toggle);
        selection.choose(&ROWS, 4, Choose::AddRange);
        assert_eq!(ids(&selection), [20, 30, 40, 50, 60]);
    }

    #[test]
    fn arrows_stop_at_the_ends_and_control_leaves_the_selection_alone() {
        let mut selection = chosen(&[(1, Choose::Only)]);
        selection.step(&ROWS, -5, Choose::Only);
        assert_eq!(ids(&selection), [10]);
        selection.step(&ROWS, 2, Choose::Nothing);
        assert_eq!(
            (ids(&selection), selection.cursor_row(&ROWS)),
            (vec![10], 2)
        );
        selection.step(&ROWS, isize::MAX, Choose::Range);
        assert_eq!(ids(&selection), ROWS);
        selection.step(&[], 1, Choose::Only);
        assert_eq!(selection.len(), 6, "an empty list changes nothing");
    }

    #[test]
    fn hidden_rows_stay_selected_and_the_keyboard_goes_to_the_first_match() {
        let mut selection = chosen(&[(1, Choose::Only), (3, Choose::Toggle)]);
        let found = [50, 60];
        assert_eq!(selection.cursor_row(&found), 0);
        assert_eq!(ids(&selection), [20, 40]);
        assert_eq!(selection.cursor_row(&ROWS), 3, "back after the search");
        // A range that began at a hidden row begins at the first match.
        selection.choose(&found, 1, Choose::AddRange);
        assert_eq!(ids(&selection), [20, 40, 50, 60]);
    }

    #[test]
    fn a_menu_is_for_the_whole_selection_or_for_the_row_beside_it() {
        let mut selection = chosen(&[(1, Choose::Only), (3, Choose::Toggle)]);
        selection.aim(&ROWS, 1);
        assert_eq!(ids(&selection), [20, 40]);
        selection.aim(&ROWS, 5);
        assert_eq!(ids(&selection), [60]);
    }

    #[test]
    fn a_track_that_is_gone_leaves_the_selection() {
        let mut selection = chosen(&[(1, Choose::Only), (3, Choose::Toggle)]);
        selection.retain(|id| id != 40);
        assert_eq!(ids(&selection), [20]);
        assert_eq!(selection.cursor_row(&ROWS), 0);
    }
}
