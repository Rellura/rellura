// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]

use player_core::{OutputProfile, ResolvedRoute, FORCED_SYSTEM_WORD};

use crate::theme::{label, Lang};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Empty,
    Loading,
    Ready,
    Error { message: String },
    NoSink,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub artist: String,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Backspace,
    Play,
    Pause,
    Next,
    Previous,
    SeekForward,
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    phase: Phase,
    lang: Lang,
    filter: String,
    rows: Vec<Row>,
    scroll: usize,
    viewport: usize,
    device_name: String,
    notice: Option<&'static str>,
    active: OutputProfile,
    playing: bool,
    position_label: String,
    cover_generation: u64,
    playback_generation: u64,
    transport: Vec<&'static str>,
}

impl Session {
    pub fn new(lang: Lang) -> Self {
        Self {
            phase: Phase::Empty,
            lang,
            filter: String::new(),
            rows: Vec::new(),
            scroll: 0,
            viewport: 12,
            device_name: String::new(),
            notice: None,
            active: OutputProfile::Adaptive,
            playing: false,
            position_label: "0:00".to_owned(),
            cover_generation: 0,
            playback_generation: 0,
            transport: Vec::new(),
        }
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn set_loading(&mut self) {
        self.phase = Phase::Loading;
    }

    pub fn set_error(&mut self, message: impl Into<String>) {
        self.phase = Phase::Error {
            message: message.into(),
        };
        self.playing = false;
    }

    pub fn set_rows(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.scroll = 0;
        self.phase = if self.rows.is_empty() {
            Phase::Empty
        } else {
            Phase::Ready
        };
    }

    pub fn apply_route(&mut self, device_name: impl Into<String>, route: &ResolvedRoute) {
        self.device_name = device_name.into();
        self.active = route.active;
        self.notice = route.downgraded_from_native.then_some(FORCED_SYSTEM_WORD);
        if self.device_name.is_empty() && self.phase == Phase::Ready {
            self.phase = Phase::NoSink;
        }
    }

    pub fn mark_no_sink(&mut self) {
        self.phase = Phase::NoSink;
        self.playing = false;
    }

    /// Cover decode finishes off the audio path. Playback generation stays put.
    pub fn apply_cover(&mut self) {
        self.cover_generation = self.cover_generation.saturating_add(1);
    }

    pub fn note_playback(&mut self) {
        self.playback_generation = self.playback_generation.saturating_add(1);
        self.playing = true;
        if matches!(self.phase, Phase::Empty | Phase::Loading | Phase::NoSink)
            && !self.rows.is_empty()
        {
            self.phase = Phase::Ready;
        }
    }

    pub fn cover_generation(&self) -> u64 {
        self.cover_generation
    }

    pub fn playback_generation(&self) -> u64 {
        self.playback_generation
    }

    pub fn handle_key(&mut self, key: Key) {
        match key {
            Key::Char(ch) => self.filter.push(ch),
            Key::Backspace => {
                self.filter.pop();
            }
            Key::Play => self.transport.push("play"),
            Key::Pause => {
                self.playing = false;
                self.transport.push("pause");
            }
            Key::Next => self.transport.push("next"),
            Key::Previous => self.transport.push("previous"),
            Key::SeekForward => self.transport.push("seek"),
            Key::Down => {
                let count = self.filtered().len();
                if self.scroll + 1 < count {
                    self.scroll += 1;
                }
            }
            Key::Up => self.scroll = self.scroll.saturating_sub(1),
        }
    }

    pub fn transport_log(&self) -> &[&'static str] {
        &self.transport
    }

    pub fn filtered(&self) -> Vec<Row> {
        let needle = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|row| {
                needle.is_empty()
                    || row.artist.to_lowercase().contains(&needle)
                    || row.title.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect()
    }

    /// The collection list is a window, not the whole library.
    pub fn visible(&self) -> Vec<Row> {
        let filtered = self.filtered();
        let start = self.scroll.min(filtered.len());
        let end = (start + self.viewport).min(filtered.len());
        filtered[start..end].to_vec()
    }

    #[must_use]
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("device: {}", self.device_name));
        if let Some(word) = self.notice {
            lines.push(format!("notice: {word}"));
        }
        lines.push(format!("time: {}", self.position_label));
        lines.push(match &self.phase {
            Phase::Empty => label(self.lang, "empty").to_owned(),
            Phase::Loading => label(self.lang, "loading").to_owned(),
            Phase::Error { message } => format!("{}: {message}", label(self.lang, "error")),
            Phase::NoSink => label(self.lang, "nosink").to_owned(),
            Phase::Ready => {
                let visible = self.visible();
                let titles: Vec<&str> = visible.iter().map(|row| row.title.as_str()).collect();
                format!("ready: {}", titles.join(" | "))
            }
        });
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Lang;
    use player_core::{resolve_route, OutputProfile, SinkClass};

    fn rows() -> Vec<Row> {
        (0..30)
            .map(|index| Row {
                artist: format!("Artist{index}"),
                title: format!("Title{index}"),
            })
            .collect()
    }

    #[test]
    fn empty_loading_error_and_ready_are_distinct() {
        let mut session = Session::new(Lang::De);
        assert!(matches!(session.phase(), Phase::Empty));
        assert!(session.render().contains("Keine Stücke"));
        session.set_loading();
        assert!(session.render().contains("Sammlung wird gelesen"));
        session.set_error("missing");
        assert!(session.render().contains("missing"));
        session.set_rows(rows());
        assert!(matches!(session.phase(), Phase::Ready));
    }

    #[test]
    fn the_list_is_a_window_and_the_filter_narrows_it() {
        let mut session = Session::new(Lang::En);
        session.set_rows(rows());
        assert_eq!(session.visible().len(), 12);
        session.handle_key(Key::Char('2'));
        session.handle_key(Key::Char('9'));
        let visible = session.visible();
        assert!(visible
            .iter()
            .all(|row| row.title.contains('2') || row.artist.contains('2')));
        assert!(visible.iter().any(|row| row.title == "Title29"));
    }

    #[test]
    fn transport_keys_are_recorded_and_cover_does_not_count_as_playback() {
        let mut session = Session::new(Lang::En);
        session.set_rows(rows());
        session.handle_key(Key::Play);
        session.handle_key(Key::Pause);
        session.handle_key(Key::Next);
        session.handle_key(Key::Previous);
        session.handle_key(Key::SeekForward);
        assert_eq!(
            session.transport_log(),
            ["play", "pause", "next", "previous", "seek"]
        );
        let playback = session.playback_generation();
        session.apply_cover();
        assert_eq!(session.playback_generation(), playback);
        assert_eq!(session.cover_generation(), 1);
    }

    #[test]
    fn a_forced_downgrade_is_one_word_on_the_status_line() {
        let mut session = Session::new(Lang::En);
        session.set_rows(rows());
        let route = resolve_route(OutputProfile::NativeExclusive, SinkClass::Bluetooth);
        session.apply_route("Headset", &route);
        let frame = session.render();
        assert!(frame.contains("device: Headset"));
        assert!(frame.contains("notice: System"));
        assert!(!frame.contains("44.1"));
    }

    #[test]
    fn keyboard_moves_the_window() {
        let mut session = Session::new(Lang::En);
        session.set_rows(rows());
        session.handle_key(Key::Down);
        assert_eq!(session.visible()[0].title, "Title1");
        session.handle_key(Key::Up);
        assert_eq!(session.visible()[0].title, "Title0");
    }
}
