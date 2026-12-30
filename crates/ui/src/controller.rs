// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Connects the queue to playback.
//!
//! The queue is copied when playback starts, so searching the collection does
//! not change what plays next.

use std::path::Path;

use player_core::{Nanoseconds, PlaybackState, TrackId};
use player_engine_gst::{
    AudioOutput, Event, EventKind, Media, Player, PlayerError, PlayerSnapshot, Problem,
};
use player_playlist::Queue;

use crate::catalog::ListedTrack;
use crate::text::Lang;

/// "Previous" restarts a track that has played longer than this.
const RESTART_AFTER: Nanoseconds = Nanoseconds::from_secs(3);

/// The playback side. A trait so the queue rules are tested without audio.
pub trait Deck {
    fn play(&self, track: &ListedTrack, next: Option<&ListedTrack>) -> Result<u64, PlayerError>;
    fn set_next(&self, generation: u64, next: Option<&ListedTrack>) -> Result<(), PlayerError>;
    fn pause(&self) -> Result<(), PlayerError>;
    fn resume(&self) -> Result<(), PlayerError>;
    fn stop(&self) -> Result<(), PlayerError>;
    fn seek(&self, to: Nanoseconds) -> Result<(), PlayerError>;
    fn set_volume(&self, volume: f64) -> Result<(), PlayerError>;
    fn snapshot(&self) -> PlayerSnapshot;
    /// Whether playback goes on by itself when a lost output is back.
    fn notices_returns(&self) -> bool;
    fn outputs(&self) -> Vec<AudioOutput>;
    fn choose_output(&self, key: Option<String>) -> Result<(), PlayerError>;
}

fn media(track: &ListedTrack) -> Result<Media, PlayerError> {
    Media::from_path(TrackId::new(track.path.as_str()), Path::new(&track.path))
}

impl Deck for Player {
    fn play(&self, track: &ListedTrack, next: Option<&ListedTrack>) -> Result<u64, PlayerError> {
        // `transpose` turns `Option<Result<_>>` into `Result<Option<_>>`, so `?` applies.
        Player::play(self, media(track)?, next.map(media).transpose()?)
    }

    fn set_next(&self, generation: u64, next: Option<&ListedTrack>) -> Result<(), PlayerError> {
        Player::set_next(self, generation, next.map(media).transpose()?)
    }

    fn pause(&self) -> Result<(), PlayerError> {
        Player::pause(self)
    }

    fn resume(&self) -> Result<(), PlayerError> {
        Player::resume(self)
    }

    fn stop(&self) -> Result<(), PlayerError> {
        Player::stop(self)
    }

    fn seek(&self, to: Nanoseconds) -> Result<(), PlayerError> {
        Player::seek(self, to)
    }

    fn set_volume(&self, volume: f64) -> Result<(), PlayerError> {
        Player::set_volume(self, volume)
    }

    fn snapshot(&self) -> PlayerSnapshot {
        Player::snapshot(self)
    }

    fn notices_returns(&self) -> bool {
        Player::notices_returns(self)
    }

    fn outputs(&self) -> Vec<AudioOutput> {
        Player::outputs(self)
    }

    fn choose_output(&self, key: Option<String>) -> Result<(), PlayerError> {
        Player::choose_output(self, key)
    }
}

pub struct Controller<D> {
    deck: D,
    /// Of the problems it reports.
    lang: Lang,
    queue: Queue<ListedTrack>,
    generation: u64,
    /// Queue index the deck will play after the current track.
    follower: Option<usize>,
    /// The requested track has not reported its start yet.
    awaiting_start: bool,
    problem: Option<String>,
}

impl<D: Deck> Controller<D> {
    pub fn new(deck: D, lang: Lang) -> Self {
        Self {
            deck,
            lang,
            queue: Queue::new(),
            generation: 0,
            follower: None,
            awaiting_start: false,
            problem: None,
        }
    }

    pub fn play_list(&mut self, tracks: Vec<ListedTrack>, index: usize) {
        self.problem = None;
        self.queue = Queue::from_items(tracks, index);
        self.play_current();
    }

    pub fn current(&self) -> Option<&ListedTrack> {
        self.queue.current()
    }

    /// The last failure, until the user starts something else.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Hands the last failure over, so a log prints it once.
    pub fn take_problem(&mut self) -> Option<String> {
        self.problem.take()
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.deck.snapshot()
    }

    /// Returns false when nothing is loaded, so the caller can start the selection.
    pub fn toggle(&mut self) -> bool {
        if self.queue.current().is_none() {
            return false;
        }
        match self.deck.snapshot().state {
            PlaybackState::Playing => self.note(self.deck.pause()),
            PlaybackState::Paused => {
                self.problem = None;
                self.note(self.deck.resume());
            }
            PlaybackState::Empty | PlaybackState::Idle | PlaybackState::Error => {
                self.problem = None;
                self.play_current();
            }
        }
        true
    }

