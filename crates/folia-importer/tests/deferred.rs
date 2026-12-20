#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::fs;
use std::path::Path;

use folia_importer::report::ImportStatus;
use folia_importer::sessions::MemorySessionSink;
use folia_importer::{
    apply_deferred_import, apply_import, pending_import_summary, read_profile, ApplyMode, ImportOptions, MARKER_FILE,
};
use folia_library::Library;
use folia_store::{LyricOffsets, RecentPlays, ScratchpadEntries};
use serde_json::{json, Value};
use support::{write_indexeddb, write_local_storage_values, IdbDbFixture, IdbKeySpec, IdbStoreFixture};

fn local_song(id: &str, file_path: &str, folder_name: &str, title: &str, artist: &str, album: &str, duration_ms: i64) -> Value {
    json!({
        "id": id,
        "fileName": file_path.rsplit('/').next().unwrap_or("song.mp3"),
        "filePath": file_path,
        "folderName": folder_name,
        "duration": duration_ms,
        "fileSize": 1000,
        "fileLastModified": 1700000000000i64,
        "mimeType": "audio/mpeg",
        "addedAt": 1700000000000i64,
        "title": title,
        "importedMetadata": {
            "title": title,
            "titleSource": "embedded",
            "artistNames": [artist],
            "albumName": album
        }
    })
}

fn local_entry(playlist_id: &str, song_id: &str, pos: i64) -> (IdbKeySpec, Value) {
    (
        IdbKeySpec::Array(vec![playlist_id.to_owned(), format!("local:{song_id}")]),
        json!({
            "playlistId": playlist_id,
            "key": format!("local:{song_id}"),
            "localSongId": song_id,
            "pos": pos,
            "addedAt": 1700000002000i64 + pos,
            "fromOrigin": false,
            "song": {
                "id": song_id,
                "name": format!("Local {song_id}"),
                "isLocal": true,
                "localRef": {"songId": song_id},
                "durationMs": 1000
            }
        }),
    )
}

fn online_entry(playlist_id: &str, key: &str, provider: &str, song_id: &str, pos: i64) -> (IdbKeySpec, Value) {
    (
        IdbKeySpec::Array(vec![playlist_id.to_owned(), song_id.to_owned()]),
        json!({
            "playlistId": playlist_id,
            "key": key,
            "pos": pos,
            "addedAt": 1700000001000i64 + pos,
            "fromOrigin": true,
            "song": {
                "id": song_id,
                "name": "Online Mixed Song",
                "artists": [{"id": "oa", "name": "Online Artist"}],
                "album": {"id": "oal", "name": "Online Album"},
                "durationMs": 210000,
                "sourceRef": {"kind": "online", "providerId": provider}
            }
        }),
    )
}

