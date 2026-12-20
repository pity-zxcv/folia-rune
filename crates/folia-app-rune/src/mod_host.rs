// UI-thread bridge behind the production Folium host. Runtime worker threads read only snapshots and
// enqueue mutations; Shell alone owns the playback, navigation and settings state those mutations change.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

use folia_core::{Lyrics, OnlineId, Repeat, Track};
use folia_mods_runtime::{HostCall, HostError, ModRuntime, RuntimeHost, SharedHost, SourceRegistration};
use folia_player::PlayerState;
use serde_json::{Value, json};

use folia_visualizer::folium_metadata;

#[derive(Debug, Clone, Default)]
pub struct ModVisualizerSnapshot {
    pub render_quality: folia_core::LyricRenderQuality,
    pub mode: String,
    pub random_per_song: bool,
    pub tuning_tables: std::collections::BTreeMap<String, toml::Value>,
    pub smart_beat: folia_store::SmartBeatSettings,
    pub background: String,
    pub animation_intensity: folia_core::AnimationIntensity,
    pub modes: Vec<Value>,
    pub backgrounds: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModThemeOverrideSnapshot {
    pub mod_id: String,
    pub mod_name: String,
    pub theme: folia_store::DualTheme,
}

#[derive(Debug, Clone, Default)]
pub struct ModHostSnapshot {
    pub state: Option<PlayerState>,
    pub position: f64,
    pub position_wall_clock_ms: u64,
    pub published: bool,
    pub duration: f64,
    pub current: Option<Track>,
    pub queue: Vec<Track>,
    pub queue_current: Option<usize>,
    pub queue_revision: u64,
    pub queue_is_fm: bool,
    pub volume: f32,
    pub muted: bool,
    pub repeat: Repeat,
    pub liked: bool,
    pub can_like: bool,
    pub lyrics: Option<Lyrics>,
    pub lyrics_key: u64,
    pub visualizer: ModVisualizerSnapshot,
    pub equalizer: folia_core::EqualizerSettings,
    pub equalizer_writable: bool,
    pub theme: Option<folia_core::Theme>,
    pub daylight: bool,
    pub theme_override: Option<ModThemeOverrideSnapshot>,
    pub theme_writable: bool,
    pub mod_names: BTreeMap<String, String>,
    pub language: String,
}

impl ModHostSnapshot {
    fn version(&self) -> String {
        format!("q-{}-{}", self.queue_revision, if self.queue_is_fm { "fm" } else { "queue" })
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ModHostCommand {
    Play,
    Pause,
    Toggle,
    Seek(f64),
    SeekToLyricTime(f64),
    Next,
    Previous,
    SetVolume(f32),
    SetMuted(bool),
    SetLoopMode(Repeat),
    ShuffleQueue,
    ToggleLike,
    PlaySong(Track),
    EnqueueSong(Track),
    PlayQueueItem(usize),
    RemoveFromQueue(Vec<usize>),
    ClearQueue,
    ReplaceQueue(String, Vec<Track>),
    InsertIntoQueue(Vec<Track>, bool),
    Toast(String, Option<String>, Option<u64>),
    OpenPlayerPanel(Option<String>),
    OpenHomeTab(String),
    Navigate(String),
    OpenVolume,
    Back,
    RefreshLyrics,
    SetVisualizerMode(String, String),
    SetVisualizerTuning(String, String, BTreeMap<String, Value>),
    SetBeatEffects(String, BTreeMap<String, Value>),
    SetBackground(String, String),
    SetAnimationIntensity(String, folia_core::AnimationIntensity),
    SetRenderQuality(String, folia_core::LyricRenderQuality),
    SetEqualizerMode(String, String, String),
    ApplyEqualizerCurve(String, [f32; 10]),
    ReleaseEqualizerCurve(String),
    ApplyThemeOverride(String, folia_store::DualTheme),
    ReleaseThemeOverride(String),
}

/// Raised when a mod worker queues a command, so the shell's platform watcher wakes it only then.
static COMMANDS_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn commands_pending() -> bool {
    COMMANDS_PENDING.load(std::sync::atomic::Ordering::Acquire)
}

#[derive(Clone, Default)]
pub struct ModHostBridge {
    inner: Arc<ModHostBridgeInner>,
}

#[derive(Default)]
struct ModHostBridgeInner {
    snapshot: RwLock<ModHostSnapshot>,
    commands: Mutex<Vec<ModHostCommand>>,
}

impl ModHostBridge {
    pub fn publish(&self, update: impl FnOnce(&mut ModHostSnapshot)) {
        let mut snapshot = self.inner.snapshot.write().unwrap_or_else(|error| error.into_inner());
        snapshot.published = true;
        update(&mut snapshot);
    }

    pub fn snapshot(&self) -> ModHostSnapshot {
        self.inner.snapshot.read().unwrap_or_else(|error| error.into_inner()).clone()
    }

    fn enqueue(&self, command: ModHostCommand) {
        self.inner.commands.lock().unwrap_or_else(|error| error.into_inner()).push(command);
        COMMANDS_PENDING.store(true, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn drain_commands(&self) -> Vec<ModHostCommand> {
        COMMANDS_PENDING.store(false, std::sync::atomic::Ordering::Release);
        std::mem::take(&mut *self.inner.commands.lock().unwrap_or_else(|error| error.into_inner()))
    }
}

/// The production host facade. Storage, secrets and network stay in `base`; UI-facing services read this
/// bridge. A missing piece of state is represented honestly instead of guessed.
#[derive(Clone)]
struct OnlineRuntimeAccess {
    omni: folia_omni::Omni,
    runtime: tokio::runtime::Handle,
}

#[derive(Clone)]
enum OmniCursorItems {
    Tracks(Vec<Track>),
    Collections(Vec<folia_omni::Collection>),
}

#[derive(Clone)]
struct OmniResolveCacheEntry {
    song: Option<Track>,
    at_ms: u64,
    order: u64,
}

#[derive(Clone)]
struct OmniSearchCursor {
    method: String,
    provider: String,
    subject: String,
    items: OmniCursorItems,
    start: usize,
    provider_offset: u32,
    provider_has_more: bool,
    limit: u32,
    total: Option<u64>,
    use_order: u64,
}

pub struct UiRuntimeHost {
    base: SharedHost,
    bridge: ModHostBridge,
    visualizer_writes: Mutex<BTreeMap<(String, &'static str), VecDeque<u128>>>,
    online: Mutex<Option<OnlineRuntimeAccess>>,
    omni_cursors: Mutex<BTreeMap<String, OmniSearchCursor>>,
    omni_cursor_counter: Mutex<u64>,
    omni_resolve_cache: Mutex<BTreeMap<String, OmniResolveCacheEntry>>,
    omni_resolve_cache_counter: Mutex<u64>,
    data_dir: Mutex<Option<std::path::PathBuf>>,
    account_salt: Mutex<Option<String>>,
    account_keys: Mutex<BTreeMap<String, String>>,
    rpc_router: Mutex<Option<Arc<folia_mods_runtime::main_entry_host::MainRpcRouter>>>,
    source_runtimes: RwLock<BTreeMap<String, ModRuntime>>,
    source_registrations: RwLock<BTreeMap<String, SourceRegistration>>,
    platform_quota: Mutex<folia_mods::FoliumRequestQuota>,
}

impl UiRuntimeHost {
    pub fn new(base: SharedHost, bridge: ModHostBridge) -> Self {
        Self {
            base,
            bridge,
            visualizer_writes: Mutex::new(BTreeMap::new()),
            online: Mutex::new(None),
            omni_cursors: Mutex::new(BTreeMap::new()),
            omni_cursor_counter: Mutex::new(0),
            omni_resolve_cache: Mutex::new(BTreeMap::new()),
            omni_resolve_cache_counter: Mutex::new(0),
            data_dir: Mutex::new(None),
            account_salt: Mutex::new(None),
            account_keys: Mutex::new(BTreeMap::new()),
            rpc_router: Mutex::new(None),
            source_runtimes: RwLock::new(BTreeMap::new()),
            source_registrations: RwLock::new(BTreeMap::new()),
            platform_quota: Mutex::new(folia_mods::FoliumRequestQuota::default()),
        }
    }

    /// Client-to-main rpc routing: the same router the runtime manager hands to
    /// main entries, so `folium.rpc.call` in a client reaches the mod's own
    /// `api.rpc.handle` handlers — upstream's renderer-to-mod-process IPC shape.
    pub fn set_rpc_router(&self, router: Arc<folia_mods_runtime::main_entry_host::MainRpcRouter>) {
        *self.rpc_router.lock().unwrap_or_else(|error| error.into_inner()) = Some(router);
    }

    pub fn set_online(&self, omni: folia_omni::Omni, runtime: tokio::runtime::Handle) {
        *self.online.lock().unwrap_or_else(|error| error.into_inner()) = Some(OnlineRuntimeAccess { omni, runtime });
    }

    /// Live source-capability handles for experimental platform.raw. The supervisor replaces the whole
    /// set after every differential reload; the runtime worker boundary itself stays synchronous.
    pub fn replace_source_runtime_handles(&self, runtimes: Vec<(String, ModRuntime)>, registrations: Vec<SourceRegistration>) {
        *self.source_runtimes.write().unwrap_or_else(|error| error.into_inner()) = runtimes.into_iter().collect();
        *self.source_registrations.write().unwrap_or_else(|error| error.into_inner()) =
            registrations.into_iter().map(|registration| (registration.host_id.clone(), registration)).collect();
    }

    pub fn set_data_dir(&self, data_dir: std::path::PathBuf) {
        *self.data_dir.lock().unwrap_or_else(|error| error.into_inner()) = Some(data_dir);
    }

    fn account_salt(&self) -> String {
        if let Some(salt) = self.account_salt.lock().unwrap_or_else(|error| error.into_inner()).clone() {
            return salt;
        }
        let data_dir = self.data_dir.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let path = data_dir.map(|dir| dir.join("folia_folium_account_salt_v1"));
        let mut salt = path.as_ref().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default().trim().to_owned();
        if !(salt.len() == 32 && salt.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())) {
            let mut bytes = [0u8; 16];
            if getrandom::getrandom(&mut bytes).is_err() {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
                bytes.copy_from_slice(&now.to_le_bytes());
            }
            salt = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
            if let Some(path) = path.as_ref()
                && let Some(parent) = path.parent()
            {
                let _ = std::fs::create_dir_all(parent);
                let _ = std::fs::write(path, &salt);
            }
        }
        *self.account_salt.lock().unwrap_or_else(|error| error.into_inner()) = Some(salt.clone());
        salt
    }

    fn account_key(&self, provider: &str, user: &str) -> String {
        let cache_key = format!("{provider}
{user}");
        if let Some(key) = self.account_keys.lock().unwrap_or_else(|error| error.into_inner()).get(&cache_key).cloned() {
            return key;
        }
        let digest = <sha2::Sha256 as sha2::Digest>::digest(format!("{}
{}", self.account_salt(), cache_key).as_bytes());
        let key = digest.iter().map(|byte| format!("{byte:02x}")).collect::<String>()[..32].to_owned();
        self.account_keys.lock().unwrap_or_else(|error| error.into_inner()).insert(cache_key, key.clone());
        key
    }

    pub(crate) fn folium_account_state(&self, omni: &folia_omni::Omni, provider: &str) -> Value {
        if provider.is_empty() || !omni.folium_provider_summaries().iter().any(|summary| summary.get("providerId").and_then(Value::as_str) == Some(provider)) {
            return Value::Null;
        }
        let cached = omni.provider_account(provider);
        let status = if !omni.provider_requires_account(provider) {
            "signed-out"
        } else if cached.user.is_some() {
            "signed-in"
        } else if cached.status == "anonymous" {
            "signed-out"
        } else {
            "unknown"
        };
        let user = if status == "signed-in" { cached.user.clone() } else { None };
        json!({
            "providerId": provider,
            "status": status,
            "user": user.as_ref().map(|user| {
                let mut object = json!({"nickname": user.nickname});
                if let Some(avatar) = user.avatar_url.as_ref().filter(|avatar| !avatar.is_empty()) {
                    object["avatarUrl"] = json!(avatar);
                }
                object
            }),
            "accountKey": user.as_ref().map(|user| self.account_key(provider, &user.id)),
        })
    }

    fn account(&self, call: &HostCall) -> Result<Value, HostError> {
        let access = self.online_access()?;
        match call.action.as_str() {
            "getState" => {
                let provider = call.payload.get("providerId").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| access.omni.active_provider_id());
                Ok(self.folium_account_state(&access.omni, &provider))
            }
            _ => Err(HostError::unavailable("account")),
        }
    }

    /// `api.runtime.getPlaybackSnapshot`: the public playback picture main entries read. The shell
    /// publishes position at most a few hundred milliseconds apart; while playing, upstream advances it
    /// by wall time since that push.
    pub fn main_playback_snapshot(&self) -> Value {
        let snapshot = self.bridge.snapshot();
        if !snapshot.published {
            return Value::Null;
        }
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let mut position = snapshot.position;
        if snapshot.state == Some(PlayerState::Playing) && snapshot.position_wall_clock_ms != 0 {
            position += now_ms.saturating_sub(snapshot.position_wall_clock_ms) as f64 / 1000.0;
            if snapshot.duration > 0.0 {
                position = position.min(snapshot.duration);
            }
        }
        json!({
            "song": snapshot.current.as_ref().map(track_json).unwrap_or(Value::Null),
            "state": match snapshot.state {
                Some(PlayerState::Playing) => "playing",
                Some(PlayerState::Paused) => "paused",
                _ => "stopped",
            },
            "position": position,
            "duration": snapshot.duration,
            "lines": snapshot.lyrics.as_ref().map(|lyrics| lyrics.lines.iter().map(line_json).collect::<Vec<_>>()).unwrap_or_default(),
            "theme": snapshot.theme.as_ref().map(|theme| theme_json(theme, snapshot.daylight)).unwrap_or(Value::Null),
            "visualizerMode": if snapshot.visualizer.mode.is_empty() { Value::Null } else { json!(snapshot.visualizer.mode) },
            "volume": snapshot.volume,
            "muted": snapshot.muted,
            "loopMode": loop_mode_name(snapshot.repeat),
        })
    }

    fn raw_registration(&self, provider: &str) -> Option<SourceRegistration> {
        let registrations = self.source_registrations.read().unwrap_or_else(|error| error.into_inner());
        registrations
            .get(provider)
            .or_else(|| registrations.values().find(|registration| registration.local_id == provider))
            .filter(|registration| registration.capabilities.contains_key("raw@1"))
            .cloned()
    }

    fn raw_meta(registration: &SourceRegistration) -> Value {
        registration
            .definition
            .pointer("/declarationMeta/capabilities/raw@1")
            .cloned()
            .unwrap_or_else(|| json!({}))
    }

    fn invoke_raw_member(&self, registration: &SourceRegistration, member: &str, args: Vec<Value>) -> Result<Value, HostError> {
        let runtime = self
            .source_runtimes
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .get(&registration.mod_id)
            .cloned()
            .ok_or_else(|| HostError::unavailable("experimental.platform"))?;
        runtime.invoke_source(registration, "raw@1", member, args).map_err(|error| HostError::new(error.to_string()))
    }

    /// The production transport of experimental platform.raw. Validation follows upstream's order:
    /// unsupported, endpoint-denied, read/write permission, caller params, provider param rules,
    /// quota, then the account-key comparison around the provider call.
    fn experimental_platform(&self, call: &HostCall) -> Result<Value, HostError> {
        let provider = call.payload.get("provider").and_then(Value::as_str).unwrap_or_default();
        let Some(registration) = self.raw_registration(provider) else {
            return if call.action == "describe" { Ok(json!({"supported":false})) } else { Err(HostError::new("unsupported")) };
        };
        let meta = Self::raw_meta(&registration);
        let backend = meta.get("backend").cloned().unwrap_or_else(|| json!({"name":"","version":""}));
        if call.action == "describe" {
            return Ok(json!({"supported":true,"backend":backend}));
        }
        if call.action != "request" {
            return Err(HostError::unavailable("experimental.platform"));
        }
        let endpoint = call.payload.get("endpoint").and_then(Value::as_str).unwrap_or_default();
        if provider.is_empty() || endpoint.is_empty() {
            return Err(HostError::new("invalid-arguments: providerId and endpoint must be strings"));
        }
        let rule = self
            .invoke_raw_member(&registration, "describeEndpoint", vec![json!(endpoint)])
            .map_err(|_| HostError::new("endpoint-denied"))?;
        if rule.is_null() || rule.get("access").and_then(Value::as_str) == Some("denied") {
            return Err(HostError::new("endpoint-denied"));
        }
        let access = rule.get("access").and_then(Value::as_str).unwrap_or("read");
        let permissions = call.payload.get("_permissions").and_then(Value::as_array).cloned().unwrap_or_default();
        let has_permission = |permission: String| permissions.iter().any(|present| present.as_str() == Some(permission.as_str()));
        let read = format!("platform.{provider}.read");
        if !has_permission(read.clone()) {
            return Err(HostError::new(format!("permission-denied:{read}")));
        }
        if access == "write" {
            let write = format!("platform.{provider}.write");
            if !has_permission(write.clone()) {
                return Err(HostError::new(format!("permission-denied:{write}")));
            }
        }
        let params = call.payload.get("params").cloned().unwrap_or_else(|| json!({}));
        let reserved = meta.get("reservedParams").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        if let Err(error) = folia_mods::check_platform_raw_params(Some(&params), &reserved) {
            return Err(HostError::new(error.get("message").and_then(Value::as_str).unwrap_or("invalid-params")));
        }
        if registration.capabilities.get("raw@1").is_some_and(|members| members.iter().any(|member| member == "checkParams")) {
            let problem = self.invoke_raw_member(&registration, "checkParams", vec![json!(endpoint), params.clone()])?;
            if let Some(problem) = problem.as_str().filter(|problem| !problem.is_empty()) {
                return Err(HostError::new(format!("invalid-params: {problem}")));
            }
        }

        // Upstream `platformRaw.ts` runs every request through `runFoliumRequest` with
        // `origin: 'host'` and `perSource: false`: the per-mod minute/at-once allowance applies,
        // the per-source allowance across all mods does not, and unlike the `folium.omni` gate
        // there is no owns-source bypass — a source mod calling its own platform is counted too.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let (quota_id, start) = self.platform_quota.lock().unwrap_or_else(|error| error.into_inner()).submit(
            &call.mod_id,
            provider,
            folia_mods::FoliumSourceOrigin::Host,
            false,
            now,
            false,
        );
        match start {
            folia_mods::QuotaStart::RateLimited => return Err(HostError::new("rate-limited")),
            folia_mods::QuotaStart::Aborted => return Err(HostError::new("aborted")),
            folia_mods::QuotaStart::Started => {}
            folia_mods::QuotaStart::Queued => {
                let started = std::time::Instant::now();
                loop {
                    if self.platform_quota.lock().unwrap_or_else(|error| error.into_inner()).is_active(quota_id) {
                        break;
                    }
                    if started.elapsed().as_millis() as u64 >= folia_mods::HOLD_AT_MOST_MS {
                        self.platform_quota.lock().unwrap_or_else(|error| error.into_inner()).cancel_queued(quota_id);
                        return Err(HostError::new("aborted"));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
            }
        }

        let access_online = self.online.lock().unwrap_or_else(|error| error.into_inner()).clone();
        // `omni.requestProviderRaw`: an endpoint about the current user (`selfParam`) is filled with the
        // signed-in account's user id when the caller did not give it; nobody signed in is auth-required,
        // which the contract codes as not-signed-in because no session existed when the request was sent.
        let mut sent = params;
        if let Some(self_param) = rule.get("selfParam").and_then(Value::as_str).filter(|name| !name.is_empty())
            && sent.get(self_param).is_none()
        {
            let user_id = access_online
                .as_ref()
                .and_then(|access| access.omni.provider_account(&registration.host_id).user)
                .map(|user| user.id);
            match user_id {
                Some(user_id) => {
                    sent[self_param] = json!(user_id);
                }
                None => {
                    self.platform_quota.lock().unwrap_or_else(|error| error.into_inner()).finish(quota_id);
                    return Err(HostError::new("not-signed-in"));
                }
            }
        }
        let before_key = access_online.as_ref().map(|access| self.folium_account_state(&access.omni, &registration.host_id).get("accountKey").cloned().unwrap_or(Value::Null));
        let answer = self.invoke_raw_member(&registration, "request", vec![json!(endpoint), sent, Value::Null]);
        self.platform_quota.lock().unwrap_or_else(|error| error.into_inner()).finish(quota_id);
        let body = answer.map_err(|error| {
            let text = error.to_string();
            if text.contains("auth-required") {
                let signed_in = before_key.as_ref().and_then(|state| state.as_str()).is_some();
                HostError::new(if signed_in { "session-expired" } else { "not-signed-in" })
            } else if text.contains("subscription-required") {
                HostError::new("vip-required")
            } else if text.contains("unsupported") {
                HostError::new("unsupported")
            } else if text.contains("429") || text.contains("retryAfter") {
                HostError::new("rate-limited")
            } else {
                HostError::new("network")
            }
        })?;
        let after_key = access_online.as_ref().map(|access| self.folium_account_state(&access.omni, &registration.host_id).get("accountKey").cloned().unwrap_or(Value::Null));
        if before_key != after_key {
            return Err(HostError::new("account-changed"));
        }
        // `withoutCredentials` (rawResponse.ts): the shared credential field names at any depth and the
        // platform's own, both case-insensitive, are stripped before the answer leaves the host.
        let credential_fields = meta.get("credentialFields").and_then(Value::as_array).cloned().unwrap_or_default().iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        let body = folia_mods::strip_raw_credentials(&body, &credential_fields);
        Ok(json!({"body":body,"accountKey":after_key.unwrap_or(Value::Null)}))
    }

    fn online_access(&self) -> Result<OnlineRuntimeAccess, HostError> {
        self.online
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
            .ok_or_else(|| HostError::unavailable("omni"))
    }

    pub(crate) fn drop_resolved_songs(&self, provider: &str) {
        let prefix = format!("{provider}
");
        self.omni_resolve_cache.lock().unwrap_or_else(|error| error.into_inner()).retain(|key, _| !key.starts_with(&prefix));
    }

    fn read_resolved_song(&self, provider: &str, id: &str) -> Option<Option<Track>> {
        let key = format!("{provider}
{id}");
        let now = epoch_ms();
        let mut entries = self.omni_resolve_cache.lock().unwrap_or_else(|error| error.into_inner());
        let entry = entries.get(&key)?;
        if now.saturating_sub(entry.at_ms) >= 600_000 {
            entries.remove(&key);
            return None;
        }
        Some(entry.song.clone())
    }

    fn keep_resolved_song(&self, provider: &str, id: &str, song: Option<Track>) {
        let key = format!("{provider}
{id}");
        let mut counter = self.omni_resolve_cache_counter.lock().unwrap_or_else(|error| error.into_inner());
        *counter += 1;
        let order = *counter;
        drop(counter);
        let mut entries = self.omni_resolve_cache.lock().unwrap_or_else(|error| error.into_inner());
        entries.remove(&key);
        entries.insert(key, OmniResolveCacheEntry { song, at_ms: epoch_ms(), order });
        if entries.len() > 1000
            && let Some(oldest) = entries.iter().min_by_key(|(_, entry)| entry.order).map(|(key, _)| key.clone())
        {
            entries.remove(&oldest);
        }
    }

    fn mint_omni_cursor(&self, mut state: OmniSearchCursor) -> String {
        let mut counter = self.omni_cursor_counter.lock().unwrap_or_else(|error| error.into_inner());
        *counter += 1;
        let order = *counter;
        let cursor = format!("cursor-{}", base36(order));
        drop(counter);
        state.use_order = order;
        let mut cursors = self.omni_cursors.lock().unwrap_or_else(|error| error.into_inner());
        if cursors.len() >= 500
            && let Some(oldest) = cursors.iter().min_by_key(|(_, state)| state.use_order).map(|(cursor, _)| cursor.clone())
        {
            cursors.remove(&oldest);
        }
        cursors.insert(cursor.clone(), state);
        cursor
    }

    fn touch_omni_cursor(&self, cursor: &str) -> Option<OmniSearchCursor> {
        let mut counter = self.omni_cursor_counter.lock().unwrap_or_else(|error| error.into_inner());
        *counter += 1;
        let order = *counter;
        drop(counter);
        let mut cursors = self.omni_cursors.lock().unwrap_or_else(|error| error.into_inner());
        let state = cursors.get_mut(cursor)?;
        state.use_order = order;
        Some(state.clone())
    }

    fn omni_error(error: folia_omni::OmniError) -> HostError {
        match error {
            folia_omni::OmniError::Unsupported(_) => HostError::new("unsupported"),
            folia_omni::OmniError::Unavailable | folia_omni::OmniError::UnknownProvider(_) => HostError::new("unavailable"),
            folia_omni::OmniError::SignedOut => HostError::new("not-signed-in"),
            folia_omni::OmniError::SubscriptionRequired => HostError::new("vip-required"),
            _ => HostError::new("network"),
        }
    }

    fn omni_supports(omni: &folia_omni::Omni, provider: &str, capability: &str) -> bool {
        omni.folium_provider_summaries().iter().any(|summary| {
            summary.get("providerId").and_then(Value::as_str) == Some(provider)
                && summary.pointer(&format!("/supports/{capability}")).and_then(Value::as_bool) == Some(true)
        })
    }

    fn omni(&self, call: &HostCall) -> Result<Value, HostError> {
        let access = self.online_access()?;
        match call.action.as_str() {
            "listProviders" => Ok(Value::Array(access.omni.folium_provider_summaries())),
            "resolveSongs" => {
                let Some(keys) = call.payload.get("keys").and_then(Value::as_array) else { return Err(HostError::new("invalid-response")) };
                let mut resolved = vec![Value::Null; keys.len()];
                let mut groups = std::collections::BTreeMap::<String, Vec<(String, Vec<usize>)>>::new();
                for (index, key) in keys.iter().enumerate() {
                    let source = key.get("source").and_then(Value::as_str).unwrap_or_default();
                    let id = key.get("id").and_then(Value::as_str).unwrap_or_default();
                    if source.is_empty() || id.is_empty() || !Self::omni_supports(&access.omni, source, "resolve") {
                        resolved[index] = json!({"status":"unsupported"});
                        continue;
                    }
                    if let Some(kept) = self.read_resolved_song(source, id) {
                        resolved[index] = kept.as_ref().map(|track| {
                            let mut song = track_json(track);
                            song["ref"] = json!(format!("song-{}", ref_json(track)));
                            json!({"status":"found","song":song})
                        }).unwrap_or_else(|| json!({"status":"not-found"}));
                        continue;
                    }
                    let ids = groups.entry(source.to_owned()).or_default();
                    if let Some((_, indexes)) = ids.iter_mut().find(|(candidate, _)| candidate == id) {
                        indexes.push(index);
                    } else {
                        ids.push((id.to_owned(), vec![index]));
                    }
                }
                for (source, ids) in groups {
                    let lookup_ids = ids.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>();
                    match access.runtime.block_on(access.omni.song_details(&source, &lookup_ids)) {
                        Ok(lookups) => {
                            for (position, (id, indexes)) in ids.iter().enumerate() {
                                match lookups.get(position) {
                                    Some(folia_omni::SongDetailLookup::Found(track)) => self.keep_resolved_song(&source, id, Some(track.clone())),
                                    Some(folia_omni::SongDetailLookup::Missing) | None => self.keep_resolved_song(&source, id, None),
                                    _ => {}
                                }
                                let result = match lookups.get(position) {
                                    Some(folia_omni::SongDetailLookup::Found(track)) => {
                                        let mut song = track_json(track);
                                        song["ref"] = json!(format!("song-{}", ref_json(track)));
                                        json!({"status":"found","song":song})
                                    }
                                    Some(folia_omni::SongDetailLookup::Missing) | None => json!({"status":"not-found"}),
                                    Some(folia_omni::SongDetailLookup::Failed(folia_omni::OmniError::Unsupported(_))) => json!({"status":"unsupported"}),
                                    Some(folia_omni::SongDetailLookup::Failed(error)) => {
                                        let code = match error {
                                            folia_omni::OmniError::SignedOut => "auth-required",
                                            folia_omni::OmniError::Unavailable | folia_omni::OmniError::UnknownProvider(_) => "unavailable",
                                            folia_omni::OmniError::SubscriptionRequired => "subscription-required",
                                            _ => "network",
                                        };
                                        json!({"status":"failed","code":code})
                                    }
                                };
                                for index in indexes {
                                    resolved[*index] = result.clone();
                                }
                            }
                        }
                        Err(error) => {
                            let result = if matches!(error, folia_omni::OmniError::Unsupported(_) | folia_omni::OmniError::UnknownProvider(_) | folia_omni::OmniError::Unavailable) {
                                json!({"status":"unsupported"})
                            } else {
                                json!({"status":"failed","code":"network"})
                            };
                            for (_, indexes) in ids {
                                for index in indexes {
                                    resolved[index] = result.clone();
                                }
                            }
                        }
                    }
                }
                Ok(Value::Array(resolved))
            }
            "getAlbum" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Ok(Value::Null) };
                let Some(track) = track_from_ref(&Value::String(reference.to_owned())) else { return Ok(Value::Null) };
                let Some(song) = track.online.clone() else { return Ok(Value::Null) };
                if !Self::omni_supports(&access.omni, &song.provider, "albums") { return Err(HostError::new("unsupported")) }
                let catalog = access.runtime.block_on(access.omni.track_catalog(&track)).map_err(Self::omni_error)?;
                let Some(album) = catalog.album.filter(|album| !album.id.is_empty()) else { return Ok(Value::Null) };
                let name = if album.name.trim().is_empty() { track.album.clone().unwrap_or_default() } else { album.name.clone() };
                let cover_url = album.cover_url.clone().or_else(|| track.cover_url.clone());
                Ok(collection_json(&folia_omni::Collection { name, cover_url, ..album }, None))
            }
            "getArtists" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Ok(Value::Array(Vec::new())) };
                let Some(track) = track_from_ref(&Value::String(reference.to_owned())) else { return Ok(Value::Array(Vec::new())) };
                let Some(song) = track.online.clone() else { return Ok(Value::Array(Vec::new())) };
                if !Self::omni_supports(&access.omni, &song.provider, "artists") { return Err(HostError::new("unsupported")) }
                let catalog = access.runtime.block_on(access.omni.track_catalog(&track)).map_err(Self::omni_error)?;
                Ok(Value::Array(catalog.artists.iter().filter(|artist| !artist.id.is_empty()).map(|artist| {
                    collection_json(&folia_omni::Collection {
                        updated_at: None,
                        tracks_updated_at: None,
                        provider: song.provider.clone(),
                        id: artist.id.clone(),
                        kind: folia_omni::CollectionKind::Artist,
                        rank_range: None,
                        name: artist.name.clone(),
                        cover_url: None,
                        track_count: None,
                        album_count: None,
                        creator: None,
                        description: None,
                        published: None,
                        play_count: None,
                        owned: false,
                    }, None)
                }).collect()))
            }
            "resolveCollection" => {
                let key = call.payload.get("key").cloned().unwrap_or(Value::Null);
                let source = key.get("source").and_then(Value::as_str).unwrap_or_default();
                let kind = key.get("kind").and_then(Value::as_str).unwrap_or_default();
                let id = key.get("id").and_then(Value::as_str).unwrap_or_default();
                if source.is_empty() || id.is_empty() || !matches!(kind, "album" | "artist") { return Err(HostError::new("invalid-response")) }
                if !Self::omni_supports(&access.omni, source, if kind == "album" { "albums" } else { "artists" }) { return Err(HostError::new("unsupported")) }
                let online = OnlineId { provider: source.to_owned(), id: id.to_owned() };
                let collection = if kind == "album" {
                    access.runtime.block_on(access.omni.album(&online)).map_err(Self::omni_error)?
                } else {
                    let artist = access.runtime.block_on(access.omni.artist_detail(&online)).map_err(Self::omni_error)?;
                    folia_omni::Collection {
                        updated_at: None,
                        tracks_updated_at: None,
                        provider: artist.provider,
                        id: artist.id,
                        kind: folia_omni::CollectionKind::Artist,
                        rank_range: None,
                        name: artist.name,
                        cover_url: artist.picture_url,
                        track_count: None,
                        album_count: artist.album_count,
                        creator: None,
                        description: artist.description,
                        published: None,
                        play_count: None,
                        owned: false,
                    }
                };
                if collection.id.is_empty() || collection.name.trim().is_empty() { return Ok(Value::Null) }
                Ok(collection_json(&collection, None))
            }
            "describeSong" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Ok(Value::Null) };
                let Some(track) = track_from_ref(&Value::String(reference.to_owned())) else { return Ok(Value::Null) };
                if track.online.is_none() { return Ok(Value::Null) }
                let duration_ms = (track.duration.is_finite() && track.duration > 0.0).then_some(track.duration * 1000.0);
                let availability = access.runtime.block_on(access.omni.song_availability(&track)).unwrap_or_else(|_| json!({"state":"unknown"}));
                let state = availability.get("state").and_then(Value::as_str);
                let availability = if state == Some("playable") { "playable" }
                    else if state == Some("unavailable") { "taken-down" }
                    else if availability.get("reason").and_then(Value::as_str) == Some("restricted") { "restricted" }
                    else { "unknown" };
                let page_url = access.runtime.block_on(access.omni.song_page_url(&track)).unwrap_or_default();
                Ok(json!({
                    "durationMs": duration_ms,
                    "coverUrl": track.cover_url,
                    "availability": availability,
                    "pageUrl": page_url,
                }))
            }
            "searchSongs" => {
                let query = call.payload.get("query").and_then(Value::as_str).unwrap_or_default();
                let target = call
                    .payload
                    .get("providerId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| access.omni.active_provider_id());
                if target.is_empty() || !Self::omni_supports(&access.omni, &target, "search") {
                    return Err(HostError::new("unsupported"));
                }
                let page = call.payload.get("page").cloned().unwrap_or_else(|| json!({}));
                let cursor_value = page.get("cursor").and_then(Value::as_str);
                let mut state = if let Some(cursor) = cursor_value {
                    let Some(state) = self.touch_omni_cursor(cursor) else {
                        return Err(HostError::new("stale-ref"));
                    };
                    if state.method != "searchSongs" || state.provider != target || state.subject != query {
                        return Err(HostError::new("invalid-arguments: cursor is for another list"));
                    }
                    state
                } else {
                    OmniSearchCursor {
                        method: "searchSongs".to_owned(),
                        provider: target.clone(),
                        subject: query.to_owned(),
                        items: OmniCursorItems::Tracks(Vec::new()),
                        start: 0,
                        provider_offset: 0,
                        provider_has_more: true,
                        limit: page.get("limit").and_then(Value::as_u64).unwrap_or(30) as u32,
                        total: None,
                        use_order: 0,
                    }
                };
                let limit = state.limit as usize;
                let OmniCursorItems::Tracks(saved) = state.items.clone() else {
                    return Err(HostError::new("invalid-arguments: cursor is for another list"));
                };
                let mut available = saved;
                if available.len().saturating_sub(state.start) < limit && state.provider_has_more {
                    let omni = access.omni.clone();
                    let runtime = access.runtime.clone();
                    let provider = target.clone();
                    let asked_limit = state.limit;
                    let offset = state.provider_offset;
                    let answer = runtime.block_on(async move { omni.search(&provider, query, asked_limit, offset).await });
                    let answer = answer.map_err(Self::omni_error)?;
                    available = available[state.start..].to_vec();
                    state.start = 0;
                    available.extend(answer.items);
                    let next_offset = answer.next_offset;
                    state.provider_offset = next_offset;
                    state.provider_has_more = answer.has_more;
                    if answer.total.is_some() { state.total = answer.total }
                    if state.provider_has_more && available.len() > limit + 1000 {
                        let dropped = available.len() - (limit + 1000);
                        available.truncate(limit + 1000);
                        state.provider_offset = next_offset.saturating_sub(dropped as u32);
                    }
                }
                let end = (state.start + limit).min(available.len());
                let items = available[state.start..end].iter().map(track_json).collect::<Vec<_>>();
                state.start = end;
                state.items = OmniCursorItems::Tracks(available);
                let next_cursor = (state.start < match &state.items { OmniCursorItems::Tracks(items) => items.len(), OmniCursorItems::Collections(_) => 0 } || state.provider_has_more)
                    .then(|| self.mint_omni_cursor(state.clone()));
                Ok(json!({"items": items, "nextCursor": next_cursor, "total": state.total}))
            }
            "getTracks" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Err(HostError::new("stale-ref")) };
                let Some(collection) = collection_from_ref(reference) else { return Err(HostError::new("stale-ref")) };
                if !matches!(collection.kind, folia_omni::CollectionKind::Album | folia_omni::CollectionKind::Artist | folia_omni::CollectionKind::Playlist) {
                    return Err(HostError::new("invalid-arguments: getTracks takes album, artist or playlist"));
                }
                let capability = match collection.kind {
                    folia_omni::CollectionKind::Album => "albums",
                    folia_omni::CollectionKind::Artist => "artists",
                    _ => "catalog",
                };
                if !Self::omni_supports(&access.omni, &collection.provider, capability) {
                    return Err(HostError::new("unsupported"));
                }
                let page = call.payload.get("page").cloned().unwrap_or_else(|| json!({}));
                let subject = format!("{}:{}", match collection.kind {
                    folia_omni::CollectionKind::Album => "album",
                    folia_omni::CollectionKind::Artist => "artist",
                    _ => "playlist",
                }, collection.id);
                let cursor_value = page.get("cursor").and_then(Value::as_str);
                let mut state = if let Some(cursor) = cursor_value {
                    let Some(state) = self.touch_omni_cursor(cursor) else {
                        return Err(HostError::new("stale-ref"));
                    };
                    if state.method != "getTracks" || state.provider != collection.provider || state.subject != subject {
                        return Err(HostError::new("invalid-arguments: cursor is for another list"));
                    }
                    state
                } else {
                    OmniSearchCursor {
                        method: "getTracks".to_owned(),
                        provider: collection.provider.clone(),
                        subject: subject.clone(),
                        items: OmniCursorItems::Tracks(Vec::new()),
                        start: 0,
                        provider_offset: 0,
                        provider_has_more: true,
                        limit: page.get("limit").and_then(Value::as_u64).unwrap_or(50) as u32,
                        total: None,
                        use_order: 0,
                    }
                };
                let limit = state.limit as usize;
                let OmniCursorItems::Tracks(saved) = state.items.clone() else {
                    return Err(HostError::new("invalid-arguments: cursor is for another list"));
                };
                let mut available = saved;
                if available.len().saturating_sub(state.start) < limit && state.provider_has_more {
                    let omni = access.omni.clone();
                    let runtime = access.runtime.clone();
                    let online = OnlineId { provider: collection.provider.clone(), id: collection.id.clone() };
                    let is_album = matches!(collection.kind, folia_omni::CollectionKind::Album);
                    let asked_limit = state.limit;
                    let offset = state.provider_offset;
                    let is_playlist = matches!(collection.kind, folia_omni::CollectionKind::Playlist);
                    let answer = runtime.block_on(async move {
                        if is_playlist {
                            omni.collection_tracks(&collection, asked_limit, offset).await
                        } else if is_album {
                            omni.album_tracks(&online, asked_limit, offset).await
                        } else {
                            omni.artist_tracks(&online, asked_limit, offset).await
                        }
                    });
                    let answer = answer.map_err(Self::omni_error)?;
                    available = available[state.start..].to_vec();
                    state.start = 0;
                    available.extend(answer.items);
                    let next_offset = answer.next_offset;
                    state.provider_offset = next_offset;
                    state.provider_has_more = answer.has_more;
                    if answer.total.is_some() { state.total = answer.total }
                    if state.provider_has_more && available.len() > limit + 1000 {
                        let dropped = available.len() - (limit + 1000);
                        available.truncate(limit + 1000);
                        state.provider_offset = next_offset.saturating_sub(dropped as u32);
                    }
                }
                let end = (state.start + limit).min(available.len());
                let items = available[state.start..end].iter().map(track_json).collect::<Vec<_>>();
                state.start = end;
                state.items = OmniCursorItems::Tracks(available);
                let next_cursor = (state.start < match &state.items { OmniCursorItems::Tracks(items) => items.len(), OmniCursorItems::Collections(_) => 0 } || state.provider_has_more)
                    .then(|| self.mint_omni_cursor(state.clone()));
                Ok(json!({"items": items, "nextCursor": next_cursor, "total": state.total}))
            }
            "getArtistAlbums" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Err(HostError::new("stale-ref")) };
                let Some(artist) = collection_from_ref(reference) else { return Err(HostError::new("stale-ref")) };
                if !matches!(artist.kind, folia_omni::CollectionKind::Artist) {
                    return Err(HostError::new("invalid-arguments: getArtistAlbums takes artist"));
                }
                if !Self::omni_supports(&access.omni, &artist.provider, "artists") {
                    return Err(HostError::new("unsupported"));
                }
                let page = call.payload.get("page").cloned().unwrap_or_else(|| json!({}));
                let subject = format!("artist:{}", artist.id);
                let cursor_value = page.get("cursor").and_then(Value::as_str);
                let mut state = if let Some(cursor) = cursor_value {
                    let Some(state) = self.touch_omni_cursor(cursor) else {
                        return Err(HostError::new("stale-ref"));
                    };
                    if state.method != "getArtistAlbums" || state.provider != artist.provider || state.subject != subject {
                        return Err(HostError::new("invalid-arguments: cursor is for another list"));
                    }
                    state
                } else {
                    OmniSearchCursor {
                        method: "getArtistAlbums".to_owned(),
                        provider: artist.provider.clone(),
                        subject: subject.clone(),
                        items: OmniCursorItems::Collections(Vec::new()),
                        start: 0,
                        provider_offset: 0,
                        provider_has_more: true,
                        limit: page.get("limit").and_then(Value::as_u64).unwrap_or(50) as u32,
                        total: None,
                        use_order: 0,
                    }
                };
                let limit = state.limit as usize;
                let OmniCursorItems::Collections(saved) = state.items.clone() else {
                    return Err(HostError::new("invalid-arguments: cursor is for another list"));
                };
                let mut available = saved;
                if available.len().saturating_sub(state.start) < limit && state.provider_has_more {
                    let omni = access.omni.clone();
                    let runtime = access.runtime.clone();
                    let online = OnlineId { provider: artist.provider.clone(), id: artist.id.clone() };
                    let asked_limit = state.limit;
                    let offset = state.provider_offset;
                    let answer = runtime.block_on(async move { omni.artist_albums(&online, asked_limit, offset).await });
                    let answer = answer.map_err(Self::omni_error)?;
                    available = available[state.start..].to_vec();
                    state.start = 0;
                    available.extend(answer.items.into_iter().filter(|item| matches!(item.kind, folia_omni::CollectionKind::Album) && !item.name.trim().is_empty()));
                    let next_offset = answer.next_offset;
                    state.provider_offset = next_offset;
                    state.provider_has_more = answer.has_more;
                    if answer.total.is_some() { state.total = answer.total }
                    if state.provider_has_more && available.len() > limit + 1000 {
                        let dropped = available.len() - (limit + 1000);
                        available.truncate(limit + 1000);
                        state.provider_offset = next_offset.saturating_sub(dropped as u32);
                    }
                }
                let end = (state.start + limit).min(available.len());
                let items = available[state.start..end].iter().map(|collection| collection_json(collection, None)).collect::<Vec<_>>();
                state.start = end;
                state.items = OmniCursorItems::Collections(available);
                let next_cursor = (state.start < match &state.items { OmniCursorItems::Collections(items) => items.len(), OmniCursorItems::Tracks(_) => 0 } || state.provider_has_more)
                    .then(|| self.mint_omni_cursor(state.clone()));
                Ok(json!({"items": items, "nextCursor": next_cursor, "total": state.total}))
            }
            "getLyrics" => {
                let Some(reference) = call.payload.get("ref").and_then(Value::as_str) else { return Err(HostError::new("stale-ref")) };
                let Some(track) = track_from_ref(&Value::String(reference.to_owned())) else { return Err(HostError::new("stale-ref")) };
                let Some(online) = track.online.as_ref() else { return Err(HostError::new("unsupported")) };
                if !Self::omni_supports(&access.omni, &online.provider, "lyrics") {
                    return Err(HostError::new("unsupported"));
                }
                let omni = access.omni.clone();
                let runtime = access.runtime.clone();
                let result = runtime.block_on(async move { omni.provider_lyrics(&track).await }).map_err(Self::omni_error)?;
                let Some(result) = result else {
                    return Ok(json!({"lines": [], "isWordByWord": false, "isPureMusic": false}));
                };
                let host = lyrics_json(&result.lyrics);
                let lines = folia_mods::to_folium_lines(host.get("lines"));
                let has_lines = lines.as_array().is_some_and(|lines| !lines.is_empty());
                Ok(json!({
                    "lines": lines,
                    "isWordByWord": result.lyrics.word_timed && has_lines,
                    "isPureMusic": result.is_pure_music,
                }))
            }
            _ => Err(HostError::unavailable("omni")),
        }
    }

    fn playback(&self, call: &HostCall) -> Result<Value, HostError> {
        let snapshot = self.bridge.snapshot();
        match call.action.as_str() {
            "getState" => Ok(json!({
                "song": snapshot.current.as_ref().map(track_json).unwrap_or(Value::Null),
                "state": match snapshot.state {
                    Some(PlayerState::Playing) => "playing",
                    Some(PlayerState::Paused) => "paused",
                    _ => "stopped",
                },
                "position": snapshot.position,
                "duration": snapshot.duration,
                "liked": snapshot.liked,
                "canLike": snapshot.can_like,
            })),
            "getVolume" => Ok(json!({"volume": snapshot.volume, "muted": snapshot.muted})),
            "getLoopMode" => Ok(json!(loop_mode_name(snapshot.repeat))),
            "getQueue" => Ok(queue_json(&snapshot, &call.payload)),
            "play" => self.command(ModHostCommand::Play),
            "pause" => self.command(ModHostCommand::Pause),
            "toggle" => self.command(ModHostCommand::Toggle),
            "seek" => finite(&call.payload, "seconds").map(|seconds| self.command(ModHostCommand::Seek(seconds))).unwrap_or(Ok(json!(false))),
            "seekToLyricTime" => finite(&call.payload, "lyricSeconds").map(|seconds| self.command(ModHostCommand::SeekToLyricTime(seconds))).unwrap_or(Ok(json!(false))),
            "seekBy" => finite(&call.payload, "seconds").map(|seconds| self.command(ModHostCommand::Seek(snapshot.position + seconds))).unwrap_or(Ok(json!(false))),
            "next" => self.command(ModHostCommand::Next),
            "previous" => self.command(ModHostCommand::Previous),
            "setVolume" => finite(&call.payload, "volume").map(|volume| self.command(ModHostCommand::SetVolume(volume as f32))).unwrap_or(Ok(json!(false))),
            "setMuted" => self.command(ModHostCommand::SetMuted(call.payload.get("muted").and_then(Value::as_bool).unwrap_or(false))),
            "setLoopMode" => match call.payload.get("mode").and_then(Value::as_str) {
                Some("off") => self.command(ModHostCommand::SetLoopMode(Repeat::Off)),
                Some("all") => self.command(ModHostCommand::SetLoopMode(Repeat::All)),
                Some("one") => self.command(ModHostCommand::SetLoopMode(Repeat::One)),
                _ => Ok(json!(false)),
            },
            "shuffleQueue" => {
                if snapshot.queue_is_fm || snapshot.queue.len() < 2 { Ok(json!(false)) } else { self.command(ModHostCommand::ShuffleQueue) }
            }
            "toggleLike" => {
                if !snapshot.can_like { Ok(json!(false)) } else { self.command(ModHostCommand::ToggleLike) }
            }
            "playSong" | "playSongRef" | "enqueueSongRef" => {
                let value = if call.action == "playSong" { call.payload.get("song").cloned() } else { call.payload.get("ref").cloned() };
                let Some(track) = value.as_ref().and_then(track_from_value).or_else(|| value.as_ref().and_then(track_from_ref)) else {
                    return Ok(json!(false));
                };
                if call.action == "enqueueSongRef" { self.command(ModHostCommand::EnqueueSong(track)) } else { self.command(ModHostCommand::PlaySong(track)) }
            }
            "playQueueItem" => {
                let Some(index) = call.payload.get("index").and_then(Value::as_u64).map(|index| index as usize) else { return Ok(json!(false)) };
                if index >= snapshot.queue.len() || snapshot.queue_is_fm { return Ok(json!(false)) }
                if let Some(expected) = call.payload.get("expectedRef").and_then(Value::as_str) {
                    if snapshot.queue.get(index).map(track_json).and_then(|song| song.get("ref").and_then(Value::as_str).map(str::to_owned)).as_deref() != Some(expected) {
                        return Ok(json!(false));
                    }
                }
                self.command(ModHostCommand::PlayQueueItem(index))
            }
            "replaceQueue" => {
                let Some(expected) = call.payload.get("expectedVersion").and_then(Value::as_str) else {
                    return Err(HostError::unavailable("playback.replaceQueue"));
                };
                if expected != snapshot.version() {
                    return Ok(json!({"status":"refused","reason":"stale-version","version":snapshot.version(),"index":null,"retryAfterMs":null}));
                }
                let songs = call.payload.get("refs").and_then(Value::as_array).cloned().unwrap_or_default();
                if songs.len() > 5000 { return Err(HostError::unavailable("playback.replaceQueue")) }
                let tracks: Vec<Track> = songs.iter().filter_map(track_from_ref).collect();
                if tracks.len() != songs.len() {
                    let index = songs.iter().position(|song| track_from_ref(song).is_none()).unwrap_or(0);
                    return Ok(json!({"status":"refused","reason":"stale-ref","version":snapshot.version(),"index":index,"retryAfterMs":null}));
                }
                self.bridge.enqueue(ModHostCommand::ReplaceQueue(call.mod_id.clone(), tracks.clone()));
                let current_index = snapshot.current.as_ref().and_then(|current| {
                    tracks.iter().position(|track| same_track(track, current)).map(|index| index as i64)
                }).unwrap_or(-1);
                Ok(json!({
                    "status":"replaced",
                    "version":format!("q-{}-queue", snapshot.queue_revision.wrapping_add(1)),
                    "length":tracks.len(),
                    "currentIndex":current_index,
                }))
            }
            "insertIntoQueue" => {
                let songs = call.payload.get("songs").and_then(Value::as_array).cloned().unwrap_or_default();
                let tracks: Vec<Track> = songs.iter().filter_map(track_from_value).collect();
                if tracks.len() != songs.len() { return Ok(json!(false)) }
                let next = call.payload.pointer("/options/next").and_then(Value::as_bool).unwrap_or(false);
                self.command(ModHostCommand::InsertIntoQueue(tracks, next))
            }
            "removeFromQueue" => {
                let indexes = call.payload.get("ids").and_then(Value::as_array).cloned().unwrap_or_default().iter()
                    .filter_map(Value::as_u64).map(|index| index as usize).collect::<Vec<_>>();
                self.command(ModHostCommand::RemoveFromQueue(indexes))
            }
            "clearQueue" => self.command(ModHostCommand::ClearQueue),
            _ => Err(HostError::unavailable("playback")),
        }
    }

    fn command(&self, command: ModHostCommand) -> Result<Value, HostError> {
        self.bridge.enqueue(command);
        Ok(json!(true))
    }

    fn ui(&self, call: &HostCall) -> Result<Value, HostError> {
        match call.action.as_str() {
            "toast" | "notify" => {
                let message = call.payload.get("message").and_then(Value::as_str).unwrap_or_default();
                let options = call.payload.get("options");
                let kind = options.and_then(|options| options.get("type")).and_then(Value::as_str).map(str::to_owned);
                let duration = options.and_then(|options| options.get("durationMs")).and_then(Value::as_u64);
                self.command(ModHostCommand::Toast(message.to_owned(), kind, duration))
            }
            "openPlayerPanel" => self.command(ModHostCommand::OpenPlayerPanel(call.payload.get("tab").and_then(Value::as_str).map(str::to_owned))),
            "openHomeTab" => self.command(ModHostCommand::OpenHomeTab(call.payload.get("tabId").and_then(Value::as_str).unwrap_or_default().to_owned())),
            "navigate" => self.command(ModHostCommand::Navigate(call.payload.get("view").and_then(Value::as_str).unwrap_or("home").to_owned())),
            "openVolume" => Err(HostError::unavailable("ui.openVolume")),
            "back" => self.command(ModHostCommand::Back),
            _ => Err(HostError::unavailable("ui")),
        }
    }

    fn lyrics(&self, call: &HostCall) -> Result<Value, HostError> {
        match call.action.as_str() {
            "parse" => {
                let content = call.payload.get("content").or_else(|| call.payload.get("text")).and_then(Value::as_str).unwrap_or_default();
                if content.is_empty() { return Err(HostError::unavailable("lyrics.parse")) }
                let translation = call.payload.get("translationText").or_else(|| call.payload.get("translation")).and_then(Value::as_str).unwrap_or("");
                let romanization = call.payload.get("romanizationText").or_else(|| call.payload.get("romanization")).and_then(Value::as_str).unwrap_or("");
                let format = call.payload.get("format").and_then(Value::as_str).unwrap_or_default();
                if format == "awlrc" {
                    return Ok(lyrics_json(&folia_lyrics::parse_awlrc(content, translation, romanization)));
                }
                let format = match format {
                    "lrc" => folia_lyrics::Format::Lrc,
                    "enhanced-lrc" => folia_lyrics::Format::EnhancedLrc,
                    "vtt" => folia_lyrics::Format::Vtt,
                    "ttml" => folia_lyrics::Format::Ttml,
                    "yrc" => folia_lyrics::Format::Yrc,
                    "qrc" => folia_lyrics::Format::Qrc,
                    "krc" => folia_lyrics::Format::Krc,
                    _ => return Err(HostError::new("invalid-lyrics-track: format must be one of lrc, enhanced-lrc, yrc, qrc, krc, ttml, vtt, awlrc")),
                };
                Ok(lyrics_json(&folia_lyrics::parse(format, content, translation, romanization)))
            }
            "getLines" => Ok(self.bridge.snapshot().lyrics.as_ref().map(lyrics_json).and_then(|lyrics| lyrics.get("lines").cloned()).unwrap_or_else(|| json!([]))),
            "refresh" => self.command(ModHostCommand::RefreshLyrics),
            "getLineRenderEndTime" => Ok(folia_mods::get_line_render_end_time(call.payload.get("line").unwrap_or(&Value::Null))),
            "segmentWords" => Ok(folia_mods::folium_segment_words(call.payload.get("line").unwrap_or(&Value::Null))),
            "getRecentCompletedLine" => {
                let lines = call.payload.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
                let index = call.payload.get("lineIndex").and_then(Value::as_i64).unwrap_or(-1) as isize;
                let time = call.payload.get("time").and_then(Value::as_f64).unwrap_or(0.0);
                Ok(folia_mods::folium_get_recent_completed_line(&lines, index, time))
            }
            "getUpcomingLine" => {
                let lines = call.payload.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
                let index = call.payload.get("lineIndex").and_then(Value::as_i64).unwrap_or(-1) as isize;
                let time = call.payload.get("time").and_then(Value::as_f64).unwrap_or(0.0);
                Ok(folia_mods::folium_get_upcoming_line(&lines, index, time))
            }
            "getUpcomingLines" => {
                let lines = call.payload.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
                let index = call.payload.get("lineIndex").and_then(Value::as_i64).unwrap_or(-1) as isize;
                let count = call.payload.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
                Ok(folia_mods::folium_get_upcoming_lines(&lines, index, count))
            }
            "isPureMusicText" => Ok(json!(folia_mods::folium_is_pure_music_text(call.payload.get("text").and_then(Value::as_str)))),
            _ => Err(HostError::unavailable("lyrics")),
        }
    }
}

impl UiRuntimeHost {
    fn visualizer(&self, call: &HostCall) -> Result<Value, HostError> {
        let snapshot = self.bridge.snapshot();
        let visualizer = snapshot.visualizer;
        let validate_only = call.payload.get("_validateOnly").and_then(Value::as_bool).unwrap_or(false);
        match call.action.as_str() {
            "getRenderQuality" => Ok(render_quality_json(visualizer.render_quality)),
            "setRenderQuality" => {
                let patch = call.payload.get("patch").cloned().unwrap_or(Value::Null);
                let checked = checked_render_quality(&patch)?;
                if validate_only { return Ok(json!({"ok":true})); }
                let current = visualizer.render_quality;
                let next = folia_core::LyricRenderQuality {
                    scale: checked.get("scale").and_then(Value::as_f64).map(|value| value as f32).unwrap_or(current.scale),
                    antialias: checked.get("antialias").and_then(Value::as_str).map(parse_antialias).unwrap_or(current.antialias),
                };
                if next == current {
                    return Ok(json!({"ok":true,"quality":render_quality_json(current)}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "renderQuality") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                self.bridge.enqueue(ModHostCommand::SetRenderQuality(call.mod_id.clone(), next));
                Ok(json!({"ok":true,"quality":render_quality_json(next)}))
            }
            "listModes" => Ok(Value::Array(visualizer.modes)),
            "getMode" => Ok(json!(visualizer.mode)),
            "setMode" => {
                let Some(id) = call.payload.get("id").and_then(Value::as_str) else {
                    return Err(HostError::new("invalid-arguments: mode id must be a string"));
                };
                if folium_metadata::mode(id).is_none() || folia_visualizer::Style::from_id(id).is_none() {
                    return Err(HostError::new(format!("invalid-arguments: \"{id}\" is not a lyric animation mode")));
                }
                if validate_only { return Ok(json!({"ok":true})); }
                let unchanged = visualizer.mode == id && !visualizer.random_per_song;
                if unchanged {
                    return Ok(json!({"ok":true,"mode":id}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "mode") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                self.bridge.enqueue(ModHostCommand::SetVisualizerMode(call.mod_id.clone(), id.to_owned()));
                Ok(json!({"ok":true,"mode":id}))
            }
            "getTuning" => {
                let Some(mode_id) = call.payload.get("mode").or_else(|| call.payload.get("id")).and_then(Value::as_str) else {
                    return Err(HostError::new("invalid-arguments: tuning mode must be a string"));
                };
                tuning_json(&visualizer, mode_id)
            }
            "setTuning" => {
                let Some(mode_id) = call.payload.get("mode").or_else(|| call.payload.get("id")).and_then(Value::as_str) else {
                    return Err(HostError::new("invalid-arguments: tuning mode must be a string"));
                };
                let current = tuning_json(&visualizer, mode_id)?;
                let patch = call.payload.get("patch").or_else(|| call.payload.get("values")).cloned().unwrap_or(Value::Null);
                let (checked, ignored) = checked_tuning_patch(mode_id, &current, &patch)?;
                if validate_only { return Ok(json!({"ok":true})); }
                let unchanged = checked.iter().all(|(key, value)| current.get(key) == Some(value));
                if unchanged {
                    return Ok(json!({"ok":true,"tuning":current,"ignored":ignored}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "tuning") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                let mut after = current.as_object().cloned().unwrap_or_default();
                for (key, value) in &checked {
                    after.insert(key.clone(), value.clone());
                }
                self.bridge.enqueue(ModHostCommand::SetVisualizerTuning(call.mod_id.clone(), mode_id.to_owned(), checked.clone()));
                Ok(json!({"ok":true,"tuning":Value::Object(after),"ignored":ignored}))
            }
            "getBeatEffects" => Ok(beat_effects_json(&visualizer.smart_beat)),
            "setBeatEffects" => {
                let patch = call.payload.get("patch").cloned().unwrap_or(Value::Null);
                let (checked, ignored) = checked_beat_patch(&patch)?;
                if validate_only { return Ok(json!({"ok":true})); }
                let current = beat_effects_json(&visualizer.smart_beat);
                let unchanged = beat_patch_unchanged(&current, &checked);
                if unchanged {
                    return Ok(json!({"ok":true,"state":current,"ignored":ignored}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "beatEffects") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                let mut next_settings = visualizer.smart_beat.clone();
                apply_beat_patch(&mut next_settings, &checked);
                let state = beat_effects_json(&next_settings);
                self.bridge.enqueue(ModHostCommand::SetBeatEffects(call.mod_id.clone(), checked));
                Ok(json!({"ok":true,"state":state,"ignored":ignored}))
            }
            "listBackgrounds" => Ok(Value::Array(visualizer.backgrounds)),
            "getBackground" => Ok(json!(visualizer.background)),
            "setBackground" => {
                let Some(id) = call.payload.get("id").and_then(Value::as_str) else {
                    return Err(HostError::new("invalid-arguments: background id must be a string"));
                };
                if !folium_metadata::metadata().backgrounds.iter().any(|background| background.id == id) || folia_visualizer::Background::from_id(id).is_none() {
                    return Err(HostError::new(format!("invalid-arguments: \"{id}\" is not a background type")));
                }
                if validate_only { return Ok(json!({"ok":true})); }
                if visualizer.background == id {
                    return Ok(json!({"ok":true,"background":id}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "background") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                self.bridge.enqueue(ModHostCommand::SetBackground(call.mod_id.clone(), id.to_owned()));
                Ok(json!({"ok":true,"background":id}))
            }
            "getAnimationIntensity" => Ok(json!(animation_intensity_name(visualizer.animation_intensity))),
            "setAnimationIntensity" => {
                let Some(value) = call.payload.get("value").and_then(Value::as_str) else {
                    return Err(HostError::new("invalid-arguments: the animation intensity must be one of calm, normal, chaotic"));
                };
                let Some(next) = parse_animation_intensity(value) else {
                    return Err(HostError::new("invalid-arguments: the animation intensity must be one of calm, normal, chaotic"));
                };
                if validate_only { return Ok(json!({"ok":true})); }
                if visualizer.animation_intensity == next {
                    return Ok(json!({"ok":true,"intensity":animation_intensity_name(next)}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "animationIntensity") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                self.bridge.enqueue(ModHostCommand::SetAnimationIntensity(call.mod_id.clone(), next));
                Ok(json!({"ok":true,"intensity":animation_intensity_name(next)}))
            }
            _ => self.base.invoke(call.clone()),
        }
    }

    fn visualizer_write_allowed(&self, mod_id: &str, kind: &'static str) -> bool {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or(0);
        let key = (mod_id.to_owned(), kind);
        let mut writes = self.visualizer_writes.lock().unwrap_or_else(|error| error.into_inner());
        let entries = writes.entry(key).or_default();
        while entries.front().is_some_and(|at| now.saturating_sub(*at) >= 60_000) {
            entries.pop_front();
        }
        if entries.back().is_some_and(|at| now.saturating_sub(*at) < 1_000) || entries.len() >= 20 {
            return false;
        }
        entries.push_back(now);
        true
    }
}

fn beat_effects_json(settings: &folia_store::SmartBeatSettings) -> Value {
    let effects = folium_metadata::metadata().modes.iter().flat_map(|mode| {
        mode.beat_effects.iter().map(move |effect| {
            let setting = settings.effect(&effect.id);
            json!({
                "id": effect.id,
                "mode": mode.id,
                "on": setting.on,
                "strength": setting.strength,
                "parts": effect.parts.iter().map(|part| (part.key.clone(), json!(setting.part(&part.key)))).collect::<serde_json::Map<_, _>>(),
            })
        })
    }).collect::<Vec<_>>();
    json!({
        "smartBeat": match settings.mode {
            folia_store::SmartBeatMode::Off => "off",
            folia_store::SmartBeatMode::Cached => "cached",
            folia_store::SmartBeatMode::On => "on",
        },
        "effects": effects,
    })
}

fn render_quality_json(quality: folia_core::LyricRenderQuality) -> Value {
    json!({
        "scale": quality.scale,
        "antialias": match quality.antialias {
            folia_core::LyricAntialias::Auto => "auto",
            folia_core::LyricAntialias::On => "on",
            folia_core::LyricAntialias::Off => "off",
        },
    })
}

fn parse_antialias(value: &str) -> folia_core::LyricAntialias {
    match value {
        "on" => folia_core::LyricAntialias::On,
        "off" => folia_core::LyricAntialias::Off,
        _ => folia_core::LyricAntialias::Auto,
    }
}

fn animation_intensity_name(value: folia_core::AnimationIntensity) -> &'static str {
    match value {
        folia_core::AnimationIntensity::Calm => "calm",
        folia_core::AnimationIntensity::Normal => "normal",
        folia_core::AnimationIntensity::Chaotic => "chaotic",
    }
}

fn parse_animation_intensity(value: &str) -> Option<folia_core::AnimationIntensity> {
    match value {
        "calm" => Some(folia_core::AnimationIntensity::Calm),
        "normal" => Some(folia_core::AnimationIntensity::Normal),
        "chaotic" => Some(folia_core::AnimationIntensity::Chaotic),
        _ => None,
    }
}

fn invalid(problem: impl Into<String>) -> HostError {
    HostError::new(format!("invalid-arguments: {}", problem.into()))
}

fn checked_render_quality(patch: &Value) -> Result<serde_json::Map<String, Value>, HostError> {
    let Some(object) = patch.as_object() else { return Err(invalid("patch must be { scale?, antialias? }")) };
    let mut out = serde_json::Map::new();
    if let Some(scale) = object.get("scale") {
        let Some(number) = scale.as_f64() else { return Err(invalid("scale must be one of 0.5, 0.75, 1, 1.5, 2")) };
        if ![0.5, 0.75, 1.0, 1.5, 2.0].contains(&number) {
            return Err(invalid("scale must be one of 0.5, 0.75, 1, 1.5, 2"));
        }
        out.insert("scale".to_owned(), json!(number));
    }
    if let Some(antialias) = object.get("antialias") {
        let Some(value) = antialias.as_str() else { return Err(invalid("antialias must be one of auto, on, off")) };
        if !matches!(value, "auto" | "on" | "off") {
            return Err(invalid("antialias must be one of auto, on, off"));
        }
        out.insert("antialias".to_owned(), json!(value));
    }
    Ok(out)
}

fn tuning_json(visualizer: &ModVisualizerSnapshot, mode_id: &str) -> Result<Value, HostError> {
    let Some(meta) = folium_metadata::mode(mode_id) else {
        return Err(invalid(format!("\"{mode_id}\" is not a lyric animation mode")));
    };
    let Some(style) = folia_visualizer::Style::from_id(mode_id) else { return Ok(json!({})) };
    let manifest = style.manifest();
    let values = style.load(&visualizer.tuning_tables);
    let table = values.to_table(manifest);
    let mut out = serde_json::Map::new();
    for key in meta.tuning.keys() {
        let value = table.get(key).and_then(|value| serde_json::to_value(value).ok()).unwrap_or_else(|| meta.tuning[key].default_value.clone());
        out.insert(key.clone(), value);
    }
    Ok(Value::Object(out))
}

pub(crate) fn published_render_quality_json(quality: folia_core::LyricRenderQuality) -> Value {
    render_quality_json(quality)
}

pub(crate) fn published_animation_intensity_name(value: folia_core::AnimationIntensity) -> &'static str {
    animation_intensity_name(value)
}

pub(crate) fn published_beat_effects_json(settings: &folia_store::SmartBeatSettings) -> Value {
    beat_effects_json(settings)
}

pub(crate) fn published_tuning_json(visualizer: &ModVisualizerSnapshot, mode: &str) -> Result<Value, HostError> {
    tuning_json(visualizer, mode)
}

fn finite_number(value: &Value, what: &str) -> Result<f64, HostError> {
    value.as_f64().filter(|number| number.is_finite()).ok_or_else(|| invalid(format!("{what} must be a finite number")))
}

fn checked_tuning_patch(mode: &str, current: &Value, patch: &Value) -> Result<(BTreeMap<String, Value>, Vec<String>), HostError> {
    let Some(meta) = folium_metadata::mode(mode) else { return Err(invalid(format!("\"{mode}\" is not a lyric animation mode"))) };
    let Some(object) = patch.as_object() else { return Err(invalid("patch must be an object of tuning keys")) };
    let mut checked = BTreeMap::new();
    let mut ignored = Vec::new();
    for (key, value) in object {
        let Some(info) = meta.tuning.get(key) else {
            ignored.push(key.clone());
            continue;
        };
        if current.get(key) == Some(value) {
            checked.insert(key.clone(), value.clone());
            continue;
        }
        let checked_value = match info.kind.as_str() {
            "number" => {
                let min = info.min.unwrap_or(0.0);
                let max = info.max.unwrap_or(0.0);
                let within = finite_number(value, key)?.clamp(min, max);
                let stepped = info.step.filter(|step| *step != 0.0).map_or(within, |step| {
                    min + ((within - min) / step).round() * step
                });
                let stepped = (stepped * 10_000_000_000.0).round() / 10_000_000_000.0;
                json!(stepped.clamp(min, max))
            }
            "boolean" => {
                let Some(value) = value.as_bool() else { return Err(invalid(format!("{key} must be a boolean"))) };
                json!(value)
            }
            "choice" => {
                let Some(value) = value.as_str() else { return Err(invalid(format!("{key} must be one of {}", info.options.join(", ")))) };
                if !info.options.iter().any(|option| option == value) {
                    return Err(invalid(format!("{key} must be one of {}", info.options.join(", "))));
                }
                json!(value)
            }
            _ => return Err(invalid(format!("{key} cannot be set"))),
        };
        checked.insert(key.clone(), checked_value);
    }
    Ok((checked, ignored))
}

fn checked_beat_patch(patch: &Value) -> Result<(BTreeMap<String, Value>, Vec<String>), HostError> {
    let Some(object) = patch.as_object() else { return Err(invalid("patch must be an object of beat effect ids")) };
    let mut checked = BTreeMap::new();
    let mut ignored = Vec::new();
    for (id, change) in object {
        let Some((_, effect)) = folium_metadata::beat_effect(id) else {
            ignored.push(id.clone());
            continue;
        };
        let Some(change) = change.as_object() else { return Err(invalid(format!("{id} must be {{ on?, strength?, parts? }}"))) };
        let mut out = serde_json::Map::new();
        if let Some(on) = change.get("on") {
            let Some(on) = on.as_bool() else { return Err(invalid(format!("{id}.on must be a boolean"))) };
            out.insert("on".to_owned(), json!(on));
        }
        if let Some(strength) = change.get("strength") {
            out.insert("strength".to_owned(), json!(finite_number(strength, &format!("{id}.strength"))?.clamp(0.0, 2.0)));
        }
        if let Some(parts) = change.get("parts") {
            let Some(parts_object) = parts.as_object() else { return Err(invalid(format!("{id}.parts must be an object of part strengths"))) };
            let mut checked_parts = serde_json::Map::new();
            for (part, value) in parts_object {
                if !effect.parts.iter().any(|known| known.key == *part) {
                    ignored.push(format!("{id}:{part}"));
                    continue;
                }
                checked_parts.insert(part.clone(), json!(finite_number(value, &format!("{id}.parts.{part}"))?.clamp(0.0, 2.0)));
            }
            if !checked_parts.is_empty() {
                out.insert("parts".to_owned(), Value::Object(checked_parts));
            }
        }
        checked.insert(id.clone(), Value::Object(out));
    }
    Ok((checked, ignored))
}

fn beat_patch_unchanged(state: &Value, patch: &BTreeMap<String, Value>) -> bool {
    patch.iter().all(|(id, change)| {
        let Some(now) = state.get("effects").and_then(Value::as_array).and_then(|effects| effects.iter().find(|effect| effect.get("id").and_then(Value::as_str) == Some(id))) else {
            return false;
        };
        if let Some(on) = change.get("on") && now.get("on") != Some(on) { return false }
        if let Some(strength) = change.get("strength") && now.get("strength") != Some(strength) { return false }
        change.get("parts").and_then(Value::as_object).is_none_or(|parts| {
            parts.iter().all(|(part, value)| now.get("parts").and_then(Value::as_object).and_then(|held| held.get(part)) == Some(value))
        })
    })
}

fn apply_beat_patch(settings: &mut folia_store::SmartBeatSettings, patch: &BTreeMap<String, Value>) {
    for (id, change) in patch {
        if let Some(on) = change.get("on").and_then(Value::as_bool) {
            settings.set_enabled(id, on);
        }
        if let Some(strength) = change.get("strength").and_then(Value::as_f64) {
            settings.set_strength(id, strength as f32);
        }
        if let Some(parts) = change.get("parts").and_then(Value::as_object) {
            for (part, value) in parts {
                if let Some(value) = value.as_f64() {
                    settings.set_part(id, part, value as f32);
                }
            }
        }
    }
}

impl UiRuntimeHost {
    fn theme(&self, call: &HostCall) -> Result<Value, HostError> {
        let snapshot = self.bridge.snapshot();
        match call.action.as_str() {
            "getCurrent" => Ok(theme_json(snapshot.theme.as_ref().unwrap_or(&folia_core::Theme::MIDNIGHT), snapshot.daylight)),
            "getOverride" => Ok(theme_override_json(snapshot.theme_override.as_ref(), snapshot.theme_writable)),
            "fromColors" => {
                let colors = checked_theme_colors(&call.payload)?;
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_nanos() as u64).unwrap_or(0);
                Ok(dual_theme_json(&folia_ai::cover_theme(&colors, seed)))
            }
            "apply" => {
                let input = checked_theme_input(call.payload.get("theme").unwrap_or(&Value::Null))?;
                if call.payload.get("_validateOnly").and_then(Value::as_bool).unwrap_or(false) { return Ok(json!({"ok":true})); }
                let mod_name = snapshot.mod_names.get(&call.mod_id).cloned().unwrap_or_else(|| call.mod_id.clone());
                let next = mod_dual_theme(&input, &mod_name);
                let unchanged = snapshot.theme_override.as_ref().is_some_and(|override_| override_.mod_id == call.mod_id && override_.theme == next);
                if unchanged {
                    return Ok(json!({"ok":true,"override":theme_override_json(snapshot.theme_override.as_ref(), snapshot.theme_writable)}));
                }
                if !snapshot.theme_writable {
                    return Ok(json!({"ok":false,"reason":"custom-preferred"}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "theme") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                self.bridge.enqueue(ModHostCommand::ApplyThemeOverride(call.mod_id.clone(), next.clone()));
                let after = ModThemeOverrideSnapshot { mod_id: call.mod_id.clone(), mod_name, theme: next };
                Ok(json!({"ok":true,"override":theme_override_json(Some(&after), snapshot.theme_writable)}))
            }
            "release" => {
                let released = snapshot.theme_override.as_ref().is_some_and(|override_| override_.mod_id == call.mod_id);
                if released {
                    self.bridge.enqueue(ModHostCommand::ReleaseThemeOverride(call.mod_id.clone()));
                }
                Ok(json!(released))
            }
            _ => self.base.invoke(call.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ThemeSideInput {
    name: Option<String>,
    background: Option<folia_core::Rgb>,
    primary: Option<folia_core::Rgb>,
    accent: Option<folia_core::Rgb>,
    secondary: Option<folia_core::Rgb>,
    word_colors: Option<Vec<folia_core::WordColor>>,
    lyrics_icons: Option<Vec<String>>,
    description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ThemeInput {
    light: ThemeSideInput,
    dark: ThemeSideInput,
}

fn strict_theme_hex(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix('#')?;
    if (digits.len() != 3 && digits.len() != 6) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    folia_core::hex_color::parse_hex_color(trimmed)
}

fn rgb_from_hex(hex: &str) -> Option<folia_core::Rgb> {
    let normalized = strict_theme_hex(hex)?;
    let value = u32::from_str_radix(&normalized[1..], 16).ok()?;
    Some(folia_core::Rgb { r: ((value >> 16) & 255) as u8, g: ((value >> 8) & 255) as u8, b: (value & 255) as u8 })
}

fn rgb_hex(color: folia_core::Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn checked_theme_colors(payload: &Value) -> Result<Vec<folia_core::Rgb>, HostError> {
    let Some(colors) = payload.get("colors").and_then(Value::as_array) else {
        return Err(HostError::new("invalid-arguments: colors must be an array of 1-8 hex colors"));
    };
    if colors.is_empty() || colors.len() > 8 {
        return Err(HostError::new("invalid-arguments: colors must be an array of 1-8 hex colors"));
    }
    let mut out = Vec::with_capacity(colors.len());
    for (index, color) in colors.iter().enumerate() {
        let Some(color) = color.as_str().and_then(rgb_from_hex) else {
            return Err(HostError::new(format!("invalid-arguments: colors[{index}] must be a hex color (#rgb or #rrggbb)")));
        };
        out.push(color);
    }
    Ok(out)
}

fn checked_theme_side(value: Option<&Value>, side: &str) -> Result<ThemeSideInput, HostError> {
    let Some(object) = value.and_then(Value::as_object) else {
        return Err(HostError::new(format!("invalid-arguments: theme.{side} must be an object")));
    };
    let mut out = ThemeSideInput::default();
    for (field, slot) in [
        ("backgroundColor", &mut out.background),
        ("primaryColor", &mut out.primary),
        ("accentColor", &mut out.accent),
        ("secondaryColor", &mut out.secondary),
    ] {
        let Some(value) = object.get(field) else { continue };
        let Some(color) = value.as_str().and_then(rgb_from_hex) else {
            return Err(HostError::new(format!("invalid-arguments: theme.{side}.{field} must be a hex color (#rgb or #rrggbb)")));
        };
        *slot = Some(color);
    }
    for (field, slot) in [("name", &mut out.name), ("description", &mut out.description)] {
        let Some(value) = object.get(field) else { continue };
        let Some(text) = value.as_str() else {
            return Err(HostError::new(format!("invalid-arguments: theme.{side}.{field} must be a string")));
        };
        *slot = Some(text.chars().take(200).collect());
    }
    if let Some(value) = object.get("wordColors") {
        let Some(entries) = value.as_array() else {
            return Err(HostError::new(format!("invalid-arguments: theme.{side}.wordColors must be an array")));
        };
        let mut checked = Vec::new();
        for (index, entry) in entries.iter().take(64).enumerate() {
            let Some(entry) = entry.as_object() else {
                return Err(HostError::new(format!("invalid-arguments: theme.{side}.wordColors[{index}] must be {{ word: string, color: hex color }}")));
            };
            let word = entry.get("word").and_then(Value::as_str);
            let color = entry.get("color").and_then(Value::as_str).and_then(strict_theme_hex);
            let (Some(word), Some(color)) = (word, color) else {
                return Err(HostError::new(format!("invalid-arguments: theme.{side}.wordColors[{index}] must be {{ word: string, color: hex color }}")));
            };
            checked.push(folia_core::WordColor { word: word.chars().take(200).collect(), color });
        }
        out.word_colors = Some(checked);
    }
    if let Some(value) = object.get("lyricsIcons") {
        let Some(icons) = value.as_array() else {
            return Err(HostError::new(format!("invalid-arguments: theme.{side}.lyricsIcons must be an array")));
        };
        let mut checked = Vec::new();
        for (index, icon) in icons.iter().take(12).enumerate() {
            let Some(icon) = icon.as_str() else {
                return Err(HostError::new(format!("invalid-arguments: theme.{side}.lyricsIcons[{index}] must be a string")));
            };
            checked.push(icon.chars().take(200).collect::<String>());
        }
        out.lyrics_icons = Some(checked);
    }
    Ok(out)
}

fn checked_theme_input(value: &Value) -> Result<ThemeInput, HostError> {
    let Some(object) = value.as_object() else {
        return Err(HostError::new("invalid-arguments: theme must be { light, dark }"));
    };
    Ok(ThemeInput {
        light: checked_theme_side(object.get("light"), "light")?,
        dark: checked_theme_side(object.get("dark"), "dark")?,
    })
}

fn sanitize_theme_side(input: &ThemeSideInput, mut fallback: folia_store::StoredTheme, mod_name: &str) -> folia_store::StoredTheme {
    fallback.name = mod_name.to_owned();
    fallback.description = Some(String::new());
    if let Some(name) = &input.name && !name.trim().is_empty() {
        fallback.name = name.trim().to_owned();
    }
    if let Some(description) = &input.description {
        fallback.description = Some(description.trim().to_owned());
    }
    if let Some(color) = input.background { fallback.background = color }
    if let Some(color) = input.primary { fallback.primary = color }
    if let Some(color) = input.accent { fallback.accent = color }
    if let Some(color) = input.secondary { fallback.secondary = color }
    if let Some(entries) = &input.word_colors {
        fallback.word_colors = entries.iter().filter_map(|entry| {
            let word = entry.word.trim();
            (!word.is_empty()).then(|| folia_core::WordColor { word: word.to_owned(), color: entry.color.clone() })
        }).collect();
    }
    if let Some(icons) = &input.lyrics_icons {
        fallback.lyrics_icons = icons.iter().map(|icon| icon.trim()).filter(|icon| !icon.is_empty()).take(12).map(str::to_owned).collect();
    }
    fallback
}

pub(crate) fn mod_dual_theme(input: &ThemeInput, mod_name: &str) -> folia_store::DualTheme {
    let fallback = folia_ai::default_theme();
    folia_store::DualTheme {
        light: sanitize_theme_side(&input.light, fallback.light, mod_name),
        dark: sanitize_theme_side(&input.dark, fallback.dark, mod_name),
    }
}

fn stored_theme_json(theme: &folia_store::StoredTheme, daylight: bool) -> Value {
    json!({
        "name": theme.name.as_str(),
        "backgroundColor": rgb_hex(theme.background),
        "primaryColor": rgb_hex(theme.primary),
        "accentColor": rgb_hex(theme.accent),
        "secondaryColor": rgb_hex(theme.secondary),
        "fontStyle": "sans",
        "animationIntensity": "normal",
        "wordColors": theme.word_colors.iter().map(|entry| json!({"word":entry.word,"color":entry.color})).collect::<Vec<_>>(),
        "lyricsIcons": theme.lyrics_icons,
        "description": theme.description,
        "isDaylight": daylight,
    })
}

fn dual_theme_json(theme: &folia_store::DualTheme) -> Value {
    json!({"light":stored_theme_json(&theme.light,true),"dark":stored_theme_json(&theme.dark,false)})
}

pub(crate) fn theme_json(theme: &folia_core::Theme, daylight: bool) -> Value {
    json!({
        "name": theme.name,
        "backgroundColor": rgb_hex(theme.background),
        "primaryColor": rgb_hex(theme.primary),
        "accentColor": rgb_hex(theme.accent),
        "secondaryColor": rgb_hex(theme.secondary),
        "fontStyle": match theme.font_style {
            folia_core::ThemeFontStyle::Sans => "sans",
            folia_core::ThemeFontStyle::Serif => "serif",
            folia_core::ThemeFontStyle::Mono => "mono",
        },
        "fontFamily": theme.font_family.as_ref(),
        "fontFamilyStack": theme.font_family_stack.as_slice(),
        "fontWeight": theme.font_weight,
        "animationIntensity": match theme.intensity {
            folia_core::AnimationIntensity::Calm => "calm",
            folia_core::AnimationIntensity::Normal => "normal",
            folia_core::AnimationIntensity::Chaotic => "chaotic",
        },
        "wordColors": theme.word_colors.iter().map(|entry| json!({"word":entry.word,"color":entry.color})).collect::<Vec<_>>(),
        "lyricsIcons": theme.lyrics_icons.as_slice(),
        "description": theme.description.as_ref(),
        "isDaylight": daylight,
    })
}

pub(crate) fn theme_override_json(override_: Option<&ModThemeOverrideSnapshot>, writable: bool) -> Value {
    json!({"modId":override_.map(|override_| override_.mod_id.clone()),"writable":writable})
}

impl UiRuntimeHost {
    fn equalizer(&self, call: &HostCall) -> Result<Value, HostError> {
        let snapshot = self.bridge.snapshot();
        let settings = snapshot.equalizer.clone();
        match call.action.as_str() {
            "getState" => Ok(equalizer_state_json(&settings, snapshot.equalizer_writable)),
            "setMode" => {
                let mode = call.payload.get("mode").cloned().unwrap_or(Value::Null);
                let checked = checked_equalizer_mode(&mode)?;
                if call.payload.get("_validateOnly").and_then(Value::as_bool).unwrap_or(false) { return Ok(json!({"ok":true})); }
                let has_mode = equalizer_mode_exists(&checked.0, &checked.1);
                if !has_mode {
                    return Ok(json!({"ok":false,"reason":"unknown-mode"}));
                }
                let next = planned_equalizer_mode_settings(&settings, &checked.0, &checked.1);
                let would_change = settings.mod_curve.is_some() || next != settings;
                if !would_change {
                    return Ok(json!({"ok":true,"state":equalizer_state_json(&settings, snapshot.equalizer_writable)}));
                }
                if !snapshot.equalizer_writable {
                    return Ok(json!({"ok":false,"reason":"panel-open"}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "equalizer") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                let mut after = next.clone();
                after.mod_curve = None;
                after.mod_curve_suspended = false;
                self.bridge.enqueue(ModHostCommand::SetEqualizerMode(call.mod_id.clone(), checked.0, checked.1));
                Ok(json!({"ok":true,"state":equalizer_state_json(&after, snapshot.equalizer_writable)}))
            }
            "applyCurve" => {
                let gains = checked_equalizer_gains(&call.payload)?;
                if call.payload.get("_validateOnly").and_then(Value::as_bool).unwrap_or(false) { return Ok(json!({"ok":true})); }
                let normalized = folia_core::EqualizerSettings::normalized_mod_curve_gains(&gains);
                let unchanged = settings.mod_curve.as_ref().is_some_and(|curve| curve.mod_id == call.mod_id && curve.gains == normalized);
                if unchanged {
                    return Ok(json!({"ok":true,"state":equalizer_state_json(&settings, snapshot.equalizer_writable)}));
                }
                if !snapshot.equalizer_writable {
                    return Ok(json!({"ok":false,"reason":"panel-open"}));
                }
                if !self.visualizer_write_allowed(&call.mod_id, "equalizer") {
                    return Ok(json!({"ok":false,"reason":"rate-limited"}));
                }
                let mut after = settings.clone();
                after.mod_curve = Some(folia_core::EqualizerModCurve {
                    mod_id: call.mod_id.clone(),
                    mod_name: call.mod_id.clone(),
                    gains: normalized,
                    base_preset: settings.preset.clone(),
                    base_gains: settings.gains,
                    base_effects: settings.effects,
                });
                after.mod_curve_suspended = false;
                self.bridge.enqueue(ModHostCommand::ApplyEqualizerCurve(call.mod_id.clone(), normalized));
                Ok(json!({"ok":true,"state":equalizer_state_json(&after, snapshot.equalizer_writable)}))
            }
            "releaseCurve" => {
                let released = settings.mod_curve.as_ref().is_some_and(|curve| curve.mod_id == call.mod_id);
                if released {
                    self.bridge.enqueue(ModHostCommand::ReleaseEqualizerCurve(call.mod_id.clone()));
                }
                Ok(json!(released))
            }
            _ => self.base.invoke(call.clone()),
        }
    }
}

fn checked_equalizer_mode(mode: &Value) -> Result<(String, String), HostError> {
    let Some(object) = mode.as_object() else {
        return Err(HostError::new("invalid-arguments: mode must be { kind, id }"));
    };
    let Some(kind) = object.get("kind").and_then(Value::as_str) else {
        return Err(HostError::new("invalid-arguments: mode.kind must be a string"));
    };
    if kind == "mod" {
        return Err(HostError::new("invalid-arguments: a curve of your own is put in place with applyCurve, not setMode"));
    }
    if kind == "preset" || kind == "custom" {
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            return Err(HostError::new("invalid-arguments: mode.id must be a string"));
        };
        return Ok((kind.to_owned(), id.to_owned()));
    }
    Ok((kind.to_owned(), object.get("id").and_then(Value::as_str).unwrap_or_default().to_owned()))
}

fn checked_equalizer_gains(payload: &Value) -> Result<Vec<f32>, HostError> {
    let Some(gains) = payload.get("gains").and_then(Value::as_array) else {
        return Err(HostError::new("invalid-arguments: gains must be an array of 1-10 numbers"));
    };
    if gains.is_empty() || gains.len() > folia_core::EQUALIZER_FREQUENCIES.len() {
        return Err(HostError::new("invalid-arguments: gains must be an array of 1-10 numbers"));
    }
    let mut out = Vec::with_capacity(gains.len());
    for (index, gain) in gains.iter().enumerate() {
        let Some(gain) = gain.as_f64().filter(|gain| gain.is_finite()) else {
            return Err(HostError::new(format!("invalid-arguments: gains[{index}] must be a finite number")));
        };
        out.push(gain as f32);
    }
    Ok(out)
}

fn equalizer_mode_exists(kind: &str, id: &str) -> bool {
    match kind {
        "preset" => folia_core::preset(id).is_some(),
        "custom" => matches!(id, "custom1" | "custom2"),
        _ => false,
    }
}

fn planned_equalizer_mode_settings(settings: &folia_core::EqualizerSettings, kind: &str, id: &str) -> folia_core::EqualizerSettings {
    let mut next = settings.clone();
    if kind == "preset" && let Some(preset) = folia_core::preset(id) {
        next.preset = id.to_owned();
        next.gains = preset.gains;
        next.effects = preset.effects;
    } else if kind == "custom" {
        let index = if id == "custom2" { 1 } else { 0 };
        if let Some(slot) = settings.custom_slots.get(index) {
            next.preset = id.to_owned();
            next.gains = slot.gains;
            next.effects = slot.effects;
        }
    }
    next
}

pub(crate) fn equalizer_state_json(settings: &folia_core::EqualizerSettings, writable: bool) -> Value {
    let bands = folia_core::EQUALIZER_FREQUENCIES.iter().enumerate().map(|(index, frequency)| {
        json!({
            "frequency": frequency,
            "shape": match folia_core::BandShape::of(index) {
                folia_core::BandShape::LowShelf => "lowshelf",
                folia_core::BandShape::Peaking => "peaking",
                folia_core::BandShape::HighShelf => "highshelf",
            },
        })
    }).collect::<Vec<_>>();
    let mode = match &settings.mod_curve {
        Some(curve) if !settings.mod_curve_suspended => json!({"kind":"mod","modId":curve.mod_id}),
        _ if settings.preset == "custom1" || settings.preset == "custom2" => json!({"kind":"custom","id":settings.preset}),
        _ => json!({"kind":"preset","id":settings.preset}),
    };
    json!({
        "enabled": settings.enabled,
        "mode": mode,
        "gains": settings.heard_gains().iter().map(|gain| (f64::from(*gain) * 10.0).round() / 10.0).collect::<Vec<_>>(),
        "bands": bands,
        "minGain": folia_core::EQUALIZER_MIN_GAIN_DB,
        "maxGain": folia_core::EQUALIZER_MAX_GAIN_DB,
        "hostPlaysAudio": true,
        "writable": writable,
    })
}

impl RuntimeHost for UiRuntimeHost {
    fn language_code(&self) -> String {
        let language = self.bridge.snapshot().language;
        if language.is_empty() { "en".to_owned() } else { language }
    }

    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        match call.service.as_str() {
            "playback" => self.playback(&call),
            "visualizer" => self.visualizer(&call),
            "equalizer" => self.equalizer(&call),
            "theme" => self.theme(&call),
            "ui" => self.ui(&call),
            "lyrics" => self.lyrics(&call),
            "omni" => self.omni(&call),
            "account" => self.account(&call),
            "experimental.platform" => self.experimental_platform(&call),
            "rpc" if call.action == "call" => {
                let name = call.payload.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                let args = call.payload.get("args").and_then(Value::as_array).cloned().unwrap_or_default();
                let router = self.rpc_router.lock().unwrap_or_else(|error| error.into_inner()).clone();
                match router {
                    Some(router) => router.call(&call.mod_id, &name, args).map_err(HostError::new),
                    None => Err(HostError::unavailable("rpc")),
                }
            }
            _ => self.base.invoke(call),
        }
    }
}

fn same_track(a: &Track, b: &Track) -> bool {
    match (&a.online, &b.online) {
        (Some(one), Some(other)) => one.provider == other.provider && one.id == other.id,
        (Some(_), _) | (_, Some(_)) => false,
        _ => (a.id != 0 && a.id == b.id) || (!a.path.as_os_str().is_empty() && a.path == b.path),
    }
}

fn finite(payload: &Value, key: &str) -> Option<f64> {
    payload.get(key).and_then(Value::as_f64).filter(|value| value.is_finite())
}

fn loop_mode_name(mode: Repeat) -> &'static str {
    match mode {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

pub(crate) fn track_json(track: &Track) -> Value {
    let online = track.online.as_ref();
    json!({
        "id": online.map(|online| online.id.clone()),
        "title": track.title,
        "artist": track.artist.clone().unwrap_or_default(),
        "album": track.album,
        "source": online.map(|online| online.provider.clone()).or(if track.path.as_os_str().is_empty() { None } else { Some("local".to_owned()) }),
        "ref": format!("song-{}", ref_json(track)),
    })
}

fn ref_json(track: &Track) -> Value {
    json!({
        "foliaRef": 1,
        "id": track.online.as_ref().map(|online| online.id.clone()),
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "source": track.online.as_ref().map(|online| online.provider.clone()),
        // Upstream refs are opaque pool keys resolving the full host song object. Rust has no
        // cross-worker object pool, so the opaque ref carries the complete serializable row.
        "track": serde_json::to_value(track).unwrap_or(Value::Null),
    })
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn base36(mut value: u64) -> String {
    if value == 0 { return "0".to_owned() }
    let mut digits = Vec::new();
    while value > 0 {
        let digit = (value % 36) as u8;
        digits.push(if digit < 10 { b'0' + digit } else { b'a' + digit - 10 });
        value /= 36;
    }
    digits.iter().rev().map(|digit| *digit as char).collect()
}

fn collection_json(collection: &folia_omni::Collection, catalog_id: Option<&str>) -> Value {
    let kind = match collection.kind {
        folia_omni::CollectionKind::Album => "album",
        folia_omni::CollectionKind::Artist => "artist",
        _ => "playlist",
    };
    json!({
        "kind": kind,
        "source": collection.provider,
        "id": catalog_id.unwrap_or(&collection.id),
        "name": collection.name.trim(),
        "artist": if kind == "album" { collection.creator.clone().unwrap_or_default().replace(", ", " / ") } else { String::new() },
        "coverUrl": collection.cover_url,
        "description": collection.description,
        "trackCount": if kind == "album" { collection.track_count.map(Value::from).unwrap_or(Value::Null) } else { Value::Null },
        "albumCount": if kind == "artist" { collection.album_count.map(Value::from).unwrap_or(Value::Null) } else { Value::Null },
        "publishedAt": if kind == "album" { collection.published.map(Value::from).unwrap_or(Value::Null) } else { Value::Null },
        "ref": format!("collection-{}", collection_ref_json(collection)),
    })
}

fn collection_ref_json(collection: &folia_omni::Collection) -> Value {
    json!({
        "foliaRef": 1,
        "provider": collection.provider,
        "id": collection.id,
        "kind": match collection.kind {
            folia_omni::CollectionKind::Album => "album",
            folia_omni::CollectionKind::Artist => "artist",
            _ => "playlist",
        },
        "name": collection.name,
        "coverUrl": collection.cover_url,
        "albumCount": collection.album_count,
    })
}

fn collection_from_ref(reference: &str) -> Option<folia_omni::Collection> {
    let value = serde_json::from_str::<Value>(reference.strip_prefix("collection-")?).ok()?;
    if value.get("foliaRef").is_none() { return None }
    let provider = value.get("provider").and_then(Value::as_str)?.to_owned();
    let id = value.get("id").and_then(Value::as_str)?.to_owned();
    let kind = match value.get("kind").and_then(Value::as_str)? {
        "album" => folia_omni::CollectionKind::Album,
        "artist" => folia_omni::CollectionKind::Artist,
        _ => folia_omni::CollectionKind::Playlist,
    };
    Some(folia_omni::Collection {
        provider,
        id,
        kind,
        name: value.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
        cover_url: value.get("coverUrl").and_then(Value::as_str).map(str::to_owned),
        track_count: None,
        album_count: value.get("albumCount").and_then(Value::as_u64).map(|count| count as u32),
        creator: None,
        description: None,
        published: None,
        play_count: None,
        owned: false,
        rank_range: None,
        updated_at: None,
        tracks_updated_at: None,
    })
}

pub(crate) fn track_from_ref(value: &Value) -> Option<Track> {
    let text = value.as_str()?;
    let text = text.strip_prefix("song-").unwrap_or(text);
    serde_json::from_str::<Value>(text).ok().as_ref().and_then(track_from_value)
}

fn track_from_value(value: &Value) -> Option<Track> {
    if value.get("foliaRef").is_some() {
        if let Some(track) = value.get("track").and_then(|track| serde_json::from_value::<Track>(track.clone()).ok()) {
            return Some(track);
        }
        let source = value.get("source").and_then(Value::as_str);
        let id = value.get("id").and_then(Value::as_str);
        let title = value.get("title").and_then(Value::as_str)?.to_owned();
        let online = source.zip(id).map(|(provider, id)| OnlineId { provider: provider.to_owned(), id: id.to_owned() });
        return Some(Track {
            id: online.as_ref().map(OnlineId::track_id).unwrap_or_default(),
            title,
            artist: value.get("artist").and_then(Value::as_str).filter(|artist| !artist.is_empty()).map(str::to_owned),
            album: value.get("album").and_then(Value::as_str).map(str::to_owned),
            online,
            ..Track::default()
        });
    }
    let source = value.get("source").and_then(Value::as_str);
    let id = value.get("id").and_then(Value::as_str);
    let online = source.zip(id).map(|(provider, id)| OnlineId { provider: provider.to_owned(), id: id.to_owned() });
    let title = value.get("title").and_then(Value::as_str)?.to_owned();
    if title.is_empty() { return None }
    Some(Track {
        id: online.as_ref().map(OnlineId::track_id).unwrap_or_default(),
        title,
        artist: value.get("artist").and_then(Value::as_str).filter(|artist| !artist.is_empty()).map(str::to_owned),
        album: value.get("album").and_then(Value::as_str).map(str::to_owned),
        online,
        ..Track::default()
    })
}

fn queue_json(snapshot: &ModHostSnapshot, payload: &Value) -> Value {
    let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or(500).min(500) as usize;
    let offset = payload.get("offset").and_then(Value::as_u64).map(|offset| offset as usize).unwrap_or_else(|| {
        snapshot.queue_current.map(|current| current.saturating_sub(limit / 2)).unwrap_or(0)
    });
    let items = snapshot.queue.iter().enumerate().skip(offset).take(limit).map(|(index, track)| {
        json!({"song": track_json(track), "index": index})
    }).collect::<Vec<_>>();
    json!({
        "items": items,
        "length": snapshot.queue.len(),
        "currentIndex": snapshot.queue_current.map(|index| index as i64).unwrap_or(-1),
        "kind": if snapshot.queue_is_fm { "fm" } else { "queue" },
        "version": snapshot.version(),
    })
}

fn lyrics_json(lyrics: &Lyrics) -> Value {
    json!({
        "lines": lyrics.lines.iter().map(line_json).collect::<Vec<_>>(),
        "isWordByWord": lyrics.word_timed,
    })
}

pub(crate) fn line_json(line: &folia_core::Line) -> Value {
    json!({
        "words": line.words.iter().map(|word| json!({
            "text": word.text,
            "startTime": word.start,
            "endTime": word.end,
        })).collect::<Vec<_>>(),
        "startTime": line.start,
        "endTime": line.end,
        "fullText": line.text,
        "renderHints": {},
        "translation": line.translation,
        "romanization": line.romanization,
        "songPart": line.song_part,
        "blockIndex": line.block_index,
        "isChorus": line.is_chorus,
        "agentId": line.agent_id,
        "wordSegments": line.word_segments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_snapshot_is_exposed() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            snapshot.state = Some(PlayerState::Playing);
            snapshot.position = 12.5;
            snapshot.duration = 200.0;
            snapshot.volume = 0.75;
            snapshot.muted = true;
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge);
        let state = host
            .invoke(HostCall {
                mod_id: "test".to_owned(),
                service: "playback".to_owned(),
                action: "getState".to_owned(),
                payload: json!({}),
            })
            .unwrap();
        assert_eq!(state.get("state").and_then(Value::as_str), Some("playing"));
        assert_eq!(state.get("position").and_then(Value::as_f64), Some(12.5));
        let volume = host
            .invoke(HostCall {
                mod_id: "test".to_owned(),
                service: "playback".to_owned(),
                action: "getVolume".to_owned(),
                payload: json!({}),
            })
            .unwrap();
        assert_eq!(volume.get("muted").and_then(Value::as_bool), Some(true));
        let main = host.main_playback_snapshot();
        assert_eq!(main.get("state").and_then(Value::as_str), Some("playing"));
        assert_eq!(main.get("position").and_then(Value::as_f64), Some(12.5));
        assert_eq!(main.get("volume").and_then(Value::as_f64), Some(0.75));
        assert_eq!(main.get("loopMode").and_then(Value::as_str), Some("off"));
    }

    #[test]
    fn main_playback_snapshot_is_null_before_a_shell_push_and_advances_while_playing() {
        let bridge = ModHostBridge::default();
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge.clone());
        assert_eq!(host.main_playback_snapshot(), Value::Null);
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        bridge.publish(|snapshot| {
            snapshot.state = Some(PlayerState::Playing);
            snapshot.position = 10.0;
            snapshot.position_wall_clock_ms = now_ms.saturating_sub(1_000);
            snapshot.duration = 100.0;
        });
        let position = host.main_playback_snapshot().get("position").and_then(Value::as_f64).unwrap();
        assert!(position >= 11.0 && position < 11.2, "{position}");
    }

    #[test]
    fn visualizer_snapshot_exposes_upstream_registry_data() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            snapshot.visualizer.mode = "sonnet".to_owned();
            snapshot.visualizer.background = "latent".to_owned();
            snapshot.visualizer.animation_intensity = folia_core::AnimationIntensity::Normal;
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge);
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "test".to_owned(), service: "visualizer".to_owned(), action: action.to_owned(), payload }).unwrap()
        };
        assert_eq!(invoke("getMode", json!({})).as_str(), Some("sonnet"));
        let tuning = invoke("getTuning", json!({"mode":"sonnet"}));
        assert_eq!(tuning.get("cameraIntensity").and_then(Value::as_f64), Some(1.0));
        assert_eq!(tuning.get("outerFrameMode").and_then(Value::as_str), Some("full"));
        let effects = invoke("getBeatEffects", json!({}));
        assert_eq!(effects.get("smartBeat").and_then(Value::as_str), Some("off"));
        let rows = effects.get("effects").and_then(Value::as_array).unwrap();
        let sonnet = rows.iter().find(|row| row.get("id").and_then(Value::as_str) == Some("sonnet.lensTear")).unwrap();
        assert_eq!(sonnet.get("mode").and_then(Value::as_str), Some("sonnet"));
        let drizzle = rows.iter().find(|row| row.get("id").and_then(Value::as_str) == Some("nebbia.drizzleRide")).unwrap();
        assert_eq!(drizzle.pointer("/parts/rain").and_then(Value::as_f64), Some(1.0));
        assert_eq!(invoke("getBackground", json!({})).as_str(), Some("latent"));
        assert_eq!(invoke("getAnimationIntensity", json!({})).as_str(), Some("normal"));
    }

    #[test]
    fn visualizer_writes_validate_clamp_rate_limit_and_queue_shell_mutations() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            snapshot.visualizer.mode = "sonnet".to_owned();
            snapshot.visualizer.background = "latent".to_owned();
            snapshot.visualizer.render_quality = folia_core::LyricRenderQuality::default();
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge.clone());
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "writer".to_owned(), service: "visualizer".to_owned(), action: action.to_owned(), payload })
        };
        assert!(invoke("setRenderQuality", json!({"patch":{"scale":3}})).unwrap_err().to_string().contains("scale must be one of"));
        assert!(invoke("setRenderQuality", json!({"_validateOnly":true,"patch":{"scale":3}})).unwrap_err().to_string().contains("scale must be one of"));
        assert_eq!(invoke("setRenderQuality", json!({"_validateOnly":true,"patch":{"scale":2.0}})).unwrap(), json!({"ok":true}));
        assert!(bridge.drain_commands().is_empty());
        let written = invoke("setRenderQuality", json!({"patch":{"scale":2.0,"antialias":"off"}})).unwrap();
        assert_eq!(written.get("ok").and_then(Value::as_bool), Some(true));
        assert_eq!(written.pointer("/quality/scale").and_then(Value::as_f64), Some(2.0));
        let limited = invoke("setRenderQuality", json!({"patch":{"scale":1.5}})).unwrap();
        assert_eq!(limited, json!({"ok":false,"reason":"rate-limited"}));

        let tuning = invoke("setTuning", json!({"mode":"diorama","patch":{"particleDensity":601,"unknown":1}})).unwrap();
        assert_eq!(tuning.get("ok").and_then(Value::as_bool), Some(true));
        assert_eq!(tuning.pointer("/tuning/particleDensity").and_then(Value::as_f64), Some(600.0));
        assert_eq!(tuning.get("ignored").and_then(Value::as_array).unwrap()[0].as_str(), Some("unknown"));

        let beats = invoke("setBeatEffects", json!({"patch":{"nebbia.drizzleRide":{"on":false,"parts":{"rain":3,"missing":1}},"no.such":{"on":true}}})).unwrap();
        assert_eq!(beats.get("ok").and_then(Value::as_bool), Some(true));
        assert_eq!(beats.pointer("/state/effects").and_then(Value::as_array).unwrap().iter().find(|row| row.get("id").and_then(Value::as_str) == Some("nebbia.drizzleRide")).unwrap().get("on").and_then(Value::as_bool), Some(false));
        assert_eq!(beats.get("ignored").and_then(Value::as_array).unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>(), vec!["nebbia.drizzleRide:missing", "no.such"]);

        let commands = bridge.drain_commands();
        assert!(commands.iter().any(|command| matches!(command, ModHostCommand::SetRenderQuality(_, quality) if *quality == folia_core::LyricRenderQuality { scale: 2.0, antialias: folia_core::LyricAntialias::Off })));
        assert!(commands.iter().any(|command| matches!(command, ModHostCommand::SetVisualizerTuning(_, mode, patch) if mode == "diorama" && patch.get("particleDensity").and_then(Value::as_f64) == Some(600.0))));
        assert!(commands.iter().any(|command| matches!(command, ModHostCommand::SetBeatEffects(_, patch) if patch.get("nebbia.drizzleRide").is_some())));
    }

    #[test]
    fn equalizer_service_matches_upstream_write_order_and_shapes() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            let vocal = folia_core::preset("vocal").unwrap();
            snapshot.equalizer = folia_core::EqualizerSettings { enabled: true, preset: "vocal".to_owned(), gains: vocal.gains, effects: vocal.effects, ..Default::default() };
            snapshot.equalizer_writable = true;
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge.clone());
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "eq.mod".to_owned(), service: "equalizer".to_owned(), action: action.to_owned(), payload })
        };
        let state = invoke("getState", json!({})).unwrap();
        assert_eq!(state.pointer("/bands/0/shape").and_then(Value::as_str), Some("lowshelf"));
        assert_eq!(state.pointer("/bands/9/shape").and_then(Value::as_str), Some("highshelf"));
        assert_eq!(state.pointer("/mode/id").and_then(Value::as_str), Some("vocal"));
        assert_eq!(state.get("writable").and_then(Value::as_bool), Some(true));

        assert!(invoke("setMode", json!({"mode":{"kind":"mod","id":"eq.mod"}})).unwrap_err().to_string().contains("applyCurve"));
        assert_eq!(invoke("setMode", json!({"mode":{"kind":"future","id":"x"}})).unwrap(), json!({"ok":false,"reason":"unknown-mode"}));
        let unchanged = invoke("setMode", json!({"mode":{"kind":"preset","id":"vocal"}})).unwrap();
        assert_eq!(unchanged.get("ok").and_then(Value::as_bool), Some(true));
        assert!(bridge.drain_commands().is_empty(), "unchanged writes are accepted without reaching the shell");

        assert!(invoke("applyCurve", json!({"gains":[]})).unwrap_err().to_string().contains("1-10"));
        assert!(invoke("applyCurve", json!({"gains":[null]})).unwrap_err().to_string().contains("gains[0]"));
        let curve = invoke("applyCurve", json!({"gains":[12.4,-12.4,1.26,-0.04]})).unwrap();
        assert_eq!(curve.get("ok").and_then(Value::as_bool), Some(true));
        assert_eq!(curve.pointer("/state/mode/kind").and_then(Value::as_str), Some("mod"));
        assert_eq!(curve.pointer("/state/gains/0").and_then(Value::as_f64), Some(12.0));
        assert_eq!(curve.pointer("/state/gains/1").and_then(Value::as_f64), Some(-12.0));
        assert_eq!(curve.pointer("/state/gains/2").and_then(Value::as_f64), Some(1.3));
        assert_eq!(curve.pointer("/state/gains/3").and_then(Value::as_f64), Some(0.0));
        let commands = bridge.drain_commands();
        assert!(commands.iter().any(|command| matches!(command, ModHostCommand::ApplyEqualizerCurve(mod_id, gains) if mod_id == "eq.mod" && gains[2] == 1.3)));

        // Simulate the shell applying the curve, then the panel opening. A changed
        // write is panel-open before rate-limited, exactly upstream's refusal order.
        let mut applied = bridge.snapshot().equalizer;
        applied.mod_curve = Some(folia_core::EqualizerModCurve {
            mod_id: "eq.mod".to_owned(),
            mod_name: "EQ".to_owned(),
            gains: [12.0, -12.0, 1.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            base_preset: "vocal".to_owned(),
            base_gains: [0.0; 10],
            base_effects: folia_core::AudioEffects::default(),
        });
        bridge.publish(|snapshot| {
            snapshot.equalizer = applied;
            snapshot.equalizer_writable = false;
        });
        assert_eq!(invoke("applyCurve", json!({"gains":[1]})).unwrap(), json!({"ok":false,"reason":"panel-open"}));
        bridge.publish(|snapshot| snapshot.equalizer_writable = true);
        invoke("applyCurve", json!({"gains":[1]})).unwrap();
        assert_eq!(invoke("applyCurve", json!({"gains":[2]})).unwrap(), json!({"ok":false,"reason":"rate-limited"}));
        assert_eq!(invoke("releaseCurve", json!({})).unwrap(), json!(true));
    }

    #[test]
    fn theme_service_matches_upstream_validation_sanitization_and_write_order() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            snapshot.theme = Some(folia_core::Theme::DAYLIGHT);
            snapshot.daylight = true;
            snapshot.theme_writable = true;
            snapshot.mod_names.insert("wallpaper".to_owned(), "Mod wallpaper".to_owned());
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge.clone());
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "wallpaper".to_owned(), service: "theme".to_owned(), action: action.to_owned(), payload })
        };
        let current = invoke("getCurrent", json!({})).unwrap();
        assert_eq!(current.get("backgroundColor").and_then(Value::as_str), Some("#f5f5f4"));
        assert_eq!(current.get("isDaylight").and_then(Value::as_bool), Some(true));
        assert_eq!(invoke("getOverride", json!({})).unwrap(), json!({"modId":null,"writable":true}));

