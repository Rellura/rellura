// SPDX-License-Identifier: GPL-3.0-or-later
//! Queue and the thin M3U gate.
//!
//! Phase 4 is `#EXTINF`, relative paths, and comments.
//! Nested playlists, character-set detection, and the depth-keyed cache from
//! Strawberry's parser suite are a later compatibility target and are not expanded here.

#![forbid(unsafe_code)]

mod load;
mod m3u;
mod queue;

pub use load::load_path;
pub use m3u::{parse_m3u, Entry, Location, Meta};
pub use queue::Queue;
