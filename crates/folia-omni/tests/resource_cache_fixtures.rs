use folia_omni::{
    CachedBlob, FetchCoverBlob, GetCachedAudioBlob, GetCachedCoverUrl, GetFromCache, HasCachedAudio, HasCachedCover,
    MigrationResult, RemoveAudioBlob, RemoveFromCache, ResourceCacheDeps, SaveAudioBlob, SaveCoverBlob, SaveToCache,
    delete_cached_song_audio, get_cached_song_audio_blob, get_cached_song_cover_url, get_cached_song_replay_gain,
    get_song_cache_with_legacy_migration, has_cached_song_audio, has_cached_song_cover, save_song_audio_level,
    save_song_replay_gain,
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct State {
    events: Vec<String>,
    kv: HashMap<String, Value>,
    audio: HashMap<String, CachedBlob>,
    audio_exists: HashSet<String>,
    remove_sizes: HashMap<String, u64>,
    covers: HashMap<String, String>,
    fetch_blobs: HashMap<String, CachedBlob>,
    fetch_failures: HashSet<String>,
}

impl State {
    fn reset(&mut self) {
        *self = Self::default();
    }
}

fn deps(state: Arc<Mutex<State>>) -> ResourceCacheDeps {
    macro_rules! callback {
        ($body:expr) => {{
            let state = state.clone();
            Arc::new(move |key: String| {
                let state = state.clone();
                Box::pin(async move { $body(state, key) })
            })
        }};
    }
    let get_from_cache: Arc<GetFromCache> = callback!(|state: Arc<Mutex<State>>, key: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("db:get:{key}"));
        state.kv.get(&key).cloned()
    });
    let save_to_cache: Arc<SaveToCache> = {
        let state = state.clone();
        Arc::new(move |key: String, value: Value| {
            let state = state.clone();
            Box::pin(async move {
                let mut state = state.lock().unwrap();
                state.events.push(format!("db:save:{key}"));
                state.kv.insert(key, value);
            })
        })
    };
    let remove_from_cache: Arc<RemoveFromCache> = callback!(|state: Arc<Mutex<State>>, key: String| {
        state.lock().unwrap().events.push(format!("db:remove:{key}"));
    });
    let get_audio: Arc<GetCachedAudioBlob> = callback!(|state: Arc<Mutex<State>>, key: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("audio:get:{key}"));
        state.audio.get(&key).cloned()
    });
    let has_audio: Arc<HasCachedAudio> = callback!(|state: Arc<Mutex<State>>, key: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("audio:has:{key}"));
        state.audio_exists.contains(&key)
    });
    let save_audio: Arc<SaveAudioBlob> = {
        let state = state.clone();
        Arc::new(move |key: String, blob: CachedBlob| {
            let state = state.clone();
            Box::pin(async move {
                let mut state = state.lock().unwrap();
                state.events.push(format!("audio:save:{key}:{}", blob.size()));
                state.audio.insert(key, blob);
            })
        })
    };
    let remove_audio: Arc<RemoveAudioBlob> = {
        let state = state.clone();
        Arc::new(move |key: String, size: u64| {
            let state = state.clone();
            Box::pin(async move {
                let mut state = state.lock().unwrap();
                let removed = state.remove_sizes.get(&key) == Some(&size);
                state.events.push(format!("audio:remove:{key}:{size}:{removed}"));
                removed
            })
        })
    };
    let get_cover: Arc<GetCachedCoverUrl> = callback!(|state: Arc<Mutex<State>>, key: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("cover:get:{key}"));
        state.covers.get(&key).cloned()
    });
    let has_cover: Arc<HasCachedCover> = callback!(|state: Arc<Mutex<State>>, key: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("cover:has:{key}"));
        state.covers.contains_key(&key)
    });
    let save_cover: Arc<SaveCoverBlob> = {
        let state = state.clone();
        Arc::new(move |key: String, blob: CachedBlob| {
            let state = state.clone();
            Box::pin(async move {
                state.lock().unwrap().events.push(format!("cover:save:{key}:{}", blob.size()));
            })
        })
    };
    let fetch_cover: Arc<FetchCoverBlob> = callback!(|state: Arc<Mutex<State>>, url: String| {
        let mut state = state.lock().unwrap();
        state.events.push(format!("fetch:{url}"));
        if state.fetch_failures.contains(&url) {
            Err(json!(format!("fetch failed {url}")))
        } else {
            Ok(state.fetch_blobs.get(&url).cloned().unwrap_or_else(|| CachedBlob::new("empty", "")))
        }
    });

    ResourceCacheDeps {
        get_from_cache,
        save_to_cache,
        remove_from_cache,
        get_cached_audio_blob: get_audio,
        has_cached_audio: has_audio,
        save_audio_blob: save_audio,
        remove_audio_blob: remove_audio,
        get_cached_cover_url: get_cover,
        has_cached_cover: has_cover,
        save_cover_blob: save_cover,
        fetch_cover_blob: fetch_cover,
    }
}

fn song() -> Value {
    json!({
        "id": 42,
        "name": "Legacy",
        "artists": [],
        "album": {"id": 1, "name": "Album"},
        "durationMs": 1000,
        "sourceRef": {"kind": "online", "providerId": "netease", "mediaId": "42", "variant": "cloud"}
    })
}

fn events(state: &Arc<Mutex<State>>) -> Value {
    json!(state.lock().unwrap().events)
}

fn blob_json(blob: Option<CachedBlob>) -> Value {
    blob.map(
        |blob| json!({"size": blob.size(), "type": blob.mime_type, "text": String::from_utf8(blob.bytes).unwrap()}),
    )
    .unwrap_or(Value::Null)
}

