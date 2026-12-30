// SPDX-License-Identifier: GPL-3.0-or-later
//! GStreamer adapter.
//!
//! Playback runs in process on its own thread. The window sends requests, reads
//! snapshots, and never waits on the audio path. No UI type appears here.

#![forbid(unsafe_code)]

mod outputs;
mod player;

pub use player::{
    AudioOutput, Event, EventKind, Media, Output, Player, PlayerError, PlayerSnapshot, Problem,
};
