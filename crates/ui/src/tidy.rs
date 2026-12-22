// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Titles as people expect to read them. Only for the screen: files and the
//! collection keep what they have.

/// Title and artist to show. Untagged files often carry both in the title, like
/// `01|Artist - Title`.
#[must_use]
pub fn tidy<'a>(title: &'a str, artist: &'a str) -> (&'a str, &'a str) {
    let (title, artist) = (without_number(title.trim()), artist.trim());
    if !artist.is_empty() {
        return (without_artist(title, artist), artist);
    }
    match title.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => {
            (title.trim(), artist.trim())
        }
        _ => (title, artist),
    }
}

/// Drops a leading `Artist - ` when the artist is shown anyway.
fn without_artist<'a>(title: &'a str, artist: &str) -> &'a str {
    match title.split_once(" - ") {
        Some((start, rest))
            if start.trim().to_lowercase() == artist.to_lowercase() && !rest.trim().is_empty() =>
        {
            rest.trim()
        }
        _ => title,
    }
}

/// Drops a leading `01|`. Other numbers can belong to the title.
fn without_number(title: &str) -> &str {
    match title.split_once('|') {
        Some((number, rest))
            if (1..=3).contains(&number.len())
                && number.bytes().all(|byte| byte.is_ascii_digit())
                && !rest.trim().is_empty() =>
        {
            rest.trim()
        }
        _ => title,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untagged_title_is_split_into_artist_and_title() {
        assert_eq!(tidy("01|Band - Song", ""), ("Song", "Band"));
        assert_eq!(tidy(" Band - Song - Live ", ""), ("Song - Live", "Band"));
    }

    #[test]
    fn a_known_artist_and_ordinary_titles_are_left_alone() {
        assert_eq!(tidy("One - Two", "Band"), ("One - Two", "Band"));
        assert_eq!(tidy("BAND - Two", "Band"), ("Two", "Band"));
        assert_eq!(tidy("99 Songs", ""), ("99 Songs", ""));
        assert_eq!(tidy("7|", ""), ("7|", ""));
        assert_eq!(tidy("a|b", ""), ("a|b", ""));
        assert_eq!(tidy(" - Song", ""), ("- Song", ""));
        assert_eq!(tidy("", ""), ("", ""));
    }
}
