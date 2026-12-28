// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Choices of the user, in `$XDG_CONFIG_HOME/rellura/settings.json`.

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

const FOLLOW_ROOM: &str = "contrast_follows_room_light";
const SHOW_PATHS: &str = "list_shows_paths";

#[derive(Debug)]
pub struct Settings {
    file: Option<PathBuf>,
    /// Everything in the file, so entries of a newer version survive.
    values: Map<String, Value>,
}

impl Settings {
    /// Reads the settings. A missing file means the defaults. A damaged one does
    /// too, and is reported, because the player should start anyway.
    #[must_use]
    pub fn load() -> Self {
        Self::from_file(crate::location::locate_settings())
    }

    fn from_file(file: Option<PathBuf>) -> Self {
        let values = match file.as_deref().map(read) {
            Some(Ok(values)) => values,
            Some(Err(error)) if error.kind() != ErrorKind::NotFound => {
                eprintln!("settings are not readable, using the defaults: {error}");
                Map::new()
            }
            _ => Map::new(),
        };
        Self { file, values }
    }

    /// Whether the contrast follows the light in the room. On by default.
    #[must_use]
    pub fn follows_room(&self) -> bool {
        self.choice(FOLLOW_ROOM, true)
    }

    /// Changes the choice and saves it.
    pub fn set_follows_room(&mut self, on: bool) -> std::io::Result<()> {
        self.choose(FOLLOW_ROOM, on)
    }

    /// Whether the list names the file of every track. Off by default.
    #[must_use]
    pub fn shows_paths(&self) -> bool {
        self.choice(SHOW_PATHS, false)
    }

    /// Changes the choice and saves it.
    pub fn set_shows_paths(&mut self, on: bool) -> std::io::Result<()> {
        self.choose(SHOW_PATHS, on)
    }

    fn choice(&self, name: &str, default: bool) -> bool {
        self.values
            .get(name)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    fn choose(&mut self, name: &str, on: bool) -> std::io::Result<()> {
        self.values.insert(name.to_owned(), on.into());
        self.save()
    }

    fn save(&self) -> std::io::Result<()> {
        let file = self
            .file
            .as_deref()
            .ok_or_else(|| Error::other("neither XDG_CONFIG_HOME nor HOME is set"))?;
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // Renamed when complete, so a crash never leaves half a file.
        let partial = file.with_extension(format!("partial-{}", std::process::id()));
        fs::write(&partial, serde_json::to_string_pretty(&self.values)? + "\n")?;
        fs::rename(partial, file)
    }
}

fn read(file: &Path) -> std::io::Result<Map<String, Value>> {
    Ok(serde_json::from_str(&fs::read_to_string(file)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_kept_and_unknown_entries_survive() {
        let dir = std::env::temp_dir().join(format!("settings-{}", std::process::id()));
        let file = dir.join("sub/settings.json");
        let mut settings = Settings::from_file(Some(file.clone()));
        assert!(settings.follows_room());
        settings.set_follows_room(false).unwrap();
        assert!(!settings.shows_paths());
        settings.set_shows_paths(true).unwrap();
        let again = Settings::from_file(Some(file.clone()));
        assert!(!again.follows_room() && again.shows_paths());

        fs::write(&file, "{\"from_the_future\": 7}").unwrap();
        let mut settings = Settings::from_file(Some(file.clone()));
        settings.set_follows_room(false).unwrap();
        assert!(fs::read_to_string(&file)
            .unwrap()
            .contains("from_the_future"));

        fs::write(&file, "not json").unwrap();
        assert!(Settings::from_file(Some(file)).follows_room());
        fs::remove_dir_all(&dir).unwrap();
    }
}
