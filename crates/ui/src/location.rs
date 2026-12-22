// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Where the collection lives.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use player_library::{adopt_collection, Library, LibraryError};

/// Older versions kept the collection in the folder the player was started from.
const OLD_PLACE: &str = "collection.db";

/// `$XDG_DATA_HOME/strawberry-rs/collection.db`, by default below `~/.local/share`.
fn collection_file(data_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let data = data_home
        .map(PathBuf::from)
        // The XDG specification says to ignore a relative path.
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| Path::new(&home).join(".local/share")))?;
    Some(data.join("strawberry-rs").join("collection.db"))
}

/// Path of the collection. On first use, one from the old place is copied there.
pub fn locate_collection() -> Result<PathBuf, LibraryError> {
    let file =
        collection_file(env::var_os("XDG_DATA_HOME"), env::var_os("HOME")).ok_or_else(|| {
            let error = std::io::Error::other("neither XDG_DATA_HOME nor HOME is set");
            LibraryError::Io(PathBuf::from(OLD_PLACE), error)
        })?;
    if adopt_collection(Path::new(OLD_PLACE), &file)? {
        eprintln!("copied ./{OLD_PLACE} to {}", file.display());
    }
    Ok(file)
}

pub fn open_collection() -> Result<Library, LibraryError> {
    Library::open(&locate_collection()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_wins_and_a_relative_one_is_ignored() {
        let at = |xdg: Option<&str>, home: Option<&str>| {
            collection_file(xdg.map(Into::into), home.map(Into::into))
        };
        let expected = |path: &str| Some(PathBuf::from(path));
        assert_eq!(
            at(Some("/x"), Some("/h")),
            expected("/x/strawberry-rs/collection.db")
        );
        let default = expected("/h/.local/share/strawberry-rs/collection.db");
        assert_eq!(at(None, Some("/h")), default);
        assert_eq!(at(Some("relative"), Some("/h")), default);
        assert_eq!(at(None, None), None);
    }
}
