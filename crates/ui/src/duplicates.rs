// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Finds tracks that are probably the same song. Only looks, never touches a file.

use std::collections::HashMap;
use std::time::Duration;

use crate::catalog::ListedTrack;

/// Two encodings of one recording differ by a little silence at the ends. A live
/// version differs by more.
const NEARLY: Duration = Duration::from_secs(2);

/// Groups of tracks with the same title and artist and nearly the same length, as
/// places in `tracks`. The groups are in the order of the collection.
///
/// A track without an artist or a length is left out: `Track 01` is on every CD.
pub(crate) fn groups(tracks: &[ListedTrack]) -> Vec<Vec<usize>> {
    // Why a map: comparing every pair is O(n²), too slow for 50,000 tracks.
    let mut same_name: HashMap<(String, String), Vec<(Duration, usize)>> = HashMap::new();
    for (index, track) in tracks.iter().enumerate() {
        let Some(length) = track.duration else {
            continue;
        };
        if track.title.is_empty() || track.artist.is_empty() {
            continue;
        }
        let name = (track.title.to_lowercase(), track.artist.to_lowercase());
        same_name.entry(name).or_default().push((length, index));
    }
    let mut groups = Vec::new();
    for mut copies in same_name.into_values() {
        copies.sort_unstable();
        // Measured from the shortest, so many small steps do not join a long
        // version to a short one.
        for group in runs(&copies) {
            if group.len() > 1 {
                let mut group: Vec<usize> = group.iter().map(|(_, index)| *index).collect();
                group.sort_unstable();
                groups.push(group);
            }
        }
    }
    groups.sort_unstable();
    groups
}

/// Cuts tracks sorted by length into runs that are no longer than their shortest
/// one and [`NEARLY`].
fn runs(mut rest: &[(Duration, usize)]) -> Vec<&[(Duration, usize)]> {
    let mut runs = Vec::new();
    while let Some((shortest, _)) = rest.first() {
        let end = rest.partition_point(|(length, _)| *length <= *shortest + NEARLY);
        let (run, longer) = rest.split_at(end);
        runs.push(run);
        rest = longer;
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(title: &str, artist: &str, millis: u64) -> ListedTrack {
        ListedTrack {
            title: title.into(),
            artist: artist.into(),
            duration: (millis > 0).then(|| Duration::from_millis(millis)),
            ..ListedTrack::default()
        }
    }

    #[test]
    fn copies_are_found_and_a_live_version_is_not() {
        let tracks = [
            track("Blue", "Ada", 200_000),
            track("Red", "Ada", 200_000),
            track("blue", "ADA", 201_500),
            track("Blue", "Ada", 260_000),
            track("Blue", "Ben", 200_000),
        ];
        assert_eq!(groups(&tracks), [[0, 2]]);
    }

    #[test]
    fn groups_follow_the_collection_and_versions_stay_apart() {
        let tracks = [
            track("Live", "Ada", 300_000),
            track("Blue", "Ada", 100_000),
            track("Live", "Ada", 200_000),
            track("Live", "Ada", 300_100),
            track("Blue", "Ada", 100_000),
            track("Live", "Ada", 200_000),
        ];
        assert_eq!(groups(&tracks), [[0, 3], [1, 4], [2, 5]]);
    }

    #[test]
    fn small_steps_do_not_add_up() {
        let tracks = [0, 1, 2, 3, 4].map(|step| track("Blue", "Ada", 100_000 + step * 1_000));
        assert_eq!(groups(&tracks), [vec![0, 1, 2], vec![3, 4]]);
    }

    #[test]
    fn tracks_without_an_artist_or_a_length_say_too_little() {
        let tracks = [
            track("Track 01", "", 100_000),
            track("Track 01", "", 100_000),
            track("Blue", "Ada", 0),
            track("Blue", "Ada", 0),
        ];
        assert!(groups(&tracks).is_empty());
    }

    #[test]
    fn a_large_collection_is_quick() {
        let tracks: Vec<_> = (0..50_000)
            .map(|n| track(&format!("Song {}", n / 2), "Ada", 100_000))
            .collect();
        let begin = std::time::Instant::now();
        assert_eq!(groups(&tracks).len(), 25_000);
        // Far above what it takes, so a busy computer does not fail it.
        assert!(begin.elapsed() < Duration::from_secs(5));
    }
}
