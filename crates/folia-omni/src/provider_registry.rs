use folia_core::get_playback_source_ref;
use serde_json::{Value, json};
use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc};

pub const BUILT_IN_SOURCE_ORDER: [&str; 9] =
    ["netease", "kugou", "qq", "bodian", "ytm", "spotify", "appleMusic", "fnmusic", "lxmusic"];

pub type SongBoolCall = dyn Fn(&Value) -> Value + Send + Sync;
pub type SongRouteCall = dyn Fn(&Value) -> Option<String> + Send + Sync;
pub type SongValueCall = dyn Fn(&Value) -> Value + Send + Sync;
pub type AsyncSongBoolCall = dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<bool, Value>> + Send>> + Send + Sync;
pub type AsyncSongValueCall = dyn Fn(Value) -> Pin<Box<dyn Future<Output = Result<Value, Value>> + Send>> + Send + Sync;

#[derive(Default)]
pub struct ProviderRegistration {
    pub id: String,
    pub capabilities: Value,
    pub playback_present: bool,
    pub external_playback_present: bool,
    pub external_mount_present: bool,
    pub external_can_play: Option<Arc<SongBoolCall>>,
    pub route_of: Option<Arc<SongRouteCall>>,
    pub get_song_metadata: Option<Arc<SongValueCall>>,
    pub get_song_page_url: Option<Arc<SongValueCall>>,
    pub get_availability: Option<Arc<SongValueCall>>,
    pub get_replacement: Option<Arc<AsyncSongValueCall>>,
    pub get_played_song: Option<Arc<AsyncSongValueCall>>,
    pub can_resolve_song_catalog_refs: Option<Arc<SongValueCall>>,
    pub resolve_song_catalog_refs: Option<Arc<AsyncSongValueCall>>,
    pub item_kinds: Option<Value>,
    pub keep_audio_present: bool,
    pub has_kept_audio_present: bool,
    pub has_kept_audio: Option<Arc<AsyncSongBoolCall>>,
    pub keep_audio: Option<Arc<AsyncSongBoolCall>>,
}

impl ProviderRegistration {
    pub fn new(id: &str) -> Self {
        Self { id: id.to_owned(), capabilities: json!({}), ..Default::default() }
    }

    fn capability(&self, name: &str) -> bool {
        self.capabilities.get(name).and_then(Value::as_bool) == Some(true)
    }
}

pub type RegistryListener = Box<dyn FnMut() + Send>;

#[derive(Default)]
pub struct OnlineMusicProviderRegistry {
    providers: HashMap<String, ProviderRegistration>,
    registered_at: HashMap<String, u64>,
    registration_count: u64,
    version: u64,
    next_listener: u64,
    listeners: Vec<(u64, RegistryListener)>,
    starts_without_sources: bool,
}

impl OnlineMusicProviderRegistry {
    pub fn register(&mut self, provider: ProviderRegistration) {
        if self.starts_without_sources && BUILT_IN_SOURCE_ORDER.contains(&provider.id.as_str()) {
            return;
        }
        if !self.providers.contains_key(&provider.id) {
            self.registration_count += 1;
            self.registered_at.insert(provider.id.clone(), self.registration_count);
        }
        self.providers.insert(provider.id.clone(), provider);
        self.announce_change();
    }

