// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds audio files and keeps the collection in step with them.
//!
//! A file whose size and modification time did not change is not opened.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};

use crate::error::LibraryError;
use crate::store::Library;

/// Endings of files that hold only sound. `mp4` and `webm` are usually films.
const AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "mp3", "mp2", "ogg", "oga", "opus", "spx", "wav", "wave", "aiff", "aif", "aifc", "aac",
    "m4a", "m4b", "wma", "mka", "ape", "wv", "tta", "mpc", "dsf", "mid", "midi",
];

/// GStreamer plays these, but `lofty` does not know them, and MIDI has no real tags. The name of the file is
/// all there is, which is no fault of the file.
const WITHOUT_READABLE_TAGS: &[&str] = &["wma", "mka", "tta", "mid", "midi"];

/// Files per transaction. Small enough that the window sees progress and a
/// cancelled scan loses little, large enough that commits do not dominate.
const BATCH: usize = 200;

/// Problems kept with their text. The rest is only counted.
const PROBLEM_LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
/// What a file says about itself. Unknown text is empty.
pub struct Tag {
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub year: Option<u32>,
    pub duration: Option<Duration>,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileStamp {
    pub modified_ns: i64,
    pub size_bytes: i64,
}

impl FileStamp {
    fn of(metadata: &Metadata) -> Self {
        let modified_ns = metadata
            .mtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(metadata.mtime_nsec());
        Self {
            modified_ns,
            size_bytes: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// A file or folder that was skipped or only partly read, and why.
pub struct ScanProblem {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanProgress {
    /// New or changed files read so far, and how many there are.
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
/// What a scan did.
pub struct ScanReport {
    /// Audio files found.
    pub found: usize,
    /// Files whose tags were read, because they are new or changed.
    pub read: usize,
    pub removed: usize,
    pub cancelled: bool,
    pub problem_count: usize,
    /// The first problems. `problem_count` counts all.
    pub problems: Vec<ScanProblem>,
}

impl ScanReport {
    fn problem(&mut self, path: &Path, message: impl ToString) {
        self.problem_count += 1;
        if self.problems.len() < PROBLEM_LIMIT {
            self.problems.push(ScanProblem {
                path: path.to_owned(),
                message: message.to_string(),
            });
        }
    }
}

/// One scan of one folder.
pub struct Scan<'a> {
    pub folder: &'a Path,
    /// Set from another thread to stop after the current file.
    pub cancel: &'a AtomicBool,
}

#[derive(Default)]
struct Walk {
    files: Vec<(String, FileStamp)>,
    /// Folders that could not be read. What they held is unknown, not gone.
    unreadable: Vec<PathBuf>,
}

impl Scan<'_> {
    /// Brings the collection up to date with the folder and remembers it.
    ///
    /// An unreadable file or subfolder is reported and skipped. Only an
    /// unreadable `folder` itself is an error, and then nothing is changed.
    pub fn run(
        &self,
        library: &mut Library,
        mut progress: impl FnMut(ScanProgress),
    ) -> Result<ScanReport, LibraryError> {
        let folder = fs::canonicalize(self.folder)
            .map_err(|e| LibraryError::Io(self.folder.to_owned(), e))?;
        let Some(folder_text) = folder.to_str() else {
            let error = std::io::Error::other("the path is not valid UTF-8");
            return Err(LibraryError::Io(folder, error));
        };
        let mut report = ScanReport::default();
        let walk = self.walk(&folder, &mut report)?;
        report.found = walk.files.len();
        library.remember_folder(folder_text)?;

        let known = library.known_files(folder_text)?;
        let changed: Vec<&(String, FileStamp)> = walk
            .files
            .iter()
            .filter(|(path, stamp)| known.get(path).copied().flatten() != Some(*stamp))
            .collect();
        let total = changed.len();
        let mut done = 0;
        progress(ScanProgress { done, total });
        for batch in changed.chunks(BATCH) {
            let mut read = Vec::with_capacity(batch.len());
            for (path, stamp) in batch {
                if self.cancelled() {
                    break;
                }
                done += 1;
                // Not stored: new permissions leave the modification time as it is,
                // so a stored stamp would keep the file from ever being read.
                if let Err(error) = fs::File::open(path) {
                    report.problem(Path::new(path), error);
                    continue;
                }
                let tag = probe(Path::new(path)).unwrap_or_else(|message| {
                    if !has_ending(Path::new(path), WITHOUT_READABLE_TAGS) {
                        report.problem(Path::new(path), message);
                    }
                    untagged(Path::new(path))
                });
                read.push((tag, *stamp));
            }
            library.store_files(&read)?;
            report.read += read.len();
            progress(ScanProgress { done, total });
            if self.cancelled() {
                break;
            }
        }
        if self.cancelled() {
            // An incomplete list of files says nothing about what is gone.
            report.cancelled = true;
            return Ok(report);
        }

        if walk.files.is_empty() && !known.is_empty() {
            // Most likely a drive that is not mounted.
            report.problem(
                &folder,
                format!("empty folder, {} known tracks kept", known.len()),
            );
            return Ok(report);
        }
        let present: HashSet<&str> = walk.files.iter().map(|(path, _)| path.as_str()).collect();
        let gone: Vec<String> = known
            .into_keys()
            .filter(|path| !present.contains(path.as_str()))
            .filter(|path| {
                !walk
                    .unreadable
                    .iter()
                    .any(|dir| Path::new(path).starts_with(dir))
            })
            .collect();
        library.remove_files(&gone)?;
        report.removed = gone.len();
        Ok(report)
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn walk(&self, root: &Path, report: &mut ScanReport) -> Result<Walk, LibraryError> {
        // Only the root is fatal, so it is opened here once before the loop.
        fs::read_dir(root).map_err(|e| LibraryError::Io(root.to_owned(), e))?;
        let mut walk = Walk::default();
        // Device and inode identify a folder, so a link back up ends the descent.
        let mut visited = HashSet::new();
        let mut pending = vec![root.to_owned()];
        while let Some(dir) = pending.pop() {
            if self.cancelled() {
                break;
            }
            let entries = fs::metadata(&dir).and_then(|metadata| {
                let is_new = visited.insert((metadata.dev(), metadata.ino()));
                is_new.then(|| fs::read_dir(&dir)).transpose()
            });
            let entries = match entries {
                Ok(Some(entries)) => entries,
                Ok(None) => continue,
                Err(error) => {
                    report.problem(&dir, error);
                    walk.unreadable.push(dir);
                    continue;
                }
            };
            for entry in entries {
                let path = match entry {
                    Ok(entry) => entry.path(),
                    Err(error) => {
                        report.problem(&dir, error);
                        walk.unreadable.push(dir.clone());
                        break;
                    }
                };
                // Follows links, unlike `DirEntry::metadata`.
                match fs::metadata(&path) {
                    Ok(metadata) if metadata.is_dir() => pending.push(path),
                    Ok(metadata) if metadata.is_file() && is_audio(&path) => match path.to_str() {
                        Some(text) => walk.files.push((text.to_owned(), FileStamp::of(&metadata))),
                        None => report.problem(&path, "the name is not valid UTF-8"),
                    },
                    Ok(_) => {}
                    // A dangling link to something else than music is not worth a report.
                    Err(error) if is_audio(&path) => report.problem(&path, error),
                    Err(_) => {}
                }
            }
        }
        walk.files
            .sort_unstable_by(|left, right| left.0.cmp(&right.0));
        Ok(walk)
    }
}

fn is_audio(path: &Path) -> bool {
    has_ending(path, AUDIO_EXTENSIONS)
}

fn has_ending(path: &Path, endings: &[&str]) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            endings
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// Tags of a file, or its name as the title when they cannot be read.
pub fn read_tags(path: &Path) -> Tag {
    probe(path).unwrap_or_else(|_| untagged(path))
}

fn untagged(path: &Path) -> Tag {
    Tag {
        path: path.to_string_lossy().into_owned(),
        title: path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
        ..Tag::default()
    }
}

/// One bad detail, such as a year with three digits, must not cost the whole tag.
fn open(path: &Path, mut options: ParseOptions) -> Result<TaggedFile, String> {
    options = options.parsing_mode(ParsingMode::Relaxed);
    Probe::open(path)
        // The content decides when the ending says nothing, as with `oga`.
        .and_then(|probe| match probe.file_type() {
            Some(_) => Ok(probe),
            None => Ok(probe.guess_file_type()?),
        })
        .and_then(|probe| probe.options(options).read())
        .map_err(|error| error.to_string())
}

/// The four digits at the start, whatever follows: `1983-5`, `1983 (2009)`.
fn leading_year(date: &str) -> Option<u32> {
    let year = date.trim_start().get(..4)?;
    // `parse` alone would accept "+198".
    let digits = year.bytes().all(|byte| byte.is_ascii_digit());
    digits.then(|| year.parse().ok())?
}

fn probe(path: &Path) -> Result<Tag, String> {
    // Some files have good tags and a broken audio header. Without the header
    // only the length and the format stay unknown.
    let file = open(path, ParseOptions::new()).or_else(|error| {
        open(path, ParseOptions::new().read_properties(false)).map_err(|_| error)
    })?;
    let properties = file.properties();
    let mut result = Tag {
        duration: Some(properties.duration()).filter(|duration| !duration.is_zero()),
        sample_rate_hz: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        ..untagged(path)
    };
    // The usual kind of tag for the format, or whatever else is in the file.
    if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
        if let Some(title) = tag.title().filter(|title| !title.trim().is_empty()) {
            result.title = title.into_owned();
        }
        // `into_owned` on the `Cow`: lofty borrows the text where it can.
        result.artist = tag.artist().unwrap_or_default().into_owned();
        result.album = tag.album().unwrap_or_default().into_owned();
        result.album_artist = tag
            .get_string(ItemKey::AlbumArtist)
            .unwrap_or_default()
            .to_owned();
        result.track_number = tag.track();
        result.disc_number = tag.disk();
        // Not `date()`: it drops the year when the rest is not a standard date.
        result.year = tag
            .get_string(ItemKey::Year)
            .or_else(|| tag.get_string(ItemKey::RecordingDate))
            .and_then(leading_year);
    }
    Ok(result)
}
