use folia_core::{SongResourceKind, get_song_resource_cache_key};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

pub const REFRESH_WAIT_MS: u64 = 4_000;

pub type GetCachedPlaybackLyrics = dyn Fn(Value) -> crate::BoxFuture<'static, Option<Value>> + Send + Sync;
pub type LoadOnlineLyricsState = dyn Fn(Value) -> crate::BoxFuture<'static, Option<Value>> + Send + Sync;
pub type GetOnlineLyrics = dyn Fn(Value) -> crate::BoxFuture<'static, Result<Value, Value>> + Send + Sync;
pub type EnsureLyricDataRenderHints = dyn Fn(Value) -> Option<Value> + Send + Sync;
pub type SavePlaybackLyricsCache = dyn Fn(String, Value) -> crate::BoxFuture<'static, ()> + Send + Sync;

#[derive(Clone)]
pub struct CachedPlaybackLyricsDeps {
    pub get_cached: Arc<GetCachedPlaybackLyrics>,
    pub load_state: Arc<LoadOnlineLyricsState>,
    pub get_lyrics: Arc<GetOnlineLyrics>,
    pub ensure_render_hints: Arc<EnsureLyricDataRenderHints>,
    pub save_to_cache: Arc<SavePlaybackLyricsCache>,
    pub refresh_wait_ms: u64,
}

struct RefreshCompletion {
    result: Mutex<Option<Option<Value>>>,
    notify: Notify,
}

impl RefreshCompletion {
    async fn wait(self: &Arc<Self>) -> Option<Value> {
        loop {
            let notified = self.notify.notified();
            if let Some(result) = self.result.lock().clone() {
                return result;
            }
            notified.await;
        }
    }
}

pub struct CachedPlaybackLyrics {
    deps: CachedPlaybackLyricsDeps,
    refreshes: Arc<Mutex<HashMap<String, Arc<RefreshCompletion>>>>,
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

/// Whether every marked chorus line lacks a chorus origin, the legacy cache shape upstream refreshes once per session.
pub fn saved_before_chorus_origin(lyrics: &Value) -> bool {
    let Some(lines) = lyrics.get("lines").and_then(Value::as_array) else { return false };
    let chorus_lines: Vec<&Value> = lines.iter().filter(|line| truthy(line.get("isChorus"))).collect();
    !chorus_lines.is_empty() && chorus_lines.iter().all(|line| line.get("chorusOrigin").is_none())
}

impl CachedPlaybackLyrics {
    pub fn new(deps: CachedPlaybackLyricsDeps) -> Self {
        Self { deps, refreshes: Arc::new(Mutex::new(HashMap::new())) }
    }

    pub fn reset_refreshes(&self) {
        self.refreshes.lock().clear();
    }

    fn refresh_stale_lyrics(&self, song: &Value, cache_key: String) -> Arc<RefreshCompletion> {
        let mut refreshes = self.refreshes.lock();
        if let Some(known) = refreshes.get(&cache_key) {
            return known.clone();
        }
        let entry = Arc::new(RefreshCompletion { result: Mutex::new(None), notify: Notify::new() });
        refreshes.insert(cache_key.clone(), entry.clone());
        drop(refreshes);
        let deps = self.deps.clone();
        let song = song.clone();
        let task_entry = entry.clone();
        tokio::spawn(async move {
            let result = async {
                let response = match (deps.get_lyrics)(song).await {
                    Ok(response) => response,
                    Err(_) => return None,
                };
                tokio::task::yield_now().await;
                let lyrics = response.get("lyrics").cloned().unwrap_or(Value::Null);
                let Some(fresh) = (deps.ensure_render_hints)(lyrics) else { return None };
                if fresh.get("lines").and_then(Value::as_array).is_none_or(|lines| lines.is_empty()) {
                    return None;
                }
                (deps.save_to_cache)(cache_key, fresh.clone()).await;
                Some(fresh)
            }
            .await;
            *task_entry.result.lock() = Some(result);
            task_entry.notify.notify_waiters();
        });
        entry
    }

    /// Reads cached playback lyrics, refreshing one legacy pre-chorus-origin entry at most once per instance.
    pub async fn read_cached_playback_lyrics(&self, song: &Value, refresh: bool) -> Option<Value> {
        let cached = (self.deps.get_cached)(song.clone()).await;
        tokio::task::yield_now().await;
        let Some(cached) = cached.filter(|cached| !cached.is_null()) else { return None };
        if !refresh || !saved_before_chorus_origin(&cached) {
            return Some(cached);
        }
        let state = (self.deps.load_state)(song.clone()).await;
        tokio::task::yield_now().await;
        if truthy(state.as_ref().and_then(|state| state.get("hasOnlineOverride")))
            || (state.as_ref().and_then(|state| state.get("lyricsSource")).and_then(Value::as_str) == Some("imported")
                && truthy(state.as_ref().and_then(|state| state.get("importedLyrics"))))
        {
            return Some(cached);
        }
        let cache_key = get_song_resource_cache_key(SongResourceKind::Lyric, song);
        let refresh = self.refresh_stale_lyrics(song, cache_key);
        let waited = refresh.wait();
        tokio::pin!(waited);
        let result = tokio::select! {
            biased;
            result = &mut waited => result,
            _ = tokio::time::sleep(Duration::from_millis(self.deps.refresh_wait_ms)) => None,
        };
        result.or(Some(cached))
    }
}
