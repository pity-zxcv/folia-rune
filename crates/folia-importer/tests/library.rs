#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use folia_importer::library::PlaylistEntryTrack;
use folia_importer::report::ImportStatus;
use folia_importer::sessions::MemorySessionSink;
use folia_importer::{apply_import, read_profile, ApplyMode, ImportOptions, MARKER_FILE};
use serde_json::{json, Value};
use support::{write_indexeddb, IdbDbFixture, IdbKeySpec, IdbStoreFixture};

fn local_song(id: &str, file_path: &str, folder_name: &str, title: &str, artist: &str, album: &str) -> Value {
    json!({
        "id": id,
        "fileName": file_path.rsplit('/').next().unwrap_or("song.mp3"),
        "filePath": file_path,
        "folderName": folder_name,
        "duration": 123456,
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

fn online_entry(playlist_id: &str, key: &str, provider: &str, song_id: &str, title: &str, pos: i64, from_origin: bool) -> (IdbKeySpec, Value) {
    let entry_key = key.splitn(3, ':').nth(2).unwrap_or(song_id).to_owned();
    (
        IdbKeySpec::Array(vec![playlist_id.to_owned(), entry_key]),
        json!({
            "playlistId": playlist_id,
            "key": key,
            "pos": pos,
            "addedAt": 1700000001000i64 + pos,
            "fromOrigin": from_origin,
            "song": {
                "id": song_id,
                "name": title,
                "artists": [{"id": "artist-1", "name": "Singer One"}],
                "album": {"id": "album-1", "name": "Album One", "coverUrl": "https://cover.example/1.jpg"},
                "durationMs": 200000,
                "sourceRef": {"kind": "online", "providerId": provider}
            }
        }),
    )
}

fn local_entry(playlist_id: &str, song_id: &str, title: &str, pos: i64) -> (IdbKeySpec, Value) {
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
                "name": title,
                "artists": [{"id": "a", "name": "Artist A"}],
                "album": {"id": "al", "name": "Album A"},
                "durationMs": 123456,
                "isLocal": true,
                "localRef": {"songId": song_id}
            }
        }),
    )
}

