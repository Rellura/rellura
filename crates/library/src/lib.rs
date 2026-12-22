// SPDX-License-Identifier: GPL-3.0-or-later
//! Local collection.
//!
//! Every row carries a source. Search hits the artist and title indexes and
//! returns the first row; it does not scan the playback thread.

#![forbid(unsafe_code)]

mod scan;
mod store;

pub use scan::{read_tags, scan_dir, Tag};
pub use store::{Library, LibraryError, Track, TrackSource};
