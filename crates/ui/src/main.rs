// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::channel;

use player_engine_gst::{Output, Player};
use player_library::{read_tags, Library};
use player_ui::{run_gui, Controller, ListedTrack};

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        eprintln!("usage: player gui | play <file> [file...] | scan <dir> | search <dir> <query>");
        return ExitCode::from(2);
    };
    match command.as_str() {
        "play" => {
            let files: Vec<String> = args.collect();
            if files.is_empty() {
                eprintln!("player play <file> [file...]");
                return ExitCode::from(2);
            }
            play(&files)
        }
        "scan" => {
            let Some(dir) = args.next() else {
                eprintln!("player scan <dir>");
                return ExitCode::from(2);
            };
            match Library::open(Path::new("collection.db"))
                .and_then(|library| library.import_dir(Path::new(&dir)))
            {
                Ok(count) => {
                    println!("{count}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error:?}");
                    ExitCode::from(1)
                }
            }
        }
        "search" => {
            let Some(dir) = args.next() else {
                eprintln!("player search <dir> <query>");
                return ExitCode::from(2);
            };
            let query = args.collect::<Vec<_>>().join(" ");
            match Library::open(Path::new("collection.db")).and_then(|library| {
                library.import_dir(Path::new(&dir))?;
                library.search_first(&query)
            }) {
                Ok(Some(track)) => {
                    println!("{} — {}", track.artist, track.title);
                    ExitCode::SUCCESS
                }
                Ok(None) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error:?}");
                    ExitCode::from(1)
                }
            }
        }
        "gui" | "show" => run_gui(Path::new("collection.db")),
        _ => {
            eprintln!("unknown command {command}");
            ExitCode::from(2)
        }
    }
}

/// Plays the files in order and returns once the last one ended.
fn play(files: &[String]) -> ExitCode {
    let tracks = files
        .iter()
        .map(|file| {
            let tag = read_tags(Path::new(file));
            ListedTrack {
                artist: tag.artist,
                album: tag.album,
                title: tag.title,
                path: file.clone(),
            }
        })
        .collect();
    let (sender, events) = channel();
    let player = match Player::new(Output::System, sender) {
        Ok(player) => player,
        Err(error) => {
            eprintln!("playback failed: {error}");
            return ExitCode::from(1);
        }
    };
    let mut controller = Controller::new(player);
    controller.play_list(tracks, 0);
    // A refused request sends no event, so waiting for one would never end.
    if let Some(problem) = controller.take_problem() {
        eprintln!("{problem}");
        return ExitCode::from(1);
    }
    let mut failed = false;
    while let Ok(event) = events.recv() {
        let more = controller.on_event(event);
        if let Some(problem) = controller.take_problem() {
            eprintln!("{problem}");
            failed = true;
        }
        if !more {
            break;
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
