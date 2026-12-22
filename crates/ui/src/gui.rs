// SPDX-License-Identifier: GPL-3.0-or-later
//! Slint window. One toolkit. The list is a `ListView`, so only visible rows are built.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use player_core::{Nanoseconds, PlaybackState};
use player_engine_gst::{Event, Output, Player};
use player_library::{Library, LibraryError, Scan};
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, Timer, TimerMode};

use crate::catalog::ListedTrack;
use crate::controller::Controller;
use crate::location::{locate_collection, open_collection};

slint::include_modules!();

/// Position on screen. The timer stops while nothing plays.
const REFRESH: Duration = Duration::from_millis(50);
/// Polls without playback before the timer stops. One second, because a request
/// may still be on its way to the playback thread.
const QUIET_LIMIT: u32 = 20;

/// The rows the list asks for. Only visible ones are turned into text, so typing
/// in a large collection does not copy it.
struct ShownTracks {
    catalog: Rc<Vec<ListedTrack>>,
    shown: Rc<Vec<usize>>,
}

impl Model for ShownTracks {
    type Data = Track;

    fn row_count(&self) -> usize {
        self.shown.len()
    }

    fn row_data(&self, row: usize) -> Option<Track> {
        let track = self.catalog.get(*self.shown.get(row)?)?;
        Some(Track {
            artist: track.artist.as_str().into(),
            album: track.album.as_str().into(),
            title: track.display_title().into(),
        })
    }

    /// The rows never change. A new filter brings a new model.
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

/// Everything the callbacks share. `RefCell` because Slint callbacks are `Fn`
/// and run on one thread; each callback borrows once and never calls another.
struct App {
    library: Library,
    /// `Rc` because the list model on screen shares both.
    catalog: Rc<Vec<ListedTrack>>,
    shown: Rc<Vec<usize>>,
    query: String,
    controller: Controller<Player>,
    events: Receiver<Event>,
    quiet_polls: u32,
    scan: Option<BackgroundScan>,
}

impl App {
    fn reload(&mut self, ui: &MainWindow) -> Result<(), LibraryError> {
        let selected = usize::try_from(ui.get_selected())
            .ok()
            .and_then(|row| self.shown_track(row))
            .map(|track| track.id);
        let tracks = self.library.all_tracks()?;
        self.catalog = Rc::new(tracks.into_iter().map(ListedTrack::from).collect());
        ui.set_total(i32::try_from(self.catalog.len()).unwrap_or(i32::MAX));
        self.show_matches(ui)?;
        // The same track stays selected, wherever it is now.
        let row = (0..self.shown.len())
            .find(|row| self.shown_track(*row).map(|track| track.id) == selected);
        if let Some(row) = row.and_then(|row| i32::try_from(row).ok()) {
            ui.set_selected(row);
            ui.invoke_reveal_selected();
        }
        Ok(())
    }

    fn filter(&mut self, ui: &MainWindow, query: &str) {
        self.query = query.to_owned();
        if let Err(error) = self.show_matches(ui) {
            ui.set_library_status(error.to_string().into());
        }
    }

    fn show_matches(&mut self, ui: &MainWindow) -> Result<(), LibraryError> {
        let ids = self.library.search(&self.query)?;
        let matches = |track: &ListedTrack| ids.as_ref().is_none_or(|ids| ids.contains(&track.id));
        self.shown = Rc::new(
            (0..self.catalog.len())
                .filter(|index| matches(&self.catalog[*index]))
                .collect(),
        );
        ui.set_tracks(ModelRc::new(ShownTracks {
            catalog: self.catalog.clone(),
            shown: self.shown.clone(),
        }));
        ui.set_selected(0);
        Ok(())
    }

    fn shown_track(&self, row: usize) -> Option<&ListedTrack> {
        self.catalog.get(*self.shown.get(row)?)
    }

    fn shown_tracks(&self) -> impl Iterator<Item = &ListedTrack> {
        self.shown
            .iter()
            .filter_map(|index| self.catalog.get(*index))
    }

