use folia_core::{
    SongResourceKind, get_legacy_song_resource_cache_keys, get_playback_song_key, get_song_resource_cache_key,
};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type BoxFuture<T> = crate::BoxFuture<'static, T>;
pub type GetFromCache = dyn Fn(String) -> BoxFuture<Option<Value>> + Send + Sync;
pub type SaveToCache = dyn Fn(String, Value) -> BoxFuture<()> + Send + Sync;
pub type RemoveFromCache = dyn Fn(String) -> BoxFuture<()> + Send + Sync;
pub type GetCachedAudioBlob = dyn Fn(String) -> BoxFuture<Option<CachedBlob>> + Send + Sync;
pub type HasCachedAudio = dyn Fn(String) -> BoxFuture<bool> + Send + Sync;
pub type SaveAudioBlob = dyn Fn(String, CachedBlob) -> BoxFuture<()> + Send + Sync;
pub type RemoveAudioBlob = dyn Fn(String, u64) -> BoxFuture<bool> + Send + Sync;
pub type GetCachedCoverUrl = dyn Fn(String) -> BoxFuture<Option<String>> + Send + Sync;
pub type HasCachedCover = dyn Fn(String) -> BoxFuture<bool> + Send + Sync;
pub type SaveCoverBlob = dyn Fn(String, CachedBlob) -> BoxFuture<()> + Send + Sync;
pub type FetchCoverBlob = dyn Fn(String) -> BoxFuture<Result<CachedBlob, Value>> + Send + Sync;
pub type Migration = dyn Fn(Value) -> MigrationResult + Send + Sync;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedBlob {
    pub bytes: Vec<u8>,
    pub mime_type: String,
}

impl CachedBlob {
    pub fn new(bytes: impl Into<Vec<u8>>, mime_type: impl Into<String>) -> Self {
        Self { bytes: bytes.into(), mime_type: mime_type.into() }
    }

    pub fn size(&self) -> u64 {
        self.bytes.len() as u64
    }
}

pub struct MigrationResult {
    pub value: Value,
    pub changed: bool,
}