fn insert_track(db_path: &Path, path: &Path, title: &str, artist: &str, album: &str, duration: f64) -> i64 {
    let mut library = Library::open(db_path).unwrap();
    let conn = library.conn_mut_for_tests();
    conn.execute(
        "INSERT INTO tracks (path, title, artist, album, duration, size, mtime) VALUES (?1, ?2, ?3, ?4, ?5, 1, 1)",
        (path.to_string_lossy().into_owned(), title, artist, album, duration),
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn load_json_marker(config_dir: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(config_dir.join(MARKER_FILE)).unwrap()).unwrap()
}

struct Fixture {
    work: tempfile::TempDir,
    profile: std::path::PathBuf,
    config_dir: std::path::PathBuf,
    data_dir: std::path::PathBuf,
    search_dir: std::path::PathBuf,
    root_music: std::path::PathBuf,
}

fn build_fixture() -> Fixture {
    let work = tempfile::tempdir().unwrap();
    let profile = work.path().join("profile");
    let search_dir = work.path().join("search");
    let root_music = search_dir.join("MyMusic");
    fs::create_dir_all(root_music.join("Album")).unwrap();
    fs::write(root_music.join("Album").join("01.mp3"), b"fake-audio").unwrap();
    let config_dir = work.path().join("rust-config");
    let data_dir = work.path().join("rust-data");

    let kinetic = IdbDbFixture::new("KineticPlayerDB", 1)
        .store(
            IdbStoreFixture::new("local_music", 1)
                .put(
                    IdbKeySpec::Str("uuid-path".into()),
                    local_song("uuid-path", "MyMusic/Album/01.mp3", "MyMusic/Album", "Path Song", "Path Artist", "Path Album", 123456),
                )
                .put(
                    IdbKeySpec::Str("uuid-meta".into()),
                    local_song("uuid-meta", "Elsewhere/Disc/02.mp3", "Elsewhere/Disc", "Meta Song", "Meta Artist", "Meta Album", 200000),
                )
                .put(
                    IdbKeySpec::Str("uuid-later".into()),
                    local_song("uuid-later", "Missing/03.mp3", "Missing", "Later Song", "Later Artist", "Later Album", 300000),
                )
                .put(
                    IdbKeySpec::Str("uuid-ambiguous".into()),
                    local_song("uuid-ambiguous", "Unknown/04.mp3", "Unknown", "Ambiguous Song", "Same Artist", "Same Album", 400000),
                ),
        )
        .store(
            IdbStoreFixture::new("api_cache", 2)
                .put(
                    IdbKeySpec::Str("local_snapshot_MyMusic".into()),
                    json!({
                        "key": "local_snapshot_MyMusic",
                        "data": {
                            "rootFolderName": "MyMusic",
                            "tree": {
                                "name": "MyMusic", "relativePath": "MyMusic", "files": [], "children": [
                                    {"name": "Album", "relativePath": "MyMusic/Album", "files": [
                                        {"name": "01.mp3", "relativePath": "MyMusic/Album/01.mp3", "kind": "audio", "size": 1, "lastModified": 1, "signature": "x"}
                                    ], "children": []}
                                ]
                            }
                        }
                    }),
                )
                .put(IdbKeySpec::Str("local_dir_handles".into()), json!({"MyMusic": {"handle": true}})),
        );

    let playlists = IdbStoreFixture::new("playlists", 1)
        .put(
            IdbKeySpec::Str("fav".into()),
            json!({"id": "fav", "name": "Liked Songs", "createdAt": 1000, "updatedAt": 2000, "isFavorite": true, "rank": 0}),
        )
        .put(
            IdbKeySpec::Str("pl-origin".into()),
            json!({
                "id": "pl-origin", "name": "Origin Playlist", "createdAt": 3000, "updatedAt": 4000,
                "isFavorite": false, "rank": 1,
                "origin": {
                    "sourceId": "qq", "collectionId": "origin-collection", "name": "Origin Playlist",
                    "savedAt": 3500, "playVia": "kugou", "confirmedAt": 3600, "collectionType": "playlist",
                    "collectionData": {"k": "v"}, "fromFile": false
                }
            }),
        )
        .put(
            IdbKeySpec::Str("pl-mixed".into()),
            json!({"id": "pl-mixed", "name": "Mixed Playlist", "createdAt": 5000, "updatedAt": 6000, "isFavorite": false, "rank": 2}),
        )
        .put(
            IdbKeySpec::Str("pl-before".into()),
            json!({"id": "pl-before", "name": "Before Mixed Playlist", "createdAt": 7000, "updatedAt": 8000, "isFavorite": false, "rank": 3}),
        );
    let mut entries = IdbStoreFixture::new("entries", 2);
    for item in [
        local_entry("fav", "uuid-path", 0),
        local_entry("fav", "uuid-meta", 1),
        local_entry("fav", "uuid-later", 2),
        local_entry("pl-origin", "uuid-path", 0),
        local_entry("pl-origin", "uuid-meta", 1),
        online_entry("pl-mixed", "online:qq:onlineqq", "qq", "onlineqq", 0),
        local_entry("pl-mixed", "uuid-path", 1),
        local_entry("pl-mixed", "uuid-meta", 2),
        local_entry("pl-mixed", "uuid-later", 3),
        local_entry("pl-mixed", "uuid-ambiguous", 4),
        local_entry("pl-before", "uuid-path", 0),
        online_entry("pl-before", "online:kugou:before", "kugou", "before", 1),
        local_entry("pl-before", "uuid-meta", 2),
    ] {
        entries = entries.put(item.0, item.1);
    }
    let folia = IdbDbFixture::new("FoliaPlaylistsDB", 2)
        .store(playlists)
        .store(entries)
        .store(IdbStoreFixture::new("meta", 3).put(IdbKeySpec::Str("state".into()), json!({"version": 1})));
    write_indexeddb(&profile, "http://localhost:3000", &[kinetic, folia]).unwrap();

    let offsets = json!({
        "uuid-path": 250,
        "uuid-meta": -500,
        "uuid-later": 1500,
        "uuid-ambiguous": 750,
        "onlineqq": 750,
        "netease:abc": -250,
        "unknown-id": 1000,
        "zero": 0,
        "too-big": 40000
    });
    let recent = json!({
        "#local:": [
            {
                "song": {
                    "id": "uuid-path", "name": "Path Song", "isLocal": true,
                    "localRef": {"songId": "uuid-path"},
                    "artists": [{"name": "Path Artist"}], "album": {"name": "Path Album"}, "durationMs": 123456
                },
                "at": 5000, "heardAt": 5000, "days": [[1, 2]], "checked": true
            },
            {
                "song": {
                    "id": "onlineqq", "name": "Online Recent",
                    "sourceRef": {"kind": "online", "providerId": "qq"},
                    "artists": [{"name": "Online Artist"}], "album": {"name": "Online Album"}, "durationMs": 210000
                },
                "at": 4000, "heardAt": 4000, "days": [[1, 1]], "checked": false
            },
            {
                "song": {
                    "id": "uuid-later", "name": "Later Song", "isLocal": true,
                    "localRef": {"songId": "uuid-later"},
                    "artists": [{"name": "Later Artist"}], "album": {"name": "Later Album"}, "durationMs": 300000
                },
                "at": 6000, "heardAt": 6000, "days": [], "checked": false
            }
        ],
        "qq:acct": [{
            "song": {
                "id": "uuid-meta", "name": "Meta Song", "isLocal": true,
                "localRef": {"songId": "uuid-meta"},
                "artists": [{"name": "Meta Artist"}], "album": {"name": "Meta Album"}, "durationMs": 200000
            },
            "at": 3000, "heardAt": 0, "days": [], "checked": false
        }]
    });
    let scratchpad = json!({
        "version": 1,
        "entries": [
            {
                "key": "online:qq:scratch-online",
                "song": {
                    "id": "scratch-online", "name": "Scratch Online",
                    "sourceRef": {"kind": "online", "providerId": "qq"},
                    "artists": [{"name": "Online Artist"}], "album": {"name": "Online Album"}, "durationMs": 210000
                },
                "addedAt": 1000, "origin": {"label": "Album"}
            },
            {
                "key": "local:uuid-path",
                "song": {
                    "id": "uuid-path", "name": "Path Song", "isLocal": true,
                    "localRef": {"songId": "uuid-path"},
                    "artists": [{"name": "Path Artist"}], "album": {"name": "Path Album"}, "durationMs": 123456
                },
                "addedAt": 3000, "origin": {"label": "Folder"}
            },
            {
                "key": "local:uuid-meta",
                "song": {
                    "id": "uuid-meta", "name": "Meta Song", "isLocal": true,
                    "localRef": {"songId": "uuid-meta"},
                    "artists": [{"name": "Meta Artist"}], "album": {"name": "Meta Album"}, "durationMs": 200000
                },
                "addedAt": 2000
            },
            {
                "key": "local:uuid-later",
                "song": {
                    "id": "uuid-later", "name": "Later Song", "isLocal": true,
                    "localRef": {"songId": "uuid-later"},
                    "artists": [{"name": "Later Artist"}], "album": {"name": "Later Album"}, "durationMs": 300000
                },
                "addedAt": 4000
            }
        ]
    });
    let offsets_text = offsets.to_string();
    let recent_text = recent.to_string();
    let scratchpad_text = scratchpad.to_string();
    write_local_storage_values(
        &profile,
        "http://localhost:3000",
        &[
            ("lyric_timeline_offsets", offsets_text.as_str()),
            ("folia_recent_plays", recent_text.as_str()),
            ("folia_scratchpad_entries", scratchpad_text.as_str()),
        ],
    )
    .unwrap();

    Fixture { work, profile, config_dir, data_dir, search_dir, root_music }
}

#[test]
fn deferred_post_scan_matching_resolves_paths_metadata_offsets_recent_scratchpad_and_playlists() {
    let fixture = build_fixture();
    let mut options = ImportOptions::default();
    // Keep the initial apply scan-free so the new path/metadata matching is exercised by the
    // deferred pass after synthetic library rows are inserted.
    options.scan_library = false;
    options.root_search_dirs = vec![fixture.search_dir.clone()];
    let import = read_profile(&fixture.profile, &options).unwrap();

    // Auto-discovery from last-scanned snapshot/local_music samples finds the persisted root.
    assert_eq!(import.library.roots, vec![fixture.root_music.clone()]);
    assert_eq!(
        import.library.local_songs.get("uuid-path").unwrap().absolute_path.as_deref(),
        Some(fixture.root_music.join("Album/01.mp3").as_path())
    );
    assert_eq!(import.library.local_songs.get("uuid-path").unwrap().duration_ms, 123456.0);
    let hint_names: Vec<&str> = import.library.root_hints.iter().map(|hint| hint.name.as_str()).collect();
    assert!(hint_names.contains(&"Elsewhere"));
    assert!(hint_names.contains(&"Missing"));
    assert!(import.deferred.lyric_offsets.iter().any(|offset| offset.electron_key == "uuid-path"));
    assert!(import.deferred.recent_plays.iter().any(|entry| entry.scope == "qq:acct"));
    assert!(import.deferred.scratchpad.iter().any(|entry| entry.electron_key == "local:uuid-path"));

    let marker_path = fixture.config_dir.join(MARKER_FILE);
    let sink = MemorySessionSink::new();
    let outcome = apply_import(import.clone(), &fixture.config_dir, &fixture.data_dir, &marker_path, &sink, ApplyMode::Cli).unwrap();
    assert!(outcome.marker_written);
    let marker = load_json_marker(&fixture.config_dir);
    assert_eq!(marker["version"], 2);
    assert!(marker["pending"].is_object());
    assert_eq!(marker["pending"]["local_songs"].as_array().unwrap().len(), 4);
    let initial_summary = pending_import_summary(&fixture.config_dir);
    assert!(initial_summary.marker_present);
    assert!(initial_summary.pending_items > 0);
    assert_eq!(initial_summary.expires_after_scans, 3);
    assert_eq!(initial_summary.expires_after_days, 30);
    assert!(initial_summary.entries.iter().any(|entry| entry.area == "lyric_offsets"));
    assert!(initial_summary.entries.iter().any(|entry| entry.area == "playlists.append"));
    assert!(initial_summary.entries.iter().any(|entry| entry.area == "playlists.create"));
    assert!(initial_summary.entries.iter().any(|entry| entry.area == "recent_plays" && entry.song_title.is_some()));

    // Initial apply resolved online-keyed offsets immediately and kept local keys pending.
    let store = folia_store::Store::at(&fixture.config_dir);
    let initial_offsets: LyricOffsets = store.load_or_default();
    assert_eq!(initial_offsets.get("qq:onlineqq"), Some(0.75));
    assert_eq!(initial_offsets.get("netease:abc"), Some(-0.25));
    assert!(initial_offsets.tracks.iter().all(|offset| !offset.key.contains("uuid")));
    // Online playlist entry is present immediately; all-local playlists are pending.
    let library = Library::open(&fixture.data_dir.join("library.db")).unwrap();
    assert_eq!(library.folders().unwrap(), vec![fixture.root_music.clone()]);
    let playlists = library.playlists().unwrap();
    let mixed = playlists.iter().find(|playlist| playlist.name == "Mixed Playlist").unwrap();
    assert_eq!(mixed.entries.len(), 1);
    assert_eq!(mixed.entries[0].key, "online:qq:onlineqq");
    assert!(playlists.iter().all(|playlist| playlist.name != "Origin Playlist" && !playlist.favorite));
    drop(library);
    let initial_recent: RecentPlays = store.load_or_default();
    assert!(initial_recent.scopes.get("#local:").unwrap().iter().any(|entry| entry.key == "online:qq:onlineqq"));
    assert!(initial_recent.scopes.get("#local:").unwrap().iter().all(|entry| !entry.key.contains("uuid")));
    assert!(!initial_recent.scopes.contains_key("qq:acct"));
    let initial_scratchpad: ScratchpadEntries = store.load_or_default();
    assert_eq!(initial_scratchpad.entries.len(), 1);
    assert_eq!(initial_scratchpad.entries[0].key, "online:qq:scratch-online");
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "deferred" && entry.key == "pending" && entry.status == ImportStatus::Skipped));

    // Insert tracks for path-matched uuid-path and metadata-only uuid-meta (unrelated path).
    let db_path = fixture.data_dir.join("library.db");
    let id_path = insert_track(
        &db_path,
        &fixture.root_music.join("Album/01.mp3"),
        "Path Song",
        "Path Artist",
        "Path Album",
        123.456,
    );
    let meta_path = fixture.work.path().join("elsewhere").join("02.mp3");
    fs::create_dir_all(meta_path.parent().unwrap()).unwrap();
    fs::write(&meta_path, b"fake-audio").unwrap();
    let id_meta = insert_track(&db_path, &meta_path, "Meta Song", "Meta Artist", "Meta Album", 200.0);

    let deferred = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(deferred.ran);
    assert!(deferred.resolved >= 6);
    assert!(deferred.remaining > 0, "uuid-later stays pending until a matching track exists");

    let offsets: LyricOffsets = store.load_or_default();
    assert_eq!(offsets.get(&format!("local:{id_path}")), Some(0.25));
    assert_eq!(offsets.get(&format!("local:{id_meta}")), Some(-0.5));
    assert!(!offsets.tracks.iter().any(|offset| offset.key.contains("uuid")));
    assert!(offsets.tracks.iter().all(|offset| offset.key != "unknown-id"));

    let recent: RecentPlays = store.load_or_default();
    let local_scope = recent.scopes.get("#local:").unwrap();
    assert!(local_scope.iter().any(|entry| entry.key == format!("local:{id_path}")));
    assert!(local_scope.iter().any(|entry| entry.key == "online:qq:onlineqq"));
    assert!(!local_scope.iter().any(|entry| entry.key == "local:uuid-path"));
    let acct = recent.scopes.get("qq:acct").unwrap();
    assert!(acct.iter().any(|entry| entry.key == format!("local:{id_meta}")));
    let ats: Vec<i64> = local_scope.iter().map(|entry| entry.at).collect();
    assert!(ats.windows(2).all(|window| window[0] >= window[1]));

    let scratchpad: ScratchpadEntries = store.load_or_default();
    let keys: Vec<&str> = scratchpad.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert!(keys.contains(&"online:qq:scratch-online"));
    assert!(keys.iter().any(|key| *key == format!("local:{id_path}")));
    assert!(keys.iter().any(|key| *key == format!("local:{id_meta}")));
    assert!(!keys.iter().any(|key| key.contains("uuid")));

    // Favorites and regular playlists created/appended with path + metadata matches, preserving
    // order for newly created playlists, origin metadata and from_origin flags.
    let library = Library::open(&db_path).unwrap();
    let playlists = library.playlists().unwrap();
    let favorite = playlists.iter().find(|playlist| playlist.favorite).unwrap();
    assert_eq!(favorite.entries.len(), 2);
    assert_eq!(favorite.entries[0].key, format!("local:{id_path}"));
    assert_eq!(favorite.entries[1].key, format!("local:{id_meta}"));
    let mixed = playlists.iter().find(|playlist| playlist.name == "Mixed Playlist").unwrap();
    let mixed_keys: Vec<&str> = mixed.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(mixed_keys, vec!["online:qq:onlineqq", format!("local:{id_path}").as_str(), format!("local:{id_meta}").as_str()]);
    // Deferred entries of a mixed playlist insert at their original index, including before an
    // already-imported online entry.
    let before = playlists.iter().find(|playlist| playlist.name == "Before Mixed Playlist").unwrap();
    let before_keys: Vec<&str> = before.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(
        before_keys,
        vec![format!("local:{id_path}").as_str(), "online:kugou:before", format!("local:{id_meta}").as_str()]
    );
    let origin = playlists.iter().find(|playlist| playlist.name == "Origin Playlist").unwrap();
    let origin_keys: Vec<&str> = origin.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(origin_keys, vec![format!("local:{id_path}").as_str(), format!("local:{id_meta}").as_str()]);
    assert!(origin.entries.iter().all(|entry| entry.from_origin));
    let origin_meta = origin.origin.as_ref().unwrap();
    assert_eq!(origin_meta.source_id, "qq");
    assert_eq!(origin_meta.collection_id, "origin-collection");
    assert_eq!(origin_meta.play_via.as_deref(), Some("kugou"));
    assert_eq!(origin_meta.confirmed_at, Some(3600));
    assert_eq!(origin_meta.collection_data, Some(json!({"k": "v"})));
    drop(library);

    // Ambiguous metadata (two Rust tracks with identical title/artist/album/duration) must stay
    // pending rather than guessing, alongside the still-missing uuid-later.
    let ambiguous_path = fixture.work.path().join("other").join("04a.mp3");
    fs::create_dir_all(ambiguous_path.parent().unwrap()).unwrap();
    fs::write(&ambiguous_path, b"fake-audio").unwrap();
    insert_track(&db_path, &ambiguous_path, "Ambiguous Song", "Same Artist", "Same Album", 400.0);
    let ambiguous_path_b = fixture.work.path().join("other").join("04b.mp3");
    fs::write(&ambiguous_path_b, b"fake-audio").unwrap();
    insert_track(&db_path, &ambiguous_path_b, "Ambiguous Song", "Same Artist", "Same Album", 400.0);
    let deferred_again = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(deferred_again.ran);
    assert!(deferred_again.remaining >= 2);

    // Add the last missing track; the next pass resolves it and keeps only the ambiguous entries.
    let later_path = fixture.work.path().join("later").join("03.mp3");
    fs::create_dir_all(later_path.parent().unwrap()).unwrap();
    fs::write(&later_path, b"fake-audio").unwrap();
    let id_later = insert_track(&db_path, &later_path, "Later Song", "Later Artist", "Later Album", 300.0);
    let final_pass = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(final_pass.ran);
    assert_eq!(final_pass.remaining, 0, "third pass expires the two remaining ambiguous entries");
    assert_eq!(final_pass.expired, 2);
    assert!(final_pass.report.entries.iter().any(|entry| entry.area == "deferred-expired" && entry.status == ImportStatus::Skipped));
    let offsets: LyricOffsets = store.load_or_default();
    assert_eq!(offsets.get(&format!("local:{id_later}")), Some(1.5));
    assert_eq!(offsets.get(&format!("local:{id_meta}")), Some(-0.5));
    let marker = load_json_marker(&fixture.config_dir);
    assert!(marker.get("pending").is_none());
    assert_eq!(marker["deferred_runs"], 3);
    assert_eq!(marker["deferred_expired"], 2);
    assert!(marker["deferred_completed_at_unix"].is_number());
    let summary = pending_import_summary(&fixture.config_dir);
    assert!(summary.marker_present);
    assert_eq!(summary.pending_items, 0);
    assert!(summary.entries.is_empty());
    assert_eq!(summary.deferred_expired, 2);
    // A no-op pass once everything resolved or expired does not increment the run counter.
    let noop = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(!noop.ran);
    assert_eq!(noop.resolved, 0);
    assert_eq!(noop.remaining, 0);
    assert_eq!(noop.expired, 0);
    assert_eq!(load_json_marker(&fixture.config_dir)["deferred_runs"], 3);

    let library = Library::open(&db_path).unwrap();
    let playlists = library.playlists().unwrap();
    let favorite = playlists.iter().find(|playlist| playlist.favorite).unwrap();
    assert!(favorite.entries.iter().any(|entry| entry.key == format!("local:{id_later}")));
    let mixed = playlists.iter().find(|playlist| playlist.name == "Mixed Playlist").unwrap();
    let mixed_keys: Vec<&str> = mixed.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(
        mixed_keys,
        vec!["online:qq:onlineqq", format!("local:{id_path}").as_str(), format!("local:{id_meta}").as_str(), format!("local:{id_later}").as_str()]
    );
    let origin = playlists.iter().find(|playlist| playlist.name == "Origin Playlist").unwrap();
    assert!(!origin.entries.iter().any(|entry| entry.key == format!("local:{id_later}")));
    assert!(library.tracks().unwrap().len() >= 5);
}

