// SPDX-License-Identifier: GPL-3.0-or-later
//! Slint window. One toolkit. The list is a `ListView`, so only visible rows are built.

use std::cell::RefCell;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

use player_core::{Nanoseconds, PlaybackState};
use player_engine_gst::{Event, Output, Player};
use player_library::Library;
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};

use crate::catalog::{matching_indices, ListedTrack};
use crate::controller::Controller;

slint::include_modules!();

/// Position on screen. The timer stops while nothing plays.
const REFRESH: Duration = Duration::from_millis(50);
/// Polls without playback before the timer stops. One second, because a request
/// may still be on its way to the playback thread.
const QUIET_LIMIT: u32 = 20;

/// Everything the callbacks share. `RefCell` because Slint callbacks are `Fn`
/// and run on one thread; each callback borrows once and never calls another.
struct App {
    catalog: Vec<ListedTrack>,
    shown: Vec<usize>,
    controller: Controller<Player>,
    events: Receiver<Event>,
    quiet_polls: u32,
}

impl App {
    fn filter(&mut self, ui: &MainWindow, query: &str) {
        self.shown = matching_indices(&self.catalog, query);
        let rows = self
            .shown_tracks()
            .map(|track| Track {
                artist: track.artist.as_str().into(),
                album: track.album.as_str().into(),
                title: track.display_title().into(),
            })
            .collect::<Vec<_>>();
        ui.set_tracks(ModelRc::new(VecModel::from(rows)));
        ui.set_selected(0);
    }

    fn shown_tracks(&self) -> impl Iterator<Item = &ListedTrack> {
        self.shown
            .iter()
            .filter_map(|index| self.catalog.get(*index))
    }

    fn play_shown(&mut self, index: i32) {
        if let Ok(index) = usize::try_from(index) {
            let tracks = self.shown_tracks().cloned().collect();
            self.controller.play_list(tracks, index);
        }
    }

    fn toggle(&mut self, selected: i32) {
        if !self.controller.toggle() {
            self.play_shown(selected);
        }
    }

    /// Applies pending events and draws the snapshot. Returns whether to poll again.
    fn refresh(&mut self, ui: &MainWindow) -> bool {
        while let Ok(event) = self.events.try_recv() {
            self.controller.on_event(event);
        }
        let snapshot = self.controller.snapshot();
        let playing = snapshot.state == PlaybackState::Playing;
        if let Some(track) = self.controller.current() {
            ui.set_now_title(track.display_title().into());
            ui.set_now_artist(track.artist.as_str().into());
            ui.set_now_album(track.album.as_str().into());
        }
        ui.set_playing(playing);
        if let Some(output) = &snapshot.output {
            ui.set_device(output.as_str().into());
        }
        ui.set_loading(snapshot.loading);
        ui.set_length_text(clock(snapshot.length).into());
        ui.set_seekable(
            snapshot.length.get() > 0 && (playing || snapshot.state == PlaybackState::Paused),
        );
        if !ui.get_seeking() {
            ui.set_position_text(clock(snapshot.position).into());
            ui.set_progress(progress(snapshot.position, snapshot.length));
        }
        ui.set_status(self.controller.problem().unwrap_or_default().into());
        self.quiet_polls = if playing { 0 } else { self.quiet_polls + 1 };
        self.quiet_polls < QUIET_LIMIT
    }
}