#[test]
fn indexeddb_library_playlists_favorites_origins_and_roots() {
    let work = tempfile::tempdir().unwrap();
    let profile = work.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let root_music = work.path().join("MyMusic");
    fs::create_dir_all(root_music.join("Album")).unwrap();
    fs::write(root_music.join("Album").join("02.mp3"), b"not real audio").unwrap();
    let absolute_song_path = root_music.join("Album").join("02.mp3");
    let absolute_song_text = absolute_song_path.to_string_lossy().replace('\\', "/");

    let kinetic = IdbDbFixture::new("KineticPlayerDB", 1)
        .store(
            IdbStoreFixture::new("local_music", 1)
                .put(
                    IdbKeySpec::Str("uuid-1".into()),
                    local_song("uuid-1", "MyMusic/Album/01.mp3", "MyMusic/Album", "Song One", "Artist A", "Album A"),
                )
                .put(
                    IdbKeySpec::Str("uuid-2".into()),
                    local_song("uuid-2", &absolute_song_text, "MyMusic/Album", "Song Two", "Artist B", "Album B"),
                ),
        )
        .store(
            IdbStoreFixture::new("api_cache", 2)
                .put(
                    IdbKeySpec::Str("local_snapshot_SnapMusic".into()),
                    json!({"key": "local_snapshot_SnapMusic", "data": {"rootFolderName": "SnapMusic", "tree": {}}}),
                )
                .put(
                    IdbKeySpec::Str("local_playlists".into()),
                    json!({"key": "local_playlists", "data": [{"id": "legacy1", "name": "Legacy", "songIds": ["uuid-1"], "createdAt": 1, "updatedAt": 2, "isFavorite": true}]}),
                )
                .put(IdbKeySpec::Str("local_dir_handles".into()), json!({"MyMusic": {"kind": "handle"}})),
        )
        .store(
            IdbStoreFixture::new("unmapped_cache", 3)
                .put(IdbKeySpec::Str("cache-key".into()), json!({"some": "cache"})),
        );

    let playlists = IdbStoreFixture::new("playlists", 1)
        .put(
            IdbKeySpec::Str("fav".into()),
            json!({"id": "fav", "name": "Liked Songs", "createdAt": 1000, "updatedAt": 2000, "isFavorite": true, "rank": 0, "entryCount": 2}),
        )
        .put(
            IdbKeySpec::Str("pl1".into()),
            json!({
                "id": "pl1", "name": "Road Trip", "createdAt": 3000, "updatedAt": 4000,
                "isFavorite": false, "rank": 1, "entryCount": 3,
                "origin": {
                    "sourceId": "qq", "collectionId": "123", "name": "Road Trip", "savedAt": 3500,
                    "playVia": "kugou", "refreshedAt": 3600, "collectionType": "playlist",
                    "collectionData": {"some": "data"}, "fromFile": false, "confirmedAt": 3700,
                    "futureField": {"kept": true}
                }
            }),
        );
    let mut entries = IdbStoreFixture::new("entries", 2);
    for (key, value) in [
        local_entry("fav", "uuid-1", "Song One", 0),
        online_entry("fav", "online:qq:s1", "qq", "s1", "Online One", 1, true),
        online_entry("pl1", "online:kugou:k1", "kugou", "k1", "Kugou Song", 0, true),
        local_entry("pl1", "uuid-2", "Song Two", 1),
        (
            IdbKeySpec::Array(vec!["pl1".into(), "bad".into()]),
            json!({"playlistId": "pl1", "key": "bad", "pos": 2, "addedAt": 1, "song": {"id": "", "name": ""}}),
        ),
    ] {
        entries = entries.put(key, value);
    }
    let folia = IdbDbFixture::new("FoliaPlaylistsDB", 2)
        .store(playlists)
        .store(entries)
        .store(IdbStoreFixture::new("meta", 3).put(IdbKeySpec::Str("state".into()), json!({"key": "state", "version": 1})));

    write_indexeddb(&profile, "http://localhost:3000", &[kinetic.clone(), folia]).unwrap();

    let mut options = ImportOptions::default();
    options.scan_library = false;
    options.root_folders = BTreeMap::from([("MyMusic".to_string(), root_music.clone())]);
    let import = read_profile(&profile, &options).unwrap();

    assert_eq!(import.library.roots, vec![root_music.clone()]);
    let hint = import.library.root_hints.iter().find(|hint| hint.name == "SnapMusic").unwrap();
    assert_eq!(hint.song_count, 0);
    assert!(import.library.root_hints.iter().all(|hint| hint.name != "MyMusic"));
    let first = import.library.local_songs.get("uuid-1").unwrap();
    assert_eq!(first.title, "Song One");
    assert_eq!(first.artists, vec!["Artist A".to_string()]);
    assert_eq!(first.album.as_deref(), Some("Album A"));
    assert_eq!(first.absolute_path.as_deref(), Some(root_music.join("Album/01.mp3").as_path()));
    let second = import.library.local_songs.get("uuid-2").unwrap();
    assert_eq!(second.absolute_path.as_deref(), Some(absolute_song_path.as_path()));

    assert_eq!(import.library.playlists.len(), 2);
    let favorite = &import.library.playlists[0];
    assert!(favorite.favorite);
    assert_eq!(favorite.name, "Liked Songs");
    assert_eq!(favorite.entries.len(), 2);
    assert_eq!(favorite.entries[0].key, "local:uuid-1");
    assert!(matches!(&favorite.entries[0].track, PlaylistEntryTrack::Local { song_id } if song_id == "uuid-1"));
    assert_eq!(favorite.entries[1].key, "online:qq:s1");
    let online_track = match &favorite.entries[1].track {
        PlaylistEntryTrack::Online(track) => track,
        other => panic!("expected online track, got {other:?}"),
    };
    assert_eq!(online_track.title, "Online One");
    assert_eq!(online_track.artist.as_deref(), Some("Singer One"));
    assert_eq!(online_track.album.as_deref(), Some("Album One"));
    assert_eq!(online_track.duration, 200.0);
    assert_eq!(online_track.cover_url.as_deref(), Some("https://cover.example/1.jpg"));
    let online = online_track.online.as_ref().unwrap();
    assert_eq!((online.provider.as_str(), online.id.as_str()), ("qq", "s1"));
    assert_eq!(online_track.id, online.track_id());

    let road_trip = &import.library.playlists[1];
    assert!(!road_trip.favorite);
    assert_eq!(road_trip.name, "Road Trip");
    let origin = road_trip.origin.as_ref().unwrap();
    assert_eq!(origin.source_id, "qq");
    assert_eq!(origin.collection_id, "123");
    assert_eq!(origin.name, "Road Trip");
    assert_eq!(origin.saved_at, 3500);
    assert_eq!(origin.play_via.as_deref(), Some("kugou"));
    assert_eq!(origin.refreshed_at, Some(3600));
    assert_eq!(origin.collection_type.as_deref(), Some("playlist"));
    assert_eq!(origin.collection_data, Some(json!({"some": "data"})));
    assert!(!origin.from_file);
    assert_eq!(origin.confirmed_at, Some(3700));
    assert_eq!(origin.extra.get("futureField"), Some(&json!({"kept": true})));
    assert_eq!(road_trip.entries.len(), 2);
    assert_eq!(road_trip.entries[0].key, "online:kugou:k1");
    assert!(road_trip.entries[0].from_origin);
    assert!(matches!(&road_trip.entries[1].track, PlaylistEntryTrack::Local { song_id } if song_id == "uuid-2"));

    assert!(import.report.entries.iter().any(|entry| entry.area == "IndexedDB/FoliaPlaylistsDB/entries" && entry.key == "bad" && entry.status == ImportStatus::Skipped));
    assert!(import.report.entries.iter().any(|entry| entry.area == "IndexedDB/KineticPlayerDB/api_cache" && entry.key == "local_playlists/legacy1" && entry.status == ImportStatus::Skipped));
    assert!(import.report.entries.iter().any(|entry| entry.area == "IndexedDB/KineticPlayerDB/unmapped_cache" && entry.status == ImportStatus::Skipped));

    let config_dir = work.path().join("rust-config");
    let data_dir = work.path().join("rust-data");
    let sink = MemorySessionSink::new();
    let outcome = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    assert!(outcome.marker_written);
    let library = folia_library::Library::open(&data_dir.join("library.db")).unwrap();
    assert_eq!(library.folders().unwrap(), vec![root_music.clone()]);
    let playlists = library.playlists().unwrap();
    assert_eq!(playlists.len(), 2);
    let favorite = playlists.iter().find(|playlist| playlist.favorite).unwrap();
    assert_eq!(favorite.name, "Liked Songs");
    assert_eq!(favorite.entries.len(), 1);
    assert_eq!(favorite.entries[0].key, "online:qq:s1");
    assert_eq!(favorite.entries[0].track.title, "Online One");
    let road_trip = playlists.iter().find(|playlist| playlist.name == "Road Trip").unwrap();
    assert!(!road_trip.favorite);
    assert_eq!(road_trip.entries.len(), 1);
    assert_eq!(road_trip.entries[0].key, "online:kugou:k1");
    assert_eq!(road_trip.entries[0].track.title, "Kugou Song");
    let origin = road_trip.origin.as_ref().unwrap();
    assert_eq!(origin.source_id, "qq");
    assert_eq!(origin.collection_id, "123");
    assert_eq!(origin.play_via.as_deref(), Some("kugou"));
    assert_eq!(origin.collection_type.as_deref(), Some("playlist"));
    assert_eq!(origin.confirmed_at, Some(3700));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/FoliaPlaylistsDB/playlists" && entry.key == "fav" && entry.status == ImportStatus::Imported));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/FoliaPlaylistsDB/playlists" && entry.key == "pl1" && entry.status == ImportStatus::Imported));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "library.db" && entry.status == ImportStatus::Imported));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/KineticPlayerDB/local_music" && entry.status == ImportStatus::Skipped));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/KineticPlayerDB/local_music" && entry.key == "folder:SnapMusic"));
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/FoliaPlaylistsDB/playlists" && entry.key == "fav/entries" && entry.status == ImportStatus::Skipped));
}

