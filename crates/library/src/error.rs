// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;
use std::path::PathBuf;

#[derive(Debug)]
/// Why the collection could not be opened, read, or updated.
pub enum LibraryError {
    Sqlite(rusqlite::Error),
    /// The path that could not be used, and why.
    Io(PathBuf, std::io::Error),
    /// Written by a newer version of the player. Opening it could lose data.
    NewerSchema {
        found: i64,
        known: i64,
    },
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(f, "database: {error}"),
            Self::Io(path, error) => write!(f, "{}: {error}", path.display()),
            Self::NewerSchema { found, known } => write!(
                f,
                "the collection has version {found}, this player knows version {known}"
            ),
        }
    }
}

impl std::error::Error for LibraryError {}

// `?` uses this to turn a SQLite error into ours.
impl From<rusqlite::Error> for LibraryError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}
