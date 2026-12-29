// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{params, Connection, Row};

use crate::error::LibraryError;
use crate::scan::{FileStamp, Tag};
use crate::schema;

/// Another connection may be writing a scan batch. Waiting is better than failing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Where a track comes from. Track ids are unique only within one provider.
pub enum Provider {
    Local,
}

impl Provider {
    fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
        }
    }
}

/// One row of the collection. For a local file `track_id` is its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub id: i64,
    pub provider: Provider,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<u32>,
    pub duration: Option<Duration>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
}

/// An open collection. Each thread opens its own.
pub struct Library {
    pub(crate) connection: Connection,
}

impl Library {
    /// Opens or creates a collection. An older one is upgraded after a backup.
    pub fn open(path: &Path) -> Result<Self, LibraryError> {
        schema::create_parent(path)?;
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        // Before anything is changed: a newer file must stay as it is.
        schema::migrate(&mut connection, Some(path))?;
        // Write-ahead log: the window reads while a scan writes.
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Ok(Self { connection })
    }

    /// An empty collection that is gone when dropped.
    pub fn in_memory() -> Result<Self, LibraryError> {
        let mut connection = Connection::open_in_memory()?;
        schema::migrate(&mut connection, None)?;
        Ok(Self { connection })
    }

    /// Number of tracks.
    pub fn len(&self) -> Result<usize, LibraryError> {
        let count: i64 = self
            .connection
            .query_row("SELECT count(*) FROM tracks", [], |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub fn is_empty(&self) -> Result<bool, LibraryError> {
        Ok(self.len()? == 0)
    }

    /// Every track in album order.
    pub fn all_tracks(&self) -> Result<Vec<Track>, LibraryError> {
        let mut statement = self.connection.prepare(
            "SELECT id, track_id, title, artist, album, album_artist, track_number,
                    disc_number, year, duration_ms, sample_rate_hz, bit_depth
             FROM tracks
             ORDER BY coalesce(nullif(album_artist, ''), artist) COLLATE NOCASE,
                      album COLLATE NOCASE, disc_number, track_number,
                      title COLLATE NOCASE, track_id",
        )?;
        let rows = statement.query_map([], read_track)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Ids of the tracks that contain every word of `query` as the start of a word
    /// in the title, artist, album, or album artist. Accents and case do not matter.
    /// `None` means the query has no words, so nothing is filtered.
    pub fn search(&self, query: &str) -> Result<Option<HashSet<i64>>, LibraryError> {
        let Some(expression) = match_expression(query) else {
            return Ok(None);
        };
        let mut statement = self
            .connection
            .prepare_cached("SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?1")?;
        let ids = statement.query_map(params![expression], |row| row.get(0))?;
        Ok(Some(ids.collect::<Result<_, _>>()?))
    }

    /// Folders that were scanned before, so they can be scanned again.
    pub fn folders(&self) -> Result<Vec<PathBuf>, LibraryError> {
        let mut statement = self
            .connection
            .prepare("SELECT path FROM folders ORDER BY path")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0).map(PathBuf::from))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Remembers a folder for the next scans and returns its real path.
    ///
    /// Nothing is read yet, so this is quick. A folder that cannot be opened is
    /// refused, because every later scan would fail on it.
    pub fn add_folder(&self, folder: &Path) -> Result<PathBuf, LibraryError> {
        let failed = |error| LibraryError::Io(folder.to_owned(), error);
        let real = std::fs::canonicalize(folder).map_err(failed)?;
        std::fs::read_dir(&real).map_err(failed)?;
        let text = real
            .to_str()
            .ok_or_else(|| failed(std::io::Error::other("the path is not valid UTF-8")))?;
        self.remember_folder(text)?;
        Ok(real)
    }

    /// Forgets a folder and its tracks, and returns how many. The files stay.
    ///
    /// Tracks below another folder of the collection stay as well. The folder does
    /// not have to exist, so one on a lost drive can be removed.
    pub fn remove_folder(&mut self, folder: &Path) -> Result<usize, LibraryError> {
        let Some(text) = folder.to_str() else {
            // Only valid UTF-8 is ever stored.
            return Ok(0);
        };
        let transaction = self.connection.transaction()?;
        let known = transaction.execute("DELETE FROM folders WHERE path = ?1", params![text])?;
        if known == 0 {
            return Ok(0);
        }
        // The same range as in `known_files`, for the folder and for the others.
        let removed = transaction.execute(
            "DELETE FROM tracks
             WHERE provider = 'local'
                 AND track_id > rtrim(?1, '/') || '/' AND track_id < rtrim(?1, '/') || '0'
                 AND NOT EXISTS (
                     SELECT 1 FROM folders
                     WHERE track_id > rtrim(path, '/') || '/'
                         AND track_id < rtrim(path, '/') || '0')",
            params![text],
        )?;
        transaction.commit()?;
        Ok(removed)
    }

    pub(crate) fn remember_folder(&self, folder: &str) -> Result<(), LibraryError> {
        self.connection.execute(
            "INSERT OR IGNORE INTO folders (path) VALUES (?1)",
            params![folder],
        )?;
        Ok(())
    }

    /// Local files below `folder` with the stamp of their last scan.
    pub(crate) fn known_files(
        &self,
        folder: &str,
    ) -> Result<HashMap<String, Option<FileStamp>>, LibraryError> {
        // A range on the unique index. `0` is the character after `/`, so
        // `/music2` does not count as below `/music`.
        let base = folder.trim_end_matches('/');
        let mut statement = self.connection.prepare(
            "SELECT track_id, modified_ns, size_bytes FROM tracks
             WHERE provider = 'local' AND track_id > ?1 AND track_id < ?2",
        )?;
        let rows = statement.query_map(params![format!("{base}/"), format!("{base}0")], |row| {
            let stamp = match (row.get(1)?, row.get(2)?) {
                (Some(modified_ns), Some(size_bytes)) => Some(FileStamp {
                    modified_ns,
                    size_bytes,
                }),
                _ => None,
            };
            Ok((row.get(0)?, stamp))
        })?;
        rows.collect::<Result<_, _>>().map_err(Into::into)
    }

    /// Adds or replaces files in one transaction. A replaced row keeps its id.
    pub(crate) fn store_files(&mut self, files: &[(Tag, FileStamp)]) -> Result<(), LibraryError> {
        let transaction = self.connection.transaction()?;
        {
            let mut statement = transaction.prepare_cached(
                "INSERT INTO tracks (provider, track_id, title, artist, album, album_artist,
                     track_number, disc_number, year, duration_ms, sample_rate_hz, bit_depth,
                     modified_ns, size_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT (provider, track_id) DO UPDATE SET
                     title = excluded.title, artist = excluded.artist,
                     album = excluded.album, album_artist = excluded.album_artist,
                     track_number = excluded.track_number, disc_number = excluded.disc_number,
                     year = excluded.year, duration_ms = excluded.duration_ms,
                     sample_rate_hz = excluded.sample_rate_hz, bit_depth = excluded.bit_depth,
                     modified_ns = excluded.modified_ns, size_bytes = excluded.size_bytes",
            )?;
            for (tag, stamp) in files {
                let duration_ms = tag
                    .duration
                    .and_then(|duration| i64::try_from(duration.as_millis()).ok());
                statement.execute(params![
                    Provider::Local.as_str(),
                    tag.path,
                    tag.title,
                    tag.artist,
                    tag.album,
                    tag.album_artist,
                    tag.track_number,
                    tag.disc_number,
                    tag.year,
                    duration_ms,
                    tag.sample_rate_hz,
                    tag.bit_depth,
                    stamp.modified_ns,
                    stamp.size_bytes,
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn remove_files(&mut self, paths: &[String]) -> Result<(), LibraryError> {
        let transaction = self.connection.transaction()?;
        for path in paths {
            transaction.execute(
                "DELETE FROM tracks WHERE provider = 'local' AND track_id = ?1",
                params![path],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}

fn read_track(row: &Row<'_>) -> Result<Track, rusqlite::Error> {
    let duration_ms: Option<i64> = row.get(9)?;
    Ok(Track {
        id: row.get(0)?,
        provider: Provider::Local,
        track_id: row.get(1)?,
        title: row.get(2)?,
        artist: row.get(3)?,
        album: row.get(4)?,
        album_artist: row.get(5)?,
        track_number: row.get(6)?,
        disc_number: row.get(7)?,
        year: row.get(8)?,
        duration: duration_ms
            .and_then(|ms| u64::try_from(ms).ok())
            .map(Duration::from_millis),
        sample_rate_hz: row.get(10)?,
        bit_depth: row.get(11)?,
    })
}

/// Every word becomes a quoted prefix, so nothing typed is read as FTS5 syntax.
fn match_expression(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}