#[test]
fn pending_entries_expire_after_thirty_days_and_summary_lists_unresolved_before_that() {
    let fixture = build_fixture();
    let mut options = ImportOptions::default();
    options.scan_library = false;
    let import = read_profile(&fixture.profile, &options).unwrap();
    let marker_path = fixture.config_dir.join(MARKER_FILE);
    let sink = MemorySessionSink::new();
    apply_import(import, &fixture.config_dir, &fixture.data_dir, &marker_path, &sink, ApplyMode::Cli).unwrap();

    let summary = pending_import_summary(&fixture.config_dir);
    assert!(summary.pending_items > 0);
    assert!(summary.entries.iter().any(|entry| entry.area == "scratchpad"));
    assert!(summary.entries.iter().any(|entry| entry.area == "playlists.create"));

    // Age the marker past the 30-day window and pass one scan with an empty library.
    let mut marker = load_json_marker(&fixture.config_dir);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_secs())
        .unwrap_or(0);
    marker["completed_at_unix"] = json!(now.saturating_sub(31 * 24 * 60 * 60));
    fs::write(&marker_path, serde_json::to_string(&marker).unwrap()).unwrap();

    let outcome = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(outcome.ran);
    assert_eq!(outcome.remaining, 0);
    assert_eq!(outcome.expired, summary.pending_items);
    assert_eq!(outcome.resolved, 0);
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "deferred-expired"));
    let updated = load_json_marker(&fixture.config_dir);
    assert!(updated.get("pending").is_none());
    assert_eq!(updated["deferred_expired"], summary.pending_items);
    let after = pending_import_summary(&fixture.config_dir);
    assert!(after.marker_present);
    assert_eq!(after.pending_items, 0);
    assert!(after.entries.is_empty());
    assert_eq!(after.deferred_expired, summary.pending_items);
}

