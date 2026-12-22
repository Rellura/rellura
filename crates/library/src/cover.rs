// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds the cover of a file.

use std::fs;
use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::picture::PictureType;

/// Larger files are not covers, or not worth the memory.
const SIZE_LIMIT: u64 = 20 * 1024 * 1024;

/// Usual names of a cover next to the music, best first.
const NAMES: [&str; 4] = ["cover", "folder", "front", "album"];

/// The encoded picture for a file: from its tags, or from its folder. `None` when
/// there is none or it cannot be read, because music plays without a cover too.
#[must_use]
pub fn read_cover(file: &Path) -> Option<Vec<u8>> {
    embedded(file).or_else(|| beside(file.parent()?))
}

fn embedded(file: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(file).ok()?;
    let pictures = || tagged.tags().iter().flat_map(|tag| tag.pictures());
    pictures()
        .find(|picture| picture.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures().next())
        .map(|picture| picture.data().to_vec())
}

fn beside(folder: &Path) -> Option<Vec<u8>> {
    let rank = |path: &Path| {
        let extension = path.extension()?.to_str()?.to_lowercase();
        if !["jpg", "jpeg", "png"].contains(&extension.as_str()) {
            return None;
        }
        let stem = path.file_stem()?.to_str()?.to_lowercase();
        NAMES.iter().position(|name| *name == stem)
    };
    let best = fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter_map(|path| Some((rank(&path)?, path)))
        .min()?
        .1;
    (fs::metadata(&best).ok()?.len() <= SIZE_LIMIT)
        .then(|| fs::read(best).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_in_the_folder_is_found_by_its_usual_name() {
        let dir = std::env::temp_dir().join(format!("cover-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let song = dir.join("a.mp3");
        fs::write(&song, b"not audio").unwrap();
        assert_eq!(read_cover(&song), None);
        fs::write(dir.join("booklet.jpg"), b"booklet").unwrap();
        assert_eq!(read_cover(&song), None);
        fs::write(dir.join("Folder.JPG"), b"folder").unwrap();
        assert_eq!(read_cover(&song).as_deref(), Some(&b"folder"[..]));
        fs::write(dir.join("cover.png"), b"cover").unwrap();
        assert_eq!(read_cover(&song).as_deref(), Some(&b"cover"[..]));
        fs::remove_dir_all(&dir).unwrap();
    }
}
