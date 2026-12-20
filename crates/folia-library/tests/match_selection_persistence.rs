//! Integration: the lyric-match columns migrate into an existing pre-match database, and a
//! typed MatchSelectionPatch round-trips through apply_match_selection_patch exactly with
//! upstream's clear/set/untouched semantics.
#![allow(clippy::unwrap_used)]

use folia_core::local_song_match_selection::{MatchSelectionPatch, PatchField};
use folia_library::Library;

fn open_with_track(dir: &tempfile::TempDir) -> (Library, i64) {
    let db = dir.path().join("library.db");
    let mut library = Library::open(&db).unwrap();
    library
        .conn_mut_for_tests()
        .execute(
            "INSERT INTO tracks (path, title, artist, album, duration, size, mtime) VALUES ('/x.mp3', 'T', 'A', 'B', 1.0, 1, 1)",
            [],
        )
        .unwrap();
    let id: i64 = library
        .conn_mut_for_tests()
        .query_row("SELECT id FROM tracks WHERE path = '/x.mp3'", [], |row| row.get(0))
        .unwrap();
    (library, id)
}

#[test]
fn patch_roundtrip_and_clear_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let (mut library, id) = open_with_track(&dir);
    // The metadata row is lazy (upstream's record always exists; here the scan's backfill
    // or the first write materializes it) — materialize it, then baseline: nothing set.
    library.set_pure_music_mark(id, false).unwrap();
    let meta = library.song_metadata(id).unwrap().unwrap();
    assert!(meta.lyrics_source.is_none());
    assert!(!meta.has_manual_lyric_selection);
    assert!(!meta.marked_pure_music);

    // The pure-music mark patch: pins online, clears the matched provenance.
    let mut patch = MatchSelectionPatch { lyric_search_misses_cleared: true, ..MatchSelectionPatch::default() };
    patch.marked_pure_music = PatchField::Set(true);
    patch.matched_is_pure_music = PatchField::Set(true);
    patch.lyrics_source = PatchField::Set("online".to_owned());
    patch.has_manual_lyric_selection = PatchField::Set(true);
    patch.matched_lyrics_source = PatchField::Clear;
    library.apply_match_selection_patch(id, &patch).unwrap();
    let meta = library.song_metadata(id).unwrap().unwrap();
    assert!(meta.marked_pure_music);
    assert!(meta.matched_is_pure_music);
    assert_eq!(meta.lyrics_source.as_deref(), Some("online"));
    assert!(meta.has_manual_lyric_selection);
    assert!(meta.matched_lyrics_source.is_none());

    // Unmark: cleared fields go back to automatic — NULL lyrics_source, manual flag false.
    let mut unpatch = MatchSelectionPatch { lyric_search_misses_cleared: true, ..MatchSelectionPatch::default() };
    unpatch.marked_pure_music = PatchField::Clear;
    unpatch.lyrics_source = PatchField::Clear;
    unpatch.has_manual_lyric_selection = PatchField::Set(false);
    library.apply_match_selection_patch(id, &unpatch).unwrap();
    let meta = library.song_metadata(id).unwrap().unwrap();
    assert!(!meta.marked_pure_music);
    assert!(meta.lyrics_source.is_none());
    assert!(!meta.has_manual_lyric_selection);
    // Untouched fields survive: matched_is_pure_music was never in the unpatch.
    assert!(meta.matched_is_pure_music);
}

#[test]
fn search_misses_write_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let (mut library, id) = open_with_track(&dir);
    library.write_lyric_search_misses(id, Some(r#"{"inputs":"i","count":1}"#)).unwrap();
    assert_eq!(
        library.song_metadata(id).unwrap().unwrap().lyric_search_misses_json.as_deref(),
        Some(r#"{"inputs":"i","count":1}"#)
    );
    // Every match-selection patch clears the misses, upstream verbatim.
    let patch = MatchSelectionPatch { lyric_search_misses_cleared: true, ..MatchSelectionPatch::default() };
    library.apply_match_selection_patch(id, &patch).unwrap();
    assert!(library.song_metadata(id).unwrap().unwrap().lyric_search_misses_json.is_none());
    // And the explicit forget path clears too.
    library.write_lyric_search_misses(id, Some(r#"{"inputs":"i","count":2}"#)).unwrap();
    library.write_lyric_search_misses(id, None).unwrap();
    assert!(library.song_metadata(id).unwrap().unwrap().lyric_search_misses_json.is_none());
}

#[test]
fn migration_adds_columns_to_a_pre_match_database() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("old.db");
    // Build the pre-migration shape by hand: metadata table without the lyric columns.
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE local_song_metadata (
                track_id INTEGER PRIMARY KEY,
                imported_title TEXT NOT NULL,
                imported_artist TEXT,
                imported_album TEXT,
                online_json TEXT,
                title_origin TEXT NOT NULL DEFAULT 'import',
                no_auto_match INTEGER NOT NULL DEFAULT 0,
                marked_pure_music INTEGER NOT NULL DEFAULT 0,
                use_online_cover INTEGER
            );",
        )
        .unwrap();
    }
    // Opening through the library schema must add the columns without dropping rows.
    let library = Library::open(&db).unwrap();
    let count: i64 = library
        .conn_ref_for_tests()
        .query_row("SELECT COUNT(*) FROM pragma_table_info('local_song_metadata') WHERE name = 'lyrics_source'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let count2: i64 = library
        .conn_ref_for_tests()
        .query_row("SELECT COUNT(*) FROM pragma_table_info('local_song_metadata') WHERE name = 'lyric_search_misses_json'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count2, 1);
}