    /// Whether something plays now, or is about to.
    pub fn is_playing(&self) -> bool {
        self.deck.snapshot().state == PlaybackState::Playing
    }

    /// Ends playback. The track stays loaded, and plays from its start again.
    pub fn stop(&mut self) {
        self.note(self.deck.stop());
    }

    /// Whether [`Self::next`] has somewhere to go.
    pub fn has_next(&self) -> bool {
        let next = self.queue.position().map(|index| index + 1);
        next.is_some_and(|index| self.queue.get(index).is_some())
    }

    pub fn next(&mut self) {
        if self.queue.forward().is_some() {
            self.problem = None;
            self.play_current();
        }
    }

    pub fn previous(&mut self) {
        let restart = self.deck.snapshot().position > RESTART_AFTER;
        if restart || self.queue.back().is_none() {
            self.seek(Nanoseconds::default());
        } else {
            self.problem = None;
            self.play_current();
        }
    }

    pub fn seek(&mut self, to: Nanoseconds) {
        self.note(self.deck.seek(to));
    }

    pub fn seek_by(&mut self, delta: Nanoseconds) {
        let snapshot = self.deck.snapshot();
        let to = snapshot.position.saturating_add(delta);
        self.seek(to.clamp(Nanoseconds::default(), snapshot.length));
    }

    pub fn set_volume(&mut self, volume: f64) {
        self.note(self.deck.set_volume(volume));
    }

    /// The outputs to choose from.
    pub fn outputs(&self) -> Vec<AudioOutput> {
        self.deck.outputs()
    }

    /// `None` follows the system.
    pub fn choose_output(&mut self, key: Option<String>) {
        self.note(self.deck.choose_output(key));
    }

    /// Returns false once the queue has played to its end.
    pub fn on_event(&mut self, event: Event) -> bool {
        if event.generation != self.generation {
            return true;
        }
        match event.kind {
            EventKind::Started { .. } => {
                if self.awaiting_start {
                    self.awaiting_start = false;
                } else if let Some(index) = self.follower {
                    self.queue.jump(index);
                    self.follow(index + 1);
                }
                true
            }
            EventKind::NextFailed { problem, .. } => {
                if let Some(index) = self.follower {
                    self.note_track(index, &problem);
                    self.follow(index + 1);
                }
                true
            }
            EventKind::Failed { problem, .. } => {
                if let Some(index) = self.queue.position() {
                    self.note_track(index, &problem);
                }
                self.play_follower()
            }
            EventKind::OutputLost { output } => {
                self.problem = Some(if self.deck.notices_returns() {
                    self.lang.output_lost(&output)
                } else {
                    self.lang.output_lost_without_plugin(&output)
                });
                true
            }
            EventKind::OutputReturned => {
                self.problem = None;
                true
            }
            EventKind::OutputElsewhere { output } => {
                self.problem = Some(self.lang.output_elsewhere(&output));
                true
            }
            // The name is in the snapshot, which the window draws after each event.
            EventKind::OutputChanged { .. } => true,
            // A follower can be named just after a very short track ran out.
            EventKind::Finished => self.play_follower(),
        }
    }

    fn play_follower(&mut self) -> bool {
        let Some(index) = self.follower else {
            return false;
        };
        self.queue.jump(index);
        self.play_current();
        true
    }

    fn play_current(&mut self) {
        let Some(index) = self.queue.position() else {
            return;
        };
        let next = index + 1;
        self.follower = self.queue.get(next).map(|_| next);
        let Some(track) = self.queue.get(index) else {
            return;
        };
        match self.deck.play(track, self.queue.get(next)) {
            Ok(generation) => {
                self.generation = generation;
                self.awaiting_start = true;
            }
            Err(error) => self.problem = Some(error.to_string()),
        }
    }

    fn follow(&mut self, index: usize) {
        let track = self.queue.get(index);
        self.follower = track.map(|_| index);
        let result = self.deck.set_next(self.generation, track);
        self.note(result);
    }

    fn note(&mut self, result: Result<(), PlayerError>) {
        if let Err(error) = result {
            self.problem = Some(error.to_string());
        }
    }

