// SPDX-License-Identifier: GPL-3.0-or-later

use std::env;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;

use player_engine_gst::{Output, Player};
use player_library::{read_tags, Library, LibraryError, Scan, ScanReport};
use player_ui::{open_collection, run_gui, Controller, ListedTrack};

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
            match open_collection().and_then(|mut library| scan(&mut library, &dir)) {
                Ok(report) => {
                    println!(
                        "{} files, {} read, {} removed, {} problems",
                        report.found, report.read, report.removed, report.problem_count
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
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
            match search(&dir, &query) {
                Ok(tracks) => {
                    for track in tracks {
                        println!("{} — {}", track.artist, track.display_title());
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::from(1)
                }
            }
        }
        "gui" | "show" => run_gui(),
        _ => {
            eprintln!("unknown command {command}");
            ExitCode::from(2)
        }
    }
}

fn scan(library: &mut Library, dir: &str) -> Result<ScanReport, LibraryError> {
    let scan = Scan {
        folder: Path::new(dir),
        cancel: &AtomicBool::new(false),
    };
    let report = scan.run(library, |progress| {
        if progress.done > 0 {
            eprintln!("{}/{}", progress.done, progress.total);
        }
    })?;
    for problem in &report.problems {
        eprintln!("{}: {}", problem.path.display(), problem.message);
    }
    Ok(report)
}

/// Updates the folder, then returns every match in the collection.
fn search(dir: &str, query: &str) -> Result<Vec<ListedTrack>, LibraryError> {
    let mut library = open_collection()?;
    scan(&mut library, dir)?;
    let ids = library.search(query)?;
    let tracks = library.all_tracks()?.into_iter();
    Ok(tracks
        .filter(|track| ids.as_ref().is_none_or(|ids| ids.contains(&track.id)))
        .map(ListedTrack::from)
        .collect())
}

/// Plays the files in order and returns once the last one ended.
fn play(files: &[String]) -> ExitCode {
    let tracks = files
        .iter()
        .map(|file| ListedTrack::from(read_tags(Path::new(file))))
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