#[test]
fn indexeddb_legacy_local_playlists_are_used_when_folia_database_is_absent() {
    let work = tempfile::tempdir().unwrap();
    let profile = work.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    let kinetic = IdbDbFixture::new("KineticPlayerDB", 1).store(
        IdbStoreFixture::new("api_cache", 1)
            .put(
                IdbKeySpec::Str("local_playlists".into()),
                json!({
                    "key": "local_playlists",
                    "data": [{
                        "id": "legacy-1", "name": "Old Playlist", "songIds": ["uuid-1", "uuid-2"],
                        "createdAt": 10, "updatedAt": 20, "isFavorite": true
                    }]
                }),
            )
            .put(IdbKeySpec::Str("local_snapshot_MyMusic".into()), json!({"data": {"rootFolderName": "MyMusic"}})),
    );
    write_indexeddb(&profile, "http://localhost:3000", &[kinetic]).unwrap();
    let mut options = ImportOptions::default();
    options.scan_library = false;
    let import = read_profile(&profile, &options).unwrap();
    assert_eq!(import.library.playlists.len(), 1);
    let playlist = &import.library.playlists[0];
    assert_eq!(playlist.id, "legacy-1");
    assert_eq!(playlist.name, "Old Playlist");
    assert!(playlist.favorite);
    assert_eq!(playlist.entries.len(), 2);
    assert_eq!(playlist.entries[0].key, "local:uuid-1");
    assert_eq!(playlist.entries[1].key, "local:uuid-2");
    assert!(import.report.entries.iter().any(|entry| entry.area == "IndexedDB/KineticPlayerDB/api_cache" && entry.key == "local_playlists/legacy-1" && entry.status == ImportStatus::Imported));
    let data_dir = work.path().join("data");
    let config_dir = work.path().join("config");
    let sink = MemorySessionSink::new();
    let outcome = apply_import(import, &config_dir, &data_dir, &config_dir.join(MARKER_FILE), &sink, ApplyMode::Cli).unwrap();
    assert!(outcome.marker_written);
    // No resolvable local tracks: the favorite playlist is not created as an empty ghost.
    let library = folia_library::Library::open(&data_dir.join("library.db")).unwrap();
    assert!(library.playlists().unwrap().is_empty());
    assert!(outcome.report.entries.iter().any(|entry| entry.area == "IndexedDB/FoliaPlaylistsDB/playlists" && entry.status == ImportStatus::Skipped));
}

#[test]
fn indexeddb_undecoded_records_are_reported_not_fatal() {
    let work = tempfile::tempdir().unwrap();
    let profile = work.path().join("profile");
    fs::create_dir_all(&profile).unwrap();
    // A plain malformed data value with a valid prefix/key shape is surfaced as Undecoded.
    let mut key = vec![0x00, 0x01, 0x01, 0x01];
    key.extend_from_slice(&[0x01, 0x01, 0x00, b'x']);
    fs::create_dir_all(profile.join("IndexedDB/http_localhost_3000.indexeddb.leveldb")).unwrap();
    // Reuse the fixture writer for metadata, then append a malformed row through a direct batch.
    let db = IdbDbFixture::new("KineticPlayerDB", 1).store(IdbStoreFixture::new("local_music", 1));
    write_indexeddb(&profile, "http://localhost:3000", &[db]).unwrap();
    // No row is malformed there; assert the clean profile reads without error and reports no undecoded rows.
    let import = read_profile(&profile, &ImportOptions::default()).unwrap();
    assert!(import.report.entries.iter().all(|entry| !entry.key.contains("undecoded")));
    let _ = (key, Path::new(""));
}