#[derive(Clone)]
pub struct ResourceCacheDeps {
    pub get_from_cache: Arc<GetFromCache>,
    pub save_to_cache: Arc<SaveToCache>,
    pub remove_from_cache: Arc<RemoveFromCache>,
    pub get_cached_audio_blob: Arc<GetCachedAudioBlob>,
    pub has_cached_audio: Arc<HasCachedAudio>,
    pub save_audio_blob: Arc<SaveAudioBlob>,
    pub remove_audio_blob: Arc<RemoveAudioBlob>,
    pub get_cached_cover_url: Arc<GetCachedCoverUrl>,
    pub has_cached_cover: Arc<HasCachedCover>,
    pub save_cover_blob: Arc<SaveCoverBlob>,
    pub fetch_cover_blob: Arc<FetchCoverBlob>,
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn song_audio_level_key(song: &Value) -> String {
    format!("audioLevel_{}", get_playback_song_key(song))
}

/// Reads a resource entry, copying the first legacy NetEase entry found under the provider-aware key.
pub async fn get_song_cache_with_legacy_migration(
    kind: SongResourceKind,
    song: &Value,
    migrate: Option<&Migration>,
    deps: &ResourceCacheDeps,
) -> Option<Value> {
    let cache_key = get_song_resource_cache_key(kind, song);
    if let Some(current) = (deps.get_from_cache)(cache_key.clone()).await {
        let migrated = migrate
            .map(|migrate| migrate(current.clone()))
            .unwrap_or(MigrationResult { value: current, changed: false });
        if migrated.changed {
            let save = deps.save_to_cache.clone();
            let value = migrated.value.clone();
            tokio::spawn(async move { save(cache_key, value).await });
        }
        return Some(migrated.value);
    }

    for legacy_key in get_legacy_song_resource_cache_keys(kind, song) {
        let Some(legacy) = (deps.get_from_cache)(legacy_key).await else { continue };
        let migrated =
            migrate.map(|migrate| migrate(legacy.clone())).unwrap_or(MigrationResult { value: legacy, changed: false });
        (deps.save_to_cache)(cache_key.clone(), migrated.value.clone()).await;
        return Some(migrated.value);
    }
    None
}

pub async fn save_song_audio_level(song: &Value, level: Option<&str>, deps: &ResourceCacheDeps) {
    let key = song_audio_level_key(song);
    if level.is_some_and(|level| !level.is_empty()) {
        (deps.save_to_cache)(key, Value::String(level.unwrap_or_default().to_owned())).await;
    } else {
        (deps.remove_from_cache)(key).await;
    }
}

async fn is_copy_of_another_level(
    song: &Value,
    cache_key: &str,
    level: Option<&str>,
    deps: &ResourceCacheDeps,
) -> bool {
    let Some(level) = level.filter(|level| !level.is_empty()) else { return false };
    let saved = (deps.get_from_cache)(song_audio_level_key(song)).await;
    if !truthy(saved.as_ref())
        || saved.as_ref().and_then(Value::as_str) == Some(level)
        || !(deps.has_cached_audio)(cache_key.to_owned()).await
    {
        return false;
    }
    true
}

pub async fn get_cached_song_audio_blob(
    song: &Value,
    level: Option<&str>,
    deps: &ResourceCacheDeps,
) -> Option<CachedBlob> {
    let cache_key = get_song_resource_cache_key(SongResourceKind::Audio, song);
    if is_copy_of_another_level(song, &cache_key, level, deps).await {
        return None;
    }
    if let Some(current) = (deps.get_cached_audio_blob)(cache_key.clone()).await {
        return Some(current);
    }

    for legacy_key in get_legacy_song_resource_cache_keys(SongResourceKind::Audio, song) {
        let Some(legacy) = (deps.get_cached_audio_blob)(legacy_key).await else { continue };
        (deps.save_audio_blob)(cache_key.clone(), legacy.clone()).await;
        return Some(legacy);
    }
    None
}

pub async fn delete_cached_song_audio(song: &Value, size: u64, deps: &ResourceCacheDeps) -> bool {
    let mut deleted = false;
    let mut keys = vec![get_song_resource_cache_key(SongResourceKind::Audio, song)];
    keys.extend(get_legacy_song_resource_cache_keys(SongResourceKind::Audio, song));
    for cache_key in keys {
        if (deps.remove_audio_blob)(cache_key, size).await {
            deleted = true;
        }
    }
    if deleted {
        (deps.remove_from_cache)(song_audio_level_key(song)).await;
    }
    deleted
}

pub async fn has_cached_song_audio(song: &Value, level: Option<&str>, deps: &ResourceCacheDeps) -> bool {
    let cache_key = get_song_resource_cache_key(SongResourceKind::Audio, song);
    if is_copy_of_another_level(song, &cache_key, level, deps).await {
        return false;
    }
    if (deps.has_cached_audio)(cache_key).await {
        return true;
    }
    for legacy_key in get_legacy_song_resource_cache_keys(SongResourceKind::Audio, song) {
        if (deps.has_cached_audio)(legacy_key).await {
            return true;
        }
    }
    false
}

pub async fn has_cached_song_cover(song: &Value, deps: &ResourceCacheDeps) -> bool {
    if (deps.has_cached_cover)(get_song_resource_cache_key(SongResourceKind::Cover, song)).await {
        return true;
    }
    for legacy_key in get_legacy_song_resource_cache_keys(SongResourceKind::Cover, song) {
        if (deps.has_cached_cover)(legacy_key).await {
            return true;
        }
    }
    false
}

pub async fn get_cached_song_replay_gain(song: &Value, deps: &ResourceCacheDeps) -> Option<Value> {
    (deps.get_from_cache)(get_song_resource_cache_key(SongResourceKind::ReplayGain, song)).await
}

pub async fn save_song_replay_gain(song: &Value, replay_gain: Value, deps: &ResourceCacheDeps) {
    (deps.save_to_cache)(get_song_resource_cache_key(SongResourceKind::ReplayGain, song), replay_gain).await;
}

pub async fn get_cached_song_cover_url(song: &Value, deps: &ResourceCacheDeps) -> Option<String> {
    let cache_key = get_song_resource_cache_key(SongResourceKind::Cover, song);
    if let Some(current) = (deps.get_cached_cover_url)(cache_key.clone()).await.filter(|url| !url.is_empty()) {
        return Some(current);
    }

    for legacy_key in get_legacy_song_resource_cache_keys(SongResourceKind::Cover, song) {
        let Some(legacy_url) = (deps.get_cached_cover_url)(legacy_key).await.filter(|url| !url.is_empty()) else {
            continue;
        };
        if let Ok(blob) = (deps.fetch_cover_blob)(legacy_url.clone()).await {
            (deps.save_cover_blob)(cache_key.clone(), blob).await;
        }
        return Some(legacy_url);
    }
    None
}
