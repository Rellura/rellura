// SPDX-License-Identifier: GPL-3.0-or-later
//! Real folders and real database files.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lofty::config::WriteOptions;
use lofty::tag::{Accessor, ItemKey, Tag as FileTag, TagExt, TagType};
use player_library::{adopt_collection, read_details, Library, LibraryError, Scan, ScanReport};
use rusqlite::Connection;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("library-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    fn path(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A quarter of a second of 16-bit stereo.
fn write_song(path: &Path, title: &str, artist: &str, album: &str, number: u32) {
    let data = vec![0u8; 44_100];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&44_100u32.to_le_bytes());
    bytes.extend_from_slice(&176_400u32.to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&data);
    fs::write(path, bytes).unwrap();
    let mut tag = FileTag::new(TagType::Id3v2);
    tag.set_title(title.to_owned());
    tag.set_artist(artist.to_owned());
    tag.set_album(album.to_owned());
    tag.set_track(number);
    tag.insert_text(ItemKey::AlbumArtist, artist.to_owned());
    tag.save_to_path(path, WriteOptions::default()).unwrap();
}

fn scan(library: &mut Library, folder: &Path) -> ScanReport {
    let cancel = AtomicBool::new(false);
    let scan = Scan {
        folder,
        cancel: &cancel,
    };
    scan.run(library, |_| {}).unwrap()
}

fn titles(library: &Library) -> Vec<String> {
    let tracks = library.all_tracks().unwrap();
    tracks.into_iter().map(|track| track.title).collect()
}

fn found(library: &Library, query: &str) -> usize {
    library.search(query).unwrap().expect("words").len()
}

#[test]
fn a_scan_stores_the_details_and_keeps_album_order() {
    let dir = Dir::new("details");
    write_song(&dir.path("m/z.wav"), "First", "Björk", "Homogenic", 1);
    write_song(&dir.path("m/a.wav"), "Second", "Björk", "Homogenic", 2);
    let mut library = Library::in_memory().unwrap();
    let report = scan(&mut library, &dir.path("m"));
    assert_eq!((report.found, report.read, report.problem_count), (2, 2, 0));
    assert_eq!(titles(&library), ["First", "Second"]);
    let track = &library.all_tracks().unwrap()[0];
    assert_eq!(track.album_artist, "Björk");
    assert_eq!(track.track_number, Some(1));
    assert_eq!(track.sample_rate_hz, Some(44_100));
    assert_eq!(track.bit_depth, Some(16));
    assert_eq!(track.duration, Some(Duration::from_millis(250)));
    assert_eq!(library.folders().unwrap(), [dir.path("m")]);
}

#[test]
fn an_unchanged_folder_reads_no_tags_and_changes_are_picked_up() {
    let dir = Dir::new("rescan");
    let (a, b) = (dir.path("m/a.wav"), dir.path("m/b.wav"));
    write_song(&a, "A", "X", "Y", 1);
    write_song(&b, "B", "X", "Y", 2);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    let id = library.all_tracks().unwrap()[0].id;
    assert_eq!(scan(&mut library, &dir.path("m")).read, 0);

    write_song(&a, "A, a longer title", "X", "Y", 1);
    fs::remove_file(&b).unwrap();
    let report = scan(&mut library, &dir.path("m"));
    assert_eq!((report.read, report.removed), (1, 1));
    let tracks = library.all_tracks().unwrap();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].title, "A, a longer title");
    assert_eq!(tracks[0].id, id, "a changed file keeps its id");
    assert_eq!(found(&library, "longer"), 1);
    assert_eq!(found(&library, "b"), 0, "the index forgot the removed file");
}

#[test]
fn a_malformed_year_does_not_cost_the_title() {
    let dir = Dir::new("year");
    let file = dir.path("m/a.mp3");
    // ID3v2.4 with a title and the year "96".
    let mut frames = Vec::new();
    for (id, text) in [(b"TIT2", "Kept"), (b"TPE1", "Someone"), (b"TDRC", "96")] {
        frames.extend_from_slice(id);
        frames.extend_from_slice(&(text.len() as u32 + 1).to_be_bytes());
        frames.extend_from_slice(&[0, 0, 3]);
        frames.extend_from_slice(text.as_bytes());
    }
    let mut bytes = b"ID3\x04\x00\x00\x00\x00\x00".to_vec();
    bytes.push(frames.len() as u8);
    bytes.extend_from_slice(&frames);
    // Two silent MPEG frames, 128 kbit/s at 44.1 kHz.
    for _ in 0..2 {
        bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        bytes.resize(bytes.len() + 413, 0);
    }
    fs::write(&file, bytes).unwrap();
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    let track = &library.all_tracks().unwrap()[0];
    assert_eq!((&*track.title, &*track.artist), ("Kept", "Someone"));
}

