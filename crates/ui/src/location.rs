// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Where the collection lives.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use player_library::{adopt_collection, Library, LibraryError};

/// Older versions kept the collection in the folder the player was started from.
const OLD_PLACE: &str = "collection.db";

/// A file of the player below an XDG base folder, or below its usual place in `home`.
fn file_below(
    base: Option<OsString>,
    home: Option<OsString>,
    usual: &str,
    name: &str,
) -> Option<PathBuf> {
    let base = base
        .map(PathBuf::from)
        // The XDG specification says to ignore a relative path.
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| Path::new(&home).join(usual)))?;
    Some(base.join("strawberry-rs").join(name))
}

pub(crate) fn xdg_file(variable: &str, usual: &str, name: &str) -> Option<PathBuf> {
    file_below(env::var_os(variable), env::var_os("HOME"), usual, name)
}

/// Path of the collection. On first use, one from the old place is copied there.
pub fn locate_collection() -> Result<PathBuf, LibraryError> {
    let file = xdg_file("XDG_DATA_HOME", ".local/share", "collection.db").ok_or_else(|| {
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
            file_below(
                xdg.map(Into::into),
                home.map(Into::into),
                ".local/share",
                "collection.db",
            )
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
