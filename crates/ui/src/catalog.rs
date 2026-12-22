// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Tracks as the window lists them.

use std::time::Duration;

use player_library::{Tag, Track};

use crate::tidy::tidy;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedTrack {
    /// Row in the collection. Zero for a file that is played without one.
    pub id: i64,
    pub artist: String,
    pub album: String,
    pub title: String,
    pub path: String,
    pub duration: Option<Duration>,
}

impl From<Track> for ListedTrack {
    fn from(track: Track) -> Self {
        Self {
            id: track.id,
            path: track.track_id,
            duration: track.duration,
            ..Self::tidied(&track.title, &track.artist, &track.album)
        }
    }
}

impl From<Tag> for ListedTrack {
    fn from(tag: Tag) -> Self {
        Self {
            path: tag.path,
            duration: tag.duration,
            ..Self::tidied(&tag.title, &tag.artist, &tag.album)
        }
    }
}

impl ListedTrack {
    fn tidied(title: &str, artist: &str, album: &str) -> Self {
        let (title, artist) = tidy(title, artist);
        Self {
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.trim().to_owned(),
            ..Self::default()
        }
    }

    /// The title, or the file name for an untagged file.
    #[must_use]
    pub fn display_title(&self) -> &str {
        if self.title.is_empty() {
            self.path.rsplit('/').next().unwrap_or(&self.path)
        } else {
            &self.title
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untagged_file_shows_its_name() {
        let mut track = ListedTrack {
            path: "/music/demo 1.wav".into(),
            ..ListedTrack::default()
        };
        assert_eq!(track.display_title(), "demo 1.wav");
        track.title = "Demo".into();
        assert_eq!(track.display_title(), "Demo");
    }
}
