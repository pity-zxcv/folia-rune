// Catalog lookup scoring and the last-resort metadata-only track.

use crate::shazam::Song;
use folia_core::Track;
use icu_normalizer::DecomposingNormalizerBorrowed;

/// Fold case and accents for tolerant catalog comparisons.
pub fn folded(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&lower)
        .chars()
        .filter(|character| {
            let code = *character as u32;
            !matches!(code, 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x20d0..=0x20ff | 0xfe20..=0xfe2f)
        })
        .map(|character| if character == 'ı' { 'i' } else { character })
        .collect()
}

pub fn first_artist(artist: &str) -> String {
    let mut parts: Vec<&str> = vec![artist];
    for separator in [", ", " feat. ", " feat ", " ft. ", " ft ", " featuring ", " & ", "; "] {
        let mut next = Vec::new();
        for part in parts {
            next.extend(part.split(separator));
        }
        parts = next;
    }
    parts.into_iter().map(str::trim).find(|part| !part.is_empty()).unwrap_or(artist).to_owned()
}

/// Remove edition/version decoration that catalog titles usually do not carry.
fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for character in title.chars() {
        match character {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(character),
            _ => {}
        }
    }
    let out = if out.trim().is_empty() { title.to_owned() } else { out };
    out.split(" - ").next().unwrap_or(&out).trim().to_owned()
}

pub fn search_query(song: &Song) -> String {
    let artist = first_artist(&song.artist);
    if artist.is_empty() { clean_title(&song.title) } else { format!("{artist} {}", clean_title(&song.title)) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    Exact,
    Loose,
    None,
}

fn comparable(text: &str) -> String {
    folded(text).chars().filter(|character| character.is_alphanumeric()).collect()
}

fn title_match(expected: &str, got: &str) -> bool {
    let expected = comparable(&clean_title(expected));
    let got = comparable(&clean_title(got));
    !expected.is_empty() && !got.is_empty() && (expected == got || expected.contains(&got) || got.contains(&expected))
}

fn artist_match(expected: &str, got: Option<&str>) -> bool {
    if expected.trim().is_empty() {
        return true;
    }
    let Some(got) = got else { return false };
    let expected = comparable(&first_artist(expected));
    got.split([',', ';', '&']).map(str::trim).chain([got]).map(comparable).any(|artist| {
        !artist.is_empty() && (artist == expected || artist.contains(&expected) || expected.contains(&artist))
    })
}

pub fn select_match(song: &Song, tracks: &[Track]) -> (Match, Option<Track>) {
    let mut loose = None;
    for track in tracks {
        let title = title_match(&song.title, &track.title);
        let artist = artist_match(&song.artist, track.artist.as_deref());
        if title && artist {
            return (Match::Exact, Some(track.clone()));
        }
        if loose.is_none() && (title || artist) {
            loose = Some(track.clone());
        }
    }
    if let Some(track) = loose { (Match::Loose, Some(track)) } else { (Match::None, None) }
}

fn fnv1a(text: &str) -> u64 {
    text.bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Metadata-only fallback. It is not directly playable; the UI uses it to show the recognition and
/// explains that no catalog source was found. Its negative id is stable and cannot collide locally.
pub fn fallback_track(song: &Song) -> Track {
    let key = format!("{}|{}", song.title, song.artist);
    Track {
        id: -((fnv1a(&key) >> 1) as i64) - 1,
        path: format!("recognized:{}", fnv1a(&key)).into(),
        title: song.title.clone(),
        artist: (!song.artist.is_empty()).then(|| song.artist.clone()),
        album: song.album.clone(),
        duration: 0.0,
        cover_url: song.cover_url.clone(),
        ..Track::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song() -> Song {
        Song {
            title: "Never Gonna Give You Up (Remastered)".into(),
            artist: "Rick Astley, Someone".into(),
            album: None,
            year: None,
            genre: None,
            isrc: None,
            cover_url: None,
        }
    }

    #[test]
    fn query_uses_first_artist_and_clean_title() {
        assert_eq!(search_query(&song()), "Rick Astley Never Gonna Give You Up");
    }

    #[test]
    fn exact_catalog_match_wins() {
        let track =
            Track { title: "Never Gonna Give You Up".into(), artist: Some("Rick Astley".into()), ..Track::default() };
        assert_eq!(select_match(&song(), &[track.clone()]), (Match::Exact, Some(track)));
    }

    #[test]
    fn fallback_id_is_stable_and_negative() {
        let first = fallback_track(&song());
        assert_eq!(first, fallback_track(&song()));
        assert!(first.id < 0);
    }
}
