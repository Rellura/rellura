// SPDX-License-Identifier: GPL-3.0-or-later
//! What a single file is, read when someone asks for it.

use std::fs;
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::probe::Probe;

use crate::error::LibraryError;

/// Unknown values are `None`, for example the bit depth of an MP3.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileDetails {
    pub format: Option<&'static str>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub size_bytes: u64,
}

/// Opens the file, so it can take a while on a slow disk. A file that is there
/// but not understood still has a size.
///
/// # Errors
/// When the file cannot be opened, with its path.
pub fn read_details(path: &Path) -> Result<FileDetails, LibraryError> {
    let size_bytes = fs::metadata(path)
        .map_err(|error| LibraryError::Io(path.to_owned(), error))?
        .len();
    let options = ParseOptions::new().read_tags(false).read_cover_art(false);
    // By content, because the ending can be wrong.
    let file = Probe::open(path)
        .and_then(|probe| probe.guess_file_type()?.options(options).read())
        .ok();
    let Some(file) = file else {
        return Ok(FileDetails {
            size_bytes,
            ..FileDetails::default()
        });
    };
    let properties = file.properties();
    Ok(FileDetails {
        format: format_name(file.file_type()),
        sample_rate_hz: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        size_bytes,
    })
}

fn format_name(kind: FileType) -> Option<&'static str> {
    Some(match kind {
        FileType::Aac => "AAC",
        FileType::Aiff => "AIFF",
        FileType::Ape => "Monkey's Audio",
        FileType::Dff | FileType::Dsf => "DSD",
        FileType::Flac => "FLAC",
        FileType::Mpeg => "MP3",
        // AAC or Apple Lossless.
        FileType::Mp4 => "MP4",
        FileType::Mpc => "Musepack",
        FileType::Opus => "Opus",
        FileType::Vorbis => "Ogg Vorbis",
        FileType::Speex => "Speex",
        FileType::Wav => "WAV",
        FileType::WavPack => "WavPack",
        // The list of lofty may grow.
        _ => return None,
    })
}
