// SPDX-License-Identifier: GPL-3.0-or-later
//! Slint window. One toolkit. The list is a `ListView`, so only visible rows are built.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use player_core::{Nanoseconds, PlaybackState};
use player_engine_gst::{Event, Output, Player, PlayerSnapshot};
use player_library::{read_details, FileDetails, Library, LibraryError, Scan};
use slint::{
    Color, ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, SharedString, Timer,
    TimerMode, VecModel,
};

use crate::art::{for_background, tile, Rgb};
use crate::catalog::ListedTrack;
use crate::controller::Controller;
use crate::covers::{CoverLoader, LoadedCover};
use crate::duplicates;
use crate::folder_dialog::choose_folder;
use crate::location::{locate_collection, open_collection};
use crate::media_controls::{Command, MediaControls, NowPlaying, Playback, Status};
use crate::output_list::OutputList;
use crate::room::{Follow, RoomLight, RoomWatch};
use crate::selection::{Choose, Selection};
use crate::settings::Settings;
use crate::text::Lang;

slint::include_modules!();

/// Names the desktop entry and the icon in `packaging/`.
pub(crate) const APP_ID: &str = "io.github.rellura.Rellura";
/// Position on screen. The timer stops while nothing plays.
const REFRESH: Duration = Duration::from_millis(50);
/// Polls without playback before the timer stops. One second, because a request
/// may still be on its way to the playback thread.
const QUIET_LIMIT: u32 = 20;

/// The rows the list asks for. Only visible ones are turned into text, so typing
/// in a large collection does not copy it.
#[derive(Default)]
struct ShownTracks {
    catalog: Rc<Vec<ListedTrack>>,
    shown: Rc<Vec<usize>>,
    /// A copy, so the rows whose look changes can be told apart.
    selection: RefCell<Selection>,
    notify: ModelNotify,
}

impl ShownTracks {
    /// Draws only the rows again that changed sides. A new model would forget the
    /// first half of a double click.
    fn select(&self, selection: &Selection) {
        let before = self.selection.replace(selection.clone());
        for (row, index) in self.shown.iter().enumerate() {
            let id = self.catalog[*index].id;
            if before.contains(id) != selection.contains(id) {
                self.notify.row_changed(row);
            }
        }
    }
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
            length: track.duration.map(length_text).unwrap_or_default().into(),
            path: track.path.as_str().into(),
            selected: self.selection.borrow().contains(track.id),
        })
    }

    /// Only the selection changes. A new filter brings a new model.
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

/// Decides when a scan starts, so a folder added during one is not forgotten:
/// a running scan has read the list of folders already.
#[derive(Debug, Default)]
struct ScanQueue {
    running: bool,
    /// Added since the last scan began.
    added: Vec<PathBuf>,
    /// The running scan was stopped early and has to be made up for.
    again: bool,
}

impl ScanQueue {
    /// Marks a scan as running and returns the folders that are new to it.
    /// `None` while another one runs.
    fn begin(&mut self) -> Option<Vec<PathBuf>> {
        if self.running {
            return None;
        }
        self.running = true;
        Some(std::mem::take(&mut self.added))
    }

    /// Returns whether another scan has to follow.
    fn finish(&mut self) -> bool {
        self.running = false;
        std::mem::take(&mut self.again) || !self.added.is_empty()
    }

    /// Forgets a folder that was removed. A scan under way was stopped for that.
    fn removed(&mut self, folder: &Path) {
        self.added.retain(|added| added != folder);
        self.again = self.running;
    }
}

/// Everything the callbacks share. `RefCell` because Slint callbacks are `Fn`
/// and run on one thread; each callback borrows once and never calls another.
struct App {
    lang: Lang,
    library: Library,
    /// `Rc` because the list model on screen shares both.
    catalog: Rc<Vec<ListedTrack>>,
    shown: Rc<Vec<usize>>,
    /// The ids of the rows on screen, in their order.
    rows: Vec<i64>,
    list: Rc<ShownTracks>,
    selection: Selection,
    query: String,
    controller: Controller<Player>,
    events: Receiver<Event>,
    quiet_polls: u32,
    scan: Option<BackgroundScan>,
    scans: ScanQueue,
    /// Folders arrive here from the thread of the dialog.
    folder_answers: (Sender<PathBuf>, Receiver<PathBuf>),
    covers: CoverLoader,
    /// Path of the track on screen.
    now: Option<String>,
    /// Counts the tracks shown, so a late cover is recognised.
    cover_request: u64,
    settings: Settings,
    room: RoomWatch,
    media: MediaControls,
    outputs: OutputList,
}

