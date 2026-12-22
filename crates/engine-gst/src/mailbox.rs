// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio mailbox.
//!
//! Commands are the only way in. The struct stores transport, a nanosecond
//! position, and the route. It does not store a session or a widget.

use std::time::{Duration, Instant};

use player_core::{
    now_playing_line, resolve_route, DecoderLog, EndKind, GaplessRecord, Nanoseconds,
    OutputProfile, PlaybackState, ResolvedRoute, SinkClass, TrackId, Transport,
};

/// At most thirty position publications per second.
const PUBLISH_EVERY: i64 = 1_000_000_000 / 30;

/// Two hours of one-second tracks. The test advances them without sleeping.
pub const TWO_HOUR_TRACKS: u32 = 7_200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Load {
        id: String,
        length: Nanoseconds,
    },
    Play,
    Pause,
    Stop,
    Seek(Nanoseconds),
    Preload {
        id: String,
    },
    /// Advance the pipeline clock. This is not wall time.
    Tick(Nanoseconds),
    SinkLost,
    SinkReturned {
        class: SinkClass,
        name: String,
    },
    Underrun,
    NoteDecoder {
        plugin: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSnapshot {
    pub state: PlaybackState,
    pub position: Nanoseconds,
    pub length: Nanoseconds,
    pub device_name: String,
    pub notice: Option<&'static str>,
    pub active: OutputProfile,
}

pub struct Engine {
    transport: Transport,
    position: Nanoseconds,
    length: Nanoseconds,
    record: GaplessRecord,
    last_publish: Nanoseconds,
    publishes: u32,
    requested: OutputProfile,
    sink_class: SinkClass,
    device_name: String,
    route: ResolvedRoute,
    play_started: Option<Instant>,
    first_sample: Option<Duration>,
    decoder: DecoderLog,
    played_out: bool,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        let route = resolve_route(OutputProfile::Adaptive, SinkClass::SystemDefault);
        Self {
            transport: Transport::new(),
            position: Nanoseconds::from_nanos(0),
            length: Nanoseconds::from_nanos(0),
            record: GaplessRecord::default(),
            last_publish: Nanoseconds::from_nanos(0),
            publishes: 0,
            requested: OutputProfile::Adaptive,
            sink_class: SinkClass::SystemDefault,
            device_name: "System".to_owned(),
            route,
            play_started: None,
            first_sample: None,
            decoder: DecoderLog::default(),
            played_out: false,
        }
    }

    pub fn request_profile(&mut self, profile: OutputProfile) {
        self.requested = profile;
        self.route = resolve_route(profile, self.sink_class);
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let line = now_playing_line(&self.device_name, &self.route);
        EngineSnapshot {
            state: self.transport.state(),
            position: self.position,
            length: self.length,
            device_name: line.device_name,
            notice: line.notice,
            active: self.route.active,
        }
    }

    pub fn record(&self) -> GaplessRecord {
        self.record
    }

    pub fn publishes(&self) -> u32 {
        self.publishes
    }

    pub fn first_sample(&self) -> Option<Duration> {
        self.first_sample
    }

    pub fn decoder_plugin(&self) -> Option<&str> {
        self.decoder.plugin()
    }

    pub fn route_is_exclusive(&self) -> bool {
        self.route.exclusive
    }
}

pub fn step(engine: &mut Engine, command: Command) {
    match command {
        Command::Load { id, length } => {
            engine.transport.load(TrackId::new(id));
            engine.length = length;
            engine.position = Nanoseconds::from_nanos(0);
            engine.played_out = false;
        }
        Command::Play => {
            engine.transport.play();
            if engine.play_started.is_none() {
                engine.play_started = Some(Instant::now());
            }
        }
        Command::Pause => engine.transport.pause(),
        Command::Stop => {
            engine.transport.stop();
            engine.position = Nanoseconds::from_nanos(0);
            engine.played_out = false;
        }
        Command::Seek(at) => {
            engine.position = at;
        }
        Command::Preload { id } => {
            engine.transport.preload(TrackId::new(id));
        }
        Command::Tick(delta) => tick(engine, delta),
        Command::SinkLost => {
            engine.transport.sink_lost();
            let gap = engine.transport.route_changed();
            if !gap.counts_as_gapless {
                engine.record.note_route_change();
            }
        }
        Command::SinkReturned { class, name } => {
            engine.sink_class = class;
            engine.device_name = name;
            engine.route = resolve_route(engine.requested, class);
            engine.transport.sink_returned();
        }
        Command::Underrun => engine.record.note_underrun(),
        Command::NoteDecoder { plugin } => engine.decoder.record_plugin(plugin),
    }
}

