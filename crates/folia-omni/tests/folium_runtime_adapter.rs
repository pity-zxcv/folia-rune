use std::path::PathBuf;
use std::sync::Arc;

use folia_core::AudioQuality;
use folia_mods::validate_manifest;
use folia_mods_runtime::{ModRuntime, NullHost, RuntimeConfig, RuntimeRegistries};
use folia_omni::{Provider, folium_runtime_adapter};
use serde_json::{Value, json};

fn source_fixture() -> (folia_mods::Manifest, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-mods-runtime/fixtures/sample-source-full");
    let text = std::fs::read_to_string(root.join("mod.json")).unwrap();
    let validation = validate_manifest(&text);
    assert!(validation.errors.is_empty(), "{:?}", validation.errors);
    (validation.manifest.unwrap(), root)
}

#[tokio::test]
async fn live_folium_source_searches_plays_and_reads_lyrics_through_omni() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    let registration = report
        .sources
        .iter()
        .find(|source| source.local_id == "fixture")
        .cloned()
        .unwrap();
    let adapter = folium_runtime_adapter(runtime.clone(), registration.clone());
    assert_eq!(adapter.id(), "folium.sample-source-full.fixture");

    let page = adapter.search_songs("雾", 10, 0).await.unwrap();
    assert!(!page.items.is_empty());
    let track = page.items.iter().find(|track| track.online.as_ref().is_some_and(|id| id.id == "s-2")).unwrap();
    assert_eq!(track.online.as_ref().unwrap().provider, "folium.sample-source-full.fixture");
    assert_eq!(track.title, "雾");
    assert_eq!(track.duration, 6.0);

    let online = track.online.clone().unwrap();
    let audio = adapter.audio_source(&online, AudioQuality::High).await.unwrap();
    assert!(audio.url.starts_with("data:audio/wav;base64,"));
    assert_eq!(audio.extension, "wav");
    assert_eq!(audio.level, AudioQuality::High);

    let lyrics = adapter.lyrics(&online).await.unwrap().unwrap();
    assert!(!lyrics.lyrics.lines.is_empty());

    let albums = adapter.search_albums("雾", 10, 0).await.unwrap();
    assert!(albums.items.iter().any(|album| album.id == "al-1"));
    let playlists = adapter.search_playlists("契约", 10, 0).await.unwrap();
    assert!(playlists.items.iter().any(|playlist| playlist.id == "pl-1"));
    let album = albums.items.iter().find(|album| album.id == "al-1").unwrap();
    let detail = adapter.collection_detail(album).await.unwrap();
    assert_eq!(detail.tracks.len(), 3);
    assert!(detail.tracks.iter().any(|track| track.online.as_ref().is_some_and(|id| id.id == "s-2")));
    let feed = adapter.radio_feed(5).await.unwrap();
    assert_eq!(feed.personal_fm.len(), 2);
    assert_eq!(feed.daily_songs.len(), 3);
    assert!(!feed.recommended.is_empty());
    let sections = adapter.explore().await.unwrap();
    assert_eq!(sections.len(), 2);
    assert!(sections.iter().any(|section| !section.entries.is_empty()));
    let capabilities = adapter.capabilities();
    assert!(capabilities.album_search);
    assert!(capabilities.playlist_search);
    assert!(capabilities.albums);
    assert_eq!(
        adapter.sized_cover("https://covers.sample-source.invalid/al-1.png?size=300", 128).as_deref(),
        Some("https://covers.sample-source.invalid/al-1.png?size=128")
    );

    // Sign the fixture in through its source contract, then exercise the Omni-facing account,
    // library and mutation mappings against the same live runtime generation.
    let key = runtime
        .invoke_source(&registration, "auth@1", "startLogin", vec![Value::Null])
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let mut confirmed = false;
    for _ in 0..3 {
        let state = runtime.invoke_source(&registration, "auth@1", "checkLogin", vec![json!(key)]).unwrap();
        confirmed = state.get("state").and_then(Value::as_str) == Some("confirmed");
    }
    assert!(confirmed);
    let account = adapter.account().await.unwrap().unwrap();
    assert_eq!(account.id, "fixture-user");
    let playlists = adapter.user_playlists("fixture-user").await.unwrap();
    assert!(playlists.iter().any(|playlist| playlist.id == "pl-1"));

    adapter.like_song(&online, true).await.unwrap();
    let liked = adapter.liked_song_ids().await.unwrap().unwrap();
    assert!(liked.iter().any(|id| id == "s-2"));

    let created = adapter.create_playlist("Rust integration playlist").await.unwrap();
    adapter.update_playlist_tracks(&created, std::slice::from_ref(&online), true).await.unwrap();
    let created_detail = adapter.collection_detail(&created).await.unwrap();
    assert!(created_detail.tracks.iter().any(|track| track.online.as_ref().is_some_and(|id| id.id == "s-2")));
    adapter.update_playlist_tracks(&created, std::slice::from_ref(&online), false).await.unwrap();
    let created_detail = adapter.collection_detail(&created).await.unwrap();
    assert!(!created_detail.tracks.iter().any(|track| track.online.as_ref().is_some_and(|id| id.id == "s-2")));

    runtime.stop().unwrap();
}

