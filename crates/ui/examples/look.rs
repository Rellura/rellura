// SPDX-License-Identifier: GPL-3.0-or-later
//! Draws the new window in several states and saves pictures of it.
//!
//! `look <output folder> [en|de]` — music and covers are invented, nothing is played.
//!
//! `look <output folder> <en|de> <music folder>` draws only the window as it is,
//! once for each of the first tracks listed in `<music folder>/tracks.tsv`. A line
//! is `subfolder, artist, album, title, seconds`, separated by tabs. The cover is
//! the picture in the subfolder.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use player_ui::art::{for_background, tile, Rgb};
use player_ui::covers::load;
use player_ui::{Lang, ListedTrack};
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
        .enumerate()
        .map(|(row, track)| Track {
            selected: row == current,
            title: track.display_title().into(),
            artist: track.artist.as_str().into(),
            album: track.album.as_str().into(),
            length: clock(track.duration).into(),
            path: track.path.as_str().into(),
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
    ui.set_cursor(current as i32);
    ui.set_selected_count(1);
    ui.set_menu_open(false);
    ui.set_playing(true);
    ui.set_seekable(true);
    ui.set_progress(0.38);
    ui.set_volume(0.8);
    ui.set_device("Headphones".into());
    ui.set_status("".into());
}

/// Album, artist, and titles. All invented, so the pictures can be published.
const ALBUMS: [(&str, &str, &[&str]); 4] = [
    (
        "Paper Lanterns",
        "Mira Solberg Trio",
        &[
            "Harbour Lights",
            "Slow Tram Home",
            "Second Snow",
            "Letters to June",
        ],
    ),
    (
        "Low Orbit",
        "Kestrel & Vane",
        &[
            "Ignition",
            "Blue Marble",
            "Night Side",
            "Re-entry",
            "Splashdown",
        ],
    ),
    (
        "Strings in an Empty Hall",
        "Orla Dunmore",
        &[
            "Prelude in Dust",
            "The Long Corridor",
            "Balcony",
            "Last Row",
        ],
    ),
    (
        "Copper Season",
        "The Weathervanes",
        &[
            "Tin Roof",
            "Rust and Honey",
            "County Line",
            "Ladder",
            "Embers",
        ],
    ),
];

/// Only the albums before this one have a picture.
const WITHOUT_COVER: usize = 2;

fn library(covers: &Path) -> Vec<ListedTrack> {
    let mut tracks = Vec::new();
    for (index, (album, artist, titles)) in ALBUMS.iter().enumerate() {
        for (number, title) in titles.iter().enumerate() {
            tracks.push(ListedTrack {
                title: (*title).to_owned(),
                artist: (*artist).to_owned(),
                album: (*album).to_owned(),
                path: format!("{}/{index}/{number}.flac", covers.display()),
                duration: Some(Duration::from_secs(171 + (index * 47 + number * 38) as u64)),
                ..ListedTrack::default()
            });
        }
    }
    tracks
}

/// The tracks of `tracks.tsv`. The music files themselves do not have to exist.
fn listed(folder: &Path) -> Result<Vec<ListedTrack>, Box<dyn std::error::Error>> {
    let list = std::fs::read_to_string(folder.join("tracks.tsv"))?;
    list.lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [subfolder, artist, album, title, seconds] = fields[..] else {
                return Err(format!("not five fields: {line}").into());
            };
            Ok(ListedTrack {
                title: title.to_owned(),
                artist: artist.to_owned(),
                album: album.to_owned(),
                path: format!("{}/{subfolder}/track.flac", folder.display()),
                duration: Some(Duration::from_secs(seconds.parse()?)),
                ..ListedTrack::default()
            })
        })
        .collect()
}

/// How many of the listed tracks get a picture of their own.
const SHOTS: usize = 4;