#[test]
fn the_year_is_kept_however_the_date_is_written() {
    let dates = [
        "1983",
        " 1983",
        "1983-05-01",
        "1983-5",
        "1983/05/01",
        "1983 (2009)",
    ];
    let dir = Dir::new("dates");
    for (index, date) in dates.iter().enumerate() {
        let file = dir.path(&format!("m/{index}.wav"));
        write_song(&file, "", "", "", 0);
        // Only a RIFF tag, because it keeps the text exactly as written.
        TagType::Id3v2
            .remove_from_path(&file, WriteOptions::default())
            .unwrap();
        let mut tag = FileTag::new(TagType::RiffInfo);
        tag.set_title((*date).to_owned());
        tag.insert_text(ItemKey::RecordingDate, (*date).to_owned());
        tag.save_to_path(&file, WriteOptions::default()).unwrap();
    }
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    let tracks = library.all_tracks().unwrap();
    assert_eq!(tracks.len(), dates.len());
    for track in tracks {
        assert_eq!(track.year, Some(1983), "{:?}", track.title);
    }
}

#[test]
fn a_folder_is_added_once_whichever_way_leads_to_it() {
    let dir = Dir::new("add-folder");
    let music = dir.path("Müsik und mehr/x").parent().unwrap().to_owned();
    symlink(&music, dir.path("link")).unwrap();
    let library = Library::open(&dir.path("collection.db")).unwrap();

    assert_eq!(library.add_folder(&music).unwrap(), music);
    assert_eq!(library.add_folder(&music).unwrap(), music);
    assert_eq!(library.add_folder(&dir.path("link")).unwrap(), music);
    // Another connection sees it at once: the scan has its own.
    let other = Library::open(&dir.path("collection.db")).unwrap();
    assert_eq!(other.folders().unwrap(), [music]);
    assert!(library.is_empty().unwrap(), "nothing is read yet");
}

#[test]
fn a_folder_that_cannot_be_opened_is_not_added() {
    let dir = Dir::new("add-nothing");
    let library = Library::in_memory().unwrap();
    let file = dir.path("song.wav");
    write_song(&file, "Song", "A", "B", 1);
    for wrong in [file, dir.path("missing")] {
        let error = library.add_folder(&wrong).unwrap_err();
        assert!(matches!(error, LibraryError::Io(path, _) if path == wrong));
    }
    assert!(library.folders().unwrap().is_empty());
}

#[test]
fn links_in_a_circle_end_and_count_each_file_once() {
    let dir = Dir::new("circle");
    write_song(&dir.path("m/sub/a.wav"), "A", "X", "Y", 1);
    symlink(dir.path("m"), dir.path("m/sub/up")).unwrap();
    symlink(dir.path("nowhere.flac"), dir.path("m/dangling.flac")).unwrap();
    let mut library = Library::in_memory().unwrap();
    let report = scan(&mut library, &dir.path("m"));
    assert_eq!((report.found, report.problem_count), (1, 1));
}

#[test]
fn an_unreadable_folder_is_reported_and_its_tracks_are_kept() {
    let dir = Dir::new("unreadable");
    write_song(&dir.path("m/a.wav"), "A", "X", "Y", 1);
    write_song(&dir.path("m/locked/b.wav"), "B", "X", "Y", 2);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    let locked = dir.path("m/locked/b.wav").parent().unwrap().to_owned();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let readable_anyway = fs::read_dir(&locked).is_ok();
    let report = scan(&mut library, &dir.path("m"));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if readable_anyway {
        return; // Running as root, which ignores permissions.
    }
    assert_eq!((report.problem_count, report.removed), (1, 0));
    assert_eq!(library.len().unwrap(), 2);
}

