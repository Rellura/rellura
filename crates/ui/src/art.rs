// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Colours for the cover panel: a tile for albums without a picture, and the
//! light a picture throws on the window.

/// Red, green, and blue from 0 to 1, as sRGB.
pub type Rgb = [f32; 3];

/// The lightest background that still gives `Theme.faint` a contrast of 4.5:1.
const TINT_LUMINANCE: f32 = 0.020;

/// What to draw when an album has no picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub initials: String,
    pub light: Rgb,
    pub dark: Rgb,
}

/// The same album always gets the same tile.
#[must_use]
pub fn tile(artist: &str, album: &str) -> Tile {
    // FNV-1a. The standard hasher may change between Rust versions.
    let key = if album.is_empty() { artist } else { album };
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let hue = ((hash ^ (hash >> 32)) % 360) as f32;
    Tile {
        initials: initials(artist),
        light: from_hsl(hue, 0.30, 0.34),
        dark: from_hsl((hue + 28.0) % 360.0, 0.38, 0.13),
    }
}

/// First letters of the first two words. Articles do not count.
fn initials(name: &str) -> String {
    let words = |skip_articles: bool| {
        name.split_whitespace()
            .filter(|word| {
                let article = ["the", "die", "der", "das"]
                    .iter()
                    .any(|article| article.eq_ignore_ascii_case(word));
                !(skip_articles && article)
            })
            .filter_map(|word| word.chars().find(|letter| letter.is_alphanumeric()))
            .take(2)
            .flat_map(char::to_uppercase)
            .collect::<String>()
    };
    let short = words(true);
    if short.is_empty() {
        words(false)
    } else {
        short
    }
}

/// How much of the colour is left in the light. The rest is grey, so that a
/// signal-red cover glows instead of shouting.
const TINT_STRENGTH: f32 = 0.55;

/// The dominant colour of RGBA pixels, darkened for use behind text.
#[must_use]
pub fn tint(pixels: &[[u8; 4]]) -> Rgb {
    let mut sum = [0.0f32; 3];
    let mut weights = 0.0;
    // A few thousand samples are enough for one colour.
    for pixel in pixels.iter().step_by((pixels.len() / 4096).max(1)) {
        let rgb = [pixel[0], pixel[1], pixel[2]].map(|value| f32::from(value) / 255.0);
        let high = rgb.iter().copied().fold(0.0, f32::max);
        let low = rgb.iter().copied().fold(1.0, f32::min);
        // Colourful pixels decide, or most covers would come out grey.
        let weight = 0.02 + (high - low).powi(2);
        weights += weight;
        for (total, value) in sum.iter_mut().zip(rgb) {
            *total += value * weight;
        }
    }
    if weights == 0.0 {
        return [0.0; 3];
    }
    for_background(sum.map(|total| total / weights))
}

/// Scales a colour until text on it stays readable.
#[must_use]
pub fn for_background(color: Rgb) -> Rgb {
    let vivid = color.map(to_linear);
    let luminance = luminance(vivid);
    // Mixing with a grey of the same luminance keeps the brightness.
    let linear = vivid.map(|value| luminance + (value - luminance) * TINT_STRENGTH);
    if luminance <= f32::EPSILON {
        return [0.0; 3];
    }
    // Also lifts very dark covers, but not black ones into noise.
    let scale = (TINT_LUMINANCE / luminance).min(3.0);
    let scaled = linear.map(|value| value * scale);
    // A pure blue cannot be that bright without leaving the range. It is cut off.
    scaled.map(|value| to_srgb(value.min(1.0)))
}

fn luminance(linear: Rgb) -> f32 {
    0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

fn to_linear(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(value: f32) -> f32 {
    if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Rgb {
    let amplitude = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|offset| {
        let k = (offset + hue / 30.0) % 12.0;
        lightness - amplitude * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(one: Rgb, other: Rgb) -> f32 {
        let (one, other) = (
            luminance(one.map(to_linear)) + 0.05,
            luminance(other.map(to_linear)) + 0.05,
        );
        one.max(other) / one.min(other)
    }

    fn hex(value: u32) -> Rgb {
        [16, 8, 0].map(|shift| ((value >> shift) & 0xff) as f32 / 255.0)
    }

    /// The values of `ui/theme.slint`, read from the file so they cannot drift:
    /// designed, for a dark room, and for a bright one.
    fn theme(name: &str) -> [Rgb; 3] {
        let line = include_str!("../ui/theme.slint")
            .lines()
            .find(|line| line.contains(&format!("<color> {name}:")))
            .unwrap();
        let values: Vec<Rgb> = line
            .split('#')
            .skip(1)
            .map(|text| hex(u32::from_str_radix(&text[..6], 16).unwrap()))
            .collect();
        // One value holds for every room.
        [0, 1, 2].map(|index| *values.get(index).unwrap_or(&values[0]))
    }

    /// The same mix as `Theme.lit`.
    fn lit(name: &str, room: f32) -> Rgb {
        let [designed, dark, bright] = theme(name);
        let other = if room > 0.0 { bright } else { dark };
        [0, 1, 2].map(|i| designed[i] + (other[i] - designed[i]) * room.abs())
    }

    #[test]
    fn text_is_readable_in_every_room_on_every_surface_and_cover_light() {
        let lights: Vec<Rgb> = [
            0xffffff, 0x000000, 0xff0000, 0xffee00, 0x00ff00, 0x0000ff, 0x808080,
        ]
        .iter()
        .map(|color| {
            let [r, g, b] = hex(*color).map(|value| (value * 255.0) as u8);
            tint(&[[r, g, b, 255]; 16])
        })
        .collect();
        for step in -10..=10 {
            let room = step as f32 / 10.0;
            let surfaces = ["canvas", "surface", "raised"].map(|name| lit(name, room));
            for background in surfaces.iter().chain(&lights) {
                for text in ["ink", "soft", "faint", "accent"] {
                    let ratio = contrast(lit(text, room), *background);
                    assert!(ratio >= 4.5, "{text} at {room} on {background:?}: {ratio}");
                }
            }
        }
        assert!(contrast(theme("on-accent")[0], theme("accent")[0]) >= 4.5);
    }

    #[test]
    fn a_tile_is_stable_and_shows_initials() {
        assert_eq!(tile("The Beatles", "Let It Be").initials, "B");
        assert_eq!(tile("die toten Hosen", "").initials, "TH");
        assert_eq!(tile("The The", "").initials, "TT");
        assert_eq!(tile("(hed) p.e.", "").initials, "HP");
        assert_eq!(tile("", "").initials, "");
        assert_eq!(tile("a", "b"), tile("a", "b"));
        assert_ne!(tile("a", "b").light, tile("a", "c").light);
    }

    #[test]
    fn colourful_pixels_decide_the_light() {
        let mut pixels = vec![[200, 200, 200, 255]; 80];
        pixels.extend([[220, 20, 20, 255]; 20]);
        let [red, green, _] = tint(&pixels);
        assert!(red > green * 1.4);
        assert_eq!(tint(&[]), [0.0; 3]);
    }
}
