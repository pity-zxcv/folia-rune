//! Collection filtering: Electron `collectionQuery.ts` ported token-for-token.
//!
//! ## Electron truth (src/library/core/collection/collectionQuery.ts, full read)
//!
//! The search text of one track is, exactly:
//!   titleText = [name, aliases joined ' ', translatedNames joined ' '].filter(Boolean).join(' ')
//!   then [titleText, artists joined ', ', album name, artists joined ' ']
//!     .filter(non-null).join(' ').toLowerCase()
//! Note artists appear TWICE — comma-joined and space-joined — a deliberate
//! quirk of the upstream implementation (the comment says the text must be
//! character-equivalent to GridView's original inline version; the unit test
//! there diff-tests against a verbatim copy).
//!
//! Query normalization: trim + lowercase. `matchTrackIndexes` returns null
//! for an empty query — "no filter" is distinguished from "filtered to
//! nothing" (an empty array), because the grid uses null to skip filtering.

use crate::collection::CollectionTrack;

/// Electron `normalizeTrackQuery`.
pub fn normalize_query(query: &str) -> String {
    query.trim().to_lowercase()
}

/// Electron `getTrackSearchText` — the exact join order and duplication.
/// Empty alias/translated-name arrays contribute nothing, exactly like
/// Electron's `.filter(Boolean)` dropping undefined.
pub fn track_search_text(track: &CollectionTrack) -> String {
    let aliases = if track.aliases.is_empty() { None } else { Some(track.aliases.join(" ")) };
    let translated = if track.translated_names.is_empty() { None } else { Some(track.translated_names.join(" ")) };
    let title_text = [
        Some(track.title.clone()),
        aliases,
        translated,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let artist = track.artist.as_deref();
    [
        if title_text.is_empty() { None } else { Some(title_text.as_str()) },
        // artists joined ', ' — a single artist is the same both ways.
        artist,
        track.album.as_deref(),
        // artists joined ' ' — the deliberate duplicate.
        artist,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_lowercase()
}

/// Electron `matchTrackIndexes`: indices of tracks whose search text
/// contains the normalized query, in original order. `None` means "no
/// filter active" — distinct from `Some(vec![])`, "filtered to nothing".
pub fn match_track_indexes(tracks: &[CollectionTrack], query: &str) -> Option<Vec<usize>> {
    let needle = normalize_query(query);
    if needle.is_empty() {
        return None;
    }
    let matches = tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track_search_text(track).contains(&needle))
        .map(|(index, _)| index)
        .collect();
    Some(matches)
}