/// `m:ss`, or `h:mm:ss` from one hour.
fn clock(time: Nanoseconds) -> String {
    let seconds = time.get().max(0) / 1_000_000_000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn progress(position: Nanoseconds, length: Nanoseconds) -> f32 {
    if length.get() <= 0 {
        return 0.0;
    }
    (position.get() as f64 / length.get() as f64).clamp(0.0, 1.0) as f32
}

fn position_at(fraction: f32, length: Nanoseconds) -> Nanoseconds {
    Nanoseconds::from_nanos((f64::from(fraction).clamp(0.0, 1.0) * length.get() as f64) as i64)
}

fn load_catalog(database: &Path) -> Result<Vec<ListedTrack>, String> {
    Library::open(database)
        .and_then(|library| library.all_tracks())
        .map(|tracks| {
            tracks
                .into_iter()
                .map(|track| ListedTrack {
                    artist: track.artist,
                    album: track.album,
                    title: track.title,
                    path: track.path.display().to_string(),
                })
                .collect()
        })
        .map_err(|error| format!("{error:?}"))
}

pub fn run_gui(database: &Path) -> ExitCode {
    let (sender, events) = channel();
    let player = match Player::new(Output::System, sender) {
        Ok(player) => player,
        Err(error) => {
            eprintln!("Wiedergabe konnte nicht gestartet werden: {error}");
            return ExitCode::from(1);
        }
    };
    let ui = match MainWindow::new() {
        Ok(ui) => ui,
        Err(error) => {
            eprintln!("Fenster konnte nicht geöffnet werden: {error}");
            return ExitCode::from(1);
        }
    };
    let (catalog, notice) = match load_catalog(database) {
        Ok(catalog) if catalog.is_empty() => (
            catalog,
            "collection.db ist leer oder fehlt. player scan ~/Music".to_owned(),
        ),
        Ok(catalog) => (catalog, String::new()),
        Err(error) => (
            Vec::new(),
            format!("Sammlung konnte nicht gelesen werden: {error}"),
        ),
    };
    ui.set_total(i32::try_from(catalog.len()).unwrap_or(i32::MAX));
    ui.set_status(notice.into());

    let events = forward_events(&ui, events);
    let app = Rc::new(RefCell::new(App {
        catalog,
        shown: Vec::new(),
        controller: Controller::new(player),
        events,
        quiet_polls: 0,
    }));
    app.borrow_mut().filter(&ui, "");
    connect(&ui, &app);

    ui.invoke_focus_list();
    if let Err(error) = ui.run() {
        eprintln!("Das Fenster wurde unerwartet geschlossen: {error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

/// Wakes the window for every event. The refresh timer rests while paused, and a
/// returning output has to be noticed then as well.
fn forward_events(ui: &MainWindow, events: Receiver<Event>) -> Receiver<Event> {
    let (sender, forwarded) = channel();
    let ui = ui.as_weak();
    std::thread::spawn(move || {
        while let Ok(event) = events.recv() {
            let woken = sender.send(event).is_ok()
                && ui
                    .upgrade_in_event_loop(|ui| ui.invoke_playback_event())
                    .is_ok();
            if !woken {
                break;
            }
        }
    });
    forwarded
}

fn connect(ui: &MainWindow, app: &Rc<RefCell<App>>) {
    let timer = Rc::new(Timer::default());

    // Runs one user action, draws the result, and polls for as long as it plays.
    let act = {
        let ui = ui.as_weak();
        let app = app.clone();
        Rc::new(move |action: &dyn Fn(&mut App, &MainWindow)| {
            let Some(window) = ui.upgrade() else {
                return;
            };
            {
                let mut app = app.borrow_mut();
                app.quiet_polls = 0;
                action(&mut app, &window);
                app.refresh(&window);
            }
            let (ui, app) = (ui.clone(), app.clone());
            // Weak: the timer owns this closure, so an `Rc` to it would leak both.
            let own_timer = Rc::downgrade(&timer);
            timer.start(TimerMode::Repeated, REFRESH, move || {
                let keep = ui.upgrade().is_some_and(|ui| app.borrow_mut().refresh(&ui));
                if let (false, Some(timer)) = (keep, own_timer.upgrade()) {
                    timer.stop();
                }
            });
        })
    };

    ui.on_filter_edited({
        let (ui, app) = (ui.as_weak(), app.clone());
        move |text| {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut().filter(&ui, text.as_str());
            }
        }
    });
    ui.on_playback_event({
        let act = act.clone();
        // The refresh that follows every action takes the event.
        move || act(&|_, _| {})
    });
    ui.on_play_index({
        let act = act.clone();
        move |index| act(&|app, _| app.play_shown(index))
    });
    ui.on_play_pause({
        let act = act.clone();
        move || act(&|app, ui| app.toggle(ui.get_selected()))
    });
    ui.on_next_track({
        let act = act.clone();
        move || act(&|app, _| app.controller.next())
    });
    ui.on_previous_track({
        let act = act.clone();
        move || act(&|app, _| app.controller.previous())
    });
    ui.on_seek_to({
        let act = act.clone();
        move |fraction| {
            act(&|app, _| {
                let length = app.controller.snapshot().length;
                app.controller.seek(position_at(fraction, length));
            });
        }
    });
    ui.on_seek_by({
        let act = act.clone();
        move |seconds| {
            act(&|app, _| {
                app.controller
                    .seek_by(Nanoseconds::from_secs(i64::from(seconds)));
            });
        }
    });
    ui.on_volume_changed(move |volume| {
        act(&|app, _| app.controller.set_volume(f64::from(volume)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_adds_hours_only_when_needed() {
        assert_eq!(clock(Nanoseconds::from_secs(0)), "0:00");
        assert_eq!(clock(Nanoseconds::from_secs(65)), "1:05");
        assert_eq!(clock(Nanoseconds::from_secs(3_605)), "1:00:05");
    }

    #[test]
    fn progress_and_seek_survive_an_unknown_length() {
        let unknown = Nanoseconds::default();
        assert_eq!(progress(Nanoseconds::from_secs(5), unknown), 0.0);
        assert_eq!(position_at(0.5, unknown), unknown);
        let length = Nanoseconds::from_secs(200);
        assert_eq!(position_at(0.25, length), Nanoseconds::from_secs(50));
        assert_eq!(progress(Nanoseconds::from_secs(50), length), 0.25);
    }
}
