// Production Folium mod supervision: trusted discovery and activation, plus the Omni provider
// registrations owned by those activations. This module never relaxes approval or signature rules;
// it only consumes the verified plan produced by folia-mods.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use folia_mods::{
    ApprovalStore, CatalogResponse, MarketCatalog, MarketInstallResult, MarketProgress, ModMarket, ModSystemGate, ModTier,
    ReadmeResponse, ScanDirectory, ZipInstallOptions, assess_discovery, builtin_trusted_keys, compute_trust_digest, discover_mods,
    install_mod_from_zip, prune_staging_directory, resolve_market_origin, resolve_release_proxies,
};
use folia_mods_runtime::{
    HostCall, ModRuntimeManager, NullHost, ProductionHost, ProductionMainEntryHost, RegistryEntry, RuntimeConfig, RuntimeRegistries, SharedHost, SourceRuntimeState,
};
use folia_omni::{Omni, folium_runtime_adapter};
use folia_store::Store;

use crate::mod_host::{ModHostBridge, UiRuntimeHost};

/// Upstream package.json at the ported truth revision. Folium compatibility ranges are host-versioned
/// against the Electron app version, not this crate's independent workspace version.
pub const FOLIA_HOST_VERSION: &str = "0.8.4";

fn localized_label(text: Option<&folia_mods::LocalizedText>, fallback: &str) -> String {
    match text {
        Some(folia_mods::LocalizedText::Text(text)) => text.clone(),
        Some(folia_mods::LocalizedText::Locales(locales)) => locales.get("en").or_else(|| locales.values().next()).cloned().unwrap_or_else(|| fallback.to_owned()),
        None => fallback.to_owned(),
    }
}

fn remembered_match_only(store: &Store) -> serde_json::Value {
    let remembered = folia_store::SourceSettings::load(store).map(|settings| settings.match_only).unwrap_or_default();
    remembered
        .into_iter()
        .map(|(id, value)| (id, serde_json::Value::Bool(value)))
        .collect::<serde_json::Map<String, serde_json::Value>>()
        .into()
}

fn source_can_match_only(omni: Option<&Omni>, remembered: &serde_json::Value, source_id: &str) -> bool {
    let declaration = omni.and_then(|omni| omni.source_declaration(source_id));
    folia_omni::can_source_match_only(source_id, declaration.as_ref(), Some(remembered), None)
}

fn discovery_tier(discoveries: &BTreeMap<String, folia_mods::Discovery>, mod_id: &str) -> ModTier {
    discoveries
        .values()
        .find(|discovery| discovery.manifest.as_ref().is_some_and(|manifest| manifest.id == mod_id))
        .map(|discovery| discovery.tier)
        .unwrap_or(ModTier::User)
}

fn tier_key(tier: ModTier) -> &'static str {
    match tier {
        ModTier::Repo => "repo",
        ModTier::User => "user",
        ModTier::Resources => "resources",
        ModTier::Builtin => "builtin",
        ModTier::Override => "override",
    }
}

