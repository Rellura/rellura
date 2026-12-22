// SPDX-License-Identifier: GPL-3.0-or-later
//! Thin M3U loader.
//!
//! `#EXTINF` splitting follows Strawberry's rule: the first `" - "` separates
//! artist and title, and any later separator stays in the title.
//! Copyright 2010 David Sansome, 2018-2026 Jonas Kvinge, and the Strawberry authors.
//! See `strawberry/src/playlistparsers/m3uparser.cpp`.

use std::path::{Component, Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub length: Duration,
    pub artist: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub location: Location,
    pub meta: Option<Meta>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    Path(PathBuf),
    Url(String),
}

/// Parses `text` as M3U.
///
/// Relative paths resolve against `playlist_dir`. A line whose name ends in
/// `.m3u` or `.m3u8` stays a path. This function does not open that file.
#[must_use]
pub fn parse_m3u(text: &str, playlist_dir: &Path) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut pending: Option<Meta> = None;
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(meta) = parse_extinf_line(line) {
                pending = Some(meta);
            }
            continue;
        }
        let location = resolve_location(playlist_dir, line);
        entries.push(Entry {
            location,
            meta: pending.take(),
        });
    }
    entries
}

pub(crate) fn parse_extinf_line(line: &str) -> Option<Meta> {
    let rest = line.strip_prefix("#EXTINF:")?;
    let (length, info) = rest.split_once(',')?;
    let seconds: u64 = length.trim().parse().ok()?;
    let info = info.trim();
    let (artist, title) = split_track_info(info);
    Some(Meta {
        length: Duration::from_secs(seconds),
        artist,
        title,
    })
}

/// First `" - "` splits artist and title. A trailing `" -"` with no title is an artist only.
fn split_track_info(info: &str) -> (Option<String>, Option<String>) {
    if let Some((artist, title)) = info.split_once(" - ") {
        return (nonempty(artist), nonempty(title));
    }
    if let Some(artist) = info.strip_suffix(" -") {
        return (nonempty(artist), None);
    }
    (None, nonempty(info))
}

fn nonempty(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub(crate) fn resolve_location(playlist_dir: &Path, location: &str) -> Location {
    if looks_like_url(location) {
        return Location::Url(location.to_owned());
    }
    let path = Path::new(location);
    if path.is_absolute() {
        Location::Path(normalize(path.to_path_buf()))
    } else {
        Location::Path(normalize(playlist_dir.join(path)))
    }
}

fn looks_like_url(location: &str) -> bool {
    let Some((scheme, rest)) = location.split_once(':') else {
        return false;
    };
    scheme.len() >= 2
        && scheme.chars().all(|c| c.is_ascii_alphabetic())
        && (rest.starts_with("//") || rest.starts_with('/'))
}

fn normalize(path: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extinf_keeps_a_separator_inside_the_title() {
        let text = "#EXTM3U\n#EXTINF:200,Artist - Song - Remastered 2011\ntrack.flac\n";
        let entries = parse_m3u(text, Path::new("/music"));
        assert_eq!(entries.len(), 1);
        let meta = entries[0].meta.as_ref().expect("extinf");
        assert_eq!(meta.artist.as_deref(), Some("Artist"));
        assert_eq!(meta.title.as_deref(), Some("Song - Remastered 2011"));
        assert_eq!(meta.length, Duration::from_secs(200));
        assert_eq!(
            entries[0].location,
            Location::Path(PathBuf::from("/music/track.flac"))
        );
    }

    #[test]
    fn comments_and_blank_lines_are_skipped() {
        let text = "# a comment\n\n#EXTM3U\ntrack.flac\n";
        let entries = parse_m3u(text, Path::new("/music"));
        assert_eq!(entries.len(), 1);
        assert!(entries[0].meta.is_none());
    }

    #[test]
    fn relative_paths_resolve_against_the_playlist_directory() {
        let entries = parse_m3u("../album/t.flac\n", Path::new("/music/lists"));
        assert_eq!(
            entries[0].location,
            Location::Path(PathBuf::from("/music/album/t.flac"))
        );
    }

    #[test]
    fn a_nested_playlist_line_is_not_expanded() {
        let text = "child.m3u\n";
        let entries = parse_m3u(text, Path::new("/music"));
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].location,
            Location::Path(PathBuf::from("/music/child.m3u"))
        );
    }

    #[test]
    fn a_remote_url_stays_a_url() {
        let entries = parse_m3u("http://example.com/stream.m3u8\n", Path::new("/music"));
        assert_eq!(
            entries[0].location,
            Location::Url("http://example.com/stream.m3u8".to_owned())
        );
    }
}
