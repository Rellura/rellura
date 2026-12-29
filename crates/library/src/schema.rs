// SPDX-License-Identifier: GPL-3.0-or-later
//! Schema versions. `PRAGMA user_version` holds the version of a file.
//!
//! A track is identified by its provider and the provider's own id. For local
//! files that id is the path. A streaming provider can be added without another
//! change of identity.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};

use crate::error::LibraryError;

/// Changes the tables from one version to the next.
type Step = fn(&Connection) -> Result<(), rusqlite::Error>;

/// The step at place `n` leads from version `n` to `n + 1`. A step that was in a
/// release never changes again, because files in the wild went through it. New
/// tables get a new step at the end.
const STEPS: &[Step] = &[from_0_to_1];

/// Version 0 is the first table, from before versions were written.
const V1_TABLES: &str = "
    CREATE TABLE tracks (
        id INTEGER PRIMARY KEY,
        provider TEXT NOT NULL,
        track_id TEXT NOT NULL,
        title TEXT NOT NULL DEFAULT '',
        artist TEXT NOT NULL DEFAULT '',
        album TEXT NOT NULL DEFAULT '',
        album_artist TEXT NOT NULL DEFAULT '',
        track_number INTEGER,
        disc_number INTEGER,
        year INTEGER,
        duration_ms INTEGER,
        sample_rate_hz INTEGER,
        bit_depth INTEGER,
        -- Both unset until a scan has read the file.
        modified_ns INTEGER,
        size_bytes INTEGER,
        UNIQUE (provider, track_id)
    );
    CREATE TABLE folders (path TEXT PRIMARY KEY NOT NULL);
";

/// The index stores no text of its own (`content='tracks'`), so triggers keep it in step.
const V1_SEARCH: &str = "
    CREATE VIRTUAL TABLE tracks_fts USING fts5(
        title, artist, album, album_artist,
        content='tracks', content_rowid='id',
        tokenize='unicode61 remove_diacritics 2', prefix='1 2 3'
    );
    INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild');
    CREATE TRIGGER tracks_fts_insert AFTER INSERT ON tracks BEGIN
        INSERT INTO tracks_fts(rowid, title, artist, album, album_artist)
        VALUES (new.id, new.title, new.artist, new.album, new.album_artist);
    END;
    CREATE TRIGGER tracks_fts_delete AFTER DELETE ON tracks BEGIN
        INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, album_artist)
        VALUES ('delete', old.id, old.title, old.artist, old.album, old.album_artist);
    END;
    CREATE TRIGGER tracks_fts_update AFTER UPDATE ON tracks BEGIN
        INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album, album_artist)
        VALUES ('delete', old.id, old.title, old.artist, old.album, old.album_artist);
        INSERT INTO tracks_fts(rowid, title, artist, album, album_artist)
        VALUES (new.id, new.title, new.artist, new.album, new.album_artist);
    END;
";

fn version(connection: &Connection) -> Result<i64, rusqlite::Error> {
    connection.query_row("PRAGMA user_version", [], |row| row.get(0))
}

fn has_tracks(connection: &Connection) -> Result<bool, rusqlite::Error> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = 'tracks')",
        [],
        |row| row.get(0),
    )
}

/// Version 0 had one table and no search. A new file has no table at all.
fn from_0_to_1(connection: &Connection) -> Result<(), rusqlite::Error> {
    if has_tracks(connection)? {
        connection.execute_batch(
            "DROP INDEX IF EXISTS idx_tracks_artist;
             DROP INDEX IF EXISTS idx_tracks_album;
             DROP INDEX IF EXISTS idx_tracks_title;
             ALTER TABLE tracks RENAME TO tracks_v0;",
        )?;
        connection.execute_batch(V1_TABLES)?;
        connection.execute_batch(
            "INSERT INTO tracks (id, provider, track_id, title, artist, album)
             SELECT id, 'local', path, title, artist, album FROM tracks_v0;
             DROP TABLE tracks_v0;",
        )?;
    } else {
        connection.execute_batch(V1_TABLES)?;
    }
    connection.execute_batch(V1_SEARCH)
}

/// Brings a database to the version of the last step. An existing collection is
/// copied to a backup next to `file` first. `file` is `None` for a database in
/// memory.
pub(crate) fn migrate(
    connection: &mut Connection,
    file: Option<&Path>,
) -> Result<(), LibraryError> {
    run_steps(connection, file, STEPS)
}

fn run_steps(
    connection: &mut Connection,
    file: Option<&Path>,
    steps: &[Step],
) -> Result<(), LibraryError> {
    let latest = steps.len() as i64;
    let found = version(connection)?;
    if found > latest {
        return Err(LibraryError::NewerSchema {
            found,
            known: latest,
        });
    }
    if found == latest {
        return Ok(());
    }
    if let (Some(file), true) = (file, has_tracks(connection)?) {
        copy_into(connection, &free_backup_name(file, found))?;
    }
    // Immediate: a second player that starts now waits, then sees the new version.
    // One transaction for all steps, so a failure in the last undoes the first.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let done = usize::try_from(version(&transaction)?).unwrap_or(0);
    for step in steps.iter().skip(done) {
        step(&transaction)?;
    }
    if done < steps.len() {
        transaction.pragma_update(None, "user_version", latest)?;
    }
    transaction.commit()?;
    Ok(())
}

