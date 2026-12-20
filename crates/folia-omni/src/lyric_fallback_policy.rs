// Anonymous lyric-fallback switch and routing policy; gate/storage/event mechanics are injected.

use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub const LYRIC_FALLBACK_ENABLED_KEY: &str = "lyric_fallback_enabled";

pub type FallbackFuture = Pin<Box<dyn Future<Output = Result<Value, LyricFallbackGateError>> + Send>>;
type FallbackCall = dyn Fn(Vec<Value>) -> FallbackFuture + Send + Sync;

#[derive(Clone)]
pub struct LyricFallbackAccess {
    pub search: Arc<FallbackCall>,
    pub fetch: Arc<FallbackCall>,
    pub get_chorus_ranges: Arc<FallbackCall>,
    pub get_song_detail: Arc<FallbackCall>,
}

impl LyricFallbackAccess {
    pub fn new(
        search: impl Fn(Vec<Value>) -> FallbackFuture + Send + Sync + 'static,
        fetch: impl Fn(Vec<Value>) -> FallbackFuture + Send + Sync + 'static,
        get_chorus_ranges: impl Fn(Vec<Value>) -> FallbackFuture + Send + Sync + 'static,
        get_song_detail: impl Fn(Vec<Value>) -> FallbackFuture + Send + Sync + 'static,
    ) -> Self {
        Self {
            search: Arc::new(search),
            fetch: Arc::new(fetch),
            get_chorus_ranges: Arc::new(get_chorus_ranges),
            get_song_detail: Arc::new(get_song_detail),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricFallbackGateError {
    pub reason: String,
    pub message: String,
}

impl LyricFallbackGateError {
    fn off(id: &str) -> Self {
        Self { reason: "off".to_owned(), message: format!("{id}: the fallback is off") }
    }
}

pub trait LyricFallbackGate {
    fn paused(&self, platform_id: &str) -> bool;
    fn source_paused(&self, platform_id: &str) -> bool;
    fn reach(&self, platform_id: &str, access: LyricFallbackAccess, priority: &str) -> LyricFallbackAccess;
    fn note_source_outcome(&self, platform_id: &str, outcome: &str);
}

pub struct LyricFallbackPolicy<'a> {
    pub gate: &'a dyn LyricFallbackGate,
    pub build_platforms: Arc<Vec<String>>,
    pub switch_on: Arc<dyn Fn() -> bool + Send + Sync>,
    pub onboarding_owed: Arc<dyn Fn() -> bool + Send + Sync>,
    pub source_disabled: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

impl LyricFallbackPolicy<'_> {
    pub fn allowed(&self, platform_id: &str) -> bool {
        self.build_platforms.iter().any(|id| id == platform_id) && (self.switch_on)() && !(self.onboarding_owed)()
    }

    pub fn callable(&self, platform_id: &str) -> bool {
        self.allowed(platform_id) && !(self.source_disabled)(platform_id)
    }

    fn checked(&self, platform_id: &str, access: LyricFallbackAccess) -> LyricFallbackAccess {
        let wrap = |method: Arc<FallbackCall>| {
            let id = platform_id.to_owned();
            let build_platforms = self.build_platforms.clone();
            let switch_on = self.switch_on.clone();
            let onboarding_owed = self.onboarding_owed.clone();
            let source_disabled = self.source_disabled.clone();
            Arc::new(move |args: Vec<Value>| {
                let callable = build_platforms.iter().any(|platform| platform == &id)
                    && (switch_on)()
                    && !(onboarding_owed)()
                    && !(source_disabled)(&id);
                if callable {
                    method(args)
                } else {
                    let error = LyricFallbackGateError::off(&id);
                    Box::pin(async move { Err(error) }) as FallbackFuture
                }
            }) as Arc<FallbackCall>
        };
        LyricFallbackAccess {
            search: wrap(access.search.clone()),
            fetch: wrap(access.fetch.clone()),
            get_chorus_ranges: wrap(access.get_chorus_ranges.clone()),
            get_song_detail: wrap(access.get_song_detail.clone()),
        }
    }

    pub fn availability(&self, platform_id: &str) -> &'static str {
        if !self.allowed(platform_id) {
            return "off";
        }
        if self.gate.paused(platform_id) { "paused" } else { "on" }
    }

    pub fn source_paused(&self, platform_id: &str) -> bool {
        self.gate.source_paused(platform_id)
    }

    pub fn reach(&self, platform_id: &str, access: LyricFallbackAccess, priority: &str) -> LyricFallbackAccess {
        self.checked(platform_id, self.gate.reach(platform_id, self.checked(platform_id, access), priority))
    }

    pub fn note_source_outcome(&self, platform_id: &str, outcome: &str) {
        self.gate.note_source_outcome(platform_id, outcome);
    }
}

#[derive(Clone, Default)]
pub struct LyricFallbackSwitch {
    enabled: Arc<Mutex<bool>>,
    listeners: Arc<Mutex<Vec<Box<dyn FnMut() + Send>>>>,
}

impl LyricFallbackSwitch {
    pub fn new(stored_value: Option<&str>) -> Self {
        let enabled = stored_value.map(|value| value == "true").unwrap_or(true);
        Self { enabled: Arc::new(Mutex::new(enabled)), listeners: Default::default() }
    }

    pub fn is_on(&self) -> bool {
        *self.enabled.lock().unwrap()
    }

    pub fn set(&self, value: bool, write_storage: impl FnOnce(&str, &str)) -> bool {
        let mut enabled = self.enabled.lock().unwrap();
        if *enabled == value {
            return false;
        }
        *enabled = value;
        drop(enabled);
        write_storage(LYRIC_FALLBACK_ENABLED_KEY, if value { "true" } else { "false" });
        let listeners = self.listeners.lock().unwrap().len();
        for index in 0..listeners {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if let Some(listener) = self.listeners.lock().unwrap().get_mut(index) {
                    listener();
                }
            }));
            if result.is_err() {
                // The host logging boundary mirrors the upstream warning; listener isolation is the semantic part.
            }
        }
        true
    }

    pub fn subscribe(&self, listener: Box<dyn FnMut() + Send>) -> impl FnOnce() + use<> {
        self.listeners.lock().unwrap().push(listener);
        let listeners = self.listeners.clone();
        let index = listeners.lock().unwrap().len() - 1;
        move || {
            let mut listeners = listeners.lock().unwrap();
            if index < listeners.len() {
                listeners.remove(index);
            }
        }
    }
}
