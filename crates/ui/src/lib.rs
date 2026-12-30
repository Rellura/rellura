// SPDX-License-Identifier: GPL-3.0-or-later
//! Session shell.
//!
//! The window reads snapshots. Cover work updates a generation counter and
//! does not touch playback. One toolkit renders the window; a second toolkit is
//! not linked.
//!
//! `forbid(unsafe_code)` stays on the modules we write. Slint's generated
//! window code allows unsafe inside its own macros, so the crate lint cannot
//! forbid it.

pub mod art;
mod catalog;
mod controller;
pub mod covers;
mod duplicates;
mod folder_dialog;
mod gui;
mod location;
mod media_controls;
mod output_list;
pub mod room;
mod selection;
mod session;
mod settings;
pub mod text;
mod theme;
pub mod tidy;

pub use catalog::ListedTrack;
pub use controller::{Controller, Deck};
pub use gui::{run_gui, speak};
pub use location::open_collection;
pub use session::{Key, Phase, Row, Session};
pub use text::Lang;
pub use theme::{label, motion, Motion};