#[test]
fn root_discovery_requires_a_verified_relative_file_and_explicit_roots_still_win() {
    let work = tempfile::tempdir().unwrap();
    let profile = work.path().join("profile");
    let search = work.path().join("search");
    fs::create_dir_all(search.join("MyMusic")).unwrap();
    fs::create_dir_all(search.join("EmptyRoot")).unwrap();
    fs::write(search.join("MyMusic").join("song.mp3"), b"fake").unwrap();
    let explicit = work.path().join("explicit-root");
    fs::create_dir_all(&explicit).unwrap();
    let kinetic = IdbDbFixture::new("KineticPlayerDB", 1).store(
        IdbStoreFixture::new("local_music", 1)
            .put(
                IdbKeySpec::Str("song-a".into()),
                local_song("song-a", "MyMusic/song.mp3", "MyMusic", "Song A", "Artist", "Album", 1000),
            )
            .put(
                IdbKeySpec::Str("song-b".into()),
                local_song("song-b", "EmptyRoot/song.mp3", "EmptyRoot", "Song B", "Artist", "Album", 1000),
            ),
    );
    write_indexeddb(&profile, "http://localhost:3000", &[kinetic]).unwrap();
    let mut options = ImportOptions::default();
    options.root_search_dirs = vec![search.clone()];
    options.root_folders.insert("EmptyRoot".to_string(), explicit.clone());
    let import = read_profile(&profile, &options).unwrap();
    assert_eq!(import.library.roots, vec![explicit.clone(), search.join("MyMusic")]);
    assert!(import.library.root_hints.iter().all(|hint| hint.name != "MyMusic" && hint.name != "EmptyRoot"));

    // Without the explicit mapping, EmptyRoot is not guessed (no relative file present) and stays a hint.
    let mut options_without_explicit = ImportOptions::default();
    options_without_explicit.root_search_dirs = vec![search.clone()];
    let import2 = read_profile(&profile, &options_without_explicit).unwrap();
    assert_eq!(import2.library.roots, vec![search.join("MyMusic")]);
    assert!(import2.library.root_hints.iter().any(|hint| hint.name == "EmptyRoot"));
}