        assert!(invoke("apply", json!({"theme":null})).unwrap_err().to_string().contains("theme must be { light, dark }"));
        assert!(invoke("apply", json!({"theme":{"light":{}}})).unwrap_err().to_string().contains("theme.dark"));
        assert!(invoke("apply", json!({"theme":{"light":{"backgroundColor":"navy"},"dark":{}}})).unwrap_err().to_string().contains("theme.light.backgroundColor"));
        assert!(invoke("apply", json!({"theme":{"light":{"wordColors":[{"word":"x","color":"red"}]},"dark":{}}})).unwrap_err().to_string().contains("wordColors[0]"));
        assert!(invoke("fromColors", json!({"colors":[]})).unwrap_err().to_string().contains("1-8"));
        assert!(invoke("fromColors", json!({"colors":["rgb(0, 0, 0)"]})).unwrap_err().to_string().contains("colors[0]"));
        let made = invoke("fromColors", json!({"colors":["#3a5f7d","#d9c8a0"]})).unwrap();
        assert_eq!(made.pointer("/light/isDaylight").and_then(Value::as_bool), Some(true));
        assert_eq!(made.pointer("/dark/isDaylight").and_then(Value::as_bool), Some(false));
        assert!(made.pointer("/dark/backgroundColor").and_then(Value::as_str).unwrap().starts_with('#'));

