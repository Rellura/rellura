// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::path::Path;
use std::process::ExitCode;

use player_core::OutputProfile;
use player_engine_gst::{run_launch, SinkElement};
use player_library::Library;
use player_ui::run_gui;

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
            let paths: Vec<&Path> = files.iter().map(Path::new).collect();
            match run_launch(&paths, OutputProfile::Adaptive, SinkElement::AutoAudio) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("playback failed: {error:?}");
                    ExitCode::from(1)
                }
            }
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