/// Upstream `reloadKeyOf`: the facts deciding whether the running copy may survive a load.
/// Enabled and matching are deliberately the same mode; only all-off differs. The JSON shape is
/// deterministic here, while equality — not its bytes across implementations — is the contract.
fn reload_key_of(
    mod_id: &str,
    prepared: &folia_mods::PreparedMod,
    report: &folia_mods::LoaderReport,
    approvals: &folia_mods::ApprovalStore,
) -> String {
    let Some(manifest) = prepared.discovery.manifest.as_ref() else { return String::new() };
    let digest = report.trust.get(mod_id).and_then(|trust| trust.trust_digest.as_ref().ok()).map(String::as_str);
    let declared_sources = manifest.sources.as_ref().is_some_and(|sources| !sources.is_empty());
    let mode = if !declared_sources {
        serde_json::Value::Null
    } else if prepared.sources_off {
        serde_json::json!("off")
    } else {
        serde_json::json!("on")
    };
    let sources = if let Some(resolved) = report.ownership.sources.get(mod_id) {
        resolved
            .iter()
            .map(|source| {
                serde_json::json!([
                    source.source_id,
                    source.legacy.as_ref().map(|legacy| serde_json::json!({
                        "storeKeys": legacy.store_keys,
                        "partitions": legacy.partitions,
                        "userDataDirs": legacy.user_data_dirs,
                        "native": legacy.native,
                        "ownNative": legacy.own_native,
                        "cacheDirs": legacy.cache_dirs,
                    })).unwrap_or(serde_json::Value::Null),
                ])
            })
            .collect::<Vec<_>>()
    } else {
        manifest
            .sources
            .as_ref()
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| {
                        serde_json::json!([
                            folia_mods::default_source_host_id(prepared.discovery.tier, manifest, &source.id),
                            serde_json::Value::Null,
                        ])
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    serde_json::json!([
        tier_key(prepared.discovery.tier),
        prepared.discovery.dir_path.to_string_lossy(),
        digest,
        mode,
        sources,
        approvals.is_range_override_confirmed(mod_id, digest),
    ])
    .to_string()
}

#[derive(Debug, Clone)]
pub struct ModSourceSummary {
    pub id: String,
    pub local_id: String,
    pub name: String,
    pub state: String,
    pub keep_for_matching: bool,
    pub off_by_default: bool,
    pub takeover: bool,
    /// Whether cross-source declarations (or the remembered declaration of an unloaded copy)
    /// permit the matching-only state.
    pub can_match_only: bool,
    /// The manifest's switch-on notice, resolved to display text when present.
    pub enable_notice: Option<String>,
}

/// One discovered mod as the settings page presents it. `enabled` is the persisted digest-bound
/// decision; `active` is only true for the runtime generation currently registered in Omni.
#[derive(Debug, Clone)]
pub struct ModSummary {
    pub key: String,
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub permissions: Vec<String>,
    pub experimental: Vec<String>,
    pub embed_origins: Vec<String>,
    pub folia: Option<String>,
    pub client: Option<String>,
    pub has_main: bool,
    pub tier: ModTier,
    pub dir_path: PathBuf,
    pub digest: Option<String>,
    pub digest_error: Option<String>,
    pub signature_status: Option<String>,
    pub signature_key: Option<String>,
    pub enabled: bool,
    pub trust_stale: bool,
    pub range_overridden: bool,
    pub active: bool,
    pub uninstallable: bool,
    pub load_order: Option<usize>,
    pub source_ids: Vec<String>,
    pub sources: Vec<ModSourceSummary>,
    pub sources_off: bool,
    pub community_blocked: bool,
    /// Folium 2 ownership notes for takeover claims (`claim-unconfirmed`, `claim-outside-row`, ...).
    pub ownership_notes: Vec<String>,
    /// Ownership refusal (`reason`, `detail`) when this copy may not take over or override.
    pub ownership_refusal: Option<(String, Option<String>)>,
    /// Built-in mod id this copy would override once confirmed.
    pub pending_override: Option<String>,
    /// The other copy upstream shows for a built-in/override pair.
    pub alternate: Option<folia_mods::AlternateCopy>,
    /// Confirmed overriding mod id while this built-in copy is shadowed.
    pub shadowed_by: Option<String>,
    /// Built-in mod whose switch this row follows (`builtin` and `override` rows).
    pub builtin_id: Option<String>,
    /// Short source ids this copy claims but no recorded holder confirmation covers yet.
    pub unconfirmed_claims: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ModSummary {
    pub fn valid(&self) -> bool {
        self.version.is_some() && self.errors.iter().all(|error| !error.starts_with("manifest"))
    }

    pub fn can_enable(&self) -> bool {
        self.version.is_some() && (self.tier == ModTier::Builtin || self.digest.is_some())
    }
}

/// The digest the user is being asked to bind. Confirmation compares it with a fresh digest before
/// writing approval, so editing the files while the prompt is open cannot smuggle new code into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModConfirmation {
    pub id: String,
    pub digest: String,
    /// Short source ids this confirmation displayed as takeovers. Only these
    /// may be recorded when accepted, as upstream never hands over an id the
    /// confirmation did not describe.
    pub takeovers: Vec<String>,
}

struct MarketJob<T> {
    rx: mpsc::Receiver<T>,
    join: tokio::task::JoinHandle<()>,
}

impl<T> MarketJob<T> {
    fn poll(&self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) | Err(mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

impl<T> Drop for MarketJob<T> {
    fn drop(&mut self) {
        self.join.abort();
    }
}

/// The digest-bound override confirmation shown in place of upstream's native dialog.
/// Accepting re-reads the copy and refuses to write anything if its digest changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModOverrideConfirmation {
    pub mod_id: String,
    pub builtin_id: String,
    pub version: String,
    pub builtin_version: Option<String>,
    pub digest: String,
    pub signature_key: Option<String>,
    pub dir_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModCommandSummary {
    pub id: String,
    pub mod_id: String,
    pub token: String,
    pub label: serde_json::Value,
    pub description: serde_json::Value,
    pub params: Vec<serde_json::Value>,
    pub keywords: Vec<String>,
    pub global_shortcut: bool,
}

impl ModCommandSummary {
    fn from_registry(entry: &RegistryEntry) -> Self {
        Self {
            id: entry.id.clone(),
            mod_id: entry.mod_id.clone(),
            token: entry.token.clone(),
            label: entry.definition.get("label").cloned().unwrap_or(serde_json::Value::Null),
            description: entry.definition.get("description").cloned().unwrap_or(serde_json::Value::Null),
            params: entry.definition.get("params").and_then(serde_json::Value::as_array).cloned().unwrap_or_default(),
            keywords: entry.definition.get("keywords").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(serde_json::Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),
            global_shortcut: entry.definition.get("globalShortcut").and_then(serde_json::Value::as_bool).unwrap_or(false),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModSettingsSectionSummary {
    pub id: String,
    pub mod_id: String,
    pub token: String,
    pub label: serde_json::Value,
    pub description: serde_json::Value,
    pub settings: Vec<serde_json::Value>,
}

impl ModSettingsSectionSummary {
    fn from_registry(entry: &RegistryEntry) -> Self {
        Self {
            id: entry.id.clone(),
            mod_id: entry.mod_id.clone(),
            token: entry.token.clone(),
            label: entry.definition.get("label").cloned().unwrap_or(serde_json::Value::Null),
            description: entry.definition.get("description").cloned().unwrap_or(serde_json::Value::Null),
            settings: entry.definition.get("settings").and_then(serde_json::Value::as_array).cloned().unwrap_or_default(),
        }
    }

    pub fn scope(&self) -> String {
        format!("settings:{}", self.id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModsSnapshot {
    pub rows: Vec<ModSummary>,
    pub directories: Vec<PathBuf>,
    pub active_providers: Vec<String>,
    /// Whether a fresh profile still owes the first-start sources answer. While true the loader
    /// prepares rows but does not start any source mod.
    pub sources_onboarding_owed: bool,
    pub pending_enable: Option<ModConfirmation>,
    pub pending_override_confirm: Option<ModOverrideConfirmation>,
    pub pending_uninstall: Option<String>,
    /// Explicit in-app equivalent of upstream's native batch confirmation
    /// before writing digest-bound expired-range overrides.
    pub pending_range_override: Option<Vec<String>>,
    pub last_error: Option<String>,
    pub installing: bool,
    pub uninstalling: Option<String>,
    pub install_notice: Option<String>,
    pub uninstall_notice: Option<String>,
    pub market_catalog: Option<Arc<MarketCatalog>>,
    pub market_catalog_loading: bool,
    pub market_catalog_stale: bool,
    pub market_catalog_error: Option<String>,
    pub market_progress: BTreeMap<String, MarketProgress>,
    pub market_installing: Vec<String>,
    pub market_readmes: BTreeMap<String, ReadmeResponse>,
    pub market_readme_loading: Vec<String>,
    /// Renderer-visible command registrations and their last run state,
    /// mirroring upstream's commandsRegistry plus useFoliumCommandState.
    pub commands: Vec<ModCommandSummary>,
    pub command_states: BTreeMap<String, folia_mods::FoliumCommandRunState>,
    /// Settings sections registered by running mods, with host-persisted values
    /// already merged against their schemas.
    pub settings_sections: Vec<ModSettingsSectionSummary>,
    pub settings_values: BTreeMap<String, serde_json::Value>,
    /// Which declared secret fields hold a value, keyed `mod-id:field-key`;
    /// values themselves never enter the renderer snapshot.
    pub secret_stored: BTreeMap<String, bool>,
}

/// Owns the active mod runtimes and the dynamic Omni providers created from their source registrations.
pub struct ModSupervisor {
    store: Store,
    data_dir: PathBuf,
    host: SharedHost,
    ui_host: Arc<UiRuntimeHost>,
    rpc_router: Arc<folia_mods_runtime::main_entry_host::MainRpcRouter>,
    bridge: ModHostBridge,
    main_host: Arc<ProductionMainEntryHost>,
    media_bridge: Option<Arc<crate::mod_media_bridge::MediaBridge>>,
    online_runtime: std::sync::Mutex<Option<tokio::runtime::Handle>>,
    account_signatures: BTreeMap<String, String>,
    account_signatures_initialized: bool,
    manager: Option<ModRuntimeManager>,
    providers: BTreeMap<String, Vec<String>>,
    /// Last registration mirrored into Omni for each host id. `changed()` produces a newer
    /// registration in place; comparing it here decides when the provider/declaration need replacement.
    provider_registrations: BTreeMap<String, folia_mods_runtime::SourceRegistration>,
    /// `reloadKeyOf` for each active runtime copy. Source copies whose key is unchanged survive
    /// reloads; ordinary mods are restarted as upstream's non-differential compatibility behavior.
    runtime_keys: BTreeMap<String, String>,
    /// Serial digest-confirmation requests behind the one visible prompt, matching upstream's
    /// sequential native dialogs during batch enable.
    enable_queue: Vec<ModConfirmation>,
    snapshot: ModsSnapshot,
    install_job: Option<mpsc::Receiver<Result<folia_mods::InstallSuccess, String>>>,
    uninstall_job: Option<mpsc::Receiver<(String, Result<(), String>)>>,
    market_runtime: Option<tokio::runtime::Runtime>,
    market: Option<Arc<ModMarket>>,
    market_progress_tx: mpsc::Sender<MarketProgress>,
    market_progress_rx: mpsc::Receiver<MarketProgress>,
    market_catalog_job: Option<MarketJob<CatalogResponse>>,
    market_install_jobs: BTreeMap<String, MarketJob<MarketInstallResult>>,
    market_readme_jobs: BTreeMap<String, MarketJob<ReadmeResponse>>,
    /// FIFO `update all` orchestration: upstream awaits one install — and the reload it
    /// causes — completely before starting the next, so only one update is ever in flight.
    market_update_queue: VecDeque<String>,
    market_update_active: Option<String>,
    command_jobs: BTreeMap<String, mpsc::Receiver<Result<serde_json::Value, String>>>,
    fingerprint: Option<(u64, u64)>,
    last_poll: std::time::Instant,
}

impl ModSupervisor {
    pub fn new(store: Store, data_dir: PathBuf, keyring_service: String) -> Self {
        let fresh_profile = config_profile_fresh(store.dir());
        Self::new_with_profile(store, data_dir, keyring_service, fresh_profile)
    }

    /// `new` with the profile freshness judged by the shell before anything could write a store.
    pub fn new_with_profile(store: Store, data_dir: PathBuf, keyring_service: String, fresh_profile: bool) -> Self {
        let mut approvals = ApprovalStore::load(store.clone());
        if let Err(error) = approvals.initialize_sources_onboarding(fresh_profile) {
            tracing::warn!(%error, "sources onboarding state could not be initialized");
        }
        let base: SharedHost = match ProductionHost::new(data_dir.clone(), keyring_service) {
            Ok(host) => host,
            Err(error) => {
                tracing::warn!(%error, "production mod host unavailable; using the closed null host");
                Arc::new(NullHost)
            }
        };
        let bridge = ModHostBridge::default();
        let ui_host = Arc::new(UiRuntimeHost::new(base, bridge.clone()));
        ui_host.set_data_dir(data_dir.clone());
        // One client-to-main rpc router per supervisor: main entries register on
        // activation (runtime.rs), clients dispatch through the ui host — upstream's
        // renderer-to-mod-process IPC, which ytm's whole playback chain rides on.
        let rpc_router = Arc::new(folia_mods_runtime::main_entry_host::MainRpcRouter::new());
        ui_host.set_rpc_router(rpc_router.clone());
        let host: SharedHost = ui_host.clone();
        // The main-entry host backing api.seal/legacy/native/net/media/rpc for
        // mod.json `main` entries — upstream's main-process services. One
        // instance per supervisor; mod facts are declared per activation.
        let main_host = ProductionMainEntryHost::new(data_dir.clone());
        // `api.runtime.getPlaybackSnapshot` reads the same shell-published public playback
        // picture as the client playback service; the hook is read per call, so later pushes
        // are visible to long-lived main entries exactly as upstream's main-process snapshot.
        let snapshot_ui_host = ui_host.clone();
        main_host.set_playback_snapshot(std::sync::Arc::new(move || snapshot_ui_host.main_playback_snapshot()));
        // `api.windows.hidden` — the ytm BotGuard sandbox surface — backed by the
        // shell's hidden WebView2 host (slices 1-2). Wired before any mod can boot.
        main_host.set_hidden_window_ops(std::sync::Arc::new(crate::hidden_window_ops::WebviewWindowOps::new(data_dir.clone())));
        // `render.exportVideo` — the shell's offscreen visualizer harness piping frames
        // into ffmpeg (upstream's parked transparent export window + capturePage).
        crate::export_video::install(&main_host);
        // The folia-mod:// playback bridge: upstream serves these URLs inside
        // Chromium; here the loopback bridge answers them through serve_media
        // and the omni pipeline fetches plain HTTP. The backend rewrite is
        // armed once for the process.
        let media_bridge = crate::mod_media_bridge::MediaBridge::start();
        if let Some(bridge) = &media_bridge {
            folia_omni::set_media_bridge_base(Some(bridge.base_url()));
        }
        let (market_progress_tx, market_progress_rx) = mpsc::channel();
        Self {
            store,
            data_dir,
            host,
            ui_host,
            rpc_router,
            bridge,
            main_host,
            media_bridge,
            online_runtime: std::sync::Mutex::new(None),
            account_signatures: BTreeMap::new(),
            account_signatures_initialized: false,
            manager: None,
            providers: BTreeMap::new(),
            provider_registrations: BTreeMap::new(),
            runtime_keys: BTreeMap::new(),
            enable_queue: Vec::new(),
            snapshot: ModsSnapshot::default(),
            install_job: None,
            uninstall_job: None,
            market_runtime: None,
            market: None,
            market_progress_tx,
            market_progress_rx,
            market_catalog_job: None,
            market_install_jobs: BTreeMap::new(),
            market_readme_jobs: BTreeMap::new(),
            market_update_queue: VecDeque::new(),
            market_update_active: None,
            command_jobs: BTreeMap::new(),
            fingerprint: None,
            last_poll: std::time::Instant::now(),
        }
    }

    /// Connects the online facade after construction; OnlineHost is created before the supervisor in the shell.
    pub fn set_online_access(&self, omni: folia_omni::Omni, runtime: tokio::runtime::Handle) {
        self.ui_host.set_online(omni, runtime.clone());
        *self.online_runtime.lock().unwrap_or_else(|error| error.into_inner()) = Some(runtime);
    }

    fn refresh_dynamic_account(&self, omni: &folia_omni::Omni, host_id: &str) {
        let Some(runtime) = self.online_runtime.lock().unwrap_or_else(|error| error.into_inner()).clone() else { return };
        let omni = omni.clone();
        let host_id = host_id.to_owned();
        drop(runtime.spawn(async move {
            let _ = omni.refresh_provider_account(&host_id).await;
        }));
    }

    /// Broadcasts one host-originated Folium event to every live worker.
    pub fn emit_event(&mut self, name: &str, event: serde_json::Value) {
        self.emit_event_per_mod(name, &|_| event.clone());
    }

    /// Upstream emitFoliumEventPerMod: every active mod receives a payload
    /// personalized for its own id (queue changes use this for byThisMod).
    pub fn emit_event_per_mod(&mut self, name: &str, event_for: &dyn Fn(&str) -> serde_json::Value) {
        let Some(manager) = self.manager.as_ref() else { return };
        for mod_id in manager.active_ids() {
            if let Some(runtime) = manager.runtime(&mod_id)
                && let Err(error) = runtime.emit(name, event_for(&mod_id))
            {
                tracing::debug!(%mod_id, %name, %error, "folium event could not be delivered");
            }
        }
    }

    pub fn has_event_handlers(&self, name: &str) -> bool {
        self.manager.as_ref().is_some_and(|manager| manager.has_event_handlers(name))
    }

    /// Runs one synchronous Folium hook chain in upstream priority order.
    pub fn dispatch_hook_sync(&mut self, name: &str, event: serde_json::Value) -> Option<(serde_json::Value, Vec<String>)> {
        self.manager.as_ref().map(|manager| manager.dispatch_hook(name, event, false, &|_| false))
    }

    /// Runs `playback.beforePlay`'s asynchronous chain and returns its function-backed state.
    /// The rune shell is synchronous at the activation point, so awaiting is blocking there;
    /// the upstream cancellation/replacement ordering itself is preserved.
    pub fn dispatch_before_play(&mut self, event: serde_json::Value) -> Option<(serde_json::Value, Vec<String>, serde_json::Value)> {
        self.manager.as_ref().map(|manager| manager.dispatch_hook_with_state("playback.beforePlay", event, true, &|_| false))
    }

    /// Mirrors `sources.changed()` and manual unregister/re-register into Omni. The rune shell polls;
    /// upstream applies synchronously inside the handle call, so this is cadence-bound by the shell pump.
    pub fn sync_provider_updates(&mut self, omni: Option<&folia_omni::Omni>) {
        let Some(omni) = omni else { return };
        let Some(manager) = self.manager.as_ref() else { return };
        let provider_rows = self.providers.clone();
        for (mod_id, host_ids) in provider_rows {
            let Some(runtime) = manager.runtime(&mod_id).cloned() else { continue };
            for host_id in host_ids {
                let current = runtime.source_registration_by_host_id(&host_id);
                let previous = self.provider_registrations.get(&host_id).cloned();
                match (current, previous) {
                    (Some(current), Some(previous)) if current != previous => {
                        omni.declare_source(&host_id, folia_omni::derive_source_declaration(&current));
                        omni.add_provider(std::sync::Arc::new(folia_omni::folium_runtime_adapter(runtime.clone(), current.clone())));
                        let account_host_id = host_id.clone();
                        self.provider_registrations.insert(host_id, current);
                        self.refresh_dynamic_account(omni, &account_host_id);
                    }
                    (Some(current), None) => {
                        omni.declare_source(&host_id, folia_omni::derive_source_declaration(&current));
                        omni.add_provider(std::sync::Arc::new(folia_omni::folium_runtime_adapter(runtime.clone(), current.clone())));
                        let account_host_id = host_id.clone();
                        self.provider_registrations.insert(host_id, current);
                        self.refresh_dynamic_account(omni, &account_host_id);
                    }
                    (None, Some(_)) => {
                        omni.remove_provider(&host_id);
                        omni.undeclare_source(&host_id);
                        self.provider_registrations.remove(&host_id);
                        self.ui_host.drop_resolved_songs(&host_id);
                    }
                    _ => {}
                }
            }
        }

        let initialized = self.account_signatures_initialized;
        let mut next_signatures = BTreeMap::new();
        for summary in omni.folium_provider_summaries() {
            let Some(provider) = summary.get("providerId").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
            let account = omni.provider_account(&provider);
            let signature = if !omni.provider_requires_account(&provider) {
                "signed-out".to_owned()
            } else if let Some(user) = account.user.as_ref() {
                format!("signed-in
{}", user.id)
            } else if account.status == "anonymous" {
                "signed-out".to_owned()
            } else {
                "unknown".to_owned()
            };
            if initialized && self.account_signatures.get(&provider) != Some(&signature) {
                self.ui_host.drop_resolved_songs(&provider);
                let event = self.ui_host.folium_account_state(omni, &provider);
                self.emit_event("account.changed", event);
            }
            next_signatures.insert(provider, signature);
        }
        self.account_signatures = next_signatures;
        self.account_signatures_initialized = true;
    }

    pub fn active_providers(&self) -> Vec<String> {
        self.providers.values().flatten().cloned().collect()
    }

    /// The client-to-main rpc router — debug verification drives main-entry
    /// handlers through it from a non-runtime thread, upstream's exact cross-thread shape.
    pub fn rpc_router(&self) -> Arc<folia_mods_runtime::main_entry_host::MainRpcRouter> {
        self.rpc_router.clone()
    }

    /// Debug automation's direct source-capability call. Production surfaces go through Omni;
    /// this entry exists so laptop probes can distinguish the runtime/mod boundary from the
    /// online seam above it without clicking through a sign-in window.
    pub fn invoke_provider_source(
        &self,
        host_id: &str,
        capability: &str,
        member: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let source = self
            .provider_registrations
            .get(host_id)
            .cloned()
            .ok_or_else(|| format!("unknown-source:{host_id}"))?;
        let runtime = self
            .manager
            .as_ref()
            .and_then(|manager| manager.runtime(&source.mod_id))
            .ok_or_else(|| format!("inactive-runtime:{}", source.mod_id))?;
        runtime.invoke_source(&source, capability, member, args).map_err(|error| error.to_string())
    }

    pub fn snapshot(&self) -> &ModsSnapshot {
        &self.snapshot
    }

    /// Starts one registered command. Values are the surface's edited values;
    /// schema defaults are merged exactly as upstream's runFoliumCommand does.
    pub fn run_command(&mut self, command_id: &str, values: &serde_json::Value) -> Result<(), String> {
        self.refresh_command_registry();
        if self.command_jobs.contains_key(command_id) {
            return Ok(());
        }
        let Some(command) = self.snapshot.commands.iter().find(|command| command.id == command_id).cloned() else {
            return Err("command-missing".to_owned());
        };
        let Some(manager) = self.manager.as_ref() else { return Err("mod-runtime-missing".to_owned()) };
        let Some(runtime) = manager.runtime(&command.mod_id).cloned() else { return Err("command-runtime-missing".to_owned()) };
        let merged = folia_mods::merge_folium_param_values(&command.params, Some(values));
        let payload = serde_json::json!({"values":merged});
        let (tx, rx) = mpsc::channel();
        let token = command.token.clone();
        std::thread::spawn(move || {
            let result = runtime.invoke_command_token(&token, payload).map_err(|error| error.to_string());
            let _ = tx.send(result);
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        self.command_jobs.insert(command_id.to_owned(), rx);
        self.snapshot.command_states.insert(
            command_id.to_owned(),
            folia_mods::FoliumCommandRunState { running: true, last_error: None, last_result: None },
        );
        Ok(())
    }

    /// The runtime cost inputs for one mod — upstream modCost.ts's read of the runtime
    /// registries, fed straight into `describe_mod_cost` at the surface.
    pub fn cost_inputs(&self, mod_id: &str) -> Option<serde_json::Value> {
        self.manager.as_ref().map(|manager| manager.registries().cost().cost_inputs(mod_id))
    }

    fn refresh_command_registry(&mut self) {
        let entries = self
            .manager
            .as_ref()
            .map(|manager| manager.registries().entries("commands"))
            .unwrap_or_default();
        self.snapshot.commands = entries.iter().map(ModCommandSummary::from_registry).collect();
        let live: std::collections::BTreeSet<&str> = self.snapshot.commands.iter().map(|command| command.id.as_str()).collect();
        self.snapshot.command_states.retain(|id, _| live.contains(id.as_str()));
        self.command_jobs.retain(|id, _| live.contains(id.as_str()));

        let sections = self
            .manager
            .as_ref()
            .map(|manager| manager.registries().entries("settingsSections"))
            .unwrap_or_default();
        self.snapshot.settings_sections = sections.iter().map(ModSettingsSectionSummary::from_registry).collect();
        let live_sections: std::collections::BTreeSet<String> = self.snapshot.settings_sections.iter().map(|section| section.id.clone()).collect();
        self.snapshot.settings_values.retain(|id, _| live_sections.contains(id));
        for section in self.snapshot.settings_sections.clone() {
            let result = self.host.invoke(HostCall {
                mod_id: section.mod_id.clone(),
                service: "folium.params".to_owned(),
                action: "get".to_owned(),
                payload: serde_json::json!({"scope":section.scope(),"schema":section.settings}),
            });
            if let Ok(values) = result {
                self.snapshot.settings_values.insert(section.id, values);
            }
        }
        let mut secret_keys_by_mod: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for section in &self.snapshot.settings_sections {
            for key in section.settings.iter().filter(|param| param.get("type").and_then(serde_json::Value::as_str) == Some("secret")).filter_map(|param| param.get("key").and_then(serde_json::Value::as_str)) {
                secret_keys_by_mod.entry(section.mod_id.clone()).or_default().push(key.to_owned());
            }
        }
        let live_secret_keys: std::collections::BTreeSet<String> = secret_keys_by_mod
            .iter()
            .flat_map(|(mod_id, keys)| keys.iter().map(move |key| format!("{mod_id}:{key}")))
            .collect();
        self.snapshot.secret_stored.retain(|id, _| live_secret_keys.contains(id));
        for (mod_id, keys) in secret_keys_by_mod {
            if let Ok(state) = self.host.invoke(HostCall {
                mod_id: mod_id.clone(),
                service: "secrets".to_owned(),
                action: "state".to_owned(),
                payload: serde_json::json!({"keys":keys}),
            }) {
                for key in keys {
                    let stored = state.get("stored").and_then(serde_json::Value::as_array).is_some_and(|items| items.iter().any(|item| item.as_str() == Some(key.as_str())));
                    self.snapshot.secret_stored.insert(format!("{mod_id}:{key}"), stored);
                }
            }
        }
    }

    /// Saves or clears one declared secret through the host and publishes the
    /// key-only change notice into the owning runtime.
    pub fn set_secret_value(&mut self, mod_id: &str, key: &str, value: Option<String>) -> Result<(), String> {
        self.host
            .invoke(HostCall {
                mod_id: mod_id.to_owned(),
                service: "secrets".to_owned(),
                action: "set".to_owned(),
                payload: serde_json::json!({"key":key,"value":value}),
            })
            .map_err(|error| error.to_string())?;
        let has_value = self
            .host
            .invoke(HostCall {
                mod_id: mod_id.to_owned(),
                service: "secrets".to_owned(),
                action: "has".to_owned(),
                payload: serde_json::json!({"key":key}),
            })
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        self.snapshot.secret_stored.insert(format!("{mod_id}:{key}"), has_value);
        if let Some(manager) = self.manager.as_ref()
            && let Some(runtime) = manager.runtime(mod_id)
        {
            runtime.notify_secret_changed(key).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Writes one host-side settings field and publishes the merged values into
    /// the owning worker, the same zustand-store write + access subscription
    /// pair upstream performs in the renderer.
    pub fn set_settings_value(&mut self, section_id: &str, key: &str, value: serde_json::Value) -> Result<(), String> {
        self.refresh_command_registry();
        let Some(section) = self.snapshot.settings_sections.iter().find(|section| section.id == section_id).cloned() else {
            return Err("settings-section-missing".to_owned());
        };
        let values = self
            .host
            .invoke(HostCall {
                mod_id: section.mod_id.clone(),
                service: "folium.params".to_owned(),
                action: "set".to_owned(),
                payload: serde_json::json!({"scope":section.scope(),"schema":section.settings,"patch":{key:value}}),
            })
            .map_err(|error| error.to_string())?;
        self.snapshot.settings_values.insert(section_id.to_owned(), values.clone());
        if let Some(manager) = self.manager.as_ref()
            && let Some(runtime) = manager.runtime(&section.mod_id)
        {
            runtime.notify_settings_token(&section.token, values).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn reset_settings_section(&mut self, section_id: &str) -> Result<(), String> {
        self.refresh_command_registry();
        let Some(section) = self.snapshot.settings_sections.iter().find(|section| section.id == section_id).cloned() else {
            return Err("settings-section-missing".to_owned());
        };
        let values = self
            .host
            .invoke(HostCall {
                mod_id: section.mod_id.clone(),
                service: "folium.params".to_owned(),
                action: "reset".to_owned(),
                payload: serde_json::json!({"scope":section.scope(),"schema":section.settings}),
            })
            .map_err(|error| error.to_string())?;
        self.snapshot.settings_values.insert(section_id.to_owned(), values.clone());
        if let Some(manager) = self.manager.as_ref()
            && let Some(runtime) = manager.runtime(&section.mod_id)
        {
            runtime.notify_settings_token(&section.token, values).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn pump_commands(&mut self) {
        let done: Vec<(String, Result<serde_json::Value, String>)> = self
            .command_jobs
            .iter()
            .filter_map(|(id, rx)| match rx.try_recv() {
                Ok(result) => Some((id.clone(), result)),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some((id.clone(), Err("command-worker-lost".to_owned()))),
            })
            .collect();
        for (id, result) in done {
            self.command_jobs.remove(&id);
            match result {
                Ok(result) => {
                    self.snapshot.command_states.insert(
                        id,
                        folia_mods::FoliumCommandRunState {
                            running: false,
                            last_error: None,
                            last_result: Some(folia_mods::summarize_folium_command_result(&result)),
                        },
                    );
                }
                Err(error) => {
                    self.snapshot.command_states.insert(
                        id,
                        folia_mods::FoliumCommandRunState { running: false, last_error: Some(error), last_result: None },
                    );
                }
            }
        }
        self.refresh_command_registry();
    }

    pub fn host_bridge(&self) -> ModHostBridge {
        self.bridge.clone()
    }

    fn ensure_market_host(&mut self) -> Result<(), String> {
        if self.market.is_some() {
            return Ok(());
        }
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("folia-mod-market")
            .enable_all()
            .build()
            .map_err(|error| format!("market-runtime:{error}"))?;
        // Unit tests in optimized profiles must retain the same environment overrides
        // they get in a dev build; otherwise fixture servers are bypassed for the real market.
        let packaged = !cfg!(debug_assertions) && !cfg!(test);
        let origin = resolve_market_origin(packaged, std::env::var("FOLIA_MOD_MARKET_ORIGIN").ok().as_deref());
        let proxies = resolve_release_proxies(packaged, std::env::var("FOLIA_MOD_MARKET_RELEASE_PROXIES").ok().as_deref());
        let progress_tx = self.market_progress_tx.clone();
        let market = ModMarket::new(
            origin,
            self.data_dir.join("mod-market"),
            self.user_mods_dir(),
            proxies,
            Some(Arc::new(move |progress| {
                let _ = progress_tx.send(progress);
                if let Some(waker) = crate::SCAN_WAKER.get() {
                    waker();
                }
            })),
        )?;
        self.market_runtime = Some(runtime);
        self.market = Some(Arc::new(market));
        Ok(())
    }

    /// Starts the catalog read upstream starts when the mods window opens. A
    /// completed read is event-driven; the shell pump applies it.
    pub fn refresh_market_catalog(&mut self, force: bool) -> Result<(), String> {
        if self.market_catalog_job.is_some() {
            return Ok(());
        }
        self.ensure_market_host()?;
        let market = Arc::clone(self.market.as_ref().expect("host ensured above"));
        let (tx, rx) = mpsc::channel();
        let join = self
            .market_runtime
            .as_ref()
            .expect("host ensured above")
            .spawn(async move {
                let result = market.catalog(force).await;
                let _ = tx.send(result);
                if let Some(waker) = crate::SCAN_WAKER.get() {
                    waker();
                }
            });
        self.snapshot.market_catalog_loading = true;
        if force {
            self.snapshot.market_catalog_error = None;
        }
        self.market_catalog_job = Some(MarketJob { rx, join });
        Ok(())
    }

    /// Starts the README read for one catalog mod. The cache key is the mod id
    /// here; the market service itself keys its disk cache by the exact README URL.
    pub fn request_market_readme(&mut self, mod_id: &str) -> Result<(), String> {
        if self.market_readme_jobs.contains_key(mod_id)
            || self.snapshot.market_readmes.get(mod_id).is_some_and(|readme| readme.text.is_some())
        {
            return Ok(());
        }
        self.ensure_market_host()?;
        let readme_url = self
            .snapshot
            .market_catalog
            .as_ref()
            .and_then(|catalog| catalog.mods.iter().find(|entry| entry.id == mod_id))
            .and_then(|entry| entry.readme_url.clone());
        let Some(readme_url) = readme_url else {
            self.snapshot.market_readmes.insert(
                mod_id.to_owned(),
                ReadmeResponse { text: None, error: Some("market-readme-url".to_owned()) },
            );
            return Ok(());
        };
        let market = Arc::clone(self.market.as_ref().expect("host ensured above"));
        let (tx, rx) = mpsc::channel();
        let join = self
            .market_runtime
            .as_ref()
            .expect("host ensured above")
            .spawn(async move {
                let result = market.readme(&readme_url).await;
                let _ = tx.send(result);
                if let Some(waker) = crate::SCAN_WAKER.get() {
                    waker();
                }
            });
        self.market_readme_jobs.insert(mod_id.to_owned(), MarketJob { rx, join });
        if !self.snapshot.market_readme_loading.iter().any(|active| active == mod_id) {
            self.snapshot.market_readme_loading.push(mod_id.to_owned());
        }
        Ok(())
    }

    /// Installed mods with a market or Awesome release newer than the copy on
    /// disk, applying the same tier/signature/host-range/community rules as
    /// upstream `availableUpdateOf` after `describeMarketCatalog`.
    pub fn market_update_ids(&self, community_on: bool) -> Vec<String> {
        let Some(catalog) = self.snapshot.market_catalog.as_ref() else { return Vec::new() };
        let mut ids = Vec::new();
        for row in &self.snapshot.rows {
            // Upstream `marketModel.ts` offers signed market updates to `user` and
            // `override` copies alike; built-in and resources copies are never updated.
            if let Some(market) = catalog.mods.iter().find(|entry| entry.id == row.id) {
                let host_blocks = market.folia.as_deref().is_some_and(|range| {
                    matches!(
                        folia_mods::classify_host_range(FOLIA_HOST_VERSION, range),
                        folia_mods::HostRangeClass::TooOld | folia_mods::HostRangeClass::Invalid
                    )
                });
                if matches!(row.tier, ModTier::User | ModTier::Override)
                    && !host_blocks
                    && folia_mods::compare_mod_versions(Some(&market.version), row.version.as_deref()) > 0
                {
                    ids.push(row.id.clone());
                }
                continue;
            }
            // The Awesome unsigned-release replacement stays restricted exactly as upstream's
            // `releaseCanReplace`: user-tier copies whose signature is unsigned or invalid.
            let release_can_replace =
                row.tier == ModTier::User && matches!(row.signature_status.as_deref(), Some("unsigned" | "invalid"));
            if community_on
                && release_can_replace
                && let Some(entry) = catalog.awesome.iter().find(|entry| entry.id == row.id)
                && let Some(download) = &entry.download
                && folia_mods::compare_mod_versions(Some(&download.version), row.version.as_deref()) > 0
            {
                ids.push(row.id.clone());
            }
        }
        ids
    }

    /// Queue one market install. ModMarket itself serializes concurrent
    /// installs exactly as upstream's promise chain does.
    pub fn install_market_mod(&mut self, mod_id: &str, gate: ModSystemGate) -> Result<(), String> {
        if self.market_install_jobs.contains_key(mod_id) {
            return Err("install-busy".to_owned());
        }
        self.ensure_market_host()?;
        let market = Arc::clone(self.market.as_ref().expect("host ensured above"));
        let mod_id_owned = mod_id.to_owned();
        let (tx, rx) = mpsc::channel();
        let job_mod_id = mod_id_owned.clone();
        let join = self
            .market_runtime
            .as_ref()
            .expect("host ensured above")
            .spawn(async move {
                let result = market.install(&job_mod_id, gate).await;
                let _ = tx.send(result);
                if let Some(waker) = crate::SCAN_WAKER.get() {
                    waker();
                }
            });
        self.market_install_jobs.insert(mod_id_owned.clone(), MarketJob { rx, join });
        self.snapshot.market_installing.push(mod_id_owned);
        Ok(())
    }

    /// Upstream `useModMarketStore.updateAll`: installs run strictly one after another because
    /// every install reloads the mod list. The supervisor owns that FIFO here — the next market
    /// install starts only after the previous result has been applied and the runtime reload has
    /// completed — so reloads never observe a half-updated set. A failed install does not stop
    /// the queue, matching upstream's answer-collecting loop.
    pub fn update_all_market_mods(&mut self, mod_ids: &[String], gate: ModSystemGate) {
        for mod_id in mod_ids {
            let already_queued = self.market_update_queue.iter().any(|queued| queued == mod_id)
                || self.market_update_active.as_deref() == Some(mod_id.as_str());
            if !already_queued {
                self.market_update_queue.push_back(mod_id.clone());
            }
        }
        if self.market_update_active.is_none() {
            self.advance_market_update_queue(gate);
        }
    }

    /// Starts the next queued update. Ids whose install cannot start (an individual install of
    /// the same mod already in flight, or the host unavailable) are skipped exactly as upstream's
    /// loop moves past a failed answer.
    fn advance_market_update_queue(&mut self, gate: ModSystemGate) {
        while let Some(mod_id) = self.market_update_queue.pop_front() {
            // An individual install of the same mod already in flight satisfies the update:
            // adopt it so its completion advances the queue instead of erroring the entry out.
            if self.market_install_jobs.contains_key(&mod_id) {
                self.market_update_active = Some(mod_id);
                return;
            }
            match self.install_market_mod(&mod_id, gate) {
                Ok(()) => {
                    self.market_update_active = Some(mod_id);
                    return;
                }
                Err(error) => {
                    self.snapshot.last_error = Some(error);
                }
            }
        }
        self.market_update_active = None;
    }

    fn pump_market(&mut self, omni: Option<&Omni>, gate: ModSystemGate) {
        while let Ok(progress) = self.market_progress_rx.try_recv() {
            self.snapshot.market_progress.insert(progress.id.clone(), progress);
        }

        if self.market_catalog_job.is_some() {
            let result = self.market_catalog_job.as_ref().and_then(MarketJob::poll);
            if let Some(result) = result {
                self.market_catalog_job = None;
                self.snapshot.market_catalog_loading = false;
                self.snapshot.market_catalog_stale = result.stale;
                self.snapshot.market_catalog_error = result.error;
                if let Some(catalog) = result.catalog {
                    self.snapshot.market_catalog = Some(Arc::new(catalog));
                }
            }
        }

        let finished_readmes = self
            .market_readme_jobs
            .iter()
            .filter_map(|(mod_id, job)| job.poll().map(|result| (mod_id.clone(), result)))
            .collect::<Vec<_>>();
        for (mod_id, result) in finished_readmes {
            self.market_readme_jobs.remove(&mod_id);
            self.snapshot.market_readme_loading.retain(|active| active != &mod_id);
            self.snapshot.market_readmes.insert(mod_id, result);
        }

        let finished = self
            .market_install_jobs
            .iter()
            .filter_map(|(mod_id, job)| job.poll().map(|result| (mod_id.clone(), result)))
            .collect::<Vec<_>>();
        let mut reload_needed = false;
        let mut update_finished = false;
        for (mod_id, result) in finished {
            self.market_install_jobs.remove(&mod_id);
            self.snapshot.market_installing.retain(|active| active != &mod_id);
            if self.market_update_active.as_deref() == Some(mod_id.as_str()) {
                self.market_update_active = None;
                update_finished = true;
            }
            if let Some(id) = result.id.filter(|_| result.error.is_none()) {
                self.snapshot.install_notice = Some(id);
                self.snapshot.last_error = None;
                reload_needed = true;
            } else {
                self.snapshot.last_error = result.error.or(Some("market-install-failed".to_owned()));
            }
        }
        if reload_needed {
            self.reload(omni, gate);
        }
        // The FIFO successor starts only here: the previous result is applied and any reload it
        // caused has completed, which is exactly upstream's awaited `updateAll` iteration boundary.
        if update_finished && self.market_update_active.is_none() && !self.market_update_queue.is_empty() {
            self.advance_market_update_queue(gate);
        }
    }

    fn show_or_queue_enable(&mut self, confirmation: ModConfirmation) {
        if self.snapshot.pending_enable.is_none() {
            self.snapshot.pending_enable = Some(confirmation);
            return;
        }
        let duplicate = self.snapshot.pending_enable.as_ref().is_some_and(|pending| pending.id == confirmation.id)
            || self.enable_queue.iter().any(|queued| queued.id == confirmation.id);
        if !duplicate {
            self.enable_queue.push(confirmation);
        }
    }

    fn advance_enable_queue(&mut self) {
        loop {
            if self.enable_queue.is_empty() {
                self.snapshot.pending_enable = None;
                return;
            }
            let mut next = self.enable_queue.remove(0);
            // Upstream hashes each copy only when its native dialog's turn arrives. Rebinding here
            // keeps an edit made while an earlier dialog was open visible in this confirmation.
            if let Ok(Some((_, digest))) = self.current_mod_digest(&next.id) {
                next.digest = digest;
                self.snapshot.pending_enable = Some(next);
                return;
            }
        }
    }

    /// Opens the digest-bound approval prompt for one ordinary mod. The digest is captured now and
    /// checked again on confirmation; no approval is written here.
    pub fn request_enable(&mut self, mod_id: &str) -> Result<(), String> {
        let Some((_, digest)) = self.current_mod_digest(mod_id)? else {
            return Err("mod-content-unverifiable".to_owned());
        };
        let takeovers = self
            .snapshot
            .rows
            .iter()
            .find(|row| row.id == mod_id)
            .map(|row| row.sources.iter().filter(|source| source.takeover).map(|source| source.id.clone()).collect())
            .unwrap_or_default();
        self.show_or_queue_enable(ModConfirmation { id: mod_id.to_owned(), digest, takeovers });
        self.snapshot.last_error = None;
        Ok(())
    }

    /// Starts the same digest-bound enable confirmation as upstream `assignSourceClaim`: assigning an
    /// unheld short source id to a claimant writes both trust and the claim-holder record only after
    /// the displayed bytes are confirmed unchanged.
    pub fn request_assign_source_claim(&mut self, gate: ModSystemGate, short_id: &str, mod_id: &str) -> Result<(), String> {
        if folia_mods::builtin_source_ids().contains(&short_id) {
            return Err("source-is-carried".to_owned());
        }
        if !gate.mod_system_enabled {
            return Err("mod-not-found".to_owned());
        }
        let discovery = self.discovery_for(mod_id).ok_or_else(|| "mod-not-found".to_owned())?;
        let Some(manifest) = discovery.manifest.as_ref() else { return Err("mod-not-found".to_owned()) };
        let claiming = manifest
            .sources
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .filter(|entry| entry.claims.as_ref().is_some_and(|claims| claims.id == short_id))
            .collect::<Vec<_>>();
        if claiming.is_empty() {
            return Err("mod-does-not-claim".to_owned());
        }
        let source_rows = folia_mods::trusted_rows_by_source();
        if let Some(reason) = claiming.iter().find_map(|entry| {
            entry.claims.as_ref().and_then(|claims| {
                folia_mods::claim_refusal(claims, source_rows.get(short_id), Some(folia_mods::SignatureStatus::Verified))
            })
        }) {
            return Err(reason.to_owned());
        }
        let Some((discovery, digest)) = self.current_mod_digest(mod_id)? else {
            return Err("mod-content-unverifiable".to_owned());
        };
        let trust = folia_mods::assess_discovery(&discovery, &folia_mods::builtin_trusted_keys(), &[]);
        let signature_status = trust.as_ref().map(|trust| trust.signature.status).unwrap_or(folia_mods::SignatureStatus::Unsigned);
        if signature_status == folia_mods::SignatureStatus::Invalid {
            return Err("claim-signature-invalid".to_owned());
        }
        if let Some(manifest) = discovery.manifest.as_ref() {
            for entry in manifest.sources.as_deref().unwrap_or(&[]) {
                if let Some(claims) = entry.claims.as_ref()
                    && claims.id == short_id
                    && let Some(reason) = folia_mods::claim_refusal(claims, source_rows.get(short_id), Some(signature_status))
                {
                    return Err(reason.to_owned());
                }
            }
            let community_gated = matches!(discovery.tier, ModTier::User | ModTier::Resources);
            let official_source = signature_status == folia_mods::SignatureStatus::Verified && manifest.is_source_mod();
            if community_gated && !gate.community_enabled && !official_source {
                return Err("community-off".to_owned());
            }
        }
        self.show_or_queue_enable(ModConfirmation { id: mod_id.to_owned(), digest, takeovers: vec![short_id.to_owned()] });
        self.snapshot.last_error = None;
        Ok(())
    }

    pub fn cancel_enable(&mut self) {
        self.advance_enable_queue();
    }

    /// Writes the approval only when the bytes are still the bytes the prompt displayed.
    pub fn confirm_enable(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str) -> Result<(), String> {
        let Some(pending) = self.snapshot.pending_enable.clone() else { return Err("enable-declined".to_owned()) };
        if pending.id != mod_id {
            return Err("enable-declined".to_owned());
        }
        let Some((discovery, digest)) = self.current_mod_digest(mod_id)? else {
            self.advance_enable_queue();
            return Err("mod-content-unverifiable".to_owned());
        };
        if digest != pending.digest {
            self.advance_enable_queue();
            self.snapshot.last_error = Some("mod-content-changed".to_owned());
            let _ = self.reload_report(omni, gate);
            return Err("mod-content-changed".to_owned());
        }
        let mut approvals = ApprovalStore::load(self.store.clone());
        if discovery.tier == ModTier::Builtin {
            approvals.set_builtin_enabled(mod_id, true).map_err(|error| error.to_string())?;
        } else {
            approvals.confirm_mod(mod_id, &digest).map_err(|error| error.to_string())?;
            if let Some(manifest) = discovery.manifest.as_ref()
                && let Some(entries) = manifest.sources.as_ref()
            {
                let signature_status = folia_mods::assess_discovery(&discovery, &folia_mods::builtin_trusted_keys(), &[])
                    .map(|trust| trust.signature.status);
                let source_rows = folia_mods::trusted_rows_by_source();
                let bundled = folia_mods::builtin_source_ids();
                for entry in entries {
                    let Some(claims) = entry.claims.as_ref() else { continue };
                    if !pending.takeovers.contains(&claims.id) || bundled.contains(&claims.id.as_str()) {
                        continue;
                    }
                    if folia_mods::claim_refusal(claims, source_rows.get(&claims.id), signature_status).is_none() {
                        approvals.set_claim_holder(&claims.id, mod_id).map_err(|error| error.to_string())?;
                    }
                }
            }
        }
        self.advance_enable_queue();
        self.snapshot.last_error = None;
        self.reload(omni, gate);
        Ok(())
    }

    /// A built-in copy does not need digest confirmation; ordinary mods do. This entry point is used
    /// by the toggle only for copies whose trust tier makes confirmation unnecessary.
    pub fn enable_builtin(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str) -> Result<(), String> {
        let builtin_id = self
            .snapshot
            .rows
            .iter()
            .find(|row| row.id == mod_id)
            .and_then(|row| row.builtin_id.clone())
            .unwrap_or_else(|| mod_id.to_owned());
        let mut approvals = ApprovalStore::load(self.store.clone());
        approvals.set_builtin_enabled(&builtin_id, true).map_err(|error| error.to_string())?;
        self.reload(omni, gate);
        Ok(())
    }

    /// Starts the confirmation upstream conducts inside `confirmModOverride`'s native dialog.
    /// The snapshot keeps the exact digest shown to the user; accepting re-reads the files before writing.
    pub fn request_override_confirmation(&mut self, mod_id: &str) -> Result<(), String> {
        let row = self.snapshot.rows.iter().find(|row| row.id == mod_id).cloned().ok_or_else(|| "mod-not-found".to_owned())?;
        let Some(builtin_id) = row.pending_override.clone() else { return Err("no-pending-override".to_owned()) };
        let Some((discovery, digest)) = self.current_mod_digest(mod_id)? else {
            return Err("override-not-verified".to_owned());
        };
        let trust = folia_mods::assess_discovery(&discovery, &folia_mods::builtin_trusted_keys(), &[]).ok_or_else(|| "override-not-verified".to_owned())?;
        if trust.signature.status != folia_mods::SignatureStatus::Verified {
            return Err("override-not-verified".to_owned());
        }
        let version = discovery.manifest.as_ref().map(|manifest| manifest.version.clone()).unwrap_or_default();
        let builtin_version = self
            .snapshot
            .rows
            .iter()
            .find(|row| row.id == builtin_id)
            .and_then(|row| row.version.clone());
        let signature_key = match (trust.signature.key_label, trust.signature.key_id) {
            (Some(label), Some(id)) => Some(format!("{label}, {id}")),
            (_, Some(id)) => Some(id),
            _ => None,
        };
        self.snapshot.pending_override_confirm = Some(ModOverrideConfirmation {
            mod_id: mod_id.to_owned(),
            builtin_id,
            version,
            builtin_version,
            digest,
            signature_key,
            dir_path: discovery.dir_path,
        });
        Ok(())
    }

    pub fn cancel_override_confirmation(&mut self) {
        self.snapshot.pending_override_confirm = None;
    }

    /// Writes the digest-bound override approval only for the exact copy the confirmation displayed.
    /// Like upstream, files changed while the prompt is open make the confirmation inapplicable.
    pub fn confirm_override(&mut self, omni: Option<&Omni>, gate: ModSystemGate) -> Result<(), String> {
        let Some(pending) = self.snapshot.pending_override_confirm.clone() else { return Err("override-declined".to_owned()) };
        let row_pending = self
            .snapshot
            .rows
            .iter()
            .find(|row| row.id == pending.mod_id)
            .and_then(|row| row.pending_override.as_ref())
            .cloned();
        if row_pending.as_deref() != Some(pending.builtin_id.as_str()) {
            self.snapshot.pending_override_confirm = None;
            return Err("no-pending-override".to_owned());
        }
        let Some((discovery, digest)) = self.current_mod_digest(&pending.mod_id)? else {
            return Err("override-not-verified".to_owned());
        };
        if digest != pending.digest {
            self.snapshot.pending_override_confirm = None;
            return Err("override-not-verified".to_owned());
        }
        let signature = folia_mods::assess_discovery(&discovery, &folia_mods::builtin_trusted_keys(), &[])
            .map(|trust| trust.signature.status)
            .unwrap_or(folia_mods::SignatureStatus::Unsigned);
        if signature != folia_mods::SignatureStatus::Verified {
            return Err("override-not-verified".to_owned());
        }
        let mut approvals = ApprovalStore::load(self.store.clone());
        approvals
            .write_override(&pending.mod_id, Some(&pending.builtin_id), Some(&digest))
            .map_err(|error| error.to_string())?;
        self.snapshot.pending_override_confirm = None;
        self.reload(omni, gate);
        Ok(())
    }

    pub fn disable_mod(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str) -> Result<(), String> {
        let mut approvals = ApprovalStore::load(self.store.clone());
        let discovery = self.discovery_for(mod_id);
        let builtin_id = self
            .snapshot
            .rows
            .iter()
            .find(|row| row.id == mod_id)
            .and_then(|row| row.builtin_id.clone())
            .unwrap_or_else(|| mod_id.to_owned());
        let result = if discovery.is_some_and(|discovery| matches!(discovery.tier, ModTier::Builtin | ModTier::Override)) {
            approvals.set_builtin_enabled(&builtin_id, false)
        } else {
            approvals.disable_mod(mod_id)
        };
        result.map_err(|error| error.to_string())?;
        self.enable_queue.retain(|queued| queued.id != mod_id);
        if self.snapshot.pending_enable.as_ref().is_some_and(|pending| pending.id == mod_id) {
            self.advance_enable_queue();
        }
        self.reload(omni, gate);
        Ok(())
    }

    /// Arms the batch confirmation upstream shows as one native dialog before
    /// digest-bound expired-range overrides are written.
    pub fn request_range_override(&mut self, mod_ids: &[String]) {
        self.snapshot.pending_range_override = Some(mod_ids.to_vec());
    }

    pub fn cancel_range_override(&mut self) {
        self.snapshot.pending_range_override = None;
    }

    /// Writes overrides only for mods whose current runtime error is exactly
    /// `host-range-expired` and whose current bytes still produce a digest.
    /// Like upstream, a content update makes the old override useless because
    /// the approval is bound to the digest written here.
    pub fn confirm_range_override(&mut self, omni: Option<&Omni>, gate: ModSystemGate) -> Result<usize, String> {
        let Some(mod_ids) = self.snapshot.pending_range_override.clone() else { return Err("range-override-declined".to_owned()) };
        let mut approvals = ApprovalStore::load(self.store.clone());
        let mut written = 0usize;
        for mod_id in mod_ids.iter().collect::<std::collections::BTreeSet<_>>() {
            let blocked = self
                .snapshot
                .rows
                .iter()
                .any(|row| row.id == *mod_id && row.errors.iter().any(|error| error == "host-range-expired"));
            if !blocked {
                continue;
            }
            let Ok(Some((discovery, digest))) = self.current_mod_digest(mod_id) else { continue };
            let expired = discovery
                .manifest
                .as_ref()
                .and_then(|manifest| manifest.folia.as_deref())
                .is_some_and(|range| folia_mods::classify_host_range(FOLIA_HOST_VERSION, range) == folia_mods::HostRangeClass::Expired);
            if !expired {
                continue;
            }
            approvals.write_range_override(mod_id, Some(&digest)).map_err(|error| error.to_string())?;
            written += 1;
        }
        self.snapshot.pending_range_override = None;
        if written == 0 {
            let _ = self.reload_report(omni, gate);
            return Err("no-expired-range".to_owned());
        }
        self.reload(omni, gate);
        Ok(written)
    }

    /// Removes the digest-bound override and reloads so the mod stops and the
    /// expired range becomes visible again, matching upstream revokeExpiredRange.
    pub fn revoke_range_override(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str) -> Result<(), String> {
        let mut approvals = ApprovalStore::load(self.store.clone());
        approvals.write_range_override(mod_id, None).map_err(|error| error.to_string())?;
        self.reload(omni, gate);
        Ok(())
    }

    /// The mods-window switch semantics upstream's `switchModOn` defines:
    /// disabling a source mod switches its live sources off while leaving its
    /// trust record alone; enabling it switches all sources on only when every
    /// one was off. A mod whose own trust is off must still pass the normal
    /// digest confirmation first.
    pub fn switch_mod_on(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str, on: bool) -> Result<(), String> {
        let Some(row) = self.snapshot.rows.iter().find(|row| row.id == mod_id).cloned() else {
            return Err("mod-not-found".to_owned());
        };
        if row.sources.is_empty() {
            if on {
                return Err("enable-confirmation-required".to_owned());
            }
            return self.disable_mod(omni, gate, mod_id);
        }
        if on && !row.enabled {
            return Err("enable-confirmation-required".to_owned());
        }
        let wanted = if on { "enabled" } else { "disabled" };
        let targets = if on {
            if row.sources_off { row.sources.iter().map(|source| source.id.clone()).collect::<Vec<_>>() } else { Vec::new() }
        } else {
            row.sources.iter().filter(|source| source.state != "disabled").map(|source| source.id.clone()).collect::<Vec<_>>()
        };
        if targets.is_empty() {
            return Ok(());
        }
        let mut approvals = ApprovalStore::load(self.store.clone());
        for source_id in targets {
            approvals.set_source_state(&source_id, wanted).map_err(|error| error.to_string())?;
        }
        self.reload(omni, gate);
        Ok(())
    }

    /// Batch/harness form of upstream `switchModOn`: built-ins switch directly, copies that can
    /// switch without trust switch immediately, and copies needing the digest dialog enter the
    /// serial confirmation queue instead of failing merely because another dialog is visible.
    pub fn switch_mod_on_queued(&mut self, omni: Option<&Omni>, gate: ModSystemGate, mod_id: &str, on: bool) -> Result<(), String> {
        let tier = self.snapshot.rows.iter().find(|row| row.id == mod_id).map(|row| row.tier);
        if on && matches!(tier, Some(ModTier::Builtin | ModTier::Override)) {
            return self.enable_builtin(omni, gate, mod_id);
        }
        match self.switch_mod_on(omni, gate, mod_id, on) {
            Err(error) if on && error == "enable-confirmation-required" => self.request_enable(mod_id),
            result => result,
        }
    }

    /// Switches one known source and replans its mod. `matching` is stored as
    /// given exactly as upstream; capability eligibility is a renderer-side
    /// concern, not a second host rule.
    pub fn set_source_state(&mut self, omni: Option<&Omni>, gate: ModSystemGate, source_id: &str, state: &str) -> Result<(), String> {
        if !matches!(state, "enabled" | "matching" | "disabled") {
            return Err(format!("unknown-source-state:{state}"));
        }
        let known = self.snapshot.rows.iter().any(|row| row.sources.iter().any(|source| source.id == source_id));
        if !known {
            return Err("source-not-found".to_owned());
        }
        if state == "matching"
            && !self
                .snapshot
                .rows
                .iter()
                .flat_map(|row| row.sources.iter())
                .any(|source| source.id == source_id && source.can_match_only)
        {
            return Err("source-cannot-match-only".to_owned());
        }
        let mut approvals = ApprovalStore::load(self.store.clone());
        approvals.set_source_state(source_id, state).map_err(|error| error.to_string())?;
        self.reload(omni, gate);
        Ok(())
    }

    /// The one batch answer of the first-start sources page. Every choice is validated before any
    /// write; host rows are supplied by the shell because Rust still registers legacy native providers
    /// outside the mod runtime, while mod rows come from the loader snapshot.
    pub fn answer_sources_onboarding(
        &mut self,
        omni: Option<&Omni>,
        gate: ModSystemGate,
        choices: &[(String, String)],
        host_rows: &[(String, bool)],
    ) -> Result<(), String> {
        if !self.snapshot.sources_onboarding_owed {
            return Err("sources-onboarding-not-owed".to_owned());
        }
        let builtin_ids = folia_mods::builtin_source_ids();
        for (source_id, state) in choices {
            if !builtin_ids.iter().any(|id| id == source_id) {
                return Err(format!("source-not-built-in:{source_id}"));
            }
            if !matches!(state.as_str(), "enabled" | "matching" | "disabled") {
                return Err(format!("unknown-source-state:{state}"));
            }
            let mod_row = self
                .snapshot
                .rows
                .iter()
                .flat_map(|row| row.sources.iter())
                .find(|source| source.id == *source_id);
            if mod_row.is_some_and(|source| source.takeover) {
                return Err(format!("source-not-built-in:{source_id}"));
            }
            let can_match = mod_row
                .map(|source| source.can_match_only)
                .or_else(|| host_rows.iter().find(|(id, _)| id == source_id).map(|(_, can_match)| *can_match))
                .unwrap_or(false);
            if state == "matching" && !can_match {
                return Err(format!("source-cannot-match-only:{source_id}"));
            }
        }
        let mut approvals = ApprovalStore::load(self.store.clone());
        for (source_id, state) in choices {
            approvals.write_source_state(source_id, state).map_err(|error| error.to_string())?;
        }
        approvals.complete_sources_onboarding().map_err(|error| error.to_string())?;
        self.reload(omni, gate);
        Ok(())
    }

    fn discovery_for(&self, mod_id: &str) -> Option<folia_mods::Discovery> {
        discover_mods(&scan_directories(&self.data_dir))
            .into_values()
            .find(|discovery| discovery.manifest.as_ref().is_some_and(|manifest| manifest.id == mod_id))
    }

    fn current_mod_digest(&self, mod_id: &str) -> Result<Option<(folia_mods::Discovery, String)>, String> {
        let Some(discovery) = self.discovery_for(mod_id) else { return Err("mod-not-found".to_owned()) };
        if discovery.manifest.is_none() || !discovery.validation_errors.is_empty() {
            return Err("mod-invalid".to_owned());
        }
        if discovery.tier == ModTier::Builtin {
            return Ok(Some((discovery, String::new())));
        }
        match compute_trust_digest(&discovery.dir_path) {
            Ok(digest) => Ok(Some((discovery, digest))),
            Err(_) => Ok(None),
        }
    }

    pub fn user_mods_dir(&self) -> PathBuf {
        self.data_dir.join("mods")
    }

    pub fn request_uninstall(&mut self, mod_id: &str) -> Result<(), String> {
        let Some(row) = self.snapshot.rows.iter().find(|row| row.id == mod_id) else {
            return Err("mod-not-found".to_owned());
        };
        if !row.uninstallable {
            return Err("uninstall-not-user-mod".to_owned());
        }
        self.snapshot.pending_uninstall = Some(mod_id.to_owned());
        Ok(())
    }

    pub fn cancel_uninstall(&mut self) {
        self.snapshot.pending_uninstall = None;
    }

    /// Starts the confirmed uninstall. As upstream, the live runtime is stopped
    /// before its folder leaves the mods directory; approval revocation happens
    /// only after the folder is really gone. Data/cache directories are not
    /// touched by this operation.
    pub fn confirm_uninstall(&mut self, omni: Option<&Omni>, mod_id: &str) -> Result<(), String> {
        if self.snapshot.pending_uninstall.as_deref() != Some(mod_id) {
            return Err("uninstall-declined".to_owned());
        }
        if self.uninstall_job.is_some() {
            return Err("install-busy".to_owned());
        }
        let Some(row) = self.snapshot.rows.iter().find(|row| row.id == mod_id).cloned() else {
            self.snapshot.pending_uninstall = None;
            return Err("mod-not-found".to_owned());
        };
        let user_mods_dir = self.user_mods_dir();
        let Some(folder) = user_mods_folder_of(&user_mods_dir, row.tier, &row.dir_path) else {
            self.snapshot.pending_uninstall = None;
            return Err("uninstall-not-user-mod".to_owned());
        };
        self.stop_one_runtime(omni, mod_id);
        self.snapshot.pending_uninstall = None;
        self.snapshot.uninstalling = Some(mod_id.to_owned());
        self.snapshot.last_error = None;
        let (tx, rx) = mpsc::channel();
        self.uninstall_job = Some(rx);
        let mod_id = mod_id.to_owned();
        std::thread::spawn(move || {
            let result = remove_user_mod_folder(&user_mods_dir, &folder);
            let _ = tx.send((mod_id, result));
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        Ok(())
    }

    fn stop_one_runtime(&mut self, omni: Option<&Omni>, mod_id: &str) {
        if let Some(omni) = omni {
            if let Some(ids) = self.providers.get(mod_id) {
                for host_id in ids {
                    omni.remove_provider(host_id);
                }
            }
        }
        self.providers.remove(mod_id);
        if let Some(manager) = self.manager.as_mut()
            && let Err(error) = manager.stop_mod(mod_id)
        {
            tracing::warn!(mod_id, ?error, "mod stop before uninstall reported errors");
        }
    }

    /// Install a user-selected mod zip with the same staged verification and
    /// rollback as upstream's main-process handler, then replan runtimes so a
    /// signed/approved copy is visible immediately. Installation itself never
    /// writes an approval: an unsigned community copy still needs the explicit
    /// digest confirmation row.
    pub fn install_zip(&mut self, gate: ModSystemGate, zip_path: &std::path::Path) -> Result<(), String> {
        if self.install_job.is_some() {
            return Err("install-busy".to_owned());
        }
        let user_mods_dir = self.data_dir.join("mods");
        let zip_path = zip_path.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.snapshot.installing = true;
        self.snapshot.install_notice = None;
        self.snapshot.last_error = None;
        self.install_job = Some(rx);
        std::thread::spawn(move || {
            // The file work stays off the shell thread exactly as upstream's
            // main-process install does. Trust inputs are immutable process
            // data; the approval-sensitive reload happens on completion in
            // the supervisor, never inside this worker.
            let result = install_mod_from_zip(
                &zip_path,
                &ZipInstallOptions {
                    user_mods_dir: &user_mods_dir,
                    mod_system_enabled: gate.mod_system_enabled,
                    community_enabled: gate.community_enabled,
                    keys: builtin_trusted_keys(),
                    revoked_digests: &[],
                    expect: None,
                },
            );
            prune_staging_directory(&user_mods_dir);
            let _ = tx.send(result);
            if let Some(waker) = crate::SCAN_WAKER.get() {
                waker();
            }
        });
        Ok(())
    }

    /// Complete background package mutations. Only here does discovery/reload
    /// run: upstream likewise serializes the folder write first and the live mod
    /// replan second, so a half-written staging directory is never activated.
    pub fn pump_install(&mut self, omni: Option<&Omni>, gate: ModSystemGate) {
        if self.install_job.is_some() {
            let result = match self.install_job.as_ref().map(|job| job.try_recv()) {
                Some(Ok(result)) => Some(result),
                Some(Err(mpsc::TryRecvError::Empty)) => None,
                Some(Err(mpsc::TryRecvError::Disconnected)) => Some(Err("install-write-failed".to_owned())),
                None => None,
            };
            if let Some(result) = result {
                self.install_job = None;
                self.snapshot.installing = false;
                match result {
                    Ok(success) => {
                        self.snapshot.install_notice = Some(success.id.clone());
                        self.snapshot.last_error = None;
                        self.reload(omni, gate);
                    }
                    Err(error) => {
                        self.snapshot.install_notice = None;
                        self.snapshot.last_error = Some(error);
                    }
                }
            }
        }

        if self.uninstall_job.is_some() {
            let result = match self.uninstall_job.as_ref().map(|job| job.try_recv()) {
                Some(Ok(result)) => Some(result),
                Some(Err(mpsc::TryRecvError::Empty)) => None,
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    Some((String::new(), Err("uninstall-trash-failed".to_owned())))
                }
                None => None,
            };
            if let Some((mod_id, result)) = result {
                self.uninstall_job = None;
                self.snapshot.uninstalling = None;
                match result {
                    Ok(()) => {
                        let revocation = (|| -> Result<(), String> {
                            let mut approvals = ApprovalStore::load(self.store.clone());
                            approvals.disable_mod(&mod_id).map_err(|error| error.to_string())?;
                            approvals.write_range_override(&mod_id, None).map_err(|error| error.to_string())?;
                            approvals.write_override(&mod_id, None, None).map_err(|error| error.to_string())?;
                            Ok(())
                        })();
                        self.reload(omni, gate);
                        match revocation {
                            Ok(()) => {
                                self.snapshot.uninstall_notice = Some(mod_id);
                                self.snapshot.last_error = None;
                            }
                            Err(error) => {
                                self.snapshot.last_error = Some(format!("uninstall-failed:{error}"));
                            }
                        }
                    }
                    Err(error) => {
                        self.snapshot.last_error = Some(error);
                        self.reload(omni, gate);
                    }
                }
            }
        }

        self.pump_commands();
        self.pump_market(omni, gate);
    }

    /// Re-reads mods.toml, rediscovers mod bytes, rebuilds the trusted load plan and replaces the active
    /// runtime set. Dynamic providers are removed before teardown so a disabled source fails closed at once.
    pub fn reload(&mut self, omni: Option<&Omni>, gate: ModSystemGate) {
        if let Err(error) = self.reload_report(omni, gate) {
            tracing::warn!(%error, "mods could not be reloaded");
            self.snapshot.last_error = Some(error);
        }
        // Upstream mainWindowChanged: the shell tells every loaded runtime
        // when the main window appears. This shell creates its one window
        // before the mod system activates, so a (re)load always lands in a
        // present-window world; window teardown is covered by the quit
        // settle in shutdown().
        self.notify_main_window_changed(true);
        self.refresh_media_bridge();
    }

    fn reload_report(&mut self, omni: Option<&Omni>, gate: ModSystemGate) -> Result<(), String> {
        let scan = scan_directories(&self.data_dir);
        let directories: Vec<PathBuf> = scan.iter().map(|directory| directory.path.clone()).collect();
        let discoveries = discover_mods(&scan);
        let builtin_scan = scan_builtin_directories();
        let builtin_discoveries = discover_mods(&builtin_scan);
        let mut approvals = ApprovalStore::load(self.store.clone());
        let prior_records = approvals.settings().enabled.clone();

        // Even with the master switch off, digest revocation stays accurate: the next time the page or
        // switch is opened it must not show a stale approval as live. No code starts from this pass.
        if !gate.mod_system_enabled {
            for discovery in discoveries.values().filter(|discovery| discovery.usable() && discovery.tier != ModTier::Builtin) {
                let Some(manifest) = &discovery.manifest else { continue };
                let trust = assess_discovery(discovery, builtin_trusted_keys(), &[]);
                let digest = trust.as_ref().and_then(|trust| trust.trust_digest.as_ref().ok()).map(String::as_str);
                let _ = approvals.resolve_trust(&manifest.id, digest, discovery.tier == ModTier::Repo);
            }
        }

        tracing::info!(
            discoveries = ?discoveries.keys().collect::<Vec<_>>(),
            builtin = ?builtin_discoveries.keys().collect::<Vec<_>>(),
            onboarding_owed = approvals.sources_onboarding_owed(),
            gate_enabled = gate.mod_system_enabled,
            "mod scan"
        );
        let report = folia_mods::plan_persisted_mod_load_with_builtins(
            &discoveries,
            &builtin_discoveries,
            &mut approvals,
            gate,
            FOLIA_HOST_VERSION,
            None,
            "production-startup",
            builtin_trusted_keys(),
            &[],
        )
        .map_err(|error| error.to_string())?;
        for (key, reasons) in &report.rejected {
            tracing::debug!(mod_key = key, ?reasons, "mod rejected before activation");
        }
        let planned_discoveries = report
            .prepared
            .iter()
            .map(|(mod_id, prepared)| (mod_id.clone(), prepared.discovery.clone()))
            .collect::<BTreeMap<_, _>>();

        // Differential reload (upstream `reloadKeyOf`, plan §5.4): an unchanged source copy stays
        // running across enabled<->matching and unrelated reloads. Ordinary mods do not use the
        // keep path; upstream restarts them for compatibility even when their bytes are unchanged.
        let next_keys = report
            .plan
            .order
            .iter()
            .filter_map(|mod_id| report.prepared.get(mod_id).map(|prepared| (mod_id.clone(), reload_key_of(mod_id, prepared, &report, &approvals))))
            .collect::<BTreeMap<_, _>>();
        let active_before = self.manager.as_ref().map(ModRuntimeManager::active_ids).unwrap_or_default();
        let mut kept = std::collections::BTreeSet::new();
        if gate.mod_system_enabled {
            for mod_id in &report.plan.order {
                let Some(prepared) = report.prepared.get(mod_id) else { continue };
                let is_source = prepared.discovery.manifest.as_ref().is_some_and(|manifest| manifest.is_source_mod());
                if is_source
                    && active_before.iter().any(|active| active == mod_id)
                    && self.runtime_keys.get(mod_id) == next_keys.get(mod_id)
                {
                    kept.insert(mod_id.clone());
                }
            }
            // A reloaded dependency reloads its dependent even when the dependent's own key is unchanged.
            loop {
                let mut changed = false;
                for mod_id in kept.clone() {
                    let Some(manifest) = report.prepared.get(&mod_id).and_then(|prepared| prepared.discovery.manifest.as_ref()) else { continue };
                    let dependency_reloaded = manifest.depends.iter().any(|dependency| {
                        let Ok(parsed) = folia_mods::parse_dependency(dependency) else { return false };
                        next_keys.contains_key(&parsed.id) && !kept.contains(&parsed.id)
                    });
                    if dependency_reloaded && kept.remove(&mod_id) {
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
        }
        let stopping = active_before.iter().rev().filter(|mod_id| !kept.contains(*mod_id)).cloned().collect::<Vec<_>>();
        for mod_id in stopping {
            self.stop_runtime_mod(omni, &mod_id);
        }

        if self.manager.is_none() {
            let mut config = RuntimeConfig::new(self.host.clone(), RuntimeRegistries::default());
            config.main_host = self.main_host.clone();
            config.main_rpc_router = Some(self.rpc_router.clone());
            self.manager = Some(ModRuntimeManager::new(config));
        }
        let start_plan = folia_mods::LoadPlan {
            order: report.plan.order.iter().filter(|mod_id| !kept.contains(*mod_id)).cloned().collect(),
            failures: report.plan.failures.clone(),
        };
        let online_runtime = self.online_runtime.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let main_host = self.main_host.clone();
        let manager = self.manager.as_mut().expect("runtime manager just installed");
        let started = if gate.mod_system_enabled {
            manager.start_plan_with(&planned_discoveries, &start_plan, |mod_id, manifest, config| {
                // Contract item 6: declare the manifest facts to the main-entry
                // host before the mod starts — secret slots, source class,
                // legacy-store keys and permissions are what the host closes
                // over, exactly like upstream's main process. Legacy keys come
                // from the builtin-source trust table rows whose source ids the
                // mod claims (upstream trustedKeys/builtinSources).
                let is_source = manifest.is_source_mod();
                let mut legacy_keys = Vec::new();
                if let Some(sources) = manifest.sources.as_ref() {
                    for row in folia_mods::BUILTIN_SOURCE_TABLE {
                        if sources.iter().any(|source| row.1.sources.contains(&source.id.as_str())) {
                            legacy_keys.extend(row.1.store_keys.iter().map(|key| (*key).to_owned()));
                        }
                    }
                }
                tracing::info!(mod_id, ?legacy_keys, is_source, secrets = ?manifest.secrets, "declaring mod to main host");
                main_host.declare_mod(
                    mod_id,
                    manifest.secrets.clone(),
                    is_source,
                    legacy_keys.clone(),
                    manifest.permissions.clone(),
                );
                // The mod-side gate reads the same claims from its runtime
                // config (main_setup_info legacyStoreKeys — the bootstrap
                // enforces api.legacy.store in-context); the host declaration
                // alone never reaches it.
                config.legacy_store_keys = legacy_keys;
                if let Some(resolved) = report.ownership.sources.get(&manifest.id) {
                    for source in resolved {
                        let stored = approvals
                            .source_state(&source.source_id)
                            .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                        let state = folia_mods::source_state_or_default(stored, source.off_by_default);
                        config.source_host_ids.insert(source.local_id.clone(), source.source_id.clone());
                        config.source_states.insert(
                            source.local_id.clone(),
                            match state {
                                "matching" => SourceRuntimeState::Matching,
                                "disabled" => SourceRuntimeState::Disabled,
                                _ => SourceRuntimeState::Enabled,
                            },
                        );
                    }
                } else if let Some(sources) = manifest.sources.as_ref() {
                    for source in sources {
                        let host_id = folia_mods::default_source_host_id(discovery_tier(&planned_discoveries, &manifest.id), manifest, &source.id);
                        let stored = approvals
                            .source_state(&host_id)
                            .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                        let state = folia_mods::source_state_or_default(stored, source.off_by_default == Some(true));
                        config.source_host_ids.insert(source.id.clone(), host_id);
                        config.source_states.insert(
                            source.id.clone(),
                            match state {
                                "matching" => SourceRuntimeState::Matching,
                                "disabled" => SourceRuntimeState::Disabled,
                                _ => SourceRuntimeState::Enabled,
                            },
                        );
                    }
                }
            })
        } else {
            Default::default()
        };
        tracing::info!(
            order = ?report.plan.order,
            failures = ?report.plan.failures,
            rejected = ?report.rejected.keys().collect::<Vec<_>>(),
            started = ?started.started.keys().collect::<Vec<_>>(),
            start_failed = ?started.failed,
            "mod activation"
        );
        for (mod_id, error) in &started.failed {
            tracing::warn!(mod_id, %error, "approved mod failed to activate");
        }
        for mod_id in started.started.keys().chain(kept.iter()) {
            if let Some(key) = next_keys.get(mod_id) {
                self.runtime_keys.insert(mod_id.clone(), key.clone());
            }
        }
        let active_now = manager.active_ids();
        let runtime_handles = active_now
            .iter()
            .filter_map(|mod_id| manager.runtime(mod_id).cloned().map(|runtime| (mod_id.clone(), runtime)))
            .collect::<Vec<_>>();
        self.ui_host.replace_source_runtime_handles(runtime_handles, manager.registries().sources());

        if let Some(omni) = omni {
            for (mod_id, activation) in &started.started {
                let Some(runtime) = manager.runtime(mod_id).cloned() else { continue };
                let mut ids = Vec::new();
                for source in &activation.sources {
                    let host_id = source.host_id.clone();
                    let declaration = folia_omni::derive_source_declaration(source);
                    if let Ok(mut source_settings) = folia_store::SourceSettings::load(&self.store) {
                        let can_match = folia_omni::declares_match_only(&declaration);
                        if source_settings.match_only.get(&host_id) != Some(&can_match) {
                            source_settings.match_only.insert(host_id.clone(), can_match);
                            if let Err(error) = self.store.save(&source_settings) {
                                tracing::warn!(%error, source = host_id, "source match-only memory could not be written");
                            }
                        }
                    }
                    omni.declare_source(&host_id, declaration);
                    omni.add_provider(Arc::new(folium_runtime_adapter(runtime.clone(), source.clone())));
                    self.provider_registrations.insert(host_id.clone(), source.clone());
                    if let Some(runtime_handle) = online_runtime.clone() {
                        let account_omni = omni.clone();
                        let account_host_id = host_id.clone();
                        drop(runtime_handle.spawn(async move {
                            let _ = account_omni.refresh_provider_account(&account_host_id).await;
                        }));
                    }
                    ids.push(host_id);
                }
                if !ids.is_empty() {
                    self.providers.insert(mod_id.clone(), ids);
                }
                if !activation.warnings.is_empty() {
                    tracing::debug!(mod_id, warnings = ?activation.warnings, "mod activated with compatibility warnings");
                }
            }
        }
        if !self.providers.is_empty() {
            tracing::info!(providers = ?self.active_providers(), "Folium source providers activated");
        }

        let user_mods_dir = self.user_mods_dir();
        let remembered_match_only = remembered_match_only(&self.store);
        let mut row_discoveries = planned_discoveries.clone();
        for discovery in discoveries.values().chain(builtin_discoveries.values()) {
            // With the master switch off the loader prepares nothing, but upstream still lists the
            // discovered copies; with it on, valid copies come from `prepared` so override shadowing
            // does not leak a second row.
            if !discovery.usable() || !gate.mod_system_enabled {
                row_discoveries.entry(discovery.key.clone()).or_insert_with(|| discovery.clone());
            }
        }
        let rows = row_discoveries
            .values()
            .map(|discovery| {
                let manifest = discovery.manifest.as_ref();
                let trust = if discovery.tier == ModTier::Builtin {
                    None
                } else {
                    report.trust.get(manifest.map(|manifest| manifest.id.as_str()).unwrap_or_default()).cloned().or_else(|| {
                        discovery.usable().then(|| assess_discovery(discovery, builtin_trusted_keys(), &[])).flatten()
                    })
                };
                let digest = trust.as_ref().and_then(|trust| trust.trust_digest.as_ref().ok()).cloned();
                let digest_error = trust.as_ref().and_then(|trust| trust.trust_digest.as_ref().err().map(|error| error.to_string()));
                let signature = trust.as_ref().map(|trust| &trust.signature);
                let id = manifest.map(|manifest| manifest.id.clone()).unwrap_or_else(|| discovery.key.clone());
                let prior = prior_records.get(&id);
                let current = approvals.trust(&id);
                let prepared = report.prepared.get(&id);
                let enabled = prepared.map(|prepared| prepared.enabled).unwrap_or_else(|| {
                    if discovery.tier == ModTier::Builtin {
                        manifest.is_some_and(|manifest| approvals.builtin_enabled(&manifest.id))
                    } else {
                        current.is_some_and(|record| record.enabled)
                    }
                });
                let trust_stale = prepared.map(|prepared| prepared.trust_stale).unwrap_or_else(|| {
                    discovery.tier != ModTier::Builtin
                        && prior.is_some_and(|record| record.enabled)
                        && !enabled
                        && digest.is_some()
                });
                let range_overridden = discovery.tier != ModTier::Builtin
                    && manifest
                        .and_then(|manifest| manifest.folia.as_deref())
                        .is_some_and(|range| {
                            folia_mods::classify_host_range(FOLIA_HOST_VERSION, range) == folia_mods::HostRangeClass::Expired
                        })
                    && approvals.is_range_override_confirmed(&id, digest.as_deref());
                let mut errors = discovery.validation_errors.clone();
                if let Some(reasons) = report.rejected.get(&discovery.key) {
                    errors.extend(reasons.iter().cloned());
                }
                if let Some(reasons) = report.plan.failures.get(&id) {
                    errors.extend(reasons.iter().cloned());
                }
                if let Some(error) = started.failed.get(&id) {
                    errors.push(error.clone());
                }
                if let Some(error) = &digest_error {
                    errors.push(format!("mod content is unverifiable: {error}"));
                }
                errors.sort();
                errors.dedup();
                let sources = manifest
                    .and_then(|manifest| manifest.sources.as_ref())
                    .map(|declared| {
                        if let Some(resolved) = manifest.and_then(|manifest| report.ownership.sources.get(&manifest.id)) {
                            return resolved
                                .iter()
                                .map(|source| {
                                    let declaration = declared.iter().find(|entry| entry.id == source.local_id);
                                    let stored = approvals
                                        .source_state(&source.source_id)
                                        .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                                    ModSourceSummary {
                                        id: source.source_id.clone(),
                                        local_id: source.local_id.clone(),
                                        name: localized_label(declaration.and_then(|entry| entry.name.as_ref()), &source.local_id),
                                        state: folia_mods::source_state_or_default(stored, source.off_by_default).to_owned(),
                                        keep_for_matching: source.keep_for_matching,
                                        off_by_default: source.off_by_default,
                                        takeover: source.takeover,
                                        can_match_only: source_can_match_only(omni, &remembered_match_only, &source.source_id),
                                        enable_notice: declaration.and_then(|entry| entry.enable_notice.as_ref()).and_then(|notice| {
                                            let text = localized_label(Some(notice), "");
                                            (!text.is_empty()).then_some(text)
                                        }),
                                    }
                                })
                                .collect::<Vec<_>>();
                        }
                        declared
                            .iter()
                            .filter_map(|source| {
                                let manifest = manifest?;
                                let host_id = folia_mods::default_source_host_id(discovery.tier, manifest, &source.id);
                                let stored = approvals
                                    .source_state(&host_id)
                                    .filter(|state| matches!(*state, "enabled" | "matching" | "disabled"));
                                let state = folia_mods::source_state_or_default(stored, source.off_by_default == Some(true)).to_owned();
                                Some(ModSourceSummary {
                                    id: host_id.clone(),
                                    local_id: source.id.clone(),
                                    name: localized_label(source.name.as_ref(), &source.id),
                                    state,
                                    keep_for_matching: source.keep_for_matching == Some(true),
                                    off_by_default: source.off_by_default == Some(true),
                                    takeover: false,
                                    can_match_only: source_can_match_only(omni, &remembered_match_only, &host_id),
                                    enable_notice: source.enable_notice.as_ref().and_then(|notice| {
                                        let text = localized_label(Some(notice), "");
                                        (!text.is_empty()).then_some(text)
                                    }),
                                })
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let source_ids = sources.iter().map(|source| source.id.clone()).collect::<Vec<_>>();
                let states = sources.iter().map(|source| source.state.as_str()).collect::<Vec<_>>();
                let sources_off = !sources.is_empty() && folia_mods::source_mode_of(&states) == folia_mods::SourceMode::Off;
                let ownership_notes = report.ownership.notes.get(&id).cloned().unwrap_or_default();
                let ownership_refusal = report
                    .ownership
                    .refused
                    .get(&id)
                    .map(|refusal| (refusal.reason.clone(), refusal.detail.clone()));
                let pending_override = report.ownership.pending_override.get(&id).cloned();
                let unconfirmed_claims = if ownership_notes.iter().any(|note| note == "claim-unconfirmed") {
                    manifest
                        .and_then(|manifest| manifest.sources.as_ref())
                        .map(|sources| sources.iter().filter_map(|source| source.claims.as_ref().map(|claims| claims.id.clone())).collect())
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                ModSummary {
                    key: discovery.key.clone(),
                    id: id.clone(),
                    name: manifest.map(|manifest| manifest.name.clone()).unwrap_or_else(|| discovery.key.clone()),
                    version: manifest.map(|manifest| manifest.version.clone()),
                    author: manifest.and_then(|manifest| manifest.author.clone()),
                    description: manifest.and_then(|manifest| manifest.description.clone()),
                    permissions: manifest.map(|manifest| manifest.permissions.clone()).unwrap_or_default(),
                    experimental: manifest.map(|manifest| manifest.experimental.clone()).unwrap_or_default(),
                    embed_origins: manifest.map(|manifest| manifest.embed_origins.clone()).unwrap_or_default(),
                    folia: manifest.and_then(|manifest| manifest.folia.clone()),
                    client: manifest.and_then(|manifest| manifest.client.clone()),
                    has_main: manifest.is_some_and(|manifest| manifest.main.is_some()),
                    tier: discovery.tier,
                    dir_path: discovery.dir_path.clone(),
                    digest,
                    digest_error,
                    signature_status: signature.map(|signature| format!("{:?}", signature.status).to_lowercase()),
                    signature_key: signature.and_then(|signature| signature.key_label.clone().or(signature.key_id.clone())),
                    enabled,
                    trust_stale,
                    range_overridden,
                    active: active_now.iter().any(|active| active == &id),
                    uninstallable: user_mods_folder_of(&user_mods_dir, discovery.tier, &discovery.dir_path).is_some(),
                    load_order: report.plan.order.iter().position(|planned| planned == &id),
                    source_ids,
                    sources,
                    sources_off,
                    community_blocked: report.rejected.get(&discovery.key).is_some_and(|reasons| reasons.iter().any(|reason| reason == "community-off")),
                    ownership_notes,
                    ownership_refusal,
                    pending_override,
                    alternate: prepared.and_then(|prepared| prepared.alternate.clone()),
                    shadowed_by: prepared.and_then(|prepared| prepared.shadowed_by.clone()),
                    builtin_id: prepared.and_then(|prepared| prepared.builtin_id.clone()),
                    unconfirmed_claims,
                    errors,
                    warnings: discovery.warnings.clone(),
                }
            })
            .collect();

        self.fingerprint = store_fingerprint(&self.store);
        self.snapshot.rows = rows;
        self.snapshot.directories = directories;
        self.snapshot.active_providers = self.active_providers();
        self.snapshot.sources_onboarding_owed = approvals.sources_onboarding_owed();
        self.snapshot.last_error = None;
        Ok(())
    }

    /// True when mods.toml changed since the last activation pass. The shell calls this only when its platform
    /// watcher wakes it (which also samples mods.toml every five seconds), so there is no time gate here: a gate
    /// could swallow the one wake-up a change produces. Individual approvals are digest-bound inside the
    /// subsequent reload, so this never bypasses trust.
    pub fn approvals_changed(&mut self) -> bool {
        self.last_poll = std::time::Instant::now();
        let current = store_fingerprint(&self.store);
        if current == self.fingerprint {
            false
        } else {
            self.fingerprint = current;
            true
        }
    }

    /// Points the media bridge at the live runtimes. Refreshed after every
    /// reload and stop — a stopped mod drops out and its media URLs answer
    /// 404, upstream's unknown-mod shape.
    fn refresh_media_bridge(&self) {
        let Some(bridge) = &self.media_bridge else { return };
        let mut runtimes = BTreeMap::new();
        if let Some(manager) = self.manager.as_ref() {
            for mod_id in manager.active_ids() {
                if let Some(runtime) = manager.runtime(&mod_id) {
                    runtimes.insert(mod_id, runtime.clone());
                }
            }
        }
        bridge.set_runtimes(runtimes);
    }

    /// Drives every active runtime's timer queue one step — upstream's
    /// setTimeout/setInterval pump, which nodeEntry runs inside the runtime.
    /// Errors are reported per mod, never fatal to the pump.
    pub fn tick_mods(&mut self, now_ms: f64) {
        if let Some(manager) = self.manager.as_mut() {
            for mod_id in manager.active_ids() {
                if let Some(runtime) = manager.runtime(&mod_id)
                    && let Err(error) = runtime.tick(now_ms)
                {
                    tracing::warn!(mod_id, %error, "mod timer tick failed");
                }
            }
        }
    }

    /// Upstream mainWindowChanged fanout (modSystem.cjs): the shell tells
    /// every loaded runtime when the main window appears or goes away.
    pub fn notify_main_window_changed(&mut self, present: bool) {
        if let Some(manager) = self.manager.as_mut() {
            for mod_id in manager.active_ids() {
                if let Some(runtime) = manager.runtime(&mod_id)
                    && let Err(error) = runtime.notify_main_window_changed(present)
                {
                    tracing::warn!(mod_id, %error, "mod main-window notification failed");
                }
            }
        }
    }

    pub fn has_active_mods(&self) -> bool {
        self.manager.as_ref().map(|manager| !manager.active_ids().is_empty()).unwrap_or(false)
    }

    fn stop_runtime_mod(&mut self, omni: Option<&Omni>, mod_id: &str) {
        if let Some(omni) = omni {
            if let Some(ids) = self.providers.remove(mod_id) {
                for host_id in ids {
                    omni.remove_provider(&host_id);
                    omni.undeclare_source(&host_id);
                    self.provider_registrations.remove(&host_id);
                }
            }
        } else if let Some(ids) = self.providers.remove(mod_id) {
            for host_id in ids {
                self.provider_registrations.remove(&host_id);
            }
        }
        if let Some(manager) = self.manager.as_mut() {
            // Upstream reloadChanged/stopMod: a mod that stops gets its
            // onBeforeUnload awaited (3s at most, inside settle) first.
            if let Some(runtime) = manager.runtime(mod_id) {
                if let Err(error) = runtime.settle_main_before_unload(false) {
                    tracing::warn!(mod_id, %error, "mod before-unload settle failed");
                }
            }
            match manager.stop_mod(mod_id) {
                Ok(errors) if !errors.is_empty() => tracing::warn!(mod_id, ?errors, "mod teardown reported errors"),
                Ok(_) => {}
                Err(error) => tracing::warn!(mod_id, %error, "mod teardown failed"),
            }
        }
        // Contract item 6: release_mod after stop — served media names, media
        // rules and legacy claims the mod held die with its runtime.
        self.main_host.release_mod(mod_id);
        self.runtime_keys.remove(mod_id);
    }

    pub fn shutdown(&mut self, omni: Option<&Omni>) {
        if let Some(omni) = omni {
            for host_id in self.providers.values().flatten() {
                omni.remove_provider(host_id);
                omni.undeclare_source(host_id);
            }
        }
        self.providers.clear();
        self.provider_registrations.clear();
        self.runtime_keys.clear();
        if let Some(mut manager) = self.manager.take() {
            // Upstream before-quit: every stopping source mod's onBeforeUnload
            // handlers run with quit=true before teardown.
            for mod_id in manager.active_ids() {
                if let Some(runtime) = manager.runtime(&mod_id) {
                    if let Err(error) = runtime.settle_main_before_unload(true) {
                        tracing::warn!(mod_id, %error, "mod before-quit settle failed");
                    }
                }
            }
            let released = manager.active_ids();
            for (mod_id, errors) in manager.shutdown() {
                tracing::warn!(mod_id, ?errors, "mod teardown reported errors");
            }
            for mod_id in &released {
                self.main_host.release_mod(mod_id);
            }
        }
    }
}

impl Drop for ModSupervisor {
    fn drop(&mut self) {
        // Omni is usually dropped after the shell; runtime teardown is still generation-scoped and safe
        // even when provider removal is no longer possible here.
        if let Some(mut manager) = self.manager.take() {
            let _ = manager.shutdown();
        }
    }
}

/// Upstream `userModsFolderOf`: only a top-level, non-hidden folder inside
/// the user mods directory may be removed from the panel. The check is
/// lexical like `path.resolve`/`path.relative`; it never follows symlinks.
fn user_mods_folder_of(user_mods_dir: &std::path::Path, tier: ModTier, dir_path: &std::path::Path) -> Option<PathBuf> {
    if !matches!(tier, ModTier::User | ModTier::Override) {
        return None;
    }
    let relative = dir_path.strip_prefix(user_mods_dir).ok()?;
    let mut components = relative.components();
    let std::path::Component::Normal(first) = components.next()? else { return None };
    if first.to_string_lossy().starts_with('.') {
        return None;
    }
    Some(user_mods_dir.join(first))
}

/// Move a mod folder out of the user mods directory. Windows first uses the
/// shell recycle operation (`FOF_ALLOWUNDO`), matching `shell.trashItem`'s
/// user-visible semantics. If the shell refuses — including the upstream
/// NukeOnDelete case — the folder is renamed into the mod staging area and
/// deleted there; being out of the mods directory is the successful outcome.
fn remove_user_mod_folder(user_mods_dir: &std::path::Path, folder: &std::path::Path) -> Result<(), String> {
    if !folder.exists() {
        return Ok(());
    }
    if trash_folder(folder) {
        return Ok(());
    }
    let staging_root = user_mods_dir.join(folia_mods::STAGING_DIRECTORY);
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|time| time.as_nanos())
        .unwrap_or(0);
    let name = folder.file_name().unwrap_or_else(|| std::ffi::OsStr::new("mod"));
    let staged = staging_root.join(format!("{}-{suffix}-{}", name.to_string_lossy(), std::process::id()));
    std::fs::create_dir_all(&staging_root).map_err(|_| "uninstall-trash-failed".to_owned())?;
    if std::fs::rename(folder, &staged).is_err() {
        return if folder.exists() { Err("uninstall-trash-failed".to_owned()) } else { Ok(()) };
    }
    let _ = std::fs::remove_dir_all(&staged);
    Ok(())
}

#[cfg(windows)]
fn trash_folder(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NO_UI, SHFILEOPSTRUCTW, SHFileOperationW};
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        fFlags: ((FOF_ALLOWUNDO | FOF_NO_UI).0) as u16,
        ..Default::default()
    };
    // SAFETY: `wide` is doubly NUL-terminated as SHFileOperationW requires and
    // outlives the call; all other operation fields are zero-initialized.
    let result = unsafe { SHFileOperationW(&mut operation) };
    result == 0 && operation.fAnyOperationsAborted.0 == 0
}

#[cfg(not(windows))]
fn trash_folder(_path: &std::path::Path) -> bool {
    false
}

/// Upstream judges a fresh profile once before either store is written. Rust's config store is split
/// into domain TOML files, so any readable domain file means this is not a fresh profile; an unreadable
/// directory fails closed the same way upstream's unreadable store does.
pub(crate) fn config_profile_fresh(dir: &std::path::Path) -> bool {
    // Upstream keeps the interface language in renderer localStorage rather than either Electron
    // store. Rust stores it in `general.toml`, so the parity harness can seed locale English there
    // without making the first-start mod-store judgment non-fresh. Any other general preference is
    // profile state and still counts as an existing profile.
    fn locale_seed_only(path: &std::path::Path) -> bool {
        let Ok(contents) = std::fs::read_to_string(path) else { return false };
        contents.lines().filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { return None; }
            Some(line.split('=').next().map(str::trim).unwrap_or(line))
        }).all(|key| matches!(key, "schema_version" | "language"))
    }

    match std::fs::read_dir(dir) {
        Ok(entries) => {
            entries.flatten().all(|entry| {
                let path = entry.path();
                if path.extension().is_none_or(|extension| extension != "toml") {
                    return true;
                }
                path.file_name().is_some_and(|name| name == "general.toml") && locale_seed_only(&path)
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
    }
}

fn store_fingerprint(store: &Store) -> Option<(u64, u64)> {
    std::fs::metadata(store.dir().join("mods.toml")).ok().and_then(|metadata| {
        let modified = metadata.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
        Some((modified, metadata.len()))
    })
}

fn scan_builtin_directories() -> Vec<ScanDirectory> {
    if let Ok(path) = std::env::var("FOLIA_BUILTIN_MODS_DIR") {
        if !path.is_empty() {
            return vec![ScanDirectory::new(PathBuf::from(path), ModTier::Builtin)];
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(root) = exe.parent()
    {
        let packaged = root.join("resources").join("builtin-mods");
        if packaged.is_dir() {
            return vec![ScanDirectory::new(packaged, ModTier::Builtin)];
        }
    }
    // Upstream development builds read dist-mods under the app tree. Cargo runs the shell from the
    // repository root, so this is the equivalent development location when it exists.
    if let Ok(root) = std::env::current_dir() {
        return vec![ScanDirectory::new(root.join("dist-mods"), ModTier::Builtin)];
    }
    Vec::new()
}

fn scan_directories(data_dir: &std::path::Path) -> Vec<ScanDirectory> {
    let mut directories = Vec::new();
    if let Ok(path) = std::env::var("FOLIA_MODS_DEV_DIR") {
        if !path.is_empty() {
            directories.push(ScanDirectory::new(PathBuf::from(path), ModTier::Repo));
        }
    }
    directories.push(ScanDirectory::new(data_dir.join("mods"), ModTier::User));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent() {
            directories.push(ScanDirectory::new(root.join("resources").join("mods"), ModTier::Resources));
        }
    }
    directories
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_mods::compute_trust_digest;

    static SCAN_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn copy_dir(source: &std::path::Path, target: &std::path::Path) {
        std::fs::create_dir_all(target).unwrap();
        for entry in std::fs::read_dir(source).unwrap().flatten() {
            let path = entry.path();
            let out = target.join(entry.file_name());
            if path.is_dir() { copy_dir(&path, &out) } else { std::fs::copy(path, out).unwrap(); }
        }
    }

    fn fixture_root(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("folia-mod-supervisor-{name}-{}-{unique}", std::process::id()));
        (root.clone(), root.join("config"), root.join("data"), root.join("cache"))
    }


    fn existing_profile(config: &std::path::Path) {
        std::fs::create_dir_all(config).unwrap();
        std::fs::write(config.join("playback_session.toml"), "schema_version = 1
").unwrap();
    }

    fn install_sample(data: &std::path::Path) -> PathBuf {
        let mods = data.join("mods").join("sample-source-full");
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-mods-runtime/fixtures/sample-source-full");
        copy_dir(&fixture, &mods);
        mods
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn approved_source_activates_and_disable_removes_provider() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("activation");
        existing_profile(&config);
        let mods = install_sample(&data);
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mods).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("sample-source-full", &digest).unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        supervisor.reload(Some(&omni), ModSystemGate { mod_system_enabled: true, community_enabled: true });
        assert!(omni.providers().iter().any(|(id, _)| *id == "folium.sample-source-full.fixture"), "{:?}", omni.providers());
        assert!(supervisor.active_providers().contains(&"folium.sample-source-full.fixture".to_owned()));
        assert_eq!(
            omni.source_declaration("folium.sample-source-full.fixture"),
            Some(serde_json::json!({
                "search": {"access": "anonymous"},
                "songs": {"access": "anonymous", "metadataMatch": true},
                "lyrics": {"access": "anonymous", "crossSource": {"linesOnly": false}},
                "checksAvailability": true,
            }))
        );
        assert_eq!(supervisor.snapshot().rows.len(), 1);
        assert!(supervisor.snapshot().rows[0].active);
        assert!(supervisor.snapshot().rows[0].sources.iter().any(|source| source.id == "folium.sample-source-full.fixture" && source.can_match_only));
        let remembered = folia_store::SourceSettings::load(&store).unwrap();
        assert_eq!(remembered.match_only.get("folium.sample-source-full.fixture"), Some(&true));
        supervisor.reload(Some(&omni), ModSystemGate { mod_system_enabled: false, community_enabled: true });
        assert!(!omni.providers().iter().any(|(id, _)| *id == "folium.sample-source-full.fixture"));
        assert!(omni.source_declaration("folium.sample-source-full.fixture").is_none());
        assert!(supervisor.active_providers().is_empty());
        assert_eq!(supervisor.snapshot().rows.len(), 1);
        assert!(!supervisor.snapshot().rows[0].active);
        assert!(supervisor.snapshot().rows[0].sources.iter().any(|source| source.id == "folium.sample-source-full.fixture" && source.can_match_only));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn platform_raw_reaches_a_live_source_raw_capability() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("platform-raw");
        existing_profile(&config);
        let source_dir = install_sample(&data);
        let caller_dir = data.join("mods").join("raw-caller");
        std::fs::create_dir_all(&caller_dir).unwrap();
        std::fs::write(
            caller_dir.join("mod.json"),
            r#"{"folium":2,"id":"raw-caller","name":"raw caller","version":"1.0.0","client":"client.mjs","experimental":["platform.raw"],"permissions":["platform.fixture.read","platform.fixture.write"]}"#,
        )
        .unwrap();
        std::fs::write(
            caller_dir.join("client.mjs"),
            r#"export default function activate(folium) {
  folium.registries.commands.register({
    id: 'probe', label: 'Probe', run: async () => {
      const raw = folium.experimental['platform.raw'];
      const described = raw.describe('fixture');
      const answer = await raw.request('fixture', 'echo', { hello: 'world' });
      let denied = '';
      try { await raw.request('fixture', 'login/cookie', {}); } catch (error) { denied = error && error.message; }
      return { described, answer, denied };
    },
  });
}
"#,
        )
        .unwrap();
        let store = Store::at(&config);
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("sample-source-full", &compute_trust_digest(&source_dir).unwrap()).unwrap();
        approvals.confirm_mod("raw-caller", &compute_trust_digest(&caller_dir).unwrap()).unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-raw-{}", std::process::id()), Vec::new()).unwrap();
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        let mut supervisor = ModSupervisor::new(store, data, "folia-mod-test".to_owned());
        supervisor.reload(Some(&omni), gate);
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == "raw-caller" && row.active), "{:?}", supervisor.snapshot().rows);
        supervisor.run_command("raw-caller:probe", &serde_json::json!({})).unwrap();
        for _ in 0..200 {
            supervisor.pump_install(Some(&omni), gate);
            if !supervisor.snapshot().command_states.get("raw-caller:probe").is_some_and(|state| state.running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let state = supervisor.snapshot().command_states.get("raw-caller:probe").unwrap();
        assert_eq!(state.last_error, None, "{state:?}");
        let result = state.last_result.as_ref().unwrap();
        let summary = result["summary"].as_str().unwrap_or_default();
        assert!(summary.contains("\"supported\":true"), "{result:?}");
        assert!(summary.contains("\"hello\":\"world\""), "{result:?}");
        assert!(summary.contains("\"denied\":\"endpoint-denied\""), "{result:?}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn changed_source_replaces_the_live_provider_and_declaration() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("source-sync");
        existing_profile(&config);
        let mod_dir = data.join("mods").join("source-sync");
        std::fs::create_dir_all(&mod_dir).unwrap();
        std::fs::write(
            mod_dir.join("mod.json"),
            r#"{"folium":2,"id":"source-sync","name":"source-sync","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1","lyrics@1"]}]}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("client.mjs"),
            r#"export default function activate(folium) {
  const def = {
    id: 'main',
    displayName: 'Before',
    capabilities: { 'search@1': { searchSongs() { return { items: [] }; } } },
  };
  const handle = folium.sources.register(def);
  folium.registries.commands.register({
    id: 'mutate',
    label: 'Mutate',
    run: () => {
      def.displayName = 'After';
      def.capabilities = { 'lyrics@1': { access: 'account', getLyrics() { return null; } } };
      handle.changed();
      return true;
    },
  });
}
"#,
        )
        .unwrap();
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mod_dir).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("source-sync", &digest).unwrap();
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-sync-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store, data, "folia-mod-test".to_owned());
        supervisor.reload(Some(&omni), gate);
        let host_id = "folium.source-sync.main";
        assert!(omni.providers().iter().any(|(id, name)| *id == host_id && *name == "Before"));
        assert!(omni.source_declaration(host_id).unwrap().get("search").is_some());
        supervisor.run_command("source-sync:mutate", &serde_json::json!({})).unwrap();
        for _ in 0..100 {
            supervisor.pump_install(Some(&omni), gate);
            if !supervisor.snapshot().command_states.get("source-sync:mutate").is_some_and(|state| state.running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        supervisor.sync_provider_updates(Some(&omni));
        assert!(omni.providers().iter().any(|(id, name)| *id == host_id && *name == "After"), "{:?}", omni.providers());
        let declaration = omni.source_declaration(host_id).unwrap();
        assert!(declaration.get("search").is_none(), "{declaration}");
        assert_eq!(declaration.get("lyrics").and_then(|lyrics| lyrics.get("access")).and_then(serde_json::Value::as_str), Some("account"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn registered_command_runs_with_merged_surface_values() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, _cache) = fixture_root("commands");
        existing_profile(&config);
        let mod_dir = data.join("mods").join("command-echo");
        std::fs::create_dir_all(&mod_dir).unwrap();
        std::fs::write(
            mod_dir.join("mod.json"),
            r#"{"folium":1,"id":"command-echo","name":"command-echo","version":"1.0.0","client":"client.mjs"}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("client.mjs"),
            r#"export default function activate(folium) {
  folium.registries.commands.register({
    id: 'echo',
    label: { en: 'Echo' },
    params: [{ key: 'text', type: 'text', label: { en: 'Text' }, defaultValue: 'fallback' }],
    run: async ({ values }) => ({ message: values.text, warnings: [] }),
  });
}
"#,
        )
        .unwrap();
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mod_dir).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("command-echo", &digest).unwrap();
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store, data, "folia-mod-test".to_owned());
        supervisor.reload(None, gate);
        supervisor.pump_install(None, gate);
        let command = supervisor.snapshot().commands.iter().find(|command| command.id == "command-echo:echo").unwrap_or_else(|| panic!("commands missing; rows={:?} error={:?}", supervisor.snapshot().rows, supervisor.snapshot().last_error)).clone();
        assert_eq!(command.params.len(), 1);
        supervisor.run_command(&command.id, &serde_json::json!({"text":"hello"})).unwrap();
        for _ in 0..100 {
            supervisor.pump_install(None, gate);
            if !supervisor.snapshot().command_states.get(&command.id).is_some_and(|state| state.running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let state = supervisor.snapshot().command_states.get(&command.id).unwrap();
        assert!(!state.running);
        assert_eq!(state.last_error, None);
        assert_eq!(state.last_result.as_ref().unwrap()["summary"], serde_json::json!("hello"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn matching_keeps_the_source_copy_running_but_disabled_restarts_it() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("differential");
        existing_profile(&config);
        let mods = install_sample(&data);
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mods).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("sample-source-full", &digest).unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-diff-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(Some(&omni), gate);
        let generation = supervisor.manager.as_ref().unwrap().runtime("sample-source-full").unwrap().generation();

        let mut approvals = ApprovalStore::load(store.clone());
        approvals.write_source_state("folium.sample-source-full.fixture", "matching").unwrap();
        approvals.write_source_state("folium.sample-source-full.fixture-external", "matching").unwrap();
        supervisor.reload(Some(&omni), gate);
        assert_eq!(supervisor.manager.as_ref().unwrap().runtime("sample-source-full").unwrap().generation(), generation);
        assert!(omni.providers().iter().any(|(id, _)| *id == "folium.sample-source-full.fixture"));

        let mut approvals = ApprovalStore::load(store.clone());
        approvals.write_source_state("folium.sample-source-full.fixture", "disabled").unwrap();
        approvals.write_source_state("folium.sample-source-full.fixture-external", "disabled").unwrap();
        supervisor.reload(Some(&omni), gate);
        assert_eq!(supervisor.snapshot().rows[0].sources[0].state, "disabled");
        assert!(supervisor.snapshot().rows[0].sources_off);
        assert!(supervisor.manager.as_ref().and_then(|manager| manager.runtime("sample-source-full")).is_none());
        assert!(!omni.providers().iter().any(|(id, _)| *id == "folium.sample-source-full.fixture"));

        let mut approvals = ApprovalStore::load(store.clone());
        approvals.write_source_state("folium.sample-source-full.fixture", "enabled").unwrap();
        approvals.write_source_state("folium.sample-source-full.fixture-external", "enabled").unwrap();
        supervisor.reload(Some(&omni), gate);
        let restarted = supervisor.manager.as_ref().unwrap().runtime("sample-source-full").unwrap().generation();
        assert_ne!(restarted, generation);
        let _ = std::fs::remove_dir_all(root);
    }

    fn write_ordinary_mod(data: &std::path::Path, id: &str) {
        let dir = data.join("mods").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mod.json"),
            format!(r#"{{"folium":1,"id":"{id}","name":"{id}","version":"1.0.0","client":"client.mjs"}}"#),
        )
        .unwrap();
        std::fs::write(dir.join("client.mjs"), "export {};
").unwrap();
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn enable_confirmations_run_serially_like_upstream_native_dialogs() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("enable-queue");
        existing_profile(&config);
        write_ordinary_mod(&data, "queue-one");
        write_ordinary_mod(&data, "queue-two");
        let second_dir = data.join("mods").join("queue-two");
        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-queue-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(Some(&omni), gate);

        supervisor.switch_mod_on_queued(Some(&omni), gate, "queue-one", true).unwrap();
        supervisor.switch_mod_on_queued(Some(&omni), gate, "queue-two", true).unwrap();
        assert_eq!(supervisor.snapshot().pending_enable.as_ref().map(|pending| pending.id.as_str()), Some("queue-one"));
        std::fs::write(second_dir.join("client.mjs"), "export const later = 1;
").unwrap();
        let fresh_digest = compute_trust_digest(&second_dir).unwrap();
        supervisor.cancel_enable();
        assert_eq!(supervisor.snapshot().pending_enable.as_ref().map(|pending| pending.id.as_str()), Some("queue-two"));
        assert_eq!(supervisor.snapshot().pending_enable.as_ref().map(|pending| pending.digest.as_str()), Some(fresh_digest.as_str()));
        supervisor.confirm_enable(Some(&omni), gate, "queue-two").unwrap();
        assert!(supervisor.snapshot().pending_enable.is_none());
        assert!(supervisor.snapshot().rows.iter().find(|row| row.id == "queue-two").is_some_and(|row| row.enabled));
        assert!(supervisor.snapshot().rows.iter().find(|row| row.id == "queue-one").is_some_and(|row| !row.enabled));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn confirmation_binds_the_exact_digest_and_disable_clears_it() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("approval");
        existing_profile(&config);
        let mods = install_sample(&data);
        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-approval-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(Some(&omni), gate);
        assert!(!supervisor.snapshot().rows[0].enabled);
        supervisor.request_enable("sample-source-full").unwrap();
        let pending = supervisor.snapshot().pending_enable.clone().unwrap();
        assert_eq!(pending.digest, compute_trust_digest(&mods).unwrap());
        supervisor.confirm_enable(Some(&omni), gate, "sample-source-full").unwrap();
        assert!(supervisor.snapshot().rows[0].enabled);
        assert!(supervisor.snapshot().rows[0].active);
        assert!(supervisor.snapshot().pending_enable.is_none());
        supervisor.disable_mod(Some(&omni), gate, "sample-source-full").unwrap();
        assert!(!supervisor.snapshot().rows[0].enabled);
        assert!(!omni.providers().iter().any(|(id, _)| *id == "folium.sample-source-full.fixture"));
        let approvals = ApprovalStore::load(store);
        assert!(approvals.trust("sample-source-full").is_none_or(|record| !record.enabled));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn confirming_a_shown_takeover_records_its_holder() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("takeover-confirm");
        existing_profile(&config);
        let dir = data.join("mods").join("netease-copy");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mod.json"),
            r#"{"folium":2,"id":"netease-copy","name":"netease-copy","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"],"claims":{"id":"netease","storeKeys":[],"partitions":[],"userDataDirs":[]}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("client.mjs"), "export {};\n").unwrap();
        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-takeover-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(Some(&omni), gate);
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == "netease-copy").unwrap().clone();
        assert_eq!(row.sources[0].id, "netease");
        assert!(row.sources[0].takeover);
        supervisor.request_enable("netease-copy").unwrap();
        assert_eq!(supervisor.snapshot().pending_enable.as_ref().unwrap().takeovers, vec!["netease"]);
        supervisor.confirm_enable(Some(&omni), gate, "netease-copy").unwrap();
        let approvals = ApprovalStore::load(store);
        assert_eq!(approvals.claim_holder("netease"), Some("netease-copy"));
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == "netease-copy" && row.enabled));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn assigning_an_unheld_claim_uses_the_same_digest_bound_confirmation() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, cache) = fixture_root("assign-claim");
        existing_profile(&config);
        let dir = data.join("mods").join("netease-copy");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mod.json"),
            r#"{"folium":2,"id":"netease-copy","name":"netease-copy","version":"1.0.0","client":"client.mjs","sources":[{"id":"main","name":"Main","requires":["search@1"],"claims":{"id":"netease","storeKeys":[],"partitions":[],"userDataDirs":[]}}]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("client.mjs"), "export {};\n").unwrap();
        let store = Store::at(&config);
        let digest = compute_trust_digest(&dir).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("netease-copy", &digest).unwrap();
        let _ = rustls::crypto::ring::default_provider().install_default();
        let omni = Omni::with_providers(cache, format!("folia-mod-test-assign-{}", std::process::id()), Vec::new()).unwrap();
        let mut supervisor = ModSupervisor::new(store.clone(), data, "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(Some(&omni), gate);
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == "netease-copy").unwrap().clone();
        assert_eq!(row.unconfirmed_claims, vec!["netease"]);
        assert!(!row.sources[0].takeover);
        supervisor.request_assign_source_claim(gate, "netease", "netease-copy").unwrap();
        assert_eq!(supervisor.snapshot().pending_enable.as_ref().unwrap().takeovers, vec!["netease"]);
        supervisor.confirm_enable(Some(&omni), gate, "netease-copy").unwrap();
        let approvals = ApprovalStore::load(store);
        assert_eq!(approvals.claim_holder("netease"), Some("netease-copy"));
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == "netease-copy").unwrap();
        assert_eq!(row.sources[0].id, "netease");
        assert!(row.sources[0].takeover);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn settings_section_values_write_through_and_notify_the_worker() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, _cache) = fixture_root("settings-values");
        existing_profile(&config);
        let mod_dir = data.join("mods").join("settings-echo");
        std::fs::create_dir_all(&mod_dir).unwrap();
        std::fs::write(
            mod_dir.join("mod.json"),
            r#"{"folium":1,"id":"settings-echo","name":"settings-echo","version":"1.0.0","client":"client.mjs"}"#,
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("client.mjs"),
            r#"export default function activate(folium) {
  const seen = [];
  const section = folium.registries.settingsSections.register({
    id: 'main',
    label: { en: 'Main' },
    settings: [{ key: 'text', type: 'text', label: { en: 'Text' }, defaultValue: 'fallback' }],
  });
  section.settings.onChange((values) => seen.push(values.text));
  folium.registries.commands.register({
    id: 'read',
    label: 'Read',
    run: () => ({ text: section.settings.get().text, seen }),
  });
}
"#,
        )
        .unwrap();
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mod_dir).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod("settings-echo", &digest).unwrap();
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store, data, "folia-mod-test".to_owned());
        supervisor.reload(None, gate);
        supervisor.pump_install(None, gate);
        assert!(supervisor.snapshot().settings_sections.iter().any(|section| section.id == "settings-echo:main"));
        assert_eq!(
            supervisor.snapshot().settings_values.get("settings-echo:main").and_then(|values| values.get("text")).and_then(serde_json::Value::as_str),
            Some("fallback"),
        );
        supervisor.set_settings_value("settings-echo:main", "text", serde_json::json!("hello")).unwrap();
        assert_eq!(
            supervisor.snapshot().settings_values.get("settings-echo:main").and_then(|values| values.get("text")).and_then(serde_json::Value::as_str),
            Some("hello"),
        );
        supervisor.run_command("settings-echo:read", &serde_json::json!({})).unwrap();
        for _ in 0..100 {
            supervisor.pump_install(None, gate);
            if !supervisor.snapshot().command_states.get("settings-echo:read").is_some_and(|state| state.running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let result = supervisor
            .snapshot()
            .command_states
            .get("settings-echo:read")
            .and_then(|state| state.last_result.clone())
            .expect("read result");
        let summary = result.get("summary").and_then(serde_json::Value::as_str).expect("summary");
        let echoed: serde_json::Value = serde_json::from_str(summary).unwrap();
        assert_eq!(echoed.get("text").and_then(serde_json::Value::as_str), Some("hello"));
        assert_eq!(echoed.get("seen").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>()), Some(vec!["hello"]));
        supervisor.reset_settings_section("settings-echo:main").unwrap();
        assert_eq!(
            supervisor.snapshot().settings_values.get("settings-echo:main").and_then(|values| values.get("text")).and_then(serde_json::Value::as_str),
            Some("fallback"),
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn host_secret_writes_update_state_and_notify_the_worker() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let mod_id = format!("secret-ui-{unique}");
        let (root, config, data, _cache) = fixture_root("secret-values");
        existing_profile(&config);
        let mod_dir = data.join("mods").join(&mod_id);
        std::fs::create_dir_all(&mod_dir).unwrap();
        std::fs::write(
            mod_dir.join("mod.json"),
            format!(r#"{{"folium":1,"id":"{mod_id}","name":"secret-ui","version":"1.0.0","client":"client.mjs"}}"#),
        )
        .unwrap();
        std::fs::write(
            mod_dir.join("client.mjs"),
            r#"export default function activate(folium) {
  const seen = [];
  folium.secrets.subscribe((key) => seen.push(key));
  folium.registries.settingsSections.register({
    id: 'main',
    label: 'Main',
    settings: [{ key: 'token', type: 'secret', label: 'Token' }],
  });
  folium.registries.commands.register({
    id: 'read',
    label: 'Read',
    run: async () => ({ has: await folium.secrets.has('token'), seen }),
  });
}
"#,
        )
        .unwrap();
        let store = Store::at(&config);
        let digest = compute_trust_digest(&mod_dir).unwrap();
        let mut approvals = ApprovalStore::load(store.clone());
        approvals.confirm_mod(&mod_id, &digest).unwrap();
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store, data, format!("folia-mod-test-secret-{}-{unique}", std::process::id()));
        supervisor.reload(None, gate);
        supervisor.pump_install(None, gate);
        let stored_key = format!("{mod_id}:token");
        assert_eq!(supervisor.snapshot().secret_stored.get(&stored_key), Some(&false));
        supervisor.set_secret_value(&mod_id, "token", Some("secret-value".to_owned())).unwrap();
        assert_eq!(supervisor.snapshot().secret_stored.get(&stored_key), Some(&true));
        supervisor.run_command(&format!("{mod_id}:read"), &serde_json::json!({})).unwrap();
        for _ in 0..100 {
            supervisor.pump_install(None, gate);
            if !supervisor.snapshot().command_states.get(&format!("{mod_id}:read")).is_some_and(|state| state.running) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let result = supervisor.snapshot().command_states.get(&format!("{mod_id}:read")).and_then(|state| state.last_result.clone()).expect("read result");
        let summary = result.get("summary").and_then(serde_json::Value::as_str).unwrap();
        let echoed: serde_json::Value = serde_json::from_str(summary).unwrap();
        assert_eq!(echoed.get("has").and_then(serde_json::Value::as_bool), Some(true), "{echoed}");
        assert_eq!(echoed.get("seen").and_then(serde_json::Value::as_array).map(|items| items.iter().filter_map(serde_json::Value::as_str).collect::<Vec<_>>()), Some(vec!["token"]), "{echoed}");
        supervisor.set_secret_value(&mod_id, "token", None).unwrap();
        assert_eq!(supervisor.snapshot().secret_stored.get(&stored_key), Some(&false));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn zip_install_completes_off_thread_and_refreshes_the_snapshot() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        use std::io::Write;

        let (root, config, data, _cache) = fixture_root("zip-install");
        existing_profile(&config);
        let zip_path = root.join("zip-mod.zip");
        std::fs::create_dir_all(&root).unwrap();
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file("mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer
            .write_all(
                br#"{"folium":1,"id":"zip-mod","name":"zip-mod","version":"1.0.0","client":"client.mjs"}"#,
            )
            .unwrap();
        writer.start_file("client.mjs", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"export {};\n").unwrap();
        writer.finish().unwrap();

        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store, data.clone(), "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.install_zip(gate, &zip_path).unwrap();
        assert!(supervisor.snapshot().installing);
        for _ in 0..200 {
            supervisor.pump_install(None, gate);
            if !supervisor.snapshot().installing {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!supervisor.snapshot().installing);
        assert_eq!(supervisor.snapshot().install_notice.as_deref(), Some("zip-mod"));
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == "zip-mod" && row.tier == ModTier::User));
        assert!(data.join("mods/zip-mod/client.mjs").is_file());
        assert!(!data.join("mods/.staging").exists());

        let digest = compute_trust_digest(&data.join("mods/zip-mod")).unwrap();
        let mut approvals = ApprovalStore::load(Store::at(&config));
        approvals.confirm_mod("zip-mod", &digest).unwrap();
        supervisor.reload(None, gate);
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == "zip-mod" && row.enabled));
        supervisor.request_uninstall("zip-mod").unwrap();
        assert_eq!(supervisor.snapshot().pending_uninstall.as_deref(), Some("zip-mod"));
        supervisor.confirm_uninstall(None, "zip-mod").unwrap();
        assert!(supervisor.snapshot().pending_uninstall.is_none());
        assert_eq!(supervisor.snapshot().uninstalling.as_deref(), Some("zip-mod"));
        for _ in 0..400 {
            supervisor.pump_install(None, gate);
            if supervisor.snapshot().uninstalling.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(supervisor.snapshot().uninstalling.is_none());
        assert_eq!(supervisor.snapshot().uninstall_notice.as_deref(), Some("zip-mod"));
        assert!(!data.join("mods/zip-mod").exists());
        assert!(!supervisor.snapshot().rows.iter().any(|row| row.id == "zip-mod"));
        let approvals = ApprovalStore::load(Store::at(&config));
        assert!(approvals.trust("zip-mod").is_none_or(|record| !record.enabled));
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    #[allow(clippy::unwrap_used)]
    fn builtin_scanning_and_a_confirmed_override_reach_the_supervisor_row() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, _cache) = fixture_root("builtin-override");
        existing_profile(&config);
        let mod_id = "more-progress-buttons";
        copy_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-mods/fixtures").join(mod_id), &data.join("mods").join(mod_id));
        let builtin_root = root.join("builtin-mods");
        let builtin_dir = builtin_root.join(mod_id);
        std::fs::create_dir_all(&builtin_dir).unwrap();
        std::fs::write(
            builtin_dir.join("mod.json"),
            r#"{"folium":1,"id":"more-progress-buttons","name":"built-in copy","version":"0.9.0","client":"client.mjs","depends":[]}"#,
        )
        .unwrap();
        std::fs::write(builtin_dir.join("client.mjs"), "export {};
").unwrap();
        unsafe { std::env::set_var("FOLIA_BUILTIN_MODS_DIR", &builtin_root) };

        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store.clone(), data.clone(), "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(None, gate);
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == mod_id).unwrap();
        assert_eq!(row.tier, ModTier::Builtin);
        assert_eq!(row.version.as_deref(), Some("0.9.0"));
        assert_eq!(row.pending_override.as_deref(), Some(mod_id));

        supervisor.request_override_confirmation(mod_id).unwrap();
        let confirmation = supervisor.snapshot().pending_override_confirm.clone().unwrap();
        assert_eq!(confirmation.mod_id, mod_id);
        assert_eq!(confirmation.builtin_id, mod_id);
        assert_eq!(confirmation.version, "1.0.0");
        assert_eq!(confirmation.builtin_version.as_deref(), Some("0.9.0"));

        let client_path = data.join("mods").join(mod_id).join("client.mjs");
        let client_original = std::fs::read(&client_path).unwrap();
        std::fs::write(&client_path, b"export {}; // edited while the confirmation was open\n").unwrap();
        assert_eq!(supervisor.confirm_override(None, gate).unwrap_err(), "override-not-verified");
        assert!(supervisor.snapshot().pending_override_confirm.is_none());
        std::fs::write(&client_path, client_original).unwrap();

        supervisor.request_override_confirmation(mod_id).unwrap();
        supervisor.confirm_override(None, gate).unwrap();
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == mod_id).unwrap();
        assert_eq!(row.tier, ModTier::Override);
        assert_eq!(row.version.as_deref(), Some("1.0.0"));
        assert!(row.enabled);
        assert!(!row.errors.iter().any(|error| error.contains("duplicate mod id")));
        unsafe { std::env::remove_var("FOLIA_BUILTIN_MODS_DIR") };
        let _ = std::fs::remove_dir_all(root);
    }

    fn market_entry_json(id: &str, version: &str, channel: &str, digest: &str, zip_name: &str, sha256: &str, size: usize) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "name": id,
            "version": version,
            "channel": channel,
            "digest": digest,
            "download": { "url": format!("/downloads/{zip_name}"), "sha256": sha256, "size": size },
            "readme": format!("/readmes/{id}.md")
        })
    }

    fn sha256_of(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn zip_fixture_mod(mod_id: &str) -> (Vec<u8>, String) {
        use std::io::Write;
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-mods/fixtures").join(mod_id);
        let digest = folia_mods::compute_signed_digest(&fixture).unwrap();
        let mut files = std::fs::read_dir(&fixture).unwrap().map(Result::unwrap).collect::<Vec<_>>();
        files.sort_by_key(|entry| entry.file_name());
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for entry in files {
            let name = entry.file_name().to_string_lossy().into_owned();
            writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(&std::fs::read(entry.path()).unwrap()).unwrap();
        }
        (writer.finish().unwrap().into_inner(), digest)
    }

    fn write_user_copy(data: &std::path::Path, mod_id: &str, version: &str) {
        let dir = data.join("mods").join(mod_id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mod.json"),
            format!(r#"{{"folium":1,"id":"{mod_id}","name":"{mod_id}","version":"{version}","client":"client.mjs"}}"#),
        )
        .unwrap();
        std::fs::write(dir.join("client.mjs"), "export {};\n").unwrap();
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn market_update_ids_cover_override_tier_but_not_builtin_or_resources() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        let (root, config, data, _cache) = fixture_root("market-update-tiers");
        existing_profile(&config);
        let mod_id = "more-progress-buttons";
        copy_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-mods/fixtures").join(mod_id), &data.join("mods").join(mod_id));
        let builtin_root = root.join("builtin-mods");
        let builtin_dir = builtin_root.join(mod_id);
        std::fs::create_dir_all(&builtin_dir).unwrap();
        std::fs::write(
            builtin_dir.join("mod.json"),
            r#"{"folium":1,"id":"more-progress-buttons","name":"built-in copy","version":"0.9.0","client":"client.mjs","depends":[]}"#,
        )
        .unwrap();
        std::fs::write(builtin_dir.join("client.mjs"), "export {};\n").unwrap();
        unsafe { std::env::set_var("FOLIA_BUILTIN_MODS_DIR", &builtin_root) };

        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store.clone(), data.clone(), "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(None, gate);
        supervisor.request_override_confirmation(mod_id).unwrap();
        supervisor.confirm_override(None, gate).unwrap();
        let row = supervisor.snapshot().rows.iter().find(|row| row.id == mod_id).unwrap();
        assert_eq!(row.tier, ModTier::Override);
        assert_eq!(row.version.as_deref(), Some("1.0.0"));

        let digest = folia_mods::compute_signed_digest(&data.join("mods").join(mod_id)).unwrap();
        let catalog_json = serde_json::json!({
            "format": folia_mods::CATALOG_FORMAT,
            "version": 3,
            "mods": [market_entry_json(mod_id, "2.0.0", "release", &digest, "x.zip", &"0".repeat(64), 10)]
        });
        let catalog = folia_mods::normalize_catalog(&catalog_json, "https://market.test").expect("catalog normalizes");
        assert_eq!(catalog.mods.len(), 1, "entry dropped: {catalog:?}");
        supervisor.snapshot.market_catalog = Some(Arc::new(catalog));
        // Upstream `marketModel.ts` offers market updates to override copies too.
        assert_eq!(supervisor.market_update_ids(gate.community_enabled), vec![mod_id.to_owned()]);

        // A range this host is too old for is never offered.
        let mut held_back = serde_json::json!({
            "format": folia_mods::CATALOG_FORMAT,
            "version": 3,
            "mods": [market_entry_json(mod_id, "2.0.0", "release", &digest, "x.zip", &"0".repeat(64), 10)]
        });
        held_back["mods"][0]["folia"] = serde_json::json!(">=99.0.0");
        supervisor.snapshot.market_catalog =
            Some(Arc::new(folia_mods::normalize_catalog(&held_back, "https://market.test").unwrap()));
        assert!(supervisor.market_update_ids(gate.community_enabled).is_empty());
        unsafe { std::env::remove_var("FOLIA_BUILTIN_MODS_DIR") };
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    #[cfg_attr(not(debug_assertions), ignore = "packaged release builds intentionally ignore FOLIA_MOD_MARKET_ORIGIN")]
    fn market_update_all_installs_strictly_one_at_a_time_in_fifo_order() {
        let _scan_env_guard = SCAN_ENV_LOCK.lock().unwrap();
        use std::io::{Read, Write};

        let (root, config, data, _cache) = fixture_root("market-fifo");
        existing_profile(&config);
        let release_id = "more-progress-buttons";
        let beta_id = "sample-beta-hello";
        write_user_copy(&data, release_id, "0.9.0");
        write_user_copy(&data, beta_id, "0.9.0");

        let (release_zip, release_digest) = zip_fixture_mod(release_id);
        let (beta_zip, beta_digest) = zip_fixture_mod(beta_id);
        let catalog = serde_json::json!({
            "format": folia_mods::CATALOG_FORMAT,
            "version": 3,
            "mods": [
                market_entry_json(release_id, "1.0.0", "release", &release_digest, "release.zip", &sha256_of(&release_zip), release_zip.len()),
                market_entry_json(beta_id, "1.0.0", "beta", &beta_digest, "beta.zip", &sha256_of(&beta_zip), beta_zip.len()),
            ]
        })
        .to_string()
        .into_bytes();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let server_requests = Arc::clone(&requests);
        std::thread::spawn(move || {
            let routes: Vec<(String, Vec<u8>)> = vec![
                ("/catalog.json".to_owned(), catalog),
                ("/downloads/release.zip".to_owned(), release_zip),
                ("/downloads/beta.zip".to_owned(), beta_zip),
                ("/readmes/more-progress-buttons.md".to_owned(), b"# a\n".to_vec()),
                ("/readmes/sample-beta-hello.md".to_owned(), b"# b\n".to_vec()),
            ];
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            bytes.extend_from_slice(&chunk[..read]);
                            if bytes.windows(4).any(|window| window == b"\r\n\r\n") || bytes.len() > 128 * 1024 {
                                break;
                            }
                        }
                    }
                }
                let request = String::from_utf8_lossy(&bytes);
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
                server_requests.lock().unwrap().push(path.clone());
                let body = routes.iter().find(|(route, _)| route == &path).map(|(_, body)| body.clone()).unwrap_or_default();
                let status = if body.is_empty() && !path.ends_with("catalog.json") { "404 Not Found" } else { "200 OK" };
                let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                if stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body)).is_err() {
                    break;
                }
            }
        });

        unsafe { std::env::set_var("FOLIA_MOD_MARKET_ORIGIN", format!("http://{address}")) };
        unsafe { std::env::set_var("FOLIA_MOD_MARKET_RELEASE_PROXIES", "") };
        let store = Store::at(&config);
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut supervisor = ModSupervisor::new(store.clone(), data.clone(), "folia-mod-test".to_owned());
        let gate = ModSystemGate { mod_system_enabled: true, community_enabled: true };
        supervisor.reload(None, gate);
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == release_id && row.tier == ModTier::User));
        assert!(supervisor.snapshot().rows.iter().any(|row| row.id == beta_id && row.tier == ModTier::User));

        supervisor.refresh_market_catalog(true).unwrap();
        for _ in 0..400 {
            supervisor.pump_install(None, gate);
            if !supervisor.snapshot().market_catalog_loading && supervisor.snapshot().market_catalog.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(supervisor.snapshot().market_catalog.is_some(), "catalog error: {:?}", supervisor.snapshot().market_catalog_error);

        let ids = supervisor.market_update_ids(gate.community_enabled);
        assert_eq!(ids, vec![release_id.to_owned(), beta_id.to_owned()], "{ids:?}");
        supervisor.update_all_market_mods(&ids, gate);
        // Exactly one install in flight from the first moment: the second waits in the FIFO.
        assert_eq!(supervisor.snapshot().market_installing.len(), 1, "{:?}", supervisor.snapshot().market_installing);
        assert_eq!(supervisor.snapshot().market_installing[0], release_id);

        let mut max_concurrent = 0usize;
        for _ in 0..1200 {
            supervisor.pump_install(None, gate);
            max_concurrent = max_concurrent.max(supervisor.snapshot().market_installing.len());
            if supervisor.market_update_active.is_none()
                && supervisor.market_update_queue.is_empty()
                && supervisor.snapshot().market_installing.is_empty()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(supervisor.market_update_queue.is_empty(), "queue stalled; error={:?}", supervisor.snapshot().last_error);
        assert!(supervisor.snapshot().market_installing.is_empty());
        assert_eq!(max_concurrent, 1, "update all overlapped installs");

        // FIFO order observed on the wire: every release.zip download step precedes beta.zip.
        let seen = requests.lock().unwrap().clone();
        let release_pos = seen.iter().position(|path| path == "/downloads/release.zip").unwrap();
        let beta_pos = seen.iter().position(|path| path == "/downloads/beta.zip").unwrap();
        assert!(release_pos < beta_pos, "{seen:?}");

        // Both copies are the market versions now, with the market signatures.
        let release_row = supervisor.snapshot().rows.iter().find(|row| row.id == release_id).unwrap();
        let beta_row = supervisor.snapshot().rows.iter().find(|row| row.id == beta_id).unwrap();
        assert_eq!(release_row.version.as_deref(), Some("1.0.0"));
        assert_eq!(beta_row.version.as_deref(), Some("1.0.0"));
        assert_eq!(release_row.signature_status.as_deref(), Some("verified"));
        assert_eq!(beta_row.signature_status.as_deref(), Some("beta"));
        assert!(supervisor.market_update_ids(gate.community_enabled).is_empty());
        unsafe {
            std::env::remove_var("FOLIA_MOD_MARKET_ORIGIN");
            std::env::remove_var("FOLIA_MOD_MARKET_RELEASE_PROXIES");
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