/// A sun over water, dark or light. The covers are found like real ones, as
/// `cover.png` next to the music.
fn paint_covers(folder: &Path) -> Result<(), Box<dyn std::error::Error>> {
    const EDGE: u32 = 800;
    let palettes = [
        ([24, 32, 58], [214, 96, 72], [250, 196, 120]),
        ([226, 222, 208], [150, 186, 190], [36, 104, 168]),
    ];
    for (index, (top, bottom, sun)) in palettes.into_iter().enumerate().take(WITHOUT_COVER) {
        let picture = image::RgbImage::from_fn(EDGE, EDGE, |x, y| {
            let (x, y) = (x as f32 / EDGE as f32, y as f32 / EDGE as f32);
            // Below the horizon the sun breaks into stripes.
            let striped = y > 0.62 && (y * 60.0).fract() < 0.45;
            if (x - 0.5).hypot(y - 0.55) < 0.24 && !striped {
                return image::Rgb(sun);
            }
            let mix = |from: u8, to: u8| (f32::from(from) * (1.0 - y) + f32::from(to) * y) as u8;
            image::Rgb([0, 1, 2].map(|c: usize| mix(top[c], bottom[c])))
        });
        let place = folder.join(index.to_string());
        std::fs::create_dir_all(&place)?;
        picture.save(place.join("cover.png"))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next() else {
        return Err("usage: look <output folder> [en|de] [music folder]".into());
    };
    let lang = match args.next().as_deref() {
        None | Some("en") => Lang::En,
        Some("de") => Lang::De,
        Some(other) => return Err(format!("no language {other}").into()),
    };
    let music = args.next();
    std::fs::create_dir_all(&folder)?;
    let covers = Path::new(&folder).join("covers");
    paint_covers(&covers)?;
    let all = Rc::new(match &music {
        Some(music) => listed(Path::new(music))?,
        None => library(&covers),
    });
    let total = all.len();
    let ui = MainWindow::new()?;
    slint::select_bundled_translation(lang.code())?;

    type Scene<Name> = (Name, f32, f32, Box<dyn Fn(&MainWindow)>);
    // Every scene sets all it shows, so the order does not matter.
    let playing_row = |current: usize| {
        let all = all.clone();
        move |ui: &MainWindow| {
            show(ui, &all.iter().collect::<Vec<_>>(), current);
            ui.set_count_text(lang.count(total, total).into());
            ui.set_query("".into());
            ui.set_collection_empty(false);
            ui.set_help_open(false);
        }
    };
    let playing = |album: usize, row: usize| {
        let before: usize = ALBUMS[..album]
            .iter()
            .map(|(_, _, titles)| titles.len())
            .sum();
        playing_row(before + row)
    };
    let invented = || -> Vec<Scene<&str>> {
        vec![
            ("1-cover", 1280.0, 800.0, Box::new(playing(0, 1))),
            (
                "2-no-cover",
                1600.0,
                960.0,
                Box::new(playing(WITHOUT_COVER, 1)),
            ),
            ("3-light-cover", 1280.0, 800.0, Box::new(playing(1, 2))),
            ("4-small", 640.0, 620.0, Box::new(playing(0, 2))),
            (
                "5-search-empty",
                1180.0,
                760.0,
                Box::new({
                    let scene = playing(2, 1);
                    move |ui| {
                        scene(ui);
                        ui.set_playing(false);
                        ui.set_tracks(ModelRc::default());
                        ui.set_query("qwertz".into());
                        ui.set_count_text(lang.count(0, total).into());
                    }
                }),
            ),
            (
                "6-error",
                1180.0,
                760.0,
                Box::new({
                    let scene = playing(3, 1);
                    move |ui| {
                        scene(ui);
                        ui.set_playing(false);
                        ui.set_status(lang.output_lost("Headphones").into());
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
                    ui.set_query("".into());
                    ui.set_help_open(false);
                    ui.set_playing(false);
                    ui.set_collection_empty(true);
                    ui.set_count_text("".into());
                    ui.set_now_title("".into());
                    ui.set_now_artist("".into());
                    ui.set_now_album("".into());
                    ui.set_device("Headphones".into());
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
            (
                "8-help",
                1180.0,
                760.0,
                Box::new({
                    let scene = playing(3, 2);
                    move |ui| {
                        scene(ui);
                        ui.set_help_open(true);
                    }
                }),
            ),
            (
                "9-settings",
                1180.0,
                760.0,
                Box::new({
                    let scene = playing(3, 2);
                    move |ui| {
                        scene(ui);
                        ui.set_has_light_sensor(true);
                        ui.set_follow_room(true);
                        ui.set_settings_open(true);
                    }
                }),
            ),
        ]
    };
    // The size the window opens with.
    let scenes: Vec<Scene<String>> = match music {
        Some(_) => (0..SHOTS.min(total))
            .map(|row| {
                let scene: Box<dyn Fn(&MainWindow)> = Box::new(playing_row(row));
                (format!("shot-{}", row + 1), 1180.0, 760.0, scene)
            })
            .collect(),
        None => invented()
            .into_iter()
            .map(|(name, width, height, set)| (name.to_owned(), width, height, set))
            .collect(),
    };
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
            ui.invoke_reveal_cursor();
            step.set(index + 1);
        },
    );
    ui.run()?;
    Ok(())
}
