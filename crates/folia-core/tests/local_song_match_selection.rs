//! Fixtures for the localSongMatchSelectionService decision port. Upstream ships no vitest
//! for this service; the scenarios replicate the call sites' expectations in
//! LocalSongLyricMatch.tsx and the service's own contract comments.
#![allow(clippy::unwrap_used)]

use folia_core::local_song_match_selection::{
    CoverSelection, LyricsSelection, MatchCandidate, MatchSelectionInput, MatchSwitches, MetadataSelection, PatchField,
    apply_outcome_flags, build_song_patch, resolve_lyric_match_metadata_selection, resolve_match_switch_selection,
};

#[test]
fn untouched_switches_keep_everything_and_do_not_hand_on_the_candidate() {
    let candidate = MatchCandidate { source: "netease", cover_url: Some("https://img/c.jpg") };
    let resolution = resolve_match_switch_selection(&candidate, MatchSwitches::default());
    assert_eq!(resolution.metadata, MetadataSelection::Keep);
    assert_eq!(resolution.cover, CoverSelection::Keep);
    assert!(!resolution.hand_on_candidate);
}

#[test]
fn cover_switch_on_without_a_candidate_cover_keeps_the_cover() {
    // upstream: "a cover switch on for a candidate without a cover leaves the cover as it is"
    let candidate = MatchCandidate { source: "netease", cover_url: None };
    let resolution = resolve_match_switch_selection(
        &candidate,
        MatchSwitches { use_online_metadata: None, use_online_cover: Some(true) },
    );
    assert_eq!(resolution.cover, CoverSelection::Keep);
    assert!(!resolution.hand_on_candidate);
}

#[test]
fn metadata_off_means_imported_and_hands_the_candidate_on() {
    let candidate = MatchCandidate { source: "netease", cover_url: Some("https://img/c.jpg") };
    let resolution = resolve_match_switch_selection(
        &candidate,
        MatchSwitches { use_online_metadata: Some(false), use_online_cover: None },
    );
    assert_eq!(resolution.metadata, MetadataSelection::Imported);
    assert!(resolution.hand_on_candidate);
}

#[test]
fn amll_never_writes_metadata_or_cover_regardless_of_switches() {
    let candidate = MatchCandidate { source: "amll", cover_url: Some("https://img/c.jpg") };
    let resolution = resolve_lyric_match_metadata_selection(
        "amll",
        &candidate,
        MatchSwitches { use_online_metadata: Some(true), use_online_cover: Some(true) },
    );
    assert!(!resolution.hand_on_candidate);
    assert_eq!(resolution.metadata, MetadataSelection::Keep);
    assert_eq!(resolution.cover, CoverSelection::Keep);
    // A platform source with the same switches resolves normally.
    let normal = resolve_lyric_match_metadata_selection(
        "netease",
        &candidate,
        MatchSwitches { use_online_metadata: Some(true), use_online_cover: Some(true) },
    );
    assert_eq!(normal.metadata, MetadataSelection::Online);
    assert_eq!(normal.cover, CoverSelection::Online);
}

#[test]
fn every_patch_clears_the_search_misses() {
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Keep,
        cover: CoverSelection::Keep,
        lyrics: LyricsSelection::Keep,
        candidate_cover_url: None,
        online_lyrics: None,
        set_no_auto_match: None,
        set_pure_music_mark: None,
    };
    assert!(build_song_patch(&input).lyric_search_misses_cleared);
}

#[test]
fn online_lyrics_write_pins_source_and_unmarks_pure_music() {
    let online = folia_core::local_song_match_selection::OnlineLyricsWrite {
        is_pure_music: false,
        song_id: "42".into(),
        source: "netease".into(),
        provider_platform: None,
    };
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Keep,
        cover: CoverSelection::Keep,
        lyrics: LyricsSelection::Online,
        candidate_cover_url: None,
        online_lyrics: Some(&online),
        set_no_auto_match: None,
        set_pure_music_mark: None,
    };
    let patch = build_song_patch(&input);
    assert!(patch.write_matched_lyrics);
    assert_eq!(patch.lyrics_source, PatchField::Set("online".to_owned()));
    assert_eq!(patch.has_manual_lyric_selection, PatchField::Set(true));
    assert_eq!(patch.marked_pure_music, PatchField::Clear);
    assert_eq!(patch.matched_lyrics_song_id, PatchField::Set("42".to_owned()));
    assert_eq!(patch.matched_lyrics_provider_platform, PatchField::Clear);
}

