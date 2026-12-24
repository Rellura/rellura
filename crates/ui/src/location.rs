// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Where the player keeps its files, and how files of its earlier name move there.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Error;
use std::path::{Path, PathBuf};

use player_library::{adopt_collection, Library, LibraryError};

/// Folder of the player below an XDG base folder.
const FOLDER: &str = "rellura";
/// The folder before the player was called Rellura. Its files are copied, never changed.
const OLD_FOLDER: &str = "strawberry-rs";

/// A file of the player, and where its earlier name kept the same file.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    file: PathBuf,
    old: PathBuf,
}

/// `name` below an XDG base folder, or below its usual place in `home`.
fn place(base: Option<OsString>, home: Option<OsString>, usual: &str, name: &str) -> Option<Place> {
    let base = base
        .map(PathBuf::from)
        // The XDG specification says to ignore a relative path.
        .filter(|path| path.is_absolute())
        .or_else(|| home.map(|home| Path::new(&home).join(usual)))?;
    Some(Place {
        file: base.join(FOLDER).join(name),
        old: base.join(OLD_FOLDER).join(name),
    })
}

fn xdg_place(variable: &str, usual: &str, name: &str) -> Option<Place> {
    place(env::var_os(variable), env::var_os("HOME"), usual, name)
}

/// Path of the collection. On first use, one from the earlier name is copied there.
pub fn locate_collection() -> Result<PathBuf, LibraryError> {
    let place = xdg_place("XDG_DATA_HOME", ".local/share", "collection.db").ok_or_else(|| {
        let error = Error::other("neither XDG_DATA_HOME nor HOME is set");
        LibraryError::Io(PathBuf::from("collection.db"), error)
    })?;
    if adopt_collection(&place.old, &place.file)? {
        eprintln!("copied {} to {}", place.old.display(), place.file.display());
    }
    Ok(place.file)
}

pub fn open_collection() -> Result<Library, LibraryError> {
    Library::open(&locate_collection()?)
}

/// Path of the settings. On first use, those from the earlier name are copied there.
pub(crate) fn locate_settings() -> Option<PathBuf> {
    let place = xdg_place("XDG_CONFIG_HOME", ".config", "settings.json")?;
    match adopt_settings(&place) {
        Ok(true) => eprintln!("copied {} to {}", place.old.display(), place.file.display()),
        Ok(false) => {}
        // The player should start anyway, with the defaults.
        Err(error) => eprintln!("cannot copy {}: {error}", place.old.display()),
    }
    Some(place.file)
}

/// Returns whether a copy was made. Existing settings always win.
fn adopt_settings(place: &Place) -> std::io::Result<bool> {
    if place.file.exists() || !place.old.is_file() {
        return Ok(false);
    }
    if let Some(folder) = place.file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Renamed when complete, so a crash never leaves half a file.
    let partial = place
        .file
        .with_extension(format!("partial-{}", std::process::id()));
    fs::copy(&place.old, &partial)?;
    fs::rename(partial, &place.file)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_wins_and_a_relative_one_is_ignored() {
        let at = |xdg: Option<&str>, home: Option<&str>| {
            place(
                xdg.map(Into::into),
                home.map(Into::into),
                ".local/share",
                "collection.db",
            )
        };
        let expected = |base: &str| {
            Some(Place {
                file: Path::new(base).join("rellura/collection.db"),
                old: Path::new(base).join("strawberry-rs/collection.db"),
            })
        };
        assert_eq!(at(Some("/x"), Some("/h")), expected("/x"));
        assert_eq!(at(None, Some("/h")), expected("/h/.local/share"));
        assert_eq!(
            at(Some("relative"), Some("/h")),
            expected("/h/.local/share")
        );
        assert_eq!(at(None, None), None);
    }

    #[test]
    fn settings_move_once_and_the_original_stays() {
        let dir = env::temp_dir().join(format!("adopt-settings-{}", std::process::id()));
        let place = place(Some(dir.clone().into()), None, "", "settings.json").unwrap();
        assert!(!adopt_settings(&place).unwrap(), "nothing to copy");

        fs::create_dir_all(place.old.parent().unwrap()).unwrap();
        fs::write(&place.old, "old").unwrap();
        assert!(adopt_settings(&place).unwrap());
        assert_eq!(fs::read_to_string(&place.file).unwrap(), "old");
        assert_eq!(fs::read_to_string(&place.old).unwrap(), "old");

        fs::write(&place.file, "new").unwrap();
        assert!(!adopt_settings(&place).unwrap(), "only once");
        assert_eq!(fs::read_to_string(&place.file).unwrap(), "new");
        fs::remove_dir_all(&dir).unwrap();
    }
}
