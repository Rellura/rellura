// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback contracts for the desktop player.
//!
//! The UI gate, the exclusive-mode proof, and the gapless transitions live here
//! so a window cannot open on a soak that never exercised a route change.

#![forbid(unsafe_code)]

mod codec;
mod gate;
mod output;
mod playback;
mod proof;
mod status;
mod time;

pub use codec::{CodecBoundary, DecoderLog};
pub use gate::{evaluate_everyday_scenarios, ui_gate_open, ScenarioReport};
pub use output::{
    first_sample_budget, other_programs_audible, resolve_route, BufferClass, FirstSampleBudget,
    OutputProfile, ResolvedRoute, SinkClass,
};
pub use playback::{Discontinuity, EndKind, GaplessRecord, PlaybackState, TrackId, Transport};
pub use proof::{native_exclusive_holds, Caps, GraphElement, ProofFault, SampleFormat};
pub use status::{now_playing_line, NowPlayingLine, FORCED_SYSTEM_WORD};
pub use time::Nanoseconds;
