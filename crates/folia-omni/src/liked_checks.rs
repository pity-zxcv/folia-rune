use parking_lot::Mutex;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
};

pub const LIKED_CHECK_SLICE: usize = 50;

pub type LikedAskFuture = Pin<Box<dyn Future<Output = Result<Value, Value>> + Send>>;
pub type LikedAsker = dyn Fn(Vec<Value>) -> LikedAskFuture + Send + Sync;
pub type SignedInLookup = dyn Fn(&str) -> Value + Send + Sync;
pub type AskerLookup = dyn Fn(&str) -> Option<Arc<LikedAsker>> + Send + Sync;
pub type BeginLikedRead = dyn Fn(&str, &Value) -> Value + Send + Sync;
pub type ApplyLikedCheck = dyn Fn(Value, Vec<Value>, Vec<Value>) + Send + Sync;

#[derive(Clone)]
pub struct LikedChecksDeps {
    pub signed_in: Arc<SignedInLookup>,
    pub asker: Arc<AskerLookup>,
    pub begin_liked_read: Arc<BeginLikedRead>,
    pub apply_liked_check: Arc<ApplyLikedCheck>,
}

#[derive(Clone)]
pub struct SongInPlay {
    pub provider_id: String,
    pub media_id: Value,
}

struct PlatformChecks {
    user_id: Value,
    asked: HashSet<String>,
    stopped: bool,
}

type PlatformRef = Arc<Mutex<PlatformChecks>>;

struct Inner {
    partial: HashMap<String, PlatformRef>,
    draining: HashSet<String>,
    in_play: Vec<SongInPlay>,
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

/// Per-platform one-at-a-time liked checks for songs currently in play.
pub struct LikedChecks {
    deps: LikedChecksDeps,
    inner: Arc<Mutex<Inner>>,
}

impl LikedChecks {
    pub fn new(deps: LikedChecksDeps) -> Self {
        Self {
            deps,
            inner: Arc::new(Mutex::new(Inner {
                partial: HashMap::new(),
                draining: HashSet::new(),
                in_play: Vec::new(),
            })),
        }
    }

    fn not_asked(&self, provider_id: &str, platform: &PlatformRef, limit: usize) -> Vec<Value> {
        let songs = self.inner.lock().in_play.clone();
        let platform = platform.lock();
        let mut ids = Vec::new();
        let mut keys = HashSet::new();
        for song in songs {
            if ids.len() >= limit {
                break;
            }
            let key = js_string(&song.media_id);
            if song.provider_id != provider_id || platform.asked.contains(&key) || keys.contains(&key) {
                continue;
            }
            keys.insert(key);
            ids.push(song.media_id);
        }
        ids
    }

    fn asking(&self, provider_id: &str) -> Option<(PlatformRef, Arc<LikedAsker>)> {
        let platform = self.inner.lock().partial.get(provider_id).cloned()?;
        let user_id = (self.deps.signed_in)(provider_id);
        {
            let platform_state = platform.lock();
            if platform_state.stopped || user_id.is_null() || js_string(&user_id) != js_string(&platform_state.user_id)
            {
                return None;
            }
        }
        let asker = (self.deps.asker)(provider_id)?;
        Some((platform, asker))
    }

    async fn drain(self: Arc<Self>, provider_id: String) {
        loop {
            let Some((platform, asker)) = self.asking(&provider_id) else { break };
            let slice = self.not_asked(&provider_id, &platform, LIKED_CHECK_SLICE);
            if slice.is_empty() {
                break;
            }
            {
                let mut platform_state = platform.lock();
                for id in &slice {
                    platform_state.asked.insert(js_string(id));
                }
            }
            let user_id = platform.lock().user_id.clone();
            let read = (self.deps.begin_liked_read)(&provider_id, &user_id);
            let states = match asker(slice.clone()).await {
                Ok(states) => states,
                Err(_) => {
                    platform.lock().stopped = true;
                    continue;
                }
            };
            let still_current =
                self.inner.lock().partial.get(&provider_id).is_some_and(|current| Arc::ptr_eq(current, &platform));
            if !still_current {
                continue;
            }
            let liked = slice
                .iter()
                .filter(|id| states.get(js_string(id)).and_then(Value::as_bool) == Some(true))
                .cloned()
                .collect();
            let not_liked = slice
                .iter()
                .filter(|id| states.get(js_string(id)).and_then(Value::as_bool) == Some(false))
                .cloned()
                .collect();
            (self.deps.apply_liked_check)(read, liked, not_liked);
        }
        self.inner.lock().draining.remove(&provider_id);
    }

    fn check(self: &Arc<Self>, provider_id: &str) {
        let should_start = self.inner.lock().draining.insert(provider_id.to_owned());
        if should_start {
            let this = self.clone();
            let provider_id = provider_id.to_owned();
            tokio::spawn(async move { this.drain(provider_id).await });
        }
    }

    /// Updates the songs being played and queued, the one playing first.
    pub fn songs_in_play(self: &Arc<Self>, songs: Vec<SongInPlay>) {
        let providers = {
            let mut inner = self.inner.lock();
            inner.in_play = songs;
            inner.partial.keys().cloned().collect::<Vec<_>>()
        };
        for provider_id in providers {
            self.check(&provider_id);
        }
    }

    /// Notes an applied liked-id read. Whole reads end checking; partial reads start a fresh generation.
    pub fn liked_read(self: &Arc<Self>, provider_id: &str, user_id: Value, whole: bool) {
        {
            let mut inner = self.inner.lock();
            if whole {
                inner.partial.remove(provider_id);
                return;
            }
            inner.partial.insert(
                provider_id.to_owned(),
                Arc::new(Mutex::new(PlatformChecks { user_id, asked: HashSet::new(), stopped: false })),
            );
        }
        self.check(provider_id);
    }
}