impl App {
    fn reload(&mut self, ui: &MainWindow) -> Result<(), LibraryError> {
        let tracks = self.library.all_tracks()?;
        self.catalog = Rc::new(tracks.into_iter().map(ListedTrack::from).collect());
        let known: HashSet<i64> = self.catalog.iter().map(|track| track.id).collect();
        self.selection.retain(|id| known.contains(&id));
        ui.set_collection_empty(self.catalog.is_empty());
        self.show_folders(ui)?;
        self.show_matches(ui)
    }

    fn show_folders(&self, ui: &MainWindow) -> Result<(), LibraryError> {
        let folders = self.library.folders()?;
        let names: Vec<SharedString> = folders
            .iter()
            .map(|folder| folder.display().to_string().into())
            .collect();
        ui.set_folders(ModelRc::new(VecModel::from(names)));
        Ok(())
    }

    /// Takes a folder out of the collection. Its files are not touched.
    fn remove_folder(&mut self, ui: &MainWindow, folder: &Path) {
        // A running scan would store the folder again. Dropping it waits for the
        // file it reads, and `scan-finished` starts it anew for the rest.
        self.scan = None;
        self.scans.removed(folder);
        let removed = self.library.remove_folder(folder);
        let message = match removed.and_then(|count| self.reload(ui).map(|()| count)) {
            Ok(count) => self.lang.folder_removed(count),
            Err(error) => error.to_string(),
        };
        ui.set_library_status(message.into());
    }

    /// Switches between the collection and its likely duplicates.
    fn toggle_duplicates(&mut self, ui: &MainWindow) {
        ui.set_duplicates_only(!ui.get_duplicates_only());
        if let Err(error) = self.show_matches(ui) {
            ui.set_library_status(error.to_string().into());
        }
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
        let shown: Vec<usize> = if ui.get_duplicates_only() {
            // One hit brings its copies along: they are what one looks for.
            duplicates::groups(&self.catalog)
                .into_iter()
                .filter(|group| group.iter().any(|index| matches(&self.catalog[*index])))
                .flatten()
                .collect()
        } else {
            (0..self.catalog.len())
                .filter(|index| matches(&self.catalog[*index]))
                .collect()
        };
        self.shown = Rc::new(shown);
        self.rows = self.shown_tracks().map(|track| track.id).collect();
        if self.selection.len() == 0 {
            self.selection.choose(&self.rows, 0, Choose::Only);
        }
        self.list = Rc::new(ShownTracks {
            catalog: self.catalog.clone(),
            shown: self.shown.clone(),
            selection: RefCell::new(self.selection.clone()),
            notify: ModelNotify::default(),
        });
        ui.set_tracks(ModelRc::from(self.list.clone()));
        self.show_selection(ui);
        self.mark_current(ui);
        Ok(())
    }

    /// Changes the selection and draws it.
    fn select(&mut self, ui: &MainWindow, change: impl FnOnce(&mut Selection, &[i64])) {
        change(&mut self.selection, &self.rows);
        self.show_selection(ui);
    }

    fn show_selection(&self, ui: &MainWindow) {
        self.list.select(&self.selection);
        let count = self.selection.len();
        ui.set_selected_count(i32::try_from(count).unwrap_or(i32::MAX));
        ui.set_cursor(i32::try_from(self.selection.cursor_row(&self.rows)).unwrap_or(0));
        ui.invoke_reveal_cursor();
        let text = if count > 1 {
            let on_screen = self.rows.iter().filter(|id| self.selection.contains(**id));
            self.lang.selected(count, count - on_screen.count())
        } else if ui.get_duplicates_only() {
            self.lang.duplicates(self.shown.len())
        } else {
            self.lang.count(self.shown.len(), self.catalog.len())
        };
        ui.set_count_text(text.into());
    }

    /// The selected tracks in the order of the collection, also those that a search
    /// hides.
    fn selected_tracks(&self) -> Vec<ListedTrack> {
        let selected = |track: &&ListedTrack| self.selection.contains(track.id);
        self.catalog.iter().filter(selected).cloned().collect()
    }

    fn mark_current(&self, ui: &MainWindow) {
        let row = self
            .now
            .as_ref()
            .and_then(|now| self.shown_tracks().position(|track| track.path == *now))
            .and_then(|row| i32::try_from(row).ok());
        ui.set_current_row(row.unwrap_or(-1));
    }

