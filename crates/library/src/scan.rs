// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::path::{Path, PathBuf};

use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::Accessor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub path: PathBuf,
    pub artist: String,
    pub album: String,
    pub title: String,
}

const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "ogg", "opus", "wav", "aac", "m4a", "aiff", "aif", "wv", "ape",
];

pub fn scan_dir(dir: &Path) -> std::io::Result<Vec<Tag>> {
    let mut found = Vec::new();
    visit(dir, &mut found)?;
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(found)
}

fn visit(dir: &Path, found: &mut Vec<Tag>) -> std::io::Result<()> {
    let entries = fs::read_dir(dir)?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            visit(&path, found)?;
            continue;
        }
        if is_audio(&path) {
            found.push(read_tags(&path));
        }
    }
    Ok(())
}

fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(false)
}

pub fn read_tags(path: &Path) -> Tag {
    let fallback = || Tag {
        title: path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Unknown")
            .to_owned(),
        artist: String::new(),
        album: String::new(),
        path: path.to_path_buf(),
    };
    let Ok(probe) = Probe::open(path) else {
        return fallback();
    };
    let Ok(tagged) = probe.read() else {
        return fallback();
    };
    let Some(tag) = tagged.primary_tag() else {
        return fallback();
    };
    Tag {
        artist: tag
            .artist()
            .map(|value| value.to_string())
            .unwrap_or_default(),
        album: tag
            .album()
            .map(|value| value.to_string())
            .unwrap_or_default(),
        title: tag
            .title()
            .map(|value| value.to_string())
            .unwrap_or_else(|| fallback().title),
        path: path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_keeps_audio_and_skips_other_files() {
        let dir = std::env::temp_dir().join(format!("strawberry-rs-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("notes.txt"), b"no").unwrap();
        fs::write(dir.join("song.wav"), b"not-a-real-wav").unwrap();
        let tags = scan_dir(&dir).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].title, "song");
        assert!(tags[0].path.ends_with("song.wav"));
    }
}
