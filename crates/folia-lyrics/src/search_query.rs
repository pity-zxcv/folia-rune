//! `utils/lyrics/searchQuery.ts`: provider lyric-search query construction.

use crate::read_song_title;
use regex::Regex;
use std::sync::OnceLock;

const MAX_ALBUM_QUERY_LENGTH: usize = 48;

fn catalog_note_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*※.*$").unwrap())
}
fn artist_credit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\s*(歌|歌唱|アーティスト|Artist)\s*[:：]?\s*.+$").unwrap())
}

/// The title without the singer it names; cover marks stay in the query.
pub fn normalize_song_title_for_lyric_search(title: Option<&str>, artist: Option<&str>) -> String {
    let trimmed_title = title.unwrap_or("").trim();
    let trimmed_artist = artist.unwrap_or("").trim();
    if trimmed_title.is_empty() || trimmed_artist.is_empty() { return trimmed_title.to_string(); }
    read_song_title(trimmed_title, trimmed_artist).title
}

fn normalize_album_for_lyric_search(album: Option<&str>) -> Option<String> {
    let trimmed = album?.trim();
    if trimmed.is_empty() { return None; }
    if trimmed.chars().count() <= MAX_ALBUM_QUERY_LENGTH { return Some(trimmed.to_string()); }
    let compact = artist_credit_re().replace(&catalog_note_re().replace(trimmed, ""), "").trim().to_string();
    if compact.chars().count() <= MAX_ALBUM_QUERY_LENGTH { return Some(compact); }
    Some(compact.chars().take(MAX_ALBUM_QUERY_LENGTH).collect::<String>().trim().to_string())
}

pub fn build_lyric_search_query(title: Option<&str>, artist: Option<&str>, album: Option<&str>) -> String {
    [
        normalize_song_title_for_lyric_search(title, artist),
        artist.unwrap_or("").trim().to_string(),
        normalize_album_for_lyric_search(album).unwrap_or_default(),
    ].into_iter().map(|part| part.trim().to_string()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" - ")
}

pub fn build_kugou_lyric_search_query(keyword: &str) -> String {
    let trimmed = keyword.trim();
    if trimmed.is_empty() { return String::new(); }
    let structured_title = trimmed.split(" - ").next().unwrap_or("").trim();
    if structured_title.is_empty() { trimmed.to_string() } else { structured_title.to_string() }
}