    /// Draws a track that was not on screen before, and asks for its cover.
    fn show_track(&mut self, ui: &MainWindow, track: &ListedTrack) {
        ui.set_now_title(track.display_title().into());
        ui.set_now_artist(track.artist.as_str().into());
        ui.set_now_album(track.album.as_str().into());
        self.now = Some(track.path.clone());
        self.cover_request += 1;
        self.covers.request(self.cover_request, &track.path);
        self.mark_current(ui);
    }

    fn show_cover(&self, ui: &MainWindow, request: u64, cover: Option<LoadedCover>) {
        // A cover that took too long belongs to an earlier track.
        if request != self.cover_request {
            return;
        }
        if let Some(track) = self.controller.current() {
            let (art, light) = art_for(track, cover);
            ui.invoke_show_art(art, light);
        }
    }

    fn shown_tracks(&self) -> impl Iterator<Item = &ListedTrack> {
        self.shown
            .iter()
            .filter_map(|index| self.catalog.get(*index))
    }

    /// Scans every known folder again. A scan that is under way goes on.
    fn rescan(&mut self, ui: &MainWindow) {
        match self.library.folders() {
            Ok(folders) if folders.is_empty() => {
                ui.set_library_status(self.lang.no_folder_yet().into());
            }
            Ok(_) => {
                let Some(added) = self.scans.begin() else {
                    return;
                };
                ui.set_scanning(true);
                self.scan = Some(BackgroundScan::start(ui, self.lang, added));
            }
            Err(error) => ui.set_library_status(error.to_string().into()),
        }
    }

    /// Opens the folder dialog of the desktop. Its answer comes as `folder-added`.
    fn ask_for_folder(&self, ui: &MainWindow) {
        if ui.get_folder_dialog_open() {
            return;
        }
        ui.set_folder_dialog_open(true);
        let (lang, sender, ui) = (self.lang, self.folder_answers.0.clone(), ui.as_weak());
        // Not joined: the user may close the window and leave the dialog open.
        std::thread::spawn(move || {
            let answer = match choose_folder(lang.add_folder()) {
                // Stored here, so a slow disk does not hold up the window.
                Ok(Some(folder)) => open_collection()
                    .and_then(|library| library.add_folder(&folder))
                    .map(Some)
                    .map_err(|error| lang.scan_failed(&error.to_string())),
                Ok(None) => Ok(None),
                Err(error) => Err(lang.no_folder_dialog(&error.to_string())),
            };
            // Everything below fails only when the window is gone.
            let _ = ui.upgrade_in_event_loop(move |ui| {
                ui.set_folder_dialog_open(false);
                match answer {
                    Ok(Some(folder)) => {
                        let _ = sender.send(folder);
                        ui.invoke_folder_added();
                    }
                    Ok(None) => {}
                    Err(problem) => ui.set_library_status(problem.into()),
                }
            });
        });
    }

    /// Scans the folders from the dialog, now or after the scan under way.
    fn take_folders(&mut self, ui: &MainWindow) {
        self.scans.added.extend(self.folder_answers.1.try_iter());
        // Not only after the scan: a wrong folder should be easy to take back.
        if let Err(error) = self.show_folders(ui) {
            ui.set_library_status(error.to_string().into());
        }
        self.rescan(ui);
    }

    /// Opens the panel for the file in this row. The file is read on its own
    /// thread, because a slow disk must not hold up the window.
    fn show_details(&self, ui: &MainWindow, row: i32) {
        let track = usize::try_from(row)
            .ok()
            .and_then(|row| self.shown_track(row));
        let Some(track) = track else { return };
        ui.set_details(Details {
            title: track.display_title().into(),
            path: track.path.as_str().into(),
            ..Details::default()
        });
        ui.set_details_open(true);
        let (lang, path, ui) = (self.lang, track.path.clone(), ui.as_weak());
        std::thread::spawn(move || {
            let result = read_details(Path::new(&path));
            // Fails only when the window is gone.
            let _ = ui.upgrade_in_event_loop(move |ui| {
                let shown = ui.get_details();
                // The panel may be for another file by now.
                if shown.path.as_str() == path {
                    ui.set_details(details_for(lang, shown, result));
                }
            });
        });
    }

    fn shown_track(&self, row: usize) -> Option<&ListedTrack> {
        self.catalog.get(*self.shown.get(row)?)
    }

    /// Plays the list on screen from this row on.
    fn play_shown(&mut self, index: usize) {
        let tracks = self.shown_tracks().cloned().collect();
        self.controller.play_list(tracks, index);
    }