fn copy_tree(from: &PathBuf, to: &PathBuf) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[tokio::test]
async fn live_folium_source_pure_music_flag_reaches_the_provider_result() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let copied = std::env::temp_dir().join(format!("folia-pure-source-{unique}"));
    copy_tree(&root, &copied);
    let client = copied.join("client.mjs");
    let text = std::fs::read_to_string(&client).unwrap().replace("        chorusRanges:", "        isPureMusic: true,
        chorusRanges:");
    std::fs::write(&client, text).unwrap();
    let config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    let (runtime, report) = ModRuntime::start(manifest, copied.clone(), config).unwrap();
    let registration = report.sources.iter().find(|source| source.local_id == "fixture").cloned().unwrap();
    let adapter = folium_runtime_adapter(runtime.clone(), registration);
    let page = adapter.search_songs("雾", 10, 0).await.unwrap();
    let online = page.items[0].online.clone().unwrap();
    let lyrics = adapter.lyrics(&online).await.unwrap().unwrap();
    assert!(lyrics.is_pure_music);
    assert!(lyrics.lyrics.lines.is_empty());
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(copied);
}

#[tokio::test]
async fn live_folium_source_root_availability_probe_updates_configured_state() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let copied = std::env::temp_dir().join(format!("folia-unavailable-source-{unique}"));
    copy_tree(&root, &copied);
    let client = copied.join("client.mjs");
    let text = std::fs::read_to_string(&client).unwrap().replace("{ configured: true }", "{ configured: false, reason: 'not-configured' }");
    std::fs::write(&client, text).unwrap();
    let config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    let (runtime, report) = ModRuntime::start(manifest, copied.clone(), config).unwrap();
    let registration = report.sources.iter().find(|source| source.local_id == "fixture").cloned().unwrap();
    let adapter = folium_runtime_adapter(runtime.clone(), registration);
    assert!(adapter.availability_configured());
    adapter.refresh_availability().await;
    assert!(!adapter.availability_configured());
    runtime.stop().unwrap();
    let _ = std::fs::remove_dir_all(copied);
}

/// Upstream omni recommendation/explore member wiring (omni.ts:1138-1230): history entries,
/// dates and songs, daily-style groups/songs/pick, recommendation preferences read/save, and
/// explore section continuation — all through the live runtime against the fixture source.
#[tokio::test]
async fn live_folium_source_reads_recommendation_history_styles_preferences_and_section_items() {
    let registries = RuntimeRegistries::default();
    let (manifest, root) = source_fixture();
    let config = RuntimeConfig::new(Arc::new(NullHost), registries.clone());
    let (runtime, report) = ModRuntime::start(manifest, root, config).unwrap();
    let registration = report
        .sources
        .iter()
        .find(|source| source.local_id == "fixture")
        .cloned()
        .unwrap();
    let adapter = folium_runtime_adapter(runtime.clone(), registration.clone());

    // explore@1.getSectionItems — the fixture answers songs for the 'songs-more' cursor.
    let page = adapter.explore_section_items("songs-more").await.unwrap();
    assert_eq!(page.entries.len(), 2, "{page:?}");
    assert!(page.entries.iter().all(|entry| matches!(entry, folia_omni::ExploreEntry::Song(_))));
    // An unknown cursor answers the empty page upstream's `{ items: [] }` shape means.
    let empty = adapter.explore_section_items("no-such-cursor").await.unwrap();
    assert!(empty.entries.is_empty());

    // recommendations@1 history members.
    let entries = adapter.recommendation_history_entries().await.unwrap();
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0].id, "h-1");
    assert_eq!(entries[0].label, "12月18日");
    assert!(entries[0].data.is_some(), "{entries:?}");
    assert!(entries[1].data.is_none());
    let dates = adapter.recommendation_history_dates().await.unwrap();
    assert_eq!(dates, vec!["2025-12-18".to_owned(), "2025-12-17".to_owned()]);
    // The entry crosses as JSON exactly as upstream passes it — object or string.
    let songs = adapter.recommendation_history_songs(&json!({"id":"h-1","label":"12月18日"})).await.unwrap();
    assert_eq!(songs.len(), 2, "{songs:?}");
    let none = adapter.recommendation_history_songs(&json!("gone")).await.unwrap();
    assert!(none.is_empty());

    // recommendations@1 daily styles.
    let groups = adapter.daily_style_groups().await.unwrap();
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0].name, "ジャンル");
    assert_eq!(groups[0].tags.len(), 2);
    assert_eq!(groups[0].tags[0].name, "ロック");
    let style_songs = adapter.daily_style_songs().await.unwrap();
    assert_eq!(style_songs.songs.len(), 2, "{style_songs:?}");
    let selection = style_songs.selection.unwrap();
    assert_eq!(selection.group_id, "g-1");
    assert_eq!(selection.tag_ids, vec!["t-1".to_owned()]);
    adapter
        .set_daily_style(&folia_omni::DailyStyleSelection { group_id: "g-1".to_owned(), tag_ids: vec!["t-2".to_owned()] })
        .await
        .unwrap();

    // recommendations@1 preferences: normalized read, confirmed save.
    let preferences = adapter.recommendation_preferences().await.unwrap();
    assert_eq!(preferences.items.len(), 2, "{preferences:?}");
    let saved = adapter.save_recommendation_preferences(&json!({"flavor": "familiar"})).await.unwrap();
    assert!(saved);

    runtime.stop().unwrap();
}
