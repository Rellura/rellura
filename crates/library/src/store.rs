// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};

use crate::scan::{scan_dir, Tag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackSource {
    LocalFile,
}

impl TrackSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::LocalFile => "local-file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub source: TrackSource,
    pub path: PathBuf,
    pub artist: String,
    pub album: String,
    pub title: String,
}

#[derive(Debug)]
pub enum LibraryError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
}

impl From<rusqlite::Error> for LibraryError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

impl From<std::io::Error> for LibraryError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

pub struct Library {
    connection: Connection,
}

impl Library {
    pub fn open(path: &Path) -> Result<Self, LibraryError> {
        let connection = Connection::open(path)?;
        connection.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY,
                source TEXT NOT NULL,
                path TEXT NOT NULL UNIQUE,
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT ''
            );
            CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album);
            CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title);
            ",
        )?;
        Ok(Self { connection })
    }

    pub fn in_memory() -> Result<Self, LibraryError> {
        Self::open(Path::new(":memory:"))
    }

    pub fn insert(&self, track: &Track) -> Result<(), LibraryError> {
        self.connection.execute(
            "INSERT INTO tracks (source, path, artist, album, title) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                track.source.as_str(),
                track.path.display().to_string(),
                track.artist,
                track.album,
                track.title
            ],
        )?;
        Ok(())
    }

    /// First row whose artist or title starts with `query`. The indexes serve
    /// a range, not a leading-wildcard scan.
    pub fn search_first(&self, query: &str) -> Result<Option<Track>, LibraryError> {
        let upper = prefix_upper(query);
        let sql = "
            SELECT source, path, artist, album, title FROM tracks
            WHERE (artist >= ?1 AND artist < ?2) OR (title >= ?1 AND title < ?2)
            ORDER BY artist, title
            LIMIT 1
        ";
        let row = self
            .connection
            .query_row(sql, params![query, upper], |row| {
                Ok(Track {
                    source: TrackSource::LocalFile,
                    path: PathBuf::from(row.get::<_, String>(1)?),
                    artist: row.get(2)?,
                    album: row.get(3)?,
                    title: row.get(4)?,
                })
            })
            .optional()?;
        Ok(row)
    }

    pub fn import_dir(&self, dir: &Path) -> Result<usize, LibraryError> {
        let tags = scan_dir(dir)?;
        let count = tags.len();
        let tx = self.connection.unchecked_transaction()?;
        for tag in tags {
            let track = track_from_tag(tag);
            tx.execute(
                "INSERT OR REPLACE INTO tracks (source, path, artist, album, title) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    track.source.as_str(),
                    track.path.display().to_string(),
                    track.artist,
                    track.album,
                    track.title
                ],
            )?;
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn len(&self) -> Result<usize, LibraryError> {
        let count: i64 = self
            .connection
            .query_row("SELECT COUNT(*) FROM tracks", [], |row| row.get(0))?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub fn is_empty(&self) -> Result<bool, LibraryError> {
        Ok(self.len()? == 0)
    }

    /// Every track, ordered for the collection list. The window virtualizes drawing.
    pub fn all_tracks(&self) -> Result<Vec<Track>, LibraryError> {
        let mut statement = self.connection.prepare(
            "SELECT path, artist, album, title FROM tracks
             ORDER BY artist COLLATE NOCASE, album COLLATE NOCASE, title COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Track {
                source: TrackSource::LocalFile,
                path: PathBuf::from(row.get::<_, String>(0)?),
                artist: row.get(1)?,
                album: row.get(2)?,
                title: row.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }
}

fn prefix_upper(query: &str) -> String {
    let mut chars: Vec<char> = query.chars().collect();
    if let Some(last) = chars.last_mut() {
        *last = char::from_u32(u32::from(*last).saturating_add(1)).unwrap_or(*last);
    }
    chars.into_iter().collect()
}

pub fn track_from_tag(tag: Tag) -> Track {
    Track {
        source: TrackSource::LocalFile,
        path: tag.path,
        artist: tag.artist,
        album: tag.album,
        title: tag.title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn all_tracks_come_back_in_artist_order() {
        let library = Library::in_memory().unwrap();
        library
            .insert(&Track {
                source: TrackSource::LocalFile,
                path: PathBuf::from("/music/b.flac"),
                artist: "Beta".into(),
                album: "Second".into(),
                title: "Two".into(),
            })
            .unwrap();
        library
            .insert(&Track {
                source: TrackSource::LocalFile,
                path: PathBuf::from("/music/a.flac"),
                artist: "Alpha".into(),
                album: "First".into(),
                title: "One".into(),
            })
            .unwrap();
        let tracks = library.all_tracks().unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].artist, "Alpha");
        assert_eq!(tracks[1].title, "Two");
    }

    #[test]
    fn a_row_without_source_is_rejected_by_the_schema() {
        let library = Library::in_memory().unwrap();
        let error = library.connection.execute(
            "INSERT INTO tracks (path, artist, album, title) VALUES ('a', '', '', '')",
            [],
        );
        assert!(error.is_err());
    }

    #[test]
    fn search_returns_the_first_prefixed_row_inside_a_frame() {
        let library = Library::in_memory().unwrap();
        let tx = library.connection.unchecked_transaction().unwrap();
        for index in 0..50_000 {
            tx.execute(
                "INSERT INTO tracks (source, path, artist, album, title) VALUES ('local-file', ?1, ?2, 'Album', ?3)",
                params![
                    format!("/music/{index}.flac"),
                    format!("Artist{index:05}"),
                    format!("Title{index:05}")
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        let _ = library.search_first("Artist04999").unwrap();
        let started = Instant::now();
        let found = library.search_first("Artist04999").unwrap().expect("row");
        let elapsed = started.elapsed();
        assert_eq!(found.artist, "Artist04999");
        assert!(
            elapsed < Duration::from_millis(16),
            "first row took {elapsed:?}"
        );
    }
}