    /// Plays several selected tracks alone, or the list from the row of the keyboard.
    fn play_selection(&mut self) {
        let row = self.selection.cursor_row(&self.rows);
        let among = self
            .rows
            .get(row)
            .is_some_and(|id| self.selection.contains(*id));
        if among && self.selection.len() > 1 {
            self.controller.play_list(self.selected_tracks(), 0);
        } else {
            self.play_shown(row);
        }
    }

    fn toggle(&mut self) {
        if !self.controller.toggle() {
            self.play_selection();
        }
    }

    /// Does what a media key or the player controls of the desktop ask for.
    fn obey(&mut self, ui: &MainWindow, command: &Command) {
        match *command {
            Command::PlayPause => self.toggle(),
            Command::Play if !self.controller.is_playing() => self.toggle(),
            Command::Pause if self.controller.is_playing() => self.toggle(),
            Command::Play | Command::Pause => {}
            Command::Stop => self.controller.stop(),
            Command::Next => self.controller.next(),
            Command::Previous => self.controller.previous(),
            Command::SeekBy(delta) => self.controller.seek_by(delta),
            // The track can have changed while the request was on its way.
            Command::SeekTo { track, position } if track == self.cover_request => {
                self.controller.seek(position);
            }
            Command::SeekTo { .. } => {}
            Command::Volume(volume) => {
                ui.set_volume(volume as f32);
                self.controller.set_volume(volume);
            }
        }
    }

    fn show_outputs(&self, ui: &MainWindow) {
        let names: Vec<SharedString> = self
            .outputs
            .names(self.lang)
            .into_iter()
            .map(SharedString::from)
            .collect();
        ui.set_outputs(ModelRc::new(VecModel::from(names)));
        ui.set_chosen_output(i32::try_from(self.outputs.row()).unwrap_or(0));
    }

    fn choose_output(&mut self, ui: &MainWindow, row: i32) {
        let key = usize::try_from(row)
            .ok()
            .and_then(|row| self.outputs.choose(row));
        if let Some(key) = key {
            self.controller.choose_output(key);
            self.show_outputs(ui);
        }
    }