fn tick(engine: &mut Engine, delta: Nanoseconds) {
    if engine.transport.state() != PlaybackState::Playing {
        return;
    }
    if engine.first_sample.is_none() {
        if let Some(started) = engine.play_started {
            engine.first_sample = Some(started.elapsed());
        }
    }
    engine.position = engine.position.saturating_add(delta);
    if engine.length.get() > 0 && engine.position.get() >= engine.length.get() && !engine.played_out
    {
        engine.played_out = true;
        match engine.transport.natural_end() {
            EndKind::Gapless => {
                engine.position = Nanoseconds::from_nanos(0);
                engine.played_out = false;
            }
            EndKind::Idle => {
                engine.position = engine.length;
            }
        }
    }
    let due = engine
        .position
        .get()
        .saturating_sub(engine.last_publish.get())
        >= PUBLISH_EVERY;
    if due {
        engine.last_publish = engine.position;
        engine.publishes += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use player_core::{OutputProfile, PlaybackState, SinkClass};
    use std::time::Duration;

    fn load_and_play(engine: &mut Engine, seconds: i64) {
        step(
            engine,
            Command::Load {
                id: "a".to_owned(),
                length: Nanoseconds::from_secs(seconds),
            },
        );
        step(engine, Command::Play);
    }

    #[test]
    fn natural_end_without_preload_is_idle() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 1);
        step(&mut engine, Command::Tick(Nanoseconds::from_secs(1)));
        let snap = engine.snapshot();
        assert_eq!(snap.state, PlaybackState::Idle);
        assert_ne!(snap.state, PlaybackState::Empty);
    }

    #[test]
    fn preload_keeps_playing_the_next_track() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 1);
        step(&mut engine, Command::Preload { id: "b".to_owned() });
        step(&mut engine, Command::Tick(Nanoseconds::from_secs(1)));
        assert_eq!(engine.snapshot().state, PlaybackState::Playing);
        assert!(engine.record().passed());
    }

    #[test]
    fn two_hour_schedule_records_no_underrun() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 1);
        for index in 0..TWO_HOUR_TRACKS - 1 {
            step(
                &mut engine,
                Command::Preload {
                    id: format!("t{index}"),
                },
            );
            step(&mut engine, Command::Tick(Nanoseconds::from_secs(1)));
            assert_eq!(engine.snapshot().state, PlaybackState::Playing);
        }
        step(&mut engine, Command::Tick(Nanoseconds::from_secs(1)));
        assert_eq!(engine.snapshot().state, PlaybackState::Idle);
        assert_eq!(engine.record().underruns(), 0);
        assert!(engine.record().passed());
    }

    #[test]
    fn a_route_change_fails_the_gapless_soak() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 10);
        step(&mut engine, Command::SinkLost);
        assert!(!engine.record().passed());
        assert_eq!(engine.snapshot().state, PlaybackState::Paused);
    }

    #[test]
    fn sink_return_resumes_and_bluetooth_drops_native_exclusive() {
        let mut engine = Engine::new();
        engine.request_profile(OutputProfile::NativeExclusive);
        load_and_play(&mut engine, 10);
        step(&mut engine, Command::SinkLost);
        step(
            &mut engine,
            Command::SinkReturned {
                class: SinkClass::Bluetooth,
                name: "Headset".to_owned(),
            },
        );
        let snap = engine.snapshot();
        assert_eq!(snap.state, PlaybackState::Playing);
        assert_eq!(snap.active, OutputProfile::Adaptive);
        assert!(!engine.route_is_exclusive());
        assert_eq!(snap.notice, Some(player_core::FORCED_SYSTEM_WORD));
        assert_eq!(snap.device_name, "Headset");
    }

    #[test]
    fn position_publications_stay_at_or_below_thirty_hertz() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 2);
        // One second in 1 ms ticks: 1000 ticks, at most 30 publications.
        for _ in 0..1_000 {
            step(
                &mut engine,
                Command::Tick(Nanoseconds::from_nanos(1_000_000)),
            );
        }
        assert!(engine.publishes() <= 30, "publishes {}", engine.publishes());
    }

    #[test]
    fn first_sample_on_the_short_class_is_under_150ms() {
        let mut engine = Engine::new();
        load_and_play(&mut engine, 1);
        step(&mut engine, Command::Tick(Nanoseconds::from_nanos(1)));
        let elapsed = engine.first_sample().expect("sample");
        assert!(elapsed < Duration::from_millis(150));
    }

    #[test]
    fn default_route_is_adaptive_and_not_exclusive() {
        let engine = Engine::new();
        assert_eq!(engine.snapshot().active, OutputProfile::Adaptive);
        assert!(!engine.route_is_exclusive());
    }

    #[test]
    fn decoder_plugin_is_recorded() {
        let mut engine = Engine::new();
        step(
            &mut engine,
            Command::NoteDecoder {
                plugin: "gst-libav".to_owned(),
            },
        );
        assert_eq!(engine.decoder_plugin(), Some("gst-libav"));
    }
}