#[test]
fn pure_music_mark_reuses_the_online_verdict_machinery() {
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Keep,
        cover: CoverSelection::Keep,
        lyrics: LyricsSelection::Keep,
        candidate_cover_url: None,
        online_lyrics: None,
        set_no_auto_match: None,
        set_pure_music_mark: Some(true),
    };
    let patch = build_song_patch(&input);
    assert_eq!(patch.marked_pure_music, PatchField::Set(true));
    assert_eq!(patch.matched_is_pure_music, PatchField::Set(true));
    assert!(patch.matched_lyrics_cleared);
    assert!(!patch.write_matched_lyrics);
    assert_eq!(patch.lyrics_source, PatchField::Set("online".to_owned()));
    assert_eq!(patch.has_manual_lyric_selection, PatchField::Set(true));
    // The mark takes precedence over a lyrics selection made in the same save.
    let both = MatchSelectionInput { set_pure_music_mark: Some(true), lyrics: LyricsSelection::Local, ..input };
    let patch2 = build_song_patch(&both);
    assert_eq!(patch2.lyrics_source, PatchField::Set("online".to_owned()));
}

#[test]
fn unmarking_returns_to_automatic() {
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Keep,
        cover: CoverSelection::Keep,
        lyrics: LyricsSelection::Keep,
        candidate_cover_url: None,
        online_lyrics: None,
        set_no_auto_match: None,
        set_pure_music_mark: Some(false),
    };
    let patch = build_song_patch(&input);
    assert_eq!(patch.marked_pure_music, PatchField::Clear);
    assert_eq!(patch.matched_is_pure_music, PatchField::Clear);
    assert_eq!(patch.lyrics_source, PatchField::Clear);
    assert_eq!(patch.has_manual_lyric_selection, PatchField::Set(false));
}

#[test]
fn cover_online_with_imported_metadata_still_stores_the_match_for_the_cover() {
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Imported,
        cover: CoverSelection::Online,
        lyrics: LyricsSelection::Keep,
        candidate_cover_url: Some("https://img/c.jpg"),
        online_lyrics: None,
        set_no_auto_match: None,
        set_pure_music_mark: None,
    };
    let patch = build_song_patch(&input);
    assert!(patch.write_online_metadata_for_cover);
    assert_eq!(patch.use_online_cover, PatchField::Set(true));
    // Without a cover url the switch falls off entirely.
    let bare = MatchSelectionInput { candidate_cover_url: None, ..input };
    let patch2 = build_song_patch(&bare);
    assert!(!patch2.write_online_metadata_for_cover);
    assert_eq!(patch2.use_online_cover, PatchField::Set(false));
}

#[test]
fn automatic_lyrics_selection_clears_the_manual_pin() {
    let input = MatchSelectionInput {
        metadata: MetadataSelection::Keep,
        cover: CoverSelection::Keep,
        lyrics: LyricsSelection::Automatic,
        candidate_cover_url: None,
        online_lyrics: None,
        set_no_auto_match: None,
        set_pure_music_mark: None,
    };
    let patch = build_song_patch(&input);
    assert_eq!(patch.lyrics_source, PatchField::Clear);
    assert_eq!(patch.has_manual_lyric_selection, PatchField::Set(false));
}

#[test]
fn outcome_flags_follow_upstream_arithmetic() {
    let flags = apply_outcome_flags(CoverSelection::Online, Some("c"), LyricsSelection::Online, false, true, false);
    assert!(flags.cover_attempted);
    assert!(flags.lyrics_applied); // pure music marked counts as applied
    let partial = apply_outcome_flags(CoverSelection::Keep, None, LyricsSelection::Online, false, false, true);
    assert!(partial.partial_lyrics_failure);
    assert!(!partial.lyrics_applied);
}