    /// Scans every known folder again. A scan that is under way goes on.
    fn rescan(&mut self, ui: &MainWindow) {
        if ui.get_scanning() {
            return;
        }
        match self.library.folders() {
            Ok(folders) if folders.is_empty() => {
                ui.set_library_status("Ordner hinzufügen: player scan ~/Music".into());
            }
            Ok(_) => {
                ui.set_scanning(true);
                self.scan = Some(BackgroundScan::start(ui));
            }
            Err(error) => ui.set_library_status(error.to_string().into()),
        }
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

/// Reads the folders on its own thread and connection. Dropping it stops the
/// scan after the current file and waits for that.
struct BackgroundScan {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl BackgroundScan {
    fn start(ui: &MainWindow) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let ui = ui.as_weak();
        let thread = std::thread::spawn(move || {
            let say = |text: String| {
                // Fails only when the window is gone, and then nobody reads it.
                let _ = ui.upgrade_in_event_loop(move |ui| ui.set_library_status(text.into()));
            };
            let summary =
                scan_folders(&stop, &say).unwrap_or_else(|error| format!("Fehler: {error}"));
            let _ = ui.upgrade_in_event_loop(move |ui| {
                ui.set_scanning(false);
                ui.set_library_status(summary.into());
                ui.invoke_scan_finished();
            });
        });
        Self {
            cancel,
            thread: Some(thread),
        }
    }
}

impl Drop for BackgroundScan {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn scan_folders(cancel: &AtomicBool, say: &dyn Fn(String)) -> Result<String, LibraryError> {
    let mut library = open_collection()?;
    let (mut read, mut removed, mut problems) = (0, 0, Vec::new());
    for folder in library.folders()? {
        let scan = Scan {
            folder: &folder,
            cancel,
        };
        let result = scan.run(&mut library, |progress| {
            if progress.total > 0 {
                say(format!("liest {} / {}", progress.done, progress.total));
            }
        });
        match result {
            Ok(report) => {
                read += report.read;
                removed += report.removed;
                if let Some(first) = report.problems.first() {
                    let count = report.problem_count;
                    let (path, message) = (first.path.display(), &first.message);
                    problems.push(format!("{count} Probleme, zuerst {path}: {message}"));
                }
            }
            // One missing folder does not keep the others from being read.
            Err(LibraryError::Io(path, error)) => {
                problems.push(format!("{}: {error}", path.display()));
            }
            Err(error) => return Err(error),
        }
    }
    let mut summary = match (read, removed) {
        (0, 0) => String::new(),
        _ => format!("{read} gelesen, {removed} entfernt"),
    };
    for problem in problems {
        if !summary.is_empty() {
            summary.push_str("; ");
        }
        summary.push_str(&problem);
    }
    Ok(summary)
}

pub fn run_gui() -> ExitCode {
    let library = match locate_collection().and_then(|file| Library::open(&file)) {
        Ok(library) => library,
        Err(error) => {
            eprintln!("Sammlung konnte nicht geöffnet werden: {error}");
            return ExitCode::from(1);
        }
    };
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
    let events = forward_events(&ui, events);
    let app = Rc::new(RefCell::new(App {
        library,
        catalog: Rc::default(),
        shown: Rc::default(),
        query: String::new(),
        controller: Controller::new(player),
        events,
        quiet_polls: 0,
        scan: None,
    }));
    if let Err(error) = app.borrow_mut().reload(&ui) {
        eprintln!("Sammlung konnte nicht gelesen werden: {error}");
        return ExitCode::from(1);
    }
    connect(&ui, &app);
    app.borrow_mut().rescan(&ui);

    ui.invoke_focus_list();
    let result = ui.run();
    // The callbacks keep `app` alive, so the scan is stopped here by hand.
    app.borrow_mut().scan = None;
    if let Err(error) = result {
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
    ui.on_rescan({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut().rescan(&ui);
            }
        }
    });
    ui.on_scan_finished({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                if let Err(error) = app.borrow_mut().reload(&ui) {
                    ui.set_library_status(error.to_string().into());
                }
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
