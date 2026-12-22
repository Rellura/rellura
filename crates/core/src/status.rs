// SPDX-License-Identifier: GPL-3.0-or-later
//! Now Playing status.
//!
//! The device name is always shown. The single word [`FORCED_SYSTEM_WORD`] appears
//! only when a route forced `NativeExclusive` down to `Adaptive`.

use crate::output::ResolvedRoute;

/// One word. It has no spaces, so the status line cannot grow into a sentence.
pub const FORCED_SYSTEM_WORD: &str = "System";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlayingLine {
    pub device_name: String,
    pub notice: Option<&'static str>,
}

#[must_use]
pub fn now_playing_line(device_name: impl Into<String>, route: &ResolvedRoute) -> NowPlayingLine {
    NowPlayingLine {
        device_name: device_name.into(),
        notice: route.downgraded_from_native.then_some(FORCED_SYSTEM_WORD),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::{resolve_route, OutputProfile, SinkClass};

    #[test]
    fn a_forced_leave_of_native_exclusive_shows_one_word() {
        let route = resolve_route(OutputProfile::NativeExclusive, SinkClass::Bluetooth);
        let line = now_playing_line("WH-1000XM5", &route);
        assert_eq!(line.device_name, "WH-1000XM5");
        assert_eq!(line.notice, Some(FORCED_SYSTEM_WORD));
        assert!(FORCED_SYSTEM_WORD.chars().all(|c| !c.is_whitespace()));
    }

    #[test]
    fn adaptive_playback_shows_the_device_and_no_notice() {
        let route = resolve_route(OutputProfile::Adaptive, SinkClass::SystemDefault);
        let line = now_playing_line("Intern", &route);
        assert!(line.notice.is_none());
    }

    #[test]
    fn native_exclusive_that_held_shows_no_downgrade_word() {
        let route = resolve_route(OutputProfile::NativeExclusive, SinkClass::Internal);
        let line = now_playing_line("DAC", &route);
        assert!(line.notice.is_none());
    }
}