    /// Tells the desktop what plays.
    fn tell_desktop(&self, ui: &MainWindow, snapshot: &PlayerSnapshot) {
        let playback = match snapshot.state {
            PlaybackState::Playing => Playback::Playing,
            PlaybackState::Paused => Playback::Paused,
            PlaybackState::Empty | PlaybackState::Idle | PlaybackState::Error => Playback::Stopped,
        };
        let track = self.controller.current().map(|track| NowPlaying {
            number: self.cover_request,
            title: track.display_title().to_owned(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            length: snapshot.length,
        });
        let status = Status {
            playback,
            can_play: track.is_some() || !self.shown.is_empty(),
            track,
            volume: f64::from(ui.get_volume()),
            can_go_next: self.controller.has_next(),
            can_seek: ui.get_seekable(),
        };
        self.media.show(status, snapshot.position);
    }

    /// Applies pending events and draws the snapshot. Returns whether to poll again.
    fn refresh(&mut self, ui: &MainWindow) -> bool {
        while let Ok(event) = self.events.try_recv() {
            self.controller.on_event(event);
        }
        let snapshot = self.controller.snapshot();
        let playing = snapshot.state == PlaybackState::Playing;
        let changed = self
            .controller
            .current()
            .filter(|track| self.now.as_ref() != Some(&track.path))
            .cloned();
        if let Some(track) = changed {
            self.show_track(ui, &track);
        }
        ui.set_playing(playing);
        // Empty without an output, so the name of one that is gone does not stay.
        ui.set_device(snapshot.output.as_deref().unwrap_or_default().into());
        ui.set_length_text(clock(snapshot.length).into());
        ui.set_seekable(
            snapshot.length.get() > 0 && (playing || snapshot.state == PlaybackState::Paused),
        );
        if !ui.get_seeking() {
            ui.set_position_text(clock(snapshot.position).into());
            ui.set_progress(progress(snapshot.position, snapshot.length));
        }
        if self.outputs.update(self.controller.outputs()) {
            self.show_outputs(ui);
        }
        ui.set_status(self.controller.problem().unwrap_or_default().into());
        self.tell_desktop(ui, &snapshot);
        self.quiet_polls = if playing { 0 } else { self.quiet_polls + 1 };
        self.quiet_polls < QUIET_LIMIT
    }
}

/// The picture, or a drawn tile without one, and the light behind the player.
#[must_use]
pub fn art_for(track: &ListedTrack, cover: Option<LoadedCover>) -> (CoverArt, Color) {
    let tile = tile(&track.artist, &track.album);
    let light = cover
        .as_ref()
        .map_or_else(|| for_background(tile.light), |cover| cover.light);
    let art = CoverArt {
        has_picture: cover.is_some(),
        picture: cover
            .map(|cover| Image::from_rgba8(cover.pixels))
            .unwrap_or_default(),
        initials: tile.initials.into(),
        light: color(tile.light),
        dark: color(tile.dark),
    };
    (art, color(light))
}

fn details_for(lang: Lang, shown: Details, read: Result<FileDetails, LibraryError>) -> Details {
    match read {
        Ok(file) => Details {
            format: file.format.unwrap_or_default().into(),
            sample_rate: file
                .sample_rate_hz
                .map(|hz| lang.sample_rate(hz))
                .unwrap_or_default()
                .into(),
            bit_depth: file
                .bit_depth
                .map(|bits| format!("{bits} bit"))
                .unwrap_or_default()
                .into(),
            size: lang.file_size(file.size_bytes).into(),
            ..shown
        },
        // The path is in the panel already.
        Err(LibraryError::Io(_, error)) => Details {
            problem: error.to_string().into(),
            ..shown
        },
        Err(error) => Details {
            problem: error.to_string().into(),
            ..shown
        },
    }
}

fn color(rgb: Rgb) -> Color {
    let [red, green, blue] = rgb.map(|value| (value * 255.0).round() as u8);
    Color::from_rgb_u8(red, green, blue)
}

fn length_text(duration: Duration) -> String {
    clock(Nanoseconds::from_nanos(
        i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX),
    ))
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
    /// `added` are the folders the user is waiting for.
    fn start(ui: &MainWindow, lang: Lang, added: Vec<PathBuf>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let ui = ui.as_weak();
        let thread = std::thread::spawn(move || {
            let say = |text: String| {
                // Fails only when the window is gone, and then nobody reads it.
                let _ = ui.upgrade_in_event_loop(move |ui| ui.set_library_status(text.into()));
            };
            let summary = open_collection()
                .and_then(|mut library| scan_folders(&mut library, &added, &stop, lang, &say))
                .unwrap_or_else(|error| lang.scan_failed(&error.to_string()));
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

/// Reads every folder and sums it up in a sentence. A folder without music is
/// only worth a word when it was just `added`.
fn scan_folders(
    library: &mut Library,
    added: &[PathBuf],
    cancel: &AtomicBool,
    lang: Lang,
    say: &dyn Fn(String),
) -> Result<String, LibraryError> {
    let (mut read, mut removed, mut problems) = (0, 0, Vec::new());
    for folder in library.folders()? {
        let scan = Scan {
            folder: &folder,
            cancel,
        };
        let result = scan.run(library, |progress| {
            if progress.total > 0 {
                say(lang.scan_progress(progress.done, progress.total));
            }
        });
        match result {
            Ok(report) => {
                read += report.read;
                removed += report.removed;
                if let Some(first) = report.problems.first() {
                    let first = format!("{}: {}", first.path.display(), first.message);
                    problems.push(lang.scan_problems(report.problem_count, &first));
                } else if report.found == 0 && !report.cancelled && added.contains(&folder) {
                    problems.push(lang.no_music_in(&folder.display().to_string()));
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
        _ => lang.scan_result(read, removed),
    };
    for problem in problems {
        if !summary.is_empty() {
            summary.push_str("; ");
        }
        summary.push_str(&problem);
    }
    Ok(summary)
}

/// The language of the window. Slint knows its translations once a window exists.
pub fn speak(lang: Lang) {
    if let Err(error) = slint::select_bundled_translation(lang.code()) {
        eprintln!("cannot switch the language: {error}");
    }
}

pub fn run_gui() -> ExitCode {
    let lang = Lang::from_env();
    let library = match locate_collection().and_then(|file| Library::open(&file)) {
        Ok(library) => library,
        Err(error) => {
            eprintln!("cannot open the collection: {error}");
            return ExitCode::from(1);
        }
    };
    let (sender, events) = channel();
    let player = match Player::new(Output::System, sender) {
        Ok(player) => player,
        Err(error) => {
            eprintln!("cannot start playback: {error}");
            return ExitCode::from(1);
        }
    };
    let ui = match MainWindow::new() {
        Ok(ui) => ui,
        Err(error) => {
            eprintln!("cannot open the window: {error}");
            return ExitCode::from(1);
        }
    };
    // Links the window to its desktop entry, for the icon and the name.
    // Slint takes it only once a window exists, and uses it when that is shown.
    if let Err(error) = slint::set_xdg_app_id(APP_ID) {
        eprintln!("cannot set the application id: {error}");
    }
    speak(lang);
    let events = forward_events(&ui, events);
    let (covers, cover_inbox) = cover_loader(&ui);
    let (media, commands) = media_controls(&ui);
    let settings = Settings::load();
    ui.set_follow_room(settings.follows_room());
    ui.set_show_paths(settings.shows_paths());
    let room = room_watch(&ui, settings.follows_room());
    let app = Rc::new(RefCell::new(App {
        lang,
        library,
        catalog: Rc::default(),
        shown: Rc::default(),
        rows: Vec::new(),
        list: Rc::default(),
        selection: Selection::default(),
        query: String::new(),
        controller: Controller::new(player, lang),
        events,
        quiet_polls: 0,
        scan: None,
        scans: ScanQueue::default(),
        folder_answers: channel(),
        covers,
        now: None,
        cover_request: 0,
        settings,
        room,
        media,
        outputs: OutputList::default(),
    }));
    if let Err(error) = app.borrow_mut().reload(&ui) {
        eprintln!("cannot read the collection: {error}");
        return ExitCode::from(1);
    }
    connect(&ui, &app, commands);
    ui.on_cover_loaded({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                while let Ok((request, cover)) = cover_inbox.try_recv() {
                    app.borrow().show_cover(&ui, request, cover);
                }
            }
        }
    });
    app.borrow_mut().rescan(&ui);
    // Polls for a second, which is enough to learn the name of the output.
    ui.invoke_playback_event();

    ui.invoke_focus_list();
    let _visible_check = rest_sensor_while_hidden(&ui, &app);
    let result = ui.run();
    // The callbacks keep `app` alive, so the scan is stopped here by hand.
    app.borrow_mut().scan = None;
    if let Err(error) = result {
        eprintln!("the window closed unexpectedly: {error}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn room_watch(ui: &MainWindow, follow: bool) -> RoomWatch {
    let ui = ui.as_weak();
    let follow = if follow { Follow::On } else { Follow::Off };
    RoomWatch::new(follow, move |news| {
        // Fails only when the window is gone.
        let _ = ui.upgrade_in_event_loop(move |ui| match news {
            RoomLight::Sensor(found) => ui.set_has_light_sensor(found),
            RoomLight::Level(level) => ui.global::<Theme>().set_room(level),
        });
    })
}

/// How often a window that follows the room is checked for being visible.
const VISIBLE_CHECK: Duration = Duration::from_secs(2);

/// Lets the light sensor rest while the window is hidden.
///
/// Why: winit does not report hidden windows on Wayland. But the desktop asks a
/// hidden window for no frames, so a redraw that never happens tells the same.
/// The timer stops when the returned value is dropped.
fn rest_sensor_while_hidden(ui: &MainWindow, app: &Rc<RefCell<App>>) -> Option<Timer> {
    let drawn = Rc::new(Cell::new(true));
    ui.window()
        .set_rendering_notifier({
            let drawn = drawn.clone();
            move |state, _| {
                if matches!(state, slint::RenderingState::AfterRendering) {
                    drawn.set(true);
                }
            }
        })
        // A renderer without this: the window counts as visible.
        .ok()?;
    let timer = Timer::default();
    let (ui, app) = (ui.as_weak(), app.clone());
    let mut was_visible = true;
    timer.start(TimerMode::Repeated, VISIBLE_CHECK, move || {
        let Some(ui) = ui.upgrade() else { return };
        if !(ui.get_follow_room() && ui.get_has_light_sensor()) {
            // Switching the option on counts as visible: someone clicked it.
            was_visible = true;
            drawn.set(true);
            return;
        }
        let visible = drawn.replace(false);
        if visible != was_visible {
            was_visible = visible;
            let follow = if visible { Follow::On } else { Follow::Paused };
            app.borrow().room.follow(follow);
        }
        ui.window().request_redraw();
    });
    Some(timer)
}

type CoverResult = (u64, Option<LoadedCover>);

/// Covers arrive in the returned inbox. The window is woken for each one.
fn cover_loader(ui: &MainWindow) -> (CoverLoader, Receiver<CoverResult>) {
    let (sender, inbox) = channel();
    let ui = ui.as_weak();
    let loader = CoverLoader::new(move |request, cover| {
        // Both fail only when the window is gone.
        let _ = sender.send((request, cover));
        let _ = ui.upgrade_in_event_loop(|ui| ui.invoke_cover_loaded());
    });
    (loader, inbox)
}

/// Media keys arrive in the returned inbox. The window is woken for each one.
fn media_controls(ui: &MainWindow) -> (MediaControls, Receiver<Command>) {
    let (sender, inbox) = channel();
    let ui = ui.as_weak();
    let controls = MediaControls::start(move |command| {
        // Both fail only when the window is gone.
        let _ = sender.send(command);
        let _ = ui.upgrade_in_event_loop(|ui| ui.invoke_media_command());
    });
    (controls, inbox)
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

fn connect(ui: &MainWindow, app: &Rc<RefCell<App>>, commands: Receiver<Command>) {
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

    connect_selection(ui, app);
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
    ui.on_follow_room_toggled({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            if !ui.get_has_light_sensor() {
                return;
            }
            let follow = !ui.get_follow_room();
            let mut app = app.borrow_mut();
            ui.set_follow_room(follow);
            app.room
                .follow(if follow { Follow::On } else { Follow::Off });
            if let Err(error) = app.settings.set_follows_room(follow) {
                ui.set_library_status(app.lang.setting_not_saved(&error.to_string()).into());
            }
        }
    });
    ui.on_show_paths_toggled({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            let show = !ui.get_show_paths();
            let mut app = app.borrow_mut();
            ui.set_show_paths(show);
            ui.invoke_reveal_cursor();
            if let Err(error) = app.settings.set_shows_paths(show) {
                ui.set_library_status(app.lang.setting_not_saved(&error.to_string()).into());
            }
        }
    });
    ui.on_duplicates_toggled({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut().toggle_duplicates(&ui);
            }
        }
    });
    ui.on_show_details({
        let (ui, app) = (ui.as_weak(), app.clone());
        move |row| {
            if let Some(ui) = ui.upgrade() {
                app.borrow().show_details(&ui, row);
            }
        }
    });
    ui.on_add_folder({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                app.borrow().ask_for_folder(&ui);
            }
        }
    });
    ui.on_folder_added({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut().take_folders(&ui);
            }
        }
    });
    ui.on_remove_folder({
        let (ui, app) = (ui.as_weak(), app.clone());
        move |folder| {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut()
                    .remove_folder(&ui, Path::new(folder.as_str()));
            }
        }
    });
    ui.on_scan_finished({
        let (ui, app) = (ui.as_weak(), app.clone());
        move || {
            if let Some(ui) = ui.upgrade() {
                let mut app = app.borrow_mut();
                if let Err(error) = app.reload(&ui) {
                    ui.set_library_status(error.to_string().into());
                }
                if app.scans.finish() {
                    app.rescan(&ui);
                }
            }
        }
    });
    ui.on_playback_event({
        let act = act.clone();
        // The refresh that follows every action takes the event.
        move || act(&|_, _| {})
    });
    ui.on_media_command({
        let act = act.clone();
        move || {
            while let Ok(command) = commands.try_recv() {
                act(&|app, ui| app.obey(ui, &command));
            }
        }
    });
    ui.on_play_index({
        let act = act.clone();
        move |index| {
            act(&|app, _| {
                if let Ok(index) = usize::try_from(index) {
                    app.play_shown(index);
                }
            });
        }
    });
    ui.on_play_pause({
        let act = act.clone();
        move || act(&|app, _| app.toggle())
    });
    ui.on_play_selection({
        let act = act.clone();
        move || act(&|app, _| app.play_selection())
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
    ui.on_choose_output({
        let act = act.clone();
        move |row| act(&|app, ui| app.choose_output(ui, row))
    });
    ui.on_volume_changed(move |volume| {
        act(&|app, _| app.controller.set_volume(f64::from(volume)));
    });
}

fn connect_selection(ui: &MainWindow, app: &Rc<RefCell<App>>) {
    // Runs a change of the selection and draws it.
    let change = {
        let (ui, app) = (ui.as_weak(), app.clone());
        Rc::new(move |change: &dyn Fn(&mut Selection, &[i64])| {
            if let Some(ui) = ui.upgrade() {
                app.borrow_mut().select(&ui, change);
            }
        })
    };
    ui.on_choose_row({
        let change = change.clone();
        move |row, control, shift| {
            if let Ok(row) = usize::try_from(row) {
                let how = Choose::by_mouse(control, shift);
                change(&|selection, rows| selection.choose(rows, row, how));
            }
        }
    });
    ui.on_move_cursor({
        let change = change.clone();
        move |delta, control, shift| {
            let how = Choose::by_key(control, shift);
            change(&|selection, rows| selection.step(rows, delta as isize, how));
        }
    });
    ui.on_toggle_row({
        let change = change.clone();
        move || {
            change(&|selection, rows| {
                selection.choose(rows, selection.cursor_row(rows), Choose::Toggle);
            });
        }
    });
    ui.on_select_all({
        let change = change.clone();
        move || change(&|selection, rows| selection.all(rows))
    });
    ui.on_aim_at(move |row| {
        if let Ok(row) = usize::try_from(row) {
            change(&|selection, rows| selection.aim(rows, row));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::software_renderer::MinimalSoftwareWindow;
    use slint::platform::{Platform, PlatformError, WindowAdapter};

    #[test]
    fn the_desktop_entry_and_the_icon_carry_the_application_id() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
        assert!(folder.join(format!("{APP_ID}.svg")).is_file());
        let entry = std::fs::read_to_string(folder.join(format!("{APP_ID}.desktop"))).unwrap();
        for line in [format!("Icon={APP_ID}"), format!("StartupWMClass={APP_ID}")] {
            assert!(entry.lines().any(|found| found == line), "{line}");
        }
    }

    #[test]
    fn a_folder_added_during_a_scan_gets_a_scan_of_its_own() {
        let mut scans = ScanQueue::default();
        assert_eq!(scans.begin(), Some(vec![]));
        scans.added.push("/new".into());
        assert_eq!(scans.begin(), None, "one at a time");
        assert!(scans.finish());
        assert_eq!(scans.begin(), Some(vec!["/new".into()]));
        assert!(!scans.finish(), "and only one");
    }

    #[test]
    fn removing_a_folder_during_a_scan_starts_the_scan_again_without_it() {
        let mut scans = ScanQueue::default();
        scans.begin();
        scans.added.push("/wrong".into());
        scans.removed(Path::new("/wrong"));
        assert!(scans.finish(), "the other folders were cut short");
        assert_eq!(scans.begin(), Some(vec![]));
        assert!(!scans.finish());
        scans.removed(Path::new("/other"));
        scans.begin();
        assert!(!scans.finish(), "nothing ran, nothing to repeat");
    }

    #[test]
    fn a_folder_without_music_is_mentioned_only_when_it_is_new() {
        let dir = std::env::temp_dir().join(format!("no-music-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut library = Library::in_memory().unwrap();
        let folder = library.add_folder(&dir).unwrap();
        let mut scan = |added: &[PathBuf]| {
            let go_on = AtomicBool::new(false);
            scan_folders(&mut library, added, &go_on, Lang::En, &|_| {}).unwrap()
        };
        let expected = format!("No music found in {}", folder.display());
        assert_eq!(scan(std::slice::from_ref(&folder)), expected);
        assert_eq!(scan(&[]), "");
        std::fs::remove_dir_all(&dir).unwrap();
    }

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

    /// Draws into memory, so a test needs no display. Slint keeps the platform per
    /// thread.
    struct Offscreen(Rc<MinimalSoftwareWindow>);

    impl Platform for Offscreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    /// A window with 200 tracks in the list.
    fn long_list() -> MainWindow {
        let window = MinimalSoftwareWindow::new(Default::default());
        slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
        let ui = MainWindow::new().unwrap();
        window.set_size(slint::PhysicalSize::new(1100, 700));
        let tracks: Vec<Track> = (0..200).map(|_| Track::default()).collect();
        ui.set_tracks(ModelRc::new(VecModel::from(tracks)));
        ui.show().unwrap();
        ui
    }

    fn offset_after_moving_to(ui: &MainWindow, row: i32) -> f32 {
        ui.set_cursor(row);
        ui.invoke_reveal_cursor();
        ui.get_list_offset()
    }

    #[test]
    fn the_list_scrolls_only_to_bring_the_cursor_into_view() {
        let ui = long_list();
        assert_eq!(offset_after_moving_to(&ui, 0), 0.0);
        let below = offset_after_moving_to(&ui, 100);
        assert!(below > 0.0, "the row further down is not shown: {below}");
        assert_eq!(offset_after_moving_to(&ui, 100), below, "the list jumped");
        assert_eq!(
            offset_after_moving_to(&ui, 99),
            below,
            "a visible row moved it"
        );
        let above = offset_after_moving_to(&ui, 20);
        assert!(
            above > 0.0 && above < below,
            "row 20 is not at the top: {above}"
        );
        assert_eq!(offset_after_moving_to(&ui, 0), 0.0);
    }
}
