// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the new window in several states and saves pictures of it.
//!
//! `look <collection copy> <output folder>` — nothing is played or changed.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use player_library::Library;
use player_ui::art::{for_background, tile, Rgb};
use player_ui::covers::load;
use player_ui::ListedTrack;
use slint::{Color, ComponentHandle, Image, LogicalSize, ModelRc, Timer, VecModel};

slint::include_modules!();

fn color(rgb: Rgb) -> Color {
    let [red, green, blue] = rgb.map(|value| (value * 255.0).round() as u8);
    Color::from_rgb_u8(red, green, blue)
}

fn art(track: &ListedTrack) -> (CoverArt, Color) {
    let tile = tile(&track.artist, &track.album);
    let cover = load(Path::new(&track.path));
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

fn clock(duration: Option<Duration>) -> String {
    duration.map_or_else(String::new, |d| {
        format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
    })
}

fn show(ui: &MainWindow, tracks: &[&ListedTrack], current: usize) {
    let rows: Vec<Track> = tracks
        .iter()
        .map(|track| Track {
            title: track.display_title().into(),
            artist: track.artist.as_str().into(),
            album: track.album.as_str().into(),
            length: clock(track.duration).into(),
        })
        .collect();
    let now = rows[current].clone();
    let (art, light) = art(tracks[current]);
    ui.set_tracks(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_now_title(now.title);
    ui.set_now_artist(now.artist);
    ui.set_now_album(now.album);
    ui.set_length_text(now.length);
    ui.set_position_text("1:32".into());
    ui.invoke_show_art(art, light);
    ui.set_current_row(current as i32);
    ui.set_selected(current as i32);
    ui.set_playing(true);
    ui.set_seekable(true);
    ui.set_progress(0.38);
    ui.set_volume(0.8);
    ui.set_device("Bose NC 700 HP".into());
    ui.set_status("".into());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(collection), Some(folder)) = (args.next(), args.next()) else {
        return Err("usage: look <collection copy> <output folder>".into());
    };
    let library = Library::open(Path::new(&collection))?;
    let all: Rc<Vec<ListedTrack>> = Rc::new(
        library
            .all_tracks()?
            .into_iter()
            .map(ListedTrack::from)
            .collect(),
    );
    let ui = MainWindow::new()?;
    ui.set_count_text("11.515 Stücke".into());

    type Scene = (&'static str, f32, f32, Box<dyn Fn(&MainWindow)>);
    let with_cover = |album: &'static str, row: usize| {
        let all = all.clone();
        move |ui: &MainWindow| {
            let first = all.iter().position(|t| t.album == album).unwrap_or(0);
            let from = first.saturating_sub(3);
            let shown: Vec<&ListedTrack> = all[from..].iter().take(60).collect();
            show(ui, &shown, first - from + row);
        }
    };
    let untagged = {
        let all = all.clone();
        move |ui: &MainWindow| {
            let shown: Vec<&ListedTrack> = all
                .iter()
                .filter(|t| t.artist == "Architects" && t.album.is_empty())
                .take(60)
                .collect();
            show(ui, &shown, 4);
        }
    };
    let (second, third, fourth) = (
        untagged.clone(),
        with_cover("90125", 2),
        with_cover("Tres Hombres", 4),
    );
    let scenes: Vec<Scene> = vec![
        (
            "1-cover",
            1600.0,
            960.0,
            Box::new(with_cover("Constellations", 3)),
        ),
        ("2-no-cover", 1600.0, 960.0, Box::new(untagged)),
        ("3-light-cover", 1180.0, 760.0, Box::new(third)),
        ("4-small", 640.0, 620.0, Box::new(fourth)),
        (
            "5-search-empty",
            1180.0,
            760.0,
            Box::new(move |ui| {
                second(ui);
                ui.set_playing(false);
                ui.set_tracks(ModelRc::default());
                ui.set_query("qwertz".into());
                ui.set_count_text("0 von 11.515 Stücken".into());
            }),
        ),
        (
            "6-error",
            1180.0,
            760.0,
            Box::new({
                let scene = with_cover("Let It Be", 2);
                move |ui: &MainWindow| {
                    scene(ui);
                    ui.set_query("".into());
                    ui.set_count_text("11.515 Stücke".into());
                    ui.set_playing(false);
                    ui.set_status("Tonausgabe getrennt: Bose NC 700 HP".into());
                }
            }),
        ),
        (
            "7-first-start",
            1180.0,
            760.0,
            Box::new(|ui| {
                ui.set_tracks(ModelRc::default());
                ui.set_status("".into());
                ui.set_collection_empty(true);
                ui.set_count_text("".into());
                ui.set_now_title("".into());
                ui.set_now_artist("".into());
                ui.set_now_album("".into());
                ui.set_device("Bose NC 700 HP".into());
                ui.set_seekable(false);
                ui.set_progress(0.0);
                ui.set_position_text("0:00".into());
                ui.set_length_text("0:00".into());
                ui.invoke_show_art(
                    CoverArt {
                        light: Color::from_rgb_u8(0x2a, 0x2c, 0x31),
                        dark: Color::from_rgb_u8(0x15, 0x17, 0x1b),
                        ..Default::default()
                    },
                    Color::from_argb_u8(0, 0, 0, 0),
                );
            }),
        ),
    ];
    let mut scenes = scenes;
    scenes.push((
        "8-help",
        1180.0,
        760.0,
        Box::new({
            let scene = with_cover("Let It Be", 2);
            move |ui: &MainWindow| {
                scene(ui);
                ui.set_collection_empty(false);
                ui.set_count_text("11.515 Stücke".into());
                ui.set_help_open(true);
            }
        }),
    ));
    // Each scene gets time to settle: one tick to change it, the next to save it.
    let weak = ui.as_weak();
    let step = std::cell::Cell::new(0usize);
    let timer = Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(900),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let index = step.get();
            if index > 0 {
                match ui.window().take_snapshot() {
                    Ok(pixels) => {
                        let path = format!("{folder}/{}.png", scenes[index - 1].0);
                        let size = (pixels.width(), pixels.height());
                        println!("{path} {size:?}");
                        if let Err(error) = image::save_buffer(
                            &path,
                            pixels.as_bytes(),
                            size.0,
                            size.1,
                            image::ColorType::Rgba8,
                        ) {
                            eprintln!("{error}");
                        }
                    }
                    Err(error) => eprintln!("{error}"),
                }
            }
            if index == scenes.len() {
                let _ = slint::quit_event_loop();
                return;
            }
            let (_, width, height, set) = &scenes[index];
            ui.window().set_size(LogicalSize::new(*width, *height));
            set(&ui);
            ui.invoke_reveal_selected();
            step.set(index + 1);
        },
    );
    ui.run()?;
    Ok(())
}
