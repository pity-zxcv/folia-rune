//! Fixtures for the localSongMatch.ts save-decision port.
#![allow(clippy::unwrap_used)]

use folia_core::local_song_match_selection::{
    CoverSelection, LyricsSelection, MetadataSelection, NO_MATCH_SELECTION, local_song_match_failure_key, lyric_outcome,
    replaces_protected_entity,
};

#[test]
fn protected_origins_are_manual_and_split_only() {
    assert!(replaces_protected_entity(true, Some("manual")));
    assert!(replaces_protected_entity(true, Some("split")));
    assert!(!replaces_protected_entity(true, Some("import")));
    assert!(!replaces_protected_entity(true, Some("auto-match")));
    assert!(!replaces_protected_entity(true, None));
    // No candidate value: nothing is replaced regardless of origin.
    assert!(!replaces_protected_entity(false, Some("manual")));
}

#[test]
fn lyric_outcome_follows_the_save_paths_decisions() {
    // A healthy online lyric: nothing failed, the write goes with the save.
    let ok = lyric_outcome(true, true, false, true, true);
    assert!(!ok.lyrics_failed && !ok.picked_pure_music && ok.write_online_lyrics);
    // A pure-music result with no lyric lines: stored as the instrumental mark, no write.
    let pure = lyric_outcome(true, true, true, false, false);
    assert!(pure.picked_pure_music && !pure.lyrics_failed && !pure.write_online_lyrics);
    // A fetch that answered but with nothing renderable: failed, rest still stored.
    let empty = lyric_outcome(true, true, false, false, false);
    assert!(empty.lyrics_failed && !empty.picked_pure_music);
    // A throw: failed the same way.
    assert!(lyric_outcome(true, false, false, false, false).lyrics_failed);
    // The lyrics switch not on online: no lyric decision at all.
    let off = lyric_outcome(false, false, false, false, false);
    assert!(!off.lyrics_failed && !off.picked_pure_music && !off.write_online_lyrics);
}

#[test]
fn no_match_selection_is_imported_embedded_automatic_with_no_auto_match() {
    let (metadata, cover, lyrics, no_auto) = NO_MATCH_SELECTION;
    assert_eq!(metadata, MetadataSelection::Imported);
    assert_eq!(cover, CoverSelection::Embedded);
    assert_eq!(lyrics, LyricsSelection::Automatic);
    assert!(no_auto);
}

#[test]
fn failure_key_priority_is_lyrics_then_cover() {
    assert_eq!(local_song_match_failure_key(true, true, false), Some("localMusic.lyricsNotAppliedOtherSaved"));
    assert_eq!(local_song_match_failure_key(false, true, false), Some("localMusic.coverCacheFailed"));
    assert_eq!(local_song_match_failure_key(false, true, true), None);
    assert_eq!(local_song_match_failure_key(false, false, false), None);
}