#[test]
fn a_file_without_permission_is_read_once_it_is_allowed() {
    let dir = Dir::new("forbidden");
    let file = dir.path("m/a.wav");
    write_song(&file, "A", "X", "Y", 1);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&file).is_ok() {
        return; // Running as root, which ignores permissions.
    }
    let mut library = Library::in_memory().unwrap();
    let report = scan(&mut library, &dir.path("m"));
    assert_eq!((report.read, report.problem_count), (0, 1));
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    scan(&mut library, &dir.path("m"));
    assert_eq!(titles(&library), ["A"]);
}

#[test]
fn an_empty_mount_point_does_not_empty_the_collection() {
    let dir = Dir::new("unmounted");
    write_song(&dir.path("m/a.wav"), "A", "X", "Y", 1);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    fs::remove_file(dir.path("m/a.wav")).unwrap();
    let report = scan(&mut library, &dir.path("m"));
    assert_eq!((report.removed, report.problem_count), (0, 1));
    fs::remove_dir(dir.path("m")).unwrap();
    let cancel = AtomicBool::new(false);
    let gone = dir.0.join("m");
    let scan = Scan {
        folder: &gone,
        cancel: &cancel,
    };
    assert!(matches!(
        scan.run(&mut library, |_| {}),
        Err(LibraryError::Io(..))
    ));
    assert_eq!(library.len().unwrap(), 1);
}

#[test]
fn a_neighbour_with_the_same_prefix_is_not_touched() {
    let dir = Dir::new("prefix");
    write_song(&dir.path("music/a.wav"), "A", "X", "Y", 1);
    write_song(&dir.path("music2/b.wav"), "B", "X", "Y", 1);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("music"));
    scan(&mut library, &dir.path("music2"));
    assert_eq!(scan(&mut library, &dir.path("music")).removed, 0);
    assert_eq!(library.len().unwrap(), 2);
}

#[test]
fn a_cancelled_scan_keeps_what_it_read_and_removes_nothing() {
    let dir = Dir::new("cancel");
    for index in 0..450 {
        fs::write(dir.path(&format!("m/{index:03}.mp3")), b"not audio").unwrap();
    }
    let mut library = Library::in_memory().unwrap();
    let cancel = AtomicBool::new(false);
    let calls = Cell::new(0);
    let folder = dir.path("m");
    let scan = Scan {
        folder: &folder,
        cancel: &cancel,
    };
    let report = scan
        .run(&mut library, |progress| {
            calls.set(calls.get() + 1);
            if progress.done > 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
    assert!(report.cancelled);
    assert_eq!((report.read, calls.get()), (200, 2));
    assert_eq!(library.len().unwrap(), 200);
    assert_eq!((report.problem_count, report.problems.len()), (200, 100));
}

#[test]
fn search_ignores_accents_case_and_syntax() {
    let dir = Dir::new("search");
    write_song(&dir.path("m/a.wav"), "Jóga", "Björk", "Homogenic", 1);
    write_song(&dir.path("m/b.wav"), "T.N.T.", "AC/DC", "High Voltage", 1);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.path("m"));
    for query in [
        "bjork", "BJÖ jog", "homo bj", "ac/dc", "volt", "t.n", "AC/D",
    ] {
        assert_eq!(found(&library, query), 1, "{query}");
    }
    for query in ["bjork volt", "\"", "title:Jóga", "NOT", "a* OR", "oga"] {
        let hits = library.search(query).unwrap();
        assert!(hits.is_none_or(|ids| ids.is_empty()), "{query}");
    }
    assert!(library.search("  - ").unwrap().is_none());
}

/// The table as the first version of the player created it.
fn write_version_0(path: &Path) {
    let old = Connection::open(path).unwrap();
    old.execute_batch(
        "CREATE TABLE tracks (id INTEGER PRIMARY KEY, source TEXT NOT NULL,
             path TEXT NOT NULL UNIQUE, artist TEXT NOT NULL DEFAULT '',
             album TEXT NOT NULL DEFAULT '', title TEXT NOT NULL DEFAULT '');
         CREATE INDEX idx_tracks_artist ON tracks(artist);
         CREATE INDEX idx_tracks_album ON tracks(album);
         CREATE INDEX idx_tracks_title ON tracks(title);
         INSERT INTO tracks (source, path, artist, album, title) VALUES
             ('local-file', '/m/one.flac', 'Beta', 'B', 'One'),
             ('local-file', '/m/two.flac', 'Alpha', 'A', 'Two');",
    )
    .unwrap();
}

