// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Appearance tokens.
//!
//! The colours are in `ui/theme.slint`. Motion exists only for a track change,
//! and a reduced-motion preference sets that duration to zero.
//! Time in the shell uses tabular figures; the token records that choice.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Motion {
    pub track_change: Duration,
    pub tabular_time: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

#[must_use]
pub fn motion(reduced: bool) -> Motion {
    Motion {
        track_change: if reduced {
            Duration::ZERO
        } else {
            Duration::from_millis(180)
        },
        tabular_time: true,
    }
}

#[must_use]
pub fn label(lang: Lang, id: &str) -> &'static str {
    match (lang, id) {
        (Lang::De, "play") => "Wiedergabe",
        (Lang::En, "play") => "Play",
        (Lang::De, "pause") => "Pause",
        (Lang::En, "pause") => "Pause",
        (Lang::De, "empty") => "Keine Stücke",
        (Lang::En, "empty") => "No tracks",
        (Lang::De, "loading") => "Sammlung wird gelesen",
        (Lang::En, "loading") => "Reading the collection",
        (Lang::De, "error") => "Wiedergabe fehlgeschlagen",
        (Lang::En, "error") => "Playback failed",
        (Lang::De, "nosink") => "Kein Ausgang",
        (Lang::En, "nosink") => "No output",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_removes_the_track_change() {
        assert_eq!(motion(true).track_change, Duration::ZERO);
        assert!(motion(false).tabular_time);
        assert_eq!(motion(false).track_change, Duration::from_millis(180));
    }
}
