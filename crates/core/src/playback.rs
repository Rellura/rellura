// SPDX-License-Identifier: GPL-3.0-or-later
//! Transport states.
//!
//! `Idle` means a track is loaded and playback was not stopped.
//! `Empty` means `stop` ran. A natural end must not land on `Empty`.

use std::time::Duration;

/// Identity of a loaded track. Owned because the transport stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackId(String);

impl TrackId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Empty,
    Idle,
    Playing,
    Paused,
    Error,
}

/// How a track finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    /// Nothing was preloaded. The machine is `Idle`, not `Empty`.
    Idle,
    /// The preloaded track is now `Playing`. The machine did not pass through `Empty`.
    Gapless,
}

/// A route change opens a new pipeline. The audible gap is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Discontinuity {
    pub counts_as_gapless: bool,
}

/// Underruns and route changes observed during a gapless run.
///
/// Underruns are counted only from the sink's underrun signal.
/// A route change fails the gapless claim even when the underrun count stays at zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GaplessRecord {
    underruns: u64,
    route_changes: u64,
}

impl GaplessRecord {
    pub fn note_underrun(&mut self) {
        self.underruns += 1;
    }

    pub fn note_route_change(&mut self) {
        self.route_changes += 1;
    }

    pub fn underruns(&self) -> u64 {
        self.underruns
    }

    pub fn route_changes(&self) -> u64 {
        self.route_changes
    }

    #[must_use]
    pub fn passed(&self) -> bool {
        self.underruns == 0 && self.route_changes == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transport {
    state: PlaybackState,
    current: Option<TrackId>,
    preloaded: Option<TrackId>,
    /// `Some(Playing)` when a sink disappeared during playback, so the return can resume.
    resume: Option<PlaybackState>,
    sink_present: bool,
}

impl Default for Transport {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport {
    pub fn new() -> Self {
        Self {
            state: PlaybackState::Empty,
            current: None,
            preloaded: None,
            resume: None,
            sink_present: true,
        }
    }

    pub fn state(&self) -> PlaybackState {
        self.state
    }

    pub fn current(&self) -> Option<&TrackId> {
        self.current.as_ref()
    }

    pub fn sink_present(&self) -> bool {
        self.sink_present
    }

    pub fn load(&mut self, track: TrackId) {
        self.current = Some(track);
        self.preloaded = None;
        self.state = PlaybackState::Idle;
    }

    pub fn play(&mut self) {
        if self.current.is_some() && self.sink_present {
            self.state = PlaybackState::Playing;
        }
    }

    /// User pause. The sink stays present, unlike [`Self::sink_lost`].
    pub fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    pub fn preload(&mut self, track: TrackId) {
        self.preloaded = Some(track);
    }

    /// Natural end of the current track.
    ///
    /// Borrows `self` mutably because the preloaded id moves into `current`.
    pub fn natural_end(&mut self) -> EndKind {
        if let Some(next) = self.preloaded.take() {
            self.current = Some(next);
            self.state = PlaybackState::Playing;
            EndKind::Gapless
        } else {
            self.state = PlaybackState::Idle;
            EndKind::Idle
        }
    }

    /// The loaded track could not be played. It stays loaded, so the window can name it.
    pub fn fail(&mut self) {
        self.preloaded = None;
        self.resume = None;
        self.state = PlaybackState::Error;
    }

    pub fn stop(&mut self) {
        self.current = None;
        self.preloaded = None;
        self.resume = None;
        self.state = PlaybackState::Empty;
    }

    /// Opens a new pipeline for the new sink. This is not a gapless handoff.
    #[must_use]
    pub fn route_changed(&mut self) -> Discontinuity {
        Discontinuity {
            counts_as_gapless: false,
        }
    }

    pub fn sink_lost(&mut self) {
        if self.state == PlaybackState::Playing {
            self.resume = Some(PlaybackState::Playing);
            self.state = PlaybackState::Paused;
        }
        self.sink_present = false;
    }

    /// Whether playback goes on by itself once the sink is back.
    pub fn resumes_with_sink(&self) -> bool {
        !self.sink_present && self.resume == Some(PlaybackState::Playing)
    }

    pub fn sink_returned(&mut self) {
        self.sink_present = true;
        if self.resume.take() == Some(PlaybackState::Playing) {
            self.state = PlaybackState::Playing;
        }
    }
}

/// The short buffer class is the only one that carries the 150 ms first-sample target.
pub fn short_class_limit() -> Duration {
    Duration::from_millis(150)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_end_without_preload_is_idle_not_empty() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        assert_eq!(transport.natural_end(), EndKind::Idle);
        assert_eq!(transport.state(), PlaybackState::Idle);
        assert_ne!(transport.state(), PlaybackState::Empty);
    }

    #[test]
    fn natural_end_with_preload_stays_playing_on_the_next_track() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        transport.preload(TrackId::new("b"));
        assert_eq!(transport.natural_end(), EndKind::Gapless);
        assert_eq!(transport.state(), PlaybackState::Playing);
        assert_eq!(transport.current().map(TrackId::as_str), Some("b"));
    }

    #[test]
    fn a_failure_keeps_the_track_and_a_new_load_clears_it() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        transport.fail();
        assert_eq!(transport.state(), PlaybackState::Error);
        assert_eq!(transport.current().map(TrackId::as_str), Some("a"));
        transport.load(TrackId::new("b"));
        assert_eq!(transport.state(), PlaybackState::Idle);
    }

    #[test]
    fn stop_is_empty() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        transport.stop();
        assert_eq!(transport.state(), PlaybackState::Empty);
        assert!(transport.current().is_none());
    }

    #[test]
    fn route_change_is_not_a_gapless_success() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        let gap = transport.route_changed();
        assert!(!gap.counts_as_gapless);
        let mut record = GaplessRecord::default();
        record.note_route_change();
        assert!(!record.passed());
        assert_eq!(record.underruns(), 0);
    }

    #[test]
    fn underrun_signal_is_the_only_xrun_source() {
        let mut record = GaplessRecord::default();
        assert!(record.passed());
        record.note_underrun();
        assert_eq!(record.underruns(), 1);
        assert!(!record.passed());
    }

    #[test]
    fn sink_loss_pauses_and_return_resumes() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        transport.sink_lost();
        assert!(!transport.sink_present());
        assert_eq!(transport.state(), PlaybackState::Paused);
        transport.sink_returned();
        assert!(transport.sink_present());
        assert_eq!(transport.state(), PlaybackState::Playing);
    }

    #[test]
    fn sink_return_does_not_start_a_track_that_was_already_paused() {
        let mut transport = Transport::new();
        transport.load(TrackId::new("a"));
        transport.play();
        transport.state = PlaybackState::Paused;
        transport.sink_lost();
        transport.sink_returned();
        assert_eq!(transport.state(), PlaybackState::Paused);
    }
}