#[test]
fn metadata_fallback_rejects_mismatched_album_or_duration_and_matches_with_tolerance() {
    let fixture = build_fixture();
    let mut options = ImportOptions::default();
    options.scan_library = false;
    let import = read_profile(&fixture.profile, &options).unwrap();
    let marker_path = fixture.config_dir.join(MARKER_FILE);
    let sink = MemorySessionSink::new();
    apply_import(import.clone(), &fixture.config_dir, &fixture.data_dir, &marker_path, &sink, ApplyMode::Cli).unwrap();
    let db_path = fixture.data_dir.join("library.db");
    // Same title/artist/duration, but the album differs: must not match.
    let wrong_album_path = fixture.work.path().join("wrong-album.mp3");
    fs::write(&wrong_album_path, b"fake").unwrap();
    insert_track(&db_path, &wrong_album_path, "Meta Song", "Meta Artist", "Different Album", 200.0);
    let outcome = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(outcome.ran);
    let marker = load_json_marker(&fixture.config_dir);
    assert!(marker["pending"]["recent_plays"].as_array().unwrap().iter().any(|entry| entry["title"] == "Meta Song"));
    // Now add the true album with a 1.5s duration difference (inside the 2.0s tolerance).
    let true_path = fixture.work.path().join("true.mp3");
    fs::write(&true_path, b"fake").unwrap();
    insert_track(&db_path, &true_path, "Meta Song", "Meta Artist", "Meta Album", 201.5);
    let outcome2 = apply_deferred_import(&fixture.config_dir, &fixture.data_dir).unwrap();
    assert!(outcome2.ran);
    assert!(outcome2.resolved > 0);
    let store = folia_store::Store::at(&fixture.config_dir);
    let recent: RecentPlays = store.load_or_default();
    assert!(!recent.scopes.get("qq:acct").unwrap().is_empty());
}
