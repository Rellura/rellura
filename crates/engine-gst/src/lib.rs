// SPDX-License-Identifier: GPL-3.0-or-later
//! GStreamer adapter.
//!
//! The in-process mailbox owns transport state and never holds a UI type.
//! Audible output is a `gst-launch-1.0` pipeline on its own process, so the
//! audio path does not wait on the window. In-process GStreamer bindings need
//! `gstreamer1-devel`, which this machine does not have installed.

#![forbid(unsafe_code)]

mod launch;
mod mailbox;
mod player;

pub use launch::{
    dither_for, exclusive_proof_holds, graph_elements, launch_args, run_launch, spawn_launch,
    LaunchError, SinkElement,
};
pub use mailbox::{step, Command, Engine, EngineSnapshot, TWO_HOUR_TRACKS};
pub use player::{Event, EventKind, Media, Output, Player, PlayerError, PlayerSnapshot};