    pub fn unregister(&mut self, provider_id: &str) {
        if self.providers.remove(provider_id).is_none() {
            return;
        }
        self.registered_at.remove(provider_id);
        self.announce_change();
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn subscribe(&mut self, listener: RegistryListener) -> u64 {
        self.next_listener += 1;
        let token = self.next_listener;
        self.listeners.push((token, listener));
        token
    }

    pub fn unsubscribe(&mut self, token: u64) {
        self.listeners.retain(|(id, _)| *id != token);
    }

    pub fn get(&self, provider_id: &str) -> Option<&ProviderRegistration> {
        self.providers.get(provider_id)
    }

    fn rank_of(&self, provider_id: &str) -> u64 {
        if let Some(index) = BUILT_IN_SOURCE_ORDER.iter().position(|id| *id == provider_id) {
            return index as u64;
        }
        BUILT_IN_SOURCE_ORDER.len() as u64 + self.registered_at.get(provider_id).copied().unwrap_or(0)
    }

    pub fn list_ids(&self) -> Vec<String> {
        let mut providers: Vec<&ProviderRegistration> = self.providers.values().collect();
        providers.sort_by_key(|provider| self.rank_of(&provider.id));
        providers.into_iter().map(|provider| provider.id.clone()).collect()
    }

    pub fn sort_ids(&self, ids: &[&str]) -> Vec<String> {
        let mut sorted: Vec<&str> = ids.to_vec();
        sorted.sort_by_key(|id| {
            if BUILT_IN_SOURCE_ORDER.contains(id) || self.providers.contains_key(*id) {
                self.rank_of(id)
            } else {
                u64::MAX
            }
        });
        sorted.into_iter().map(str::to_owned).collect()
    }

    pub fn require(&self, provider_id: &str) -> Result<&ProviderRegistration, OnlineRegistryError> {
        self.get(provider_id).ok_or_else(|| OnlineRegistryError {
            name: "OnlineProviderError".to_owned(),
            code: "unavailable".to_owned(),
            message: format!("Online music provider is not registered: {provider_id}"),
            provider_id: Some(provider_id.to_owned()),
        })
    }

    fn announce_change(&mut self) {
        self.version += 1;
        for (_, listener) in &mut self.listeners {
            listener();
        }
    }
}

#[derive(Clone, Debug)]
pub struct OnlineRegistryError {
    pub name: String,
    pub code: String,
    pub message: String,
    pub provider_id: Option<String>,
}

impl OnlineRegistryError {
    pub fn to_json(&self) -> Value {
        json!({"name":self.name,"message":self.message,"code":self.code,"providerId":self.provider_id})
    }
}

fn online_provider_for_song<'a>(
    registry: &'a OnlineMusicProviderRegistry,
    song: &Value,
) -> Option<&'a ProviderRegistration> {
    let source = get_playback_source_ref(song);
    (source.get("kind").and_then(Value::as_str) == Some("online"))
        .then(|| source.get("providerId").and_then(Value::as_str).and_then(|id| registry.get(id)))
        .flatten()
}

pub fn keeps_own_song_audio(registry: &OnlineMusicProviderRegistry, song: &Value) -> bool {
    online_provider_for_song(registry, song)
        .is_some_and(|provider| provider.keep_audio_present && provider.has_kept_audio_present)
}

pub async fn has_provider_kept_song_audio(registry: &OnlineMusicProviderRegistry, song: &Value, url: &str) -> bool {
    let Some(call) = online_provider_for_song(registry, song).and_then(|provider| provider.has_kept_audio.as_ref())
    else {
        return false;
    };
    call(url.to_owned()).await.unwrap_or(false)
}

pub async fn keep_provider_song_audio<A, AFut>(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    url: &str,
    announce_cache_limit: A,
) -> bool
where
    A: FnOnce() -> AFut,
    AFut: Future<Output = ()>,
{
    announce_cache_limit().await;
    let Some(call) = online_provider_for_song(registry, song).and_then(|provider| provider.keep_audio.as_ref()) else {
        return false;
    };
    call(url.to_owned()).await.unwrap_or(false)
}

pub fn can_play_online_music_song(registry: &OnlineMusicProviderRegistry, song: &Value) -> bool {
    let Some(provider) = online_provider_for_song(registry, song) else { return false };
    (provider.capability("playback") && provider.playback_present)
        || (provider.capability("externalPlayback")
            && provider.external_playback_present
            && provider.external_can_play.as_ref().is_none_or(|can_play| can_play(song) != Value::Bool(false)))
}

pub fn can_play_song_externally(registry: &OnlineMusicProviderRegistry, song: &Value) -> bool {
    let Some(provider) = online_provider_for_song(registry, song) else { return false };
    provider.capability("externalPlayback")
        && provider.external_playback_present
        && provider.route_of.as_ref().and_then(|route_of| route_of(song)).as_deref() != Some("audio")
}

pub fn plays_song_on_surface(registry: &OnlineMusicProviderRegistry, song: &Value) -> bool {
    let Some(provider) = online_provider_for_song(registry, song) else { return false };
    can_play_song_externally(registry, song)
        && provider.external_mount_present
        && provider.route_of.as_ref().and_then(|route_of| route_of(song)).as_deref() == Some("surface")
}

pub fn require_online_music_provider_for_song<'a>(
    registry: &'a OnlineMusicProviderRegistry,
    song: &Value,
) -> Result<&'a ProviderRegistration, OnlineRegistryError> {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return Err(OnlineRegistryError {
            name: "OnlineProviderError".to_owned(),
            code: "unsupported".to_owned(),
            message: format!(
                "Song is not from an online provider: {}",
                source.get("kind").and_then(Value::as_str).unwrap_or("")
            ),
            provider_id: None,
        });
    }
    registry.require(source.get("providerId").and_then(Value::as_str).unwrap_or(""))
}
