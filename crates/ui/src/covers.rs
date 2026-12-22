// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Loads covers on their own thread, so a slow disk never holds up the window.

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};

use image::{ImageReader, Limits};
use player_library::read_cover;
use slint::{Rgba8Pixel, SharedPixelBuffer};

use crate::art::{tint, Rgb};

/// Longest edge kept. More than the panel shows costs memory for nothing.
const EDGE: u32 = 1000;
/// Covers kept for skipping back and forth: at most 4 MB each.
const CACHE: usize = 12;
/// A small file can claim to be a huge picture.
const PIXELS_PER_EDGE: u32 = 10_000;
const MEMORY: u64 = 256 * 1024 * 1024;

/// A decoded cover. Cloning shares the pixels.
#[derive(Clone)]
pub struct LoadedCover {
    pub pixels: SharedPixelBuffer<Rgba8Pixel>,
    /// The light it throws on the window.
    pub light: Rgb,
}

/// Reads and decodes the cover of a music file. `None` when it has no usable one.
#[must_use]
pub fn load(file: &Path) -> Option<LoadedCover> {
    decode(&read_cover(file)?)
}

fn decode(data: &[u8]) -> Option<LoadedCover> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(PIXELS_PER_EDGE);
    limits.max_image_height = Some(PIXELS_PER_EDGE);
    limits.max_alloc = Some(MEMORY);
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > EDGE {
        picture = picture.thumbnail(EDGE, EDGE);
    }
    let picture = picture.into_rgba8();
    let (width, height) = picture.dimensions();
    let light = tint(picture.as_raw().as_chunks::<4>().0);
    Some(LoadedCover {
        pixels: SharedPixelBuffer::clone_from_slice(picture.as_raw(), width, height),
        light,
    })
}

/// Loads the cover of the latest request. Older ones are skipped, and the
/// receiver has to compare `request` with what it wants by then.
pub struct CoverLoader {
    requests: Sender<(u64, String)>,
}

impl CoverLoader {
    /// `deliver` runs on the loading thread.
    pub fn new(deliver: impl Fn(u64, Option<LoadedCover>) + Send + 'static) -> Self {
        let (requests, inbox) = channel();
        // Ends when the loader is dropped. Not joined: it may be waiting for a disk.
        std::thread::spawn(move || serve(&inbox, deliver));
        Self { requests }
    }

    pub fn request(&self, request: u64, file: &str) {
        // Fails only when the thread is gone, and then the drawn tile stays.
        let _ = self.requests.send((request, file.to_owned()));
    }
}

fn serve(inbox: &Receiver<(u64, String)>, deliver: impl Fn(u64, Option<LoadedCover>)) {
    let mut cache: VecDeque<(String, Option<LoadedCover>)> = VecDeque::new();
    while let Ok(mut wanted) = inbox.recv() {
        while let Ok(newer) = inbox.try_recv() {
            wanted = newer;
        }
        let (request, file) = wanted;
        let known = cache.iter().position(|(path, _)| *path == file);
        let cover = match known.and_then(|index| cache.remove(index)) {
            Some((_, cover)) => cover,
            None => load(Path::new(&file)),
        };
        cache.push_front((file, cover.clone()));
        cache.truncate(CACHE);
        deliver(request, cover);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut Cursor::new(&mut data), image::ImageFormat::Png)
            .unwrap();
        data
    }

    #[test]
    fn large_covers_are_reduced_and_small_ones_kept() {
        let large = decode(&png(1600, 800)).unwrap();
        assert_eq!((large.pixels.width(), large.pixels.height()), (1000, 500));
        let small = decode(&png(64, 64)).unwrap();
        assert_eq!(small.pixels.width(), 64);
        assert!(small.light[0] > small.light[1]);
    }

    #[test]
    fn damaged_and_oversized_pictures_are_no_cover() {
        assert!(decode(b"not a picture").is_none());
        assert!(decode(&png(PIXELS_PER_EDGE + 1, 1)).is_none());
        let mut cut = png(64, 64);
        cut.truncate(40);
        assert!(decode(&cut).is_none());
    }

    #[test]
    fn only_the_latest_of_many_requests_is_sure_to_arrive() {
        let (sender, results) = channel();
        let loader = CoverLoader::new(move |request, cover| {
            let _ = sender.send((request, cover.is_none()));
        });
        for request in 1..=10 {
            loader.request(request, "/nowhere/song.mp3");
        }
        drop(loader);
        let arrived: Vec<_> = results.iter().collect();
        assert_eq!(arrived.last(), Some(&(10, true)));
        assert!(arrived.is_sorted());
    }
}