        let blue = json!({
            "light":{"backgroundColor":"#ABC","primaryColor":"#102030","accentColor":"#2266cc","secondaryColor":"#405060"},
            "dark":{"backgroundColor":"#0a1830","primaryColor":"#e8f0ff","accentColor":"#66aaff","secondaryColor":"#a0b0c0"}
        });
        let written = invoke("apply", json!({"theme":blue.clone()})).unwrap();
        assert_eq!(written, json!({"ok":true,"override":{"modId":"wallpaper","writable":true}}));
        let commands = bridge.drain_commands();
        let Some(ModHostCommand::ApplyThemeOverride(mod_id, theme)) = commands.first() else { panic!("missing apply command: {commands:?}") };
        assert_eq!(mod_id, "wallpaper");
        assert_eq!(theme.light.background, folia_core::Rgb::hex(0xaabbcc));
        assert_eq!(theme.light.name, "Mod wallpaper");
        assert_eq!(theme.dark.accent, folia_core::Rgb::hex(0x66aaff));

        // The shell's applied state is what upstream's synchronous store would expose.
        bridge.publish(|snapshot| {
            snapshot.theme_override = Some(ModThemeOverrideSnapshot { mod_id: "wallpaper".to_owned(), mod_name: "Mod wallpaper".to_owned(), theme: theme.clone() });
        });
        let unchanged = invoke("apply", json!({"theme":blue})).unwrap();
        assert_eq!(unchanged, json!({"ok":true,"override":{"modId":"wallpaper","writable":true}}));
        assert!(bridge.drain_commands().is_empty(), "an unchanged write does not count or reach the shell");
        let red = json!({"light":{"backgroundColor":"#f5e0dd"},"dark":{"backgroundColor":"#301010"}});
        assert_eq!(invoke("apply", json!({"theme":red})).unwrap(), json!({"ok":false,"reason":"rate-limited"}));