    fn note_track(&mut self, index: usize, problem: &Problem) {
        let message = match problem {
            Problem::MissingDecoder(name) => self.lang.missing_decoder(name),
            Problem::Other(message) => message.clone(),
        };
        let title = self
            .queue
            .get(index)
            .map_or("?", ListedTrack::display_title);
        self.problem = Some(format!("{title}: {message}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// Records requests. Interior mutability because `Deck` takes `&self`.
    #[derive(Default)]
    struct FakeDeck {
        log: RefCell<Vec<String>>,
        generation: Cell<u64>,
        state: Cell<Option<PlaybackState>>,
        position: Cell<i64>,
        plugin_missing: Cell<bool>,
    }

    fn name(track: Option<&ListedTrack>) -> &str {
        track.map_or("-", |track| track.path.as_str())
    }

    impl Deck for FakeDeck {
        fn play(&self, t: &ListedTrack, n: Option<&ListedTrack>) -> Result<u64, PlayerError> {
            self.log
                .borrow_mut()
                .push(format!("play {} then {}", t.path, name(n)));
            self.generation.set(self.generation.get() + 1);
            Ok(self.generation.get())
        }
        fn set_next(&self, _: u64, n: Option<&ListedTrack>) -> Result<(), PlayerError> {
            self.log.borrow_mut().push(format!("next {}", name(n)));
            Ok(())
        }
        fn pause(&self) -> Result<(), PlayerError> {
            self.log.borrow_mut().push("pause".into());
            Ok(())
        }
        fn resume(&self) -> Result<(), PlayerError> {
            self.log.borrow_mut().push("resume".into());
            Ok(())
        }
        fn stop(&self) -> Result<(), PlayerError> {
            self.log.borrow_mut().push("stop".into());
            Ok(())
        }
        fn seek(&self, to: Nanoseconds) -> Result<(), PlayerError> {
            self.log.borrow_mut().push(format!("seek {}", to.get()));
            Ok(())
        }
        fn set_volume(&self, _: f64) -> Result<(), PlayerError> {
            Ok(())
        }
        fn snapshot(&self) -> PlayerSnapshot {
            PlayerSnapshot {
                state: self.state.get().unwrap_or(PlaybackState::Playing),
                position: Nanoseconds::from_nanos(self.position.get()),
                length: Nanoseconds::from_secs(100),
                ..PlayerSnapshot::default()
            }
        }
        fn notices_returns(&self) -> bool {
            !self.plugin_missing.get()
        }
        fn outputs(&self) -> Vec<AudioOutput> {
            Vec::new()
        }
        fn choose_output(&self, _: Option<String>) -> Result<(), PlayerError> {
            Ok(())
        }
    }

    fn playing(paths: &[&str], index: usize) -> Controller<FakeDeck> {
        let tracks = paths
            .iter()
            .map(|path| ListedTrack {
                path: (*path).to_owned(),
                ..ListedTrack::default()
            })
            .collect();
        let mut controller = Controller::new(FakeDeck::default(), Lang::En);
        controller.play_list(tracks, index);
        controller
    }

    fn started(generation: u64, id: &str) -> Event {
        Event {
            generation,
            kind: EventKind::Started {
                id: TrackId::new(id),
                gapless: false,
            },
        }
    }

    fn event(generation: u64, kind: EventKind) -> Event {
        Event { generation, kind }
    }

    fn log(controller: &Controller<FakeDeck>) -> Vec<String> {
        controller.deck.log.borrow().clone()
    }

    fn at(controller: &Controller<FakeDeck>) -> &str {
        name(controller.current())
    }

    #[test]
    fn an_album_advances_and_always_names_the_follower() {
        let mut c = playing(&["a", "b", "c"], 0);
        c.on_event(started(1, "a"));
        assert_eq!(at(&c), "a");
        c.on_event(started(1, "b"));
        assert_eq!(at(&c), "b");
        c.on_event(started(1, "c"));
        assert_eq!(at(&c), "c");
        assert!(!c.on_event(event(1, EventKind::Finished)));
        assert_eq!(log(&c), ["play a then b", "next c", "next -"]);
    }

    #[test]
    fn events_from_a_replaced_track_change_nothing() {
        let mut c = playing(&["a", "b", "c"], 0);
        c.next();
        assert!(c.on_event(event(1, EventKind::Finished)));
        assert_eq!(at(&c), "b");
        assert_eq!(log(&c), ["play a then b", "play b then c"]);
    }

    #[test]
    fn a_bad_follower_is_named_and_skipped_even_before_the_first_start() {
        let mut c = playing(&["a", "bad", "c"], 0);
        c.on_event(event(
            1,
            EventKind::NextFailed {
                id: TrackId::new("bad"),
                problem: Problem::Other("broken".into()),
            },
        ));
        c.on_event(started(1, "a"));
        assert_eq!(at(&c), "a");
        assert_eq!(c.problem(), Some("bad: broken"));
        c.on_event(started(1, "c"));
        assert_eq!(at(&c), "c");
        assert_eq!(log(&c), ["play a then bad", "next c", "next -"]);
    }

    #[test]
    fn a_failed_track_moves_on_and_stops_at_the_end() {
        let mut c = playing(&["bad", "worse"], 0);
        let failed = |generation| {
            event(
                generation,
                EventKind::Failed {
                    id: TrackId::new("x"),
                    problem: Problem::Other("broken".into()),
                },
            )
        };
        assert!(c.on_event(failed(1)));
        assert_eq!(at(&c), "worse");
        assert!(!c.on_event(failed(2)));
        assert_eq!(c.problem(), Some("worse: broken"));
    }

    #[test]
    fn a_midi_file_without_the_plugin_names_what_is_missing() {
        let mut c = playing(&["tune"], 0);
        c.on_event(event(
            1,
            EventKind::Failed {
                id: TrackId::new("tune"),
                problem: Problem::MissingDecoder("audio/x-midi-event decoder".into()),
            },
        ));
        let problem = c.problem().unwrap();
        assert!(problem.starts_with("tune: "), "{problem}");
        assert!(problem.contains("FluidSynth"), "{problem}");
        assert!(problem.contains("sound font"), "{problem}");
    }

    #[test]
    fn a_follower_named_too_late_still_plays() {
        let mut c = playing(&["a", "b", "c"], 0);
        c.on_event(started(1, "a"));
        c.on_event(started(1, "b"));
        assert!(c.on_event(event(1, EventKind::Finished)));
        assert_eq!(at(&c), "c");
    }

    #[test]
    fn previous_restarts_a_track_that_is_under_way() {
        let mut c = playing(&["a", "b"], 1);
        c.deck.position.set(4_000_000_000);
        c.previous();
        assert_eq!(at(&c), "b");
        c.deck.position.set(1_000_000_000);
        c.previous();
        assert_eq!(at(&c), "a");
        assert_eq!(log(&c), ["play b then -", "seek 0", "play a then b"]);
    }

    #[test]
    fn toggle_pauses_resumes_and_replays_after_the_end() {
        let mut c = playing(&["a"], 0);
        assert!(c.toggle());
        c.deck.state.set(Some(PlaybackState::Paused));
        c.toggle();
        c.deck.state.set(Some(PlaybackState::Idle));
        c.toggle();
        assert_eq!(
            log(&c),
            ["play a then -", "pause", "resume", "play a then -"]
        );
        assert!(!Controller::new(FakeDeck::default(), Lang::En).toggle());
    }

    #[test]
    fn a_lost_output_keeps_the_track_and_says_so_until_it_plays_again() {
        let mut c = playing(&["a", "b"], 0);
        c.on_event(started(1, "a"));
        let lost = EventKind::OutputLost {
            output: "USB".into(),
        };
        assert!(c.on_event(event(1, lost)));
        assert_eq!(at(&c), "a");
        assert_eq!(c.problem(), Some("Paused, output disconnected: USB"));
        c.on_event(event(1, EventKind::OutputReturned));
        assert_eq!(c.problem(), None);
        let elsewhere = EventKind::OutputElsewhere {
            output: "Speakers".into(),
        };
        c.on_event(event(1, elsewhere));
        assert!(c.problem().is_some_and(|text| text.contains("Speakers")));
        assert_eq!(log(&c), ["play a then b"]);
    }

    #[test]
    fn a_stopped_track_plays_from_its_start_again() {
        let mut c = playing(&["a", "b"], 1);
        assert!(c.is_playing() && !c.has_next());
        c.stop();
        c.deck.state.set(Some(PlaybackState::Empty));
        assert!(!c.is_playing());
        c.toggle();
        assert_eq!(log(&c), ["play b then -", "stop", "play b then -"]);
        assert!(playing(&["a", "b"], 0).has_next());
    }

    #[test]
    fn a_missing_plugin_is_named_when_it_matters() {
        let mut c = playing(&["a"], 0);
        c.deck.plugin_missing.set(true);
        let lost = EventKind::OutputLost {
            output: "USB".into(),
        };
        c.on_event(event(1, lost));
        let problem = c.problem().unwrap();
        assert!(problem.contains("USB") && problem.contains("PipeWire plugin"));
    }

    #[test]
    fn a_relative_seek_stays_inside_the_track() {
        let mut c = playing(&["a"], 0);
        c.deck.position.set(4_000_000_000);
        c.seek_by(Nanoseconds::from_secs(-10));
        c.seek_by(Nanoseconds::from_secs(500));
        assert_eq!(log(&c)[1..], ["seek 0", "seek 100000000000"]);
    }
}