/// Never overwrites an earlier backup.
fn free_backup_name(file: &Path, version: i64) -> PathBuf {
    let name = |suffix: String| {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let first = name(format!(".v{version}.bak"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|count| name(format!(".v{version}.{count}.bak")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(first)
}

/// Writes a complete copy, including changes that are still in the write-ahead log.
fn copy_into(connection: &Connection, target: &Path) -> Result<(), LibraryError> {
    let Some(text) = target.to_str() else {
        let error = std::io::Error::other("the path is not valid UTF-8");
        return Err(LibraryError::Io(target.to_owned(), error));
    };
    connection.execute("VACUUM INTO ?1", params![text])?;
    Ok(())
}

/// Copies an old collection to its new place and leaves the original as it is.
/// Does nothing when `to` already exists or `from` holds no collection.
/// Returns whether a copy was made.
pub fn adopt_collection(from: &Path, to: &Path) -> Result<bool, LibraryError> {
    if to.exists() || !from.is_file() {
        return Ok(false);
    }
    let old = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if !has_tracks(&old)? {
        return Ok(false);
    }
    create_parent(to)?;
    // Renamed only when complete, so an interrupted copy is never taken for a collection.
    let mut partial = to.as_os_str().to_owned();
    partial.push(format!(".partial-{}", std::process::id()));
    let partial = PathBuf::from(partial);
    copy_into(&old, &partial)?;
    std::fs::rename(&partial, to).map_err(|e| LibraryError::Io(to.to_owned(), e))?;
    Ok(true)
}

pub(crate) fn create_parent(file: &Path) -> Result<(), LibraryError> {
    match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => {
            std::fs::create_dir_all(parent).map_err(|e| LibraryError::Io(parent.to_owned(), e))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two versions that do not exist, to try more than one step.
    const FUTURE: &[Step] = &[
        from_0_to_1,
        |connection| {
            connection.execute_batch(
                "CREATE TABLE future (note TEXT); INSERT INTO future VALUES ('two');",
            )
        },
        |connection| connection.execute_batch("INSERT INTO future VALUES ('three');"),
    ];

    /// A collection with one track, as version `version` left it.
    fn collection(version: usize) -> Connection {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE tracks (id INTEGER PRIMARY KEY, source TEXT NOT NULL,
                     path TEXT NOT NULL UNIQUE, artist TEXT NOT NULL DEFAULT '',
                     album TEXT NOT NULL DEFAULT '', title TEXT NOT NULL DEFAULT '');
                 INSERT INTO tracks (source, path, title) VALUES ('local-file', '/a', 'One');",
            )
            .unwrap();
        run_steps(&mut connection, None, &FUTURE[..version]).unwrap();
        connection
    }

    fn notes(connection: &Connection) -> i64 {
        connection
            .query_row("SELECT count(*) FROM future", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn every_version_goes_through_the_steps_it_is_missing_and_no_other() {
        for start in 0..=FUTURE.len() {
            let mut connection = collection(start);
            assert_eq!(version(&connection).unwrap(), start as i64);
            run_steps(&mut connection, None, FUTURE).unwrap();
            assert_eq!(version(&connection).unwrap(), 3, "from {start}");
            assert_eq!(notes(&connection), 2, "each step once, from {start}");
            let title: String = connection
                .query_row("SELECT title FROM tracks", [], |row| row.get(0))
                .unwrap();
            assert_eq!(title, "One", "from {start}");
        }
    }

    #[test]
    fn a_new_file_takes_the_same_way() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_steps(&mut connection, None, FUTURE).unwrap();
        assert_eq!(notes(&connection), 2);
    }

    #[test]
    fn a_failing_step_undoes_the_ones_before() {
        let broken: &[Step] = &[FUTURE[0], FUTURE[1], |connection| {
            connection.execute_batch("INSERT INTO nowhere VALUES (1);")
        }];
        let mut connection = collection(0);
        assert!(run_steps(&mut connection, None, broken).is_err());
        assert_eq!(version(&connection).unwrap(), 0);
        let source: String = connection
            .query_row("SELECT source FROM tracks", [], |row| row.get(0))
            .unwrap();
        assert_eq!(source, "local-file", "the old table is back");
    }

    #[test]
    fn the_backup_holds_the_version_before_all_steps() {
        let dir = std::env::temp_dir().join(format!("steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("c.db");
        copy_into(&collection(1), &file).unwrap();
        let mut connection = Connection::open(&file).unwrap();
        run_steps(&mut connection, Some(&file), FUTURE).unwrap();
        let backup = Connection::open(dir.join("c.db.v1.bak")).unwrap();
        assert_eq!(version(&backup).unwrap(), 1);
        assert!(
            !dir.join("c.db.v2.bak").exists(),
            "one backup, not one per step"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