#[test]
fn an_old_collection_is_adopted_and_the_original_stays_as_it_was() {
    let dir = Dir::new("adopt");
    let (old, new) = (dir.path("collection.db"), dir.path("data/p/collection.db"));
    write_version_0(&old);
    let before = fs::read(&old).unwrap();
    assert!(adopt_collection(&old, &new).unwrap());
    let library = Library::open(&new).unwrap();
    assert_eq!(titles(&library), ["Two", "One"]);
    assert_eq!(found(&library, "beta"), 1);
    assert_eq!(fs::read(&old).unwrap(), before);
    assert!(!adopt_collection(&old, &new).unwrap(), "only once");
}

#[test]
fn an_upgrade_leaves_a_backup_with_the_old_rows() {
    let dir = Dir::new("backup");
    let file = dir.path("collection.db");
    write_version_0(&file);
    drop(Library::open(&file).unwrap());
    let backup = Connection::open(dir.path("collection.db.v0.bak")).unwrap();
    let rows: i64 = backup
        .query_row("SELECT count(source) FROM tracks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 2);
    drop(Library::open(&file).unwrap());
    assert!(!dir.path("collection.db.v0.2.bak").exists());
}

#[test]
fn a_newer_collection_is_refused_and_not_changed() {
    let dir = Dir::new("newer");
    let file = dir.path("collection.db");
    let newer = Connection::open(&file).unwrap();
    newer.pragma_update(None, "user_version", 99).unwrap();
    drop(newer);
    let before = fs::read(&file).unwrap();
    assert!(matches!(
        Library::open(&file),
        Err(LibraryError::NewerSchema { found: 99, .. })
    ));
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn two_providers_can_use_the_same_track_id() {
    let dir = Dir::new("identity");
    let file = dir.path("collection.db");
    drop(Library::open(&file).unwrap());
    let raw = Connection::open(&file).unwrap();
    let insert = "INSERT INTO tracks (provider, track_id) VALUES (?1, '17')";
    raw.execute(insert, ["local"]).unwrap();
    raw.execute(insert, ["subsonic"]).unwrap();
    assert!(raw.execute(insert, ["local"]).is_err());
}

#[test]
fn reading_goes_on_while_another_connection_writes() {
    let dir = Dir::new("parallel");
    let file = dir.path("collection.db");
    let reader = Library::open(&file).unwrap();
    let writer = Connection::open(&file).unwrap();
    writer
        .execute_batch(
            "BEGIN IMMEDIATE; INSERT INTO tracks (provider, track_id) VALUES ('local', 'x');",
        )
        .unwrap();
    let begin = Instant::now();
    assert_eq!(reader.len().unwrap(), 0);
    assert!(begin.elapsed() < Duration::from_secs(1));
}

// Why: a debug build is about seven times slower, and over the limit as soon as the
// computer is busy. Only the speed of the build that people use matters.
#[test]
#[cfg_attr(debug_assertions, ignore = "a speed test, needs --release")]
fn fifty_thousand_tracks_filter_within_a_few_frames() {
    let dir = Dir::new("large");
    let file = dir.path("collection.db");
    drop(Library::open(&file).unwrap());
    let raw = Connection::open(&file).unwrap();
    raw.execute_batch(
        "INSERT INTO tracks (provider, track_id, title, artist, album)
         WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 49999)
         SELECT 'local', '/m/' || i, 'Title ' || i, 'Artist ' || (i / 100), 'Album ' || (i / 10) FROM n;",
    )
    .unwrap();
    let library = Library::open(&file).unwrap();
    assert_eq!(found(&library, "49999"), 1);
    // One letter that every row contains is the worst case.
    for query in ["a", "art", "title 4", "album 49"] {
        let begin = Instant::now();
        let hits = found(&library, query);
        let elapsed = begin.elapsed();
        println!("{query}: {hits} in {elapsed:?}");
        assert!(elapsed < Duration::from_millis(50), "{query}: {elapsed:?}");
    }
}

#[test]
fn the_details_come_from_the_content_and_a_missing_file_is_an_error() {
    let dir = Dir::new("read-details");
    let song = dir.path("song.wav");
    write_song(&song, "One", "Ada", "X", 1);
    // The ending is wrong on purpose.
    let renamed = dir.path("song.mp3");
    fs::rename(&song, &renamed).unwrap();
    let details = read_details(&renamed).unwrap();
    assert_eq!(details.format, Some("WAV"));
    assert_eq!(details.sample_rate_hz, Some(44_100));
    assert_eq!(details.bit_depth, Some(16));
    assert_eq!(details.size_bytes, fs::metadata(&renamed).unwrap().len());

    let noise = dir.path("noise.flac");
    fs::write(&noise, b"not music").unwrap();
    let details = read_details(&noise).unwrap();
    assert_eq!((details.format, details.size_bytes), (None, 9));

    let missing = read_details(&dir.path("gone.flac")).unwrap_err();
    assert!(missing.to_string().contains("gone.flac"), "{missing}");
}

#[test]
fn a_removed_folder_takes_only_its_own_tracks_along() {
    let dir = Dir::new("remove-folder");
    for (name, title) in [
        ("m/pop/a.wav", "Pop"),
        ("m/jazz/b.wav", "Jazz"),
        ("m2/c.wav", "Neighbour"),
    ] {
        write_song(&dir.path(name), title, "Ada", "X", 1);
    }
    let song = fs::read(dir.path("m/pop/a.wav")).unwrap();
    let mut library = Library::in_memory().unwrap();
    for folder in ["m", "m/jazz", "m2"] {
        scan(&mut library, &dir.0.join(folder));
    }
    assert_eq!(library.remove_folder(&dir.0.join("m")).unwrap(), 1);
    let mut left = titles(&library);
    left.sort();
    assert_eq!(left, ["Jazz", "Neighbour"], "Jazz has a folder of its own");
    assert_eq!(found(&library, "pop"), 0, "the search forgets it too");
    let folders = library.folders().unwrap();
    assert_eq!(folders, [dir.0.join("m/jazz"), dir.0.join("m2")]);
    for folder in folders {
        scan(&mut library, &folder);
    }
    assert_eq!(library.len().unwrap(), 2, "a scan does not bring it back");
    assert_eq!(fs::read(dir.path("m/pop/a.wav")).unwrap(), song);
}

#[test]
fn a_folder_inside_another_one_leaves_its_tracks_there() {
    let dir = Dir::new("remove-inner");
    write_song(&dir.path("m/jazz/b.wav"), "Jazz", "Ada", "X", 1);
    let mut library = Library::in_memory().unwrap();
    scan(&mut library, &dir.0.join("m"));
    scan(&mut library, &dir.0.join("m/jazz"));
    assert_eq!(library.remove_folder(&dir.0.join("m/jazz")).unwrap(), 0);
    assert_eq!(titles(&library), ["Jazz"]);
    // The folder does not have to exist any more, and an unknown one is nothing.
    assert_eq!(library.remove_folder(Path::new("/gone")).unwrap(), 0);
    assert_eq!(library.len().unwrap(), 1);
}

#[test]
fn every_ending_is_found_and_formats_without_readable_tags_are_no_problem() {
    let dir = Dir::new("endings");
    let endings = [
        "flac", "mp3", "mp2", "ogg", "oga", "opus", "spx", "wav", "wave", "aiff", "aif", "aifc",
        "aac", "m4a", "m4b", "wma", "mka", "ape", "wv", "tta", "mpc", "dsf", "mid", "midi",
    ];
    // WMA, Matroska, and True Audio play, but nothing here can read their tags.
    for ending in ["wma", "mka", "tta"] {
        fs::write(dir.path(&format!("quiet/{ending} song.{ending}")), b"x").unwrap();
    }
    for ending in endings {
        fs::write(dir.path(&format!("all/{ending}.{ending}")), b"x").unwrap();
    }
    fs::write(dir.path("all/cover.jpg"), b"x").unwrap();
    let mut library = Library::in_memory().unwrap();
    assert_eq!(scan(&mut library, &dir.0.join("all")).found, endings.len());

    let report = scan(&mut library, &dir.0.join("quiet"));
    assert_eq!((report.read, report.problem_count), (3, 0));
    assert!(titles(&library).contains(&"wma song".to_owned()));
}

#[test]
fn an_unusual_ending_does_not_cost_the_tags() {
    let dir = Dir::new("unusual");
    // What counts is that `lofty` does not know this ending.
    write_song(&dir.path("song.oga"), "One", "Ada", "X", 1);
    let mut library = Library::in_memory().unwrap();
    assert_eq!(scan(&mut library, &dir.0).problem_count, 0);
    assert_eq!(library.all_tracks().unwrap()[0].artist, "Ada");
}
