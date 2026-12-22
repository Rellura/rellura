// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! In-memory collection for the window.
//!
//! Filtering runs here, off the audio process. The list widget only draws the
//! rows that are on screen.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListedTrack {
    pub artist: String,
    pub album: String,
    pub title: String,
    pub path: String,
}

impl ListedTrack {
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

/// Case-insensitive match on artist, album, or title. An empty query keeps every row.
#[must_use]
pub fn matching_indices(tracks: &[ListedTrack], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| {
            needle.is_empty()
                || track.artist.to_lowercase().contains(&needle)
                || track.album.to_lowercase().contains(&needle)
                || track.title.to_lowercase().contains(&needle)
        })
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<ListedTrack> {
        vec![
            ListedTrack {
                artist: "Radiohead".into(),
                album: "OK Computer".into(),
                title: "Paranoid Android".into(),
                path: "/music/paranoid.flac".into(),
            },
            ListedTrack {
                artist: "Nils Frahm".into(),
                album: "All Melody".into(),
                title: "Sunson".into(),
                path: "/music/sunson.flac".into(),
            },
        ]
    }

    #[test]
    fn an_empty_query_keeps_the_collection() {
        let tracks = sample();
        assert_eq!(matching_indices(&tracks, "  ").len(), 2);
    }

    #[test]
    fn a_query_matches_artist_album_or_title() {
        let tracks = sample();
        assert_eq!(
            tracks[matching_indices(&tracks, "frahm")[0]].title,
            "Sunson"
        );
        assert_eq!(
            tracks[matching_indices(&tracks, "melody")[0]].artist,
            "Nils Frahm"
        );
        assert_eq!(
            tracks[matching_indices(&tracks, "android")[0]].path,
            "/music/paranoid.flac"
        );
    }
}