        bridge.publish(|snapshot| snapshot.theme_writable = false);
        assert_eq!(invoke("apply", json!({"theme":red})).unwrap(), json!({"ok":false,"reason":"custom-preferred"}));
        bridge.publish(|snapshot| snapshot.theme_writable = true);
        assert_eq!(invoke("release", json!({})).unwrap(), json!(true));
        assert!(bridge.drain_commands().iter().any(|command| matches!(command, ModHostCommand::ReleaseThemeOverride(mod_id) if mod_id == "wallpaper")));
    }

    #[test]
    fn lyrics_helpers_parse_and_read_the_displayed_lines() {
        let bridge = ModHostBridge::default();
        bridge.publish(|snapshot| {
            snapshot.lyrics = Some(folia_lyrics::parse(folia_lyrics::Format::Lrc, "[00:01.00]hello
", "[00:01.00]こんにちは
", ""));
            snapshot.lyrics_key = 1;
        });
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge);
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "lyrics.mod".to_owned(), service: "lyrics".to_owned(), action: action.to_owned(), payload })
        };
        let lines = invoke("getLines", json!({})).unwrap();
        assert_eq!(lines.as_array().unwrap().len(), 1);
        assert_eq!(lines[0].get("translation").and_then(Value::as_str), Some("こんにちは"));
        let segmented = invoke("segmentWords", json!({"line":{"fullText":"one two","wordSegments":["one ","two"]}})).unwrap();
        assert_eq!(segmented, json!([{"segment":"one","index":0,"isWordLike":true},{"segment":" ","index":3,"isWordLike":false},{"segment":"two","index":4,"isWordLike":true}]));
        assert_eq!(invoke("isPureMusicText", json!({"text":"纯音乐，请欣赏"})).unwrap(), json!(true));
        let parsed = invoke("parse", json!({"format":"lrc","text":"[00:01.00]hello
","translationText":"[00:01.00]world
"})).unwrap();
        assert_eq!(parsed.pointer("/lines/0/translation").and_then(Value::as_str), Some("world"));
        assert!(invoke("parse", json!({"format":"detect","text":"[00:01.00]hello
"})).unwrap_err().to_string().contains("format must be one of"));
    }

    #[test]
    fn omni_cursors_use_base36_names_and_drop_the_least_recently_used() {
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), ModHostBridge::default());
        let state = || OmniSearchCursor {
            method: "searchSongs".to_owned(),
            provider: "fake".to_owned(),
            subject: "query".to_owned(),
            items: OmniCursorItems::Tracks(Vec::new()),
            start: 0,
            provider_offset: 0,
            provider_has_more: true,
            limit: 30,
            total: None,
            use_order: 0,
        };
        let first = host.mint_omni_cursor(state());
        assert_eq!(first, "cursor-1");
        for _ in 1..500 {
            host.mint_omni_cursor(state());
        }
        assert!(host.touch_omni_cursor(&first).is_some());
        host.mint_omni_cursor(state());
        let cursors = host.omni_cursors.lock().unwrap();
        assert!(cursors.contains_key(&first));
        assert!(!cursors.contains_key("cursor-2"));
        assert_eq!(cursors.len(), 500);
    }

    struct HostOmniFake {
        batch_calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl folia_omni::Provider for HostOmniFake {
        fn id(&self) -> &'static str { "fake" }
        fn display_name(&self) -> &'static str { "Fake" }
        fn search_songs<'a>(&'a self, _query: &'a str, _limit: u32, offset: u32) -> folia_omni::BoxFuture<'a, Result<folia_omni::Page<Track>, folia_omni::OmniError>> {
            Box::pin(async move {
                let mut track = Track { title: "Online Song".into(), artist: Some("Artist".into()), album: Some("Album".into()), duration: 180.0, cover_url: Some("https://cover".into()), ..Track::default() };
                track.online = Some(OnlineId { provider: "fake".into(), id: "1".into() });
                track.online_info = Some(folia_core::OnlineTrackInfo {
                    album_id: "album-1".into(),
                    artists: vec![folia_core::ArtistRef { id: "artist-1".into(), name: "Artist".into() }],
                    ..folia_core::OnlineTrackInfo::default()
                });
                Ok(folia_omni::Page { items: vec![track], total: Some(1), has_more: false, next_offset: offset + 1 })
            })
        }
        fn song_availability<'a>(&'a self, _track: &'a Track) -> folia_omni::BoxFuture<'a, Value> {
            Box::pin(async { json!({"state":"unknown","reason":"restricted"}) })
        }
        fn song_detail<'a>(&'a self, id: &'a str) -> folia_omni::BoxFuture<'a, Result<Option<Track>, folia_omni::OmniError>> {
            Box::pin(async move {
                if id != "1" { return Ok(None) }
                let mut track = Track { title: "Online Song".into(), artist: Some("Artist".into()), album: Some("Album".into()), duration: 180.0, cover_url: Some("https://cover".into()), ..Track::default() };
                track.online = Some(OnlineId { provider: "fake".into(), id: id.into() });
                track.online_info = Some(folia_core::OnlineTrackInfo {
                    album_id: "album-1".into(),
                    artists: vec![folia_core::ArtistRef { id: "artist-1".into(), name: "Artist".into() }],
                    ..folia_core::OnlineTrackInfo::default()
                });
                Ok(Some(track))
            })
        }
        fn song_details<'a>(&'a self, ids: &'a [String]) -> folia_omni::BoxFuture<'a, Vec<folia_omni::SongDetailLookup>> {
            Box::pin(async move {
                self.batch_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut lookups = Vec::with_capacity(ids.len());
                for id in ids {
                    lookups.push(match self.song_detail(id).await {
                        Ok(Some(track)) => folia_omni::SongDetailLookup::Found(track),
                        Ok(None) => folia_omni::SongDetailLookup::Missing,
                        Err(error) => folia_omni::SongDetailLookup::Failed(error),
                    });
                }
                lookups
            })
        }
        fn song_page_url<'a>(&'a self, track: &'a Track) -> folia_omni::BoxFuture<'a, Option<String>> {
            Box::pin(async move { track.online.as_ref().map(|online| format!("https://page/{}", online.id)) })
        }
        fn capabilities(&self) -> folia_omni::Capabilities {
            folia_omni::Capabilities { albums: true, artists: true, ..folia_omni::Capabilities::default() }
        }
        fn album<'a>(&'a self, album: &'a OnlineId) -> folia_omni::BoxFuture<'a, Result<folia_omni::Collection, folia_omni::OmniError>> {
            Box::pin(async move {
                Ok(folia_omni::Collection {
                    updated_at: None,
                    tracks_updated_at: None,
                    provider: album.provider.clone(),
                    id: album.id.clone(),
                    kind: folia_omni::CollectionKind::Album,
                    rank_range: None,
                    name: "Album".into(),
                    album_count: None,
                    cover_url: Some("https://album-cover".into()),
                    track_count: Some(12),
                    creator: Some("Artist".into()),
                    description: Some("Description".into()),
                    published: Some(123456),
                    play_count: None,
                    owned: false,
                })
            })
        }
        fn artist_detail<'a>(&'a self, artist: &'a OnlineId) -> folia_omni::BoxFuture<'a, Result<folia_omni::Artist, folia_omni::OmniError>> {
            Box::pin(async move {
                Ok(folia_omni::Artist { provider: artist.provider.clone(), id: artist.id.clone(), name: "Artist".into(), picture_url: Some("https://artist-cover".into()), album_count: Some(7), description: Some("Bio".into()) })
            })
        }
        fn audio_source<'a>(&'a self, _song: &'a OnlineId, _quality: folia_core::AudioQuality) -> folia_omni::BoxFuture<'a, Result<folia_omni::AudioSource, folia_omni::OmniError>> {
            Box::pin(async { Err(folia_omni::OmniError::Unsupported("fake audio")) })
        }
        fn lyrics<'a>(&'a self, _song: &'a OnlineId) -> folia_omni::BoxFuture<'a, Result<Option<folia_omni::ProviderLyrics>, folia_omni::OmniError>> {
            Box::pin(async { Ok(None) })
        }
        fn login_code(&self) -> folia_omni::BoxFuture<'_, Result<folia_omni::LoginCode, folia_omni::OmniError>> {
            Box::pin(async { Err(folia_omni::OmniError::Unsupported("fake login")) })
        }
        fn check_login<'a>(&'a self, _key: &'a str) -> folia_omni::BoxFuture<'a, Result<folia_omni::LoginState, folia_omni::OmniError>> {
            Box::pin(async { Err(folia_omni::OmniError::Unsupported("fake login")) })
        }
        fn account(&self) -> folia_omni::BoxFuture<'_, Result<Option<folia_omni::Account>, folia_omni::OmniError>> {
            Box::pin(async { Ok(Some(folia_omni::Account { id: "user-1".into(), nickname: "Listener".into(), avatar_url: Some("https://avatar".into()), vip: false })) })
        }
        fn logout(&self) -> folia_omni::BoxFuture<'_, Result<(), folia_omni::OmniError>> { Box::pin(async { Ok(()) }) }
        fn session(&self) -> Option<String> { None }
        fn restore_session(&self, _saved: &str) -> Result<(), folia_omni::OmniError> { Ok(()) }
        fn user_playlists<'a>(&'a self, _user: &'a str) -> folia_omni::BoxFuture<'a, Result<Vec<folia_omni::Collection>, folia_omni::OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn collection_detail<'a>(&'a self, _collection: &'a folia_omni::Collection) -> folia_omni::BoxFuture<'a, Result<folia_omni::CollectionDetail, folia_omni::OmniError>> {
            Box::pin(async {
                let tracks = (1..=2).map(|id| {
                    let mut track = Track { title: format!("Catalog Song {id}"), duration: 60.0, ..Track::default() };
                    track.online = Some(OnlineId { provider: "fake".into(), id: format!("catalog-{id}") });
                    track
                }).collect();
                Ok(folia_omni::CollectionDetail { tracks, ..folia_omni::CollectionDetail::default() })
            })
        }
        fn playlist_tracks<'a>(&'a self, _collection: &'a folia_omni::Collection, limit: u32, offset: u32) -> folia_omni::BoxFuture<'a, Result<folia_omni::Page<Track>, folia_omni::OmniError>> {
            Box::pin(async move {
                if offset >= 2 {
                    return Ok(folia_omni::Page { items: vec![], total: Some(2), has_more: false, next_offset: offset });
                }
                let count = limit.min(2 - offset);
                let items = (0..count).map(|n| {
                    let mut track = Track { title: format!("Playlist Song {}", offset + n + 1), duration: 60.0, ..Track::default() };
                    track.online = Some(OnlineId { provider: "fake".into(), id: format!("playlist-song-{}", offset + n + 1) });
                    track
                }).collect();
                Ok(folia_omni::Page { items, total: Some(2), has_more: offset + count < 2, next_offset: offset + count })
            })
        }
        fn artist_tracks<'a>(&'a self, _artist: &'a OnlineId, limit: u32, offset: u32) -> folia_omni::BoxFuture<'a, Result<folia_omni::Page<Track>, folia_omni::OmniError>> {
            Box::pin(async move {
                let mut track = Track { title: format!("Artist Song {}", offset + 1), duration: 60.0, ..Track::default() };
                track.online = Some(OnlineId { provider: "fake".into(), id: format!("artist-song-{}", offset + 1) });
                Ok(folia_omni::Page { items: vec![track], total: Some(2), has_more: offset + limit < 2, next_offset: offset + 1 })
            })
        }
        fn artist_albums<'a>(&'a self, _artist: &'a OnlineId, limit: u32, offset: u32) -> folia_omni::BoxFuture<'a, Result<folia_omni::Page<folia_omni::Collection>, folia_omni::OmniError>> {
            Box::pin(async move {
                let album = folia_omni::Collection {
                    updated_at: None,
                    tracks_updated_at: None,
                    provider: "fake".into(),
                    id: format!("artist-album-{}", offset + 1),
                    kind: folia_omni::CollectionKind::Album,
                    rank_range: None,
                    name: format!("Artist Album {}", offset + 1),
                    album_count: None,
                    cover_url: None,
                    track_count: Some(2),
                    creator: Some("Artist".into()),
                    description: None,
                    published: None,
                    play_count: None,
                    owned: false,
                };
                Ok(folia_omni::Page { items: vec![album], total: Some(2), has_more: offset + limit < 2, next_offset: offset + 1 })
            })
        }
        fn set_subscribed<'a>(&'a self, _collection: &'a folia_omni::Collection, _subscribed: bool) -> folia_omni::BoxFuture<'a, Result<(), folia_omni::OmniError>> {
            Box::pin(async { Ok(()) })
        }
        fn favorite_albums(&self) -> folia_omni::BoxFuture<'_, Result<Vec<folia_omni::Collection>, folia_omni::OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn radio_feed(&self, _limit: u32) -> folia_omni::BoxFuture<'_, Result<folia_omni::RadioFeed, folia_omni::OmniError>> {
            Box::pin(async { Ok(folia_omni::RadioFeed::default()) })
        }
        fn explore(&self) -> folia_omni::BoxFuture<'_, Result<Vec<folia_omni::ExploreSection>, folia_omni::OmniError>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn sized_cover(&self, _url: &str, _px: u32) -> Option<String> { None }
    }

    #[test]
    fn omni_service_lists_searches_and_describes_host_songs() {
        let bridge = ModHostBridge::default();
        let host = UiRuntimeHost::new(Arc::new(folia_mods_runtime::NullHost), bridge);
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let cache = std::env::temp_dir().join(format!("folia-mod-host-omni-{unique}"));
        let _ = rustls::crypto::ring::default_provider().install_default();
        let batch_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider: Box<dyn folia_omni::Provider> = Box::new(HostOmniFake { batch_calls: batch_calls.clone() });
        let omni = folia_omni::Omni::with_providers(cache.clone(), format!("folia-mod-host-omni-{unique}"), vec![provider]).unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        runtime.block_on(omni.refresh_provider_account("fake")).unwrap();
        host.set_data_dir(cache.clone());
        host.set_online(omni, runtime.handle().clone());
        let invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "test".into(), service: "omni".into(), action: action.into(), payload })
        };
        let providers = invoke("listProviders", json!({})).unwrap();
        assert_eq!(providers.as_array().unwrap().len(), 1);
        assert_eq!(providers[0].get("providerId").and_then(Value::as_str), Some("fake"));
        assert_eq!(providers[0].get("selected").and_then(Value::as_bool), Some(true));
        let page = invoke("searchSongs", json!({"query":"song","providerId":null,"page":{"cursor":null,"limit":30}})).unwrap();
        let item = page.pointer("/items/0").unwrap();
        assert_eq!(item.get("title").and_then(Value::as_str), Some("Online Song"));
        let reference = item.get("ref").and_then(Value::as_str).unwrap();
        assert!(reference.starts_with("song-"));
        assert_eq!(page.get("nextCursor").and_then(Value::as_str), None);
        assert_eq!(page.get("total").and_then(Value::as_u64), Some(1));
        let details = invoke("describeSong", json!({"ref":reference})).unwrap();
        assert_eq!(details.get("durationMs").and_then(Value::as_f64), Some(180000.0));
        assert_eq!(details.get("coverUrl").and_then(Value::as_str), Some("https://cover"));
        assert_eq!(details.get("availability").and_then(Value::as_str), Some("restricted"));
        assert_eq!(details.get("pageUrl").and_then(Value::as_str), Some("https://page/1"));
        let resolved = invoke("resolveSongs", json!({"keys":[{"source":"fake","id":"1"},{"source":"fake","id":"missing"},{"source":"fake","id":"1"}]})).unwrap();
        assert_eq!(resolved[0].get("status").and_then(Value::as_str), Some("found"));
        assert_eq!(resolved[0].pointer("/song/title").and_then(Value::as_str), Some("Online Song"));
        assert_eq!(resolved[1].get("status").and_then(Value::as_str), Some("not-found"));
        assert_eq!(resolved[2].get("status").and_then(Value::as_str), Some("found"));
        assert_eq!(resolved[2].pointer("/song/title").and_then(Value::as_str), Some("Online Song"));
        assert_eq!(batch_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let cached = invoke("resolveSongs", json!({"keys":[{"source":"fake","id":"1"},{"source":"fake","id":"missing"}]})).unwrap();
        assert_eq!(cached[0].get("status").and_then(Value::as_str), Some("found"));
        assert_eq!(cached[1].get("status").and_then(Value::as_str), Some("not-found"));
        assert_eq!(batch_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        let album = invoke("getAlbum", json!({"ref":reference})).unwrap();
        assert_eq!(album.get("kind").and_then(Value::as_str), Some("album"));
        assert_eq!(album.get("source").and_then(Value::as_str), Some("fake"));
        assert_eq!(album.get("id").and_then(Value::as_str), Some("album-1"));
        assert_eq!(album.get("name").and_then(Value::as_str), Some("Album"));
        assert!(album.get("ref").and_then(Value::as_str).unwrap().starts_with("collection-"));
        let artists = invoke("getArtists", json!({"ref":reference})).unwrap();
        assert_eq!(artists.as_array().unwrap().len(), 1);
        assert_eq!(artists[0].get("kind").and_then(Value::as_str), Some("artist"));
        assert_eq!(artists[0].get("id").and_then(Value::as_str), Some("artist-1"));
        let resolved_album = invoke("resolveCollection", json!({"key":{"kind":"album","source":"fake","id":"album-1"}})).unwrap();
        assert_eq!(resolved_album.get("name").and_then(Value::as_str), Some("Album"));
        assert_eq!(resolved_album.get("trackCount").and_then(Value::as_u64), Some(12));
        assert_eq!(resolved_album.get("publishedAt").and_then(Value::as_i64), Some(123456));
        let resolved_artist = invoke("resolveCollection", json!({"key":{"kind":"artist","source":"fake","id":"artist-1"}})).unwrap();
        assert_eq!(resolved_artist.get("kind").and_then(Value::as_str), Some("artist"));
        assert_eq!(resolved_artist.get("coverUrl").and_then(Value::as_str), Some("https://artist-cover"));
        assert_eq!(resolved_artist.get("albumCount").and_then(Value::as_u64), Some(7));
        let artist_ref = resolved_artist.get("ref").and_then(Value::as_str).unwrap();
        let album_ref = resolved_album.get("ref").and_then(Value::as_str).unwrap();
        let artist_tracks = invoke("getTracks", json!({"ref":artist_ref,"page":{"cursor":null,"limit":1}})).unwrap();
        assert_eq!(artist_tracks.pointer("/items/0/title").and_then(Value::as_str), Some("Artist Song 1"));
        let track_cursor = artist_tracks.get("nextCursor").and_then(Value::as_str).unwrap().to_owned();
        let artist_tracks_next = invoke("getTracks", json!({"ref":artist_ref,"page":{"cursor":track_cursor,"limit":99}})).unwrap();
        assert_eq!(artist_tracks_next.pointer("/items/0/title").and_then(Value::as_str), Some("Artist Song 2"));
        assert_eq!(artist_tracks_next.get("nextCursor").and_then(Value::as_str), None);
        let album_tracks = invoke("getTracks", json!({"ref":album_ref,"page":{"cursor":null,"limit":1}})).unwrap();
        assert_eq!(album_tracks.pointer("/items/0/title").and_then(Value::as_str), Some("Catalog Song 1"));
        let album_cursor = album_tracks.get("nextCursor").and_then(Value::as_str).unwrap().to_owned();
        let album_tracks_next = invoke("getTracks", json!({"ref":album_ref,"page":{"cursor":album_cursor,"limit":1}})).unwrap();
        assert_eq!(album_tracks_next.pointer("/items/0/title").and_then(Value::as_str), Some("Catalog Song 2"));
        let playlist_ref = format!("collection-{}", json!({"foliaRef":true,"provider":"fake","id":"pl-1","kind":"playlist","name":"Playlist"}));
        let playlist_tracks = invoke("getTracks", json!({"ref":playlist_ref,"page":{"cursor":null,"limit":1}})).unwrap();
        assert_eq!(playlist_tracks.pointer("/items/0/title").and_then(Value::as_str), Some("Playlist Song 1"));
        let playlist_cursor = playlist_tracks.get("nextCursor").and_then(Value::as_str).unwrap().to_owned();
        let playlist_tracks_next = invoke("getTracks", json!({"ref":playlist_ref,"page":{"cursor":playlist_cursor,"limit":99}})).unwrap();
        assert_eq!(playlist_tracks_next.pointer("/items/0/title").and_then(Value::as_str), Some("Playlist Song 2"));
        assert_eq!(playlist_tracks_next.get("nextCursor").and_then(Value::as_str), None);
        let artist_albums = invoke("getArtistAlbums", json!({"ref":artist_ref,"page":{"cursor":null,"limit":1}})).unwrap();
        assert_eq!(artist_albums.pointer("/items/0/name").and_then(Value::as_str), Some("Artist Album 1"));
        let album_list_cursor = artist_albums.get("nextCursor").and_then(Value::as_str).unwrap().to_owned();
        let artist_albums_next = invoke("getArtistAlbums", json!({"ref":artist_ref,"page":{"cursor":album_list_cursor,"limit":99}})).unwrap();
        assert_eq!(artist_albums_next.pointer("/items/0/name").and_then(Value::as_str), Some("Artist Album 2"));
        assert_eq!(artist_albums_next.get("nextCursor").and_then(Value::as_str), None);
        let account_invoke = |action: &str, payload: Value| {
            host.invoke(HostCall { mod_id: "test".into(), service: "account".into(), action: action.into(), payload })
        };
        let state = account_invoke("getState", json!({"providerId":null})).unwrap();
        assert_eq!(state.get("providerId").and_then(Value::as_str), Some("fake"));
        assert_eq!(state.get("status").and_then(Value::as_str), Some("signed-in"));
        assert_eq!(state.pointer("/user/nickname").and_then(Value::as_str), Some("Listener"));
        assert_eq!(state.pointer("/user/avatarUrl").and_then(Value::as_str), Some("https://avatar"));
        let key = state.get("accountKey").and_then(Value::as_str).unwrap();
        assert_eq!(key.len(), 32);
        assert_ne!(key, "user-1");
        let again = account_invoke("getState", json!({"providerId":"fake"})).unwrap();
        assert_eq!(again.get("accountKey").and_then(Value::as_str), Some(key));
        let lyrics = invoke("getLyrics", json!({"ref":reference})).unwrap();
        assert_eq!(lyrics.get("lines").and_then(Value::as_array).unwrap().len(), 0);
    }

    #[test]
    fn queue_song_refs_round_trip() {
        let track = Track {
            path: std::path::PathBuf::from("C:/music/song.flac"),
            title: "Song".to_owned(),
            artist: Some("Artist".to_owned()),
            duration: 123.5,
            online: Some(OnlineId { provider: "fixture".to_owned(), id: "1".to_owned() }),
            ..Track::default()
        };
        let song = track_json(&track);
        let parsed = track_from_ref(song.get("ref").unwrap()).unwrap();
        assert_eq!(parsed.online.as_ref().unwrap().id, "1");
        assert_eq!(parsed.title, "Song");
        assert_eq!(parsed.path, std::path::PathBuf::from("C:/music/song.flac"));
        assert_eq!(parsed.duration, 123.5);
        assert!(song.get("ref").and_then(Value::as_str).is_some_and(|reference| reference.starts_with("song-")));
    }
}