async fn tick() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

#[tokio::test]
async fn resource_cache_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/resource-cache-fixture.json")).unwrap();
    let state = Arc::new(Mutex::new(State::default()));
    let deps = deps(state.clone());
    let song = song();
    let mut output = json!({});

    state.lock().unwrap().reset();
    state.lock().unwrap().kv.insert("lyric_online:netease:42".into(), json!({"lines":[{"fullText":"current"}]}));
    let migrated_current = get_song_cache_with_legacy_migration(
        folia_core::SongResourceKind::Lyric,
        &song,
        Some(&|value| {
            let mut value = value;
            value["migrated"] = json!(true);
            MigrationResult { value, changed: true }
        }),
        &deps,
    )
    .await;
    tick().await;
    output["migrationCurrent"] = json!({"value": migrated_current, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().kv.insert("lyric_online:netease:42".into(), json!({"lines":[{"fullText":"same"}]}));
    output["migrationUnchanged"] = json!({
        "value": get_song_cache_with_legacy_migration(folia_core::SongResourceKind::Lyric, &song, Some(&|value| MigrationResult { value, changed: false }), &deps).await,
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    state.lock().unwrap().kv.insert("lyric_42".into(), json!({"lines":[{"fullText":"legacy"}]}));
    output["migrationLegacy"] = json!({
        "value": get_song_cache_with_legacy_migration(folia_core::SongResourceKind::Lyric, &song, None, &deps).await,
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    output["migrationMissing"] = json!({
        "value": get_song_cache_with_legacy_migration(folia_core::SongResourceKind::Lyric, &song, None, &deps).await,
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    save_song_audio_level(&song, Some("high"), &deps).await;
    save_song_audio_level(&song, None, &deps).await;
    output["saveAudioLevel"] = events(&state);

    let prepare_standard = || {
        let mut state = state.lock().unwrap();
        state.reset();
        state.kv.insert("audioLevel_online:netease:42".into(), json!("standard"));
        state.audio_exists.insert("audio_online:netease:42".into());
        state.audio.insert("audio_online:netease:42".into(), CachedBlob::new("audio", "audio/mpeg"));
    };
    prepare_standard();
    output["audioOtherLevel"] = json!({
        "blob": blob_json(get_cached_song_audio_blob(&song, Some("high"), &deps).await),
        "has": has_cached_song_audio(&song, Some("high"), &deps).await,
        "events": events(&state)
    });

    prepare_standard();
    output["audioSameLevel"] = json!({
        "blob": blob_json(get_cached_song_audio_blob(&song, Some("standard"), &deps).await),
        "has": has_cached_song_audio(&song, Some("standard"), &deps).await,
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    state.lock().unwrap().audio_exists.insert("audio_online:netease:42".into());
    state.lock().unwrap().audio.insert("audio_online:netease:42".into(), CachedBlob::new("audio", "audio/mpeg"));
    output["audioUnknownLevel"] = json!({
        "blob": blob_json(get_cached_song_audio_blob(&song, Some("high"), &deps).await),
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    state.lock().unwrap().audio_exists.insert("audio_42".into());
    state.lock().unwrap().audio.insert("audio_42".into(), CachedBlob::new("legacy", "audio/mpeg"));
    output["audioLegacy"] = json!({
        "blob": blob_json(get_cached_song_audio_blob(&song, None, &deps).await),
        "events": events(&state)
    });

    state.lock().unwrap().reset();
    state.lock().unwrap().audio_exists.insert("audio_42".into());
    output["audioHasLegacy"] =
        json!({"value": has_cached_song_audio(&song, None, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().remove_sizes.insert("audio_online:netease:42".into(), 5);
    state.lock().unwrap().remove_sizes.insert("audio_42".into(), 5);
    output["audioDelete"] = json!({"value": delete_cached_song_audio(&song, 5, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    output["audioDeleteMissing"] =
        json!({"value": delete_cached_song_audio(&song, 5, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().covers.insert("cover_online:netease:42".into(), "cover-current".into());
    output["coverCurrent"] = json!({"value": get_cached_song_cover_url(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().covers.insert("cover_cloud_42".into(), "cover-legacy-cloud".into());
    state.lock().unwrap().fetch_blobs.insert("cover-legacy-cloud".into(), CachedBlob::new("cover", "image/png"));
    output["coverLegacy"] = json!({"value": get_cached_song_cover_url(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().covers.insert("cover_42".into(), "cover-legacy-plain".into());
    state.lock().unwrap().fetch_failures.insert("cover-legacy-plain".into());
    output["coverLegacyFetchFailure"] =
        json!({"value": get_cached_song_cover_url(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    output["coverMissing"] = json!({"value": get_cached_song_cover_url(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().covers.insert("cover_42".into(), "x".into());
    output["coverHasLegacy"] = json!({"value": has_cached_song_cover(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    state.lock().unwrap().kv.insert("replayGain_online:netease:42".into(), json!({"trackGain":-1.5,"trackPeak":0.9}));
    output["replayGainHit"] =
        json!({"value": get_cached_song_replay_gain(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    output["replayGainMissing"] =
        json!({"value": get_cached_song_replay_gain(&song, &deps).await, "events": events(&state)});

    state.lock().unwrap().reset();
    save_song_replay_gain(&song, json!({"trackGain":-2,"trackPeak":1}), &deps).await;
    output["replayGainSave"] = events(&state);

    assert_eq!(output, fixture);
}
