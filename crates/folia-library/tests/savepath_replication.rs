//! Decisive replication of the lyric-match save's db write with the exact runtime inputs.
#![allow(clippy::unwrap_used)]

use folia_core::local_song_match_selection::{build_song_patch, CoverSelection, LyricsSelection, MatchSelectionInput, MetadataSelection, OnlineLyricsWrite};

#[test]
fn save_patch_writes_rows() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let mut library = folia_library::Library::open(&db_path).unwrap();
    library
        .conn_mut_for_tests()
        .execute(
            "INSERT INTO tracks (path, title, artist, album, duration, size, mtime) VALUES ('/x.wav', 'short', 'a', 'b', 1.0, 1, 1)",
            [],
        )
        .unwrap();
    let id: i64 = library
        .conn_mut_for_tests()
        .query_row("SELECT id FROM tracks WHERE path = '/x.wav'", [], |row| row.get(0))
        .unwrap();

    // The exact input lyric_match_save builds for: row selected, lyrics switch online,
    // fetch landed (is_pure_music false), metadata/cover switches untouched.
    let online = OnlineLyricsWrite {
        is_pure_music: false,
        song_id: "1409311773".to_owned(),
        source: "amll".to_owned(),
        provider_platform: Some("ncm".to_owned()),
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
    library.apply_match_selection_patch(id, &patch).unwrap();

    let row: (i64, Option<String>, i64, Option<String>, Option<String>, Option<String>) = library
        .conn_mut_for_tests()
        .query_row(
            "SELECT no_auto_match, lyrics_source, has_manual_lyric_selection, matched_lyrics_source, matched_lyrics_provider_platform, matched_lyrics_song_id FROM local_song_metadata WHERE track_id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        )
        .unwrap();
    println!("row after save patch: {row:?}");
    assert_eq!(row.1.as_deref(), Some("online"), "lyrics_source pinned");
    assert_eq!(row.2, 1, "manual selection recorded");
    assert_eq!(row.3.as_deref(), Some("amll"));
    assert_eq!(row.4.as_deref(), Some("ncm"));
    assert_eq!(row.5.as_deref(), Some("1409311773"));
}
