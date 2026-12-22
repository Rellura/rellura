// SPDX-License-Identifier: GPL-3.0-or-later
//! Slint window. One toolkit. The list is a `ListView`, so only visible rows are built.

use std::cell::RefCell;
use std::path::Path;
use std::process::{Child, ExitCode};
use std::rc::Rc;

use player_core::OutputProfile;
use player_engine_gst::{spawn_launch, SinkElement};
use player_library::Library;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::catalog::{matching_indices, ListedTrack};

slint::include_modules!();

struct Playback {
    child: Option<Child>,
}

impl Playback {
    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn play(&mut self, path: &str) -> Result<(), String> {
        self.stop();
        let file = Path::new(path);
        spawn_launch(&[file], OutputProfile::Adaptive, SinkElement::AutoAudio)
            .map(|child| self.child = Some(child))
            .map_err(|error| format!("{error:?}"))
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop();
    }
}

fn publish(ui: &MainWindow, catalog: &[ListedTrack], shown: &mut Vec<usize>, query: &str) {
    let indices = matching_indices(catalog, query);
    let rows = indices
        .iter()
        .filter_map(|index| catalog.get(*index))
        .map(|track| Track {
            artist: track.artist.clone().into(),
            album: track.album.clone().into(),
            title: track.title.clone().into(),
        })
        .collect::<Vec<_>>();
    *shown = indices;
    ui.set_tracks(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_selected(0);
}

pub fn run_gui(database: &Path) -> ExitCode {
    let catalog = match Library::open(database).and_then(|library| library.all_tracks()) {
        Ok(tracks) => tracks
            .into_iter()
            .map(|track| ListedTrack {
                artist: track.artist,
                album: track.album,
                title: track.title,
                path: track.path.display().to_string(),
            })
            .collect::<Vec<_>>(),
        Err(error) => {
            eprintln!("Sammlung konnte nicht gelesen werden ({database:?}): {error:?}");
            Vec::new()
        }
    };
    let total = catalog.len() as i32;
    let catalog = Rc::new(catalog);
    let shown: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let playback = Rc::new(RefCell::new(Playback { child: None }));

    let ui = match MainWindow::new() {
        Ok(ui) => ui,
        Err(error) => {
            eprintln!("Fenster konnte nicht geöffnet werden: {error}");
            return ExitCode::from(1);
        }
    };
    ui.set_total(total);
    ui.set_device("System".into());
    if total == 0 {
        ui.set_status("collection.db ist leer oder fehlt. player scan ~/Music".into());
    }
    publish(&ui, &catalog, &mut shown.borrow_mut(), "");

    ui.on_filter_edited({
        let ui_weak = ui.as_weak();
        let catalog = catalog.clone();
        let shown = shown.clone();
        move |text| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            publish(&ui, &catalog, &mut shown.borrow_mut(), text.as_str());
        }
    });

    let play_at = {
        let ui_weak = ui.as_weak();
        let catalog = catalog.clone();
        let shown = shown.clone();
        let playback = playback.clone();
        Rc::new(move |visible_index: i32| {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let shown = shown.borrow();
            let Some(source_index) = shown.get(visible_index as usize).copied() else {
                return;
            };
            let Some(track) = catalog.get(source_index) else {
                return;
            };
            ui.set_selected(visible_index);
            ui.invoke_reveal_selected();
            ui.set_now_title(if track.title.is_empty() {
                track.path.clone().into()
            } else {
                track.title.clone().into()
            });
            ui.set_now_artist(track.artist.clone().into());
            ui.set_now_album(track.album.clone().into());
            match playback.borrow_mut().play(&track.path) {
                Ok(()) => {
                    ui.set_playing(true);
                    ui.set_status(String::new().into());
                }
                Err(error) => {
                    ui.set_playing(false);
                    ui.set_status(error.into());
                }
            }
        })
    };

    ui.on_play_index({
        let play_at = play_at.clone();
        move |index| play_at(index)
    });

    ui.on_play_pause({
        let ui_weak = ui.as_weak();
        let playback = playback.clone();
        let play_at = play_at.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            if ui.get_playing() {
                playback.borrow_mut().stop();
                ui.set_playing(false);
            } else {
                play_at(ui.get_selected());
            }
        }
    });

    ui.on_next_track({
        let ui_weak = ui.as_weak();
        let play_at = play_at.clone();
        let shown = shown.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let count = shown.borrow().len() as i32;
            if count == 0 {
                return;
            }
            let next = (ui.get_selected() + 1).min(count - 1);
            ui.set_selected(next);
            play_at(next);
        }
    });

    ui.on_previous_track({
        let ui_weak = ui.as_weak();
        let play_at = play_at.clone();
        move || {
            let Some(ui) = ui_weak.upgrade() else {
                return;
            };
            let previous = (ui.get_selected() - 1).max(0);
            ui.set_selected(previous);
            play_at(previous);
        }
    });

    ui.invoke_focus_list();
    if ui.run().is_err() {
        eprintln!("Das Fenster wurde geschlossen, bevor die Schleife startete.");
        return ExitCode::from(1);
    }
    playback.borrow_mut().stop();
    ExitCode::SUCCESS
}
