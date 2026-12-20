//! Production backing of `MainEntryHost`: the host-injected pieces of the main-entry api surface
//! implemented for real — reqwest transport (`net.request`, `netFetch.fetch`), OS-sealed secrets and
//! `seal` (DPAPI on Windows through `OsSealer`, Electron safeStorage's exact equivalent there), on-disk
//! mod storage and the legacy migration store, shared media-rule bookkeeping the shell network layer
//! will query, and honest unavailable/null-shaped answers for inherently shell-facing services
//! (windows, dialog, render, playback snapshot). Everything portable is delegated to the
//! upstream-faithful semantics modules (`main_host`, `secrets_grants`, `net_fetch`, `media_rules`);
//! this file is assembly and I/O.
//!
//! Documented divergences and gaps (shell handoff, see docs/migration/MAIN-HOST-API-PORT.md):
//! - `media.allow` rules carrying a `test` register host-side WITHOUT the test: the test is mod-side
//!   JS and the shell cannot evaluate it synchronously off the mod worker thread. Such a rule degrades
//!   to host-pattern matching; exact enforcement needs the shell's test-eval round trip (contract item).
//! - Sessions (`net.session(name)`): the transport IS partition-isolated and persistent — per-partition
//!   cookie jars written through to `Partitions/<partition>.json` (session cookies included, as a
//!   persist: session must carry a sign-in across restarts), proxy config, `clearStorageData` resetting
//!   the jar and its backing file, `mods.sourcePartitions.json` tracking for clear-data. What remains
//!   shell-facing is window storage isolation and `intercept` enforcement, since both act on traffic no
//!   transport client makes. The unpartitioned default transport carries its own persistent jar
//!   (`default-session-cookies.json`, outside `Partitions/` so no claimed name collides), matching
//!   upstream's default Electron session, which persists cookies in the profile.
//! - `cache.provideEntries`/`requestPrune` answer upstream-shaped nulls: the cache index is shell-facing.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use serde_json::{Value, json};

use crate::main_entry_host::{MainEntryHost, err_envelope, ok_envelope};
use crate::export_ffmpeg::{self, ExportCancel, FfmpegStatus, FrameSource};
use crate::main_host::{LegacyStore, LegacyStoreBackend, MediaServeToken, ModDataStore, SealService, normalize_export_spec, require_web_url};
use crate::media_rules::MediaRules;
use crate::net_fetch::{self, plan_net_fetch};
use crate::os_sealing::OsSealer;
use crate::secrets_grants::{ModSecrets, SECRET_MAX_BYTES, SOURCE_SECRET_MAX_BYTES};

/// electron-store-shaped file backend for the legacy migration store: one JSON object on disk in the
/// userData root (`legacy-store.json`), atomic writes, missing keys read as null.
struct FileLegacyBackend {
    path: PathBuf,
    entries: HashMap<String, Value>,
}

impl FileLegacyBackend {
    fn load(path: PathBuf) -> Self {
        let entries = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .map(|object| object.into_iter().collect())
            .unwrap_or_default();
        Self { path, entries }
    }

    fn persist(&self) {
        let object: serde_json::Map<String, Value> = self.entries.clone().into_iter().collect();
        let text = serde_json::to_string(&Value::Object(object)).unwrap_or_else(|_| "{}".to_owned());
        let partial = self.path.with_extension("tmp");
        if std::fs::write(&partial, text).is_ok() {
            let _ = std::fs::rename(partial, &self.path);
        }
    }
}

impl LegacyStoreBackend for FileLegacyBackend {
    fn get(&self, key: &str) -> Value {
        self.entries.get(key).cloned().unwrap_or(Value::Null)
    }

    fn set(&mut self, key: &str, value: Value) {
        self.entries.insert(key.to_owned(), value);
        self.persist();
    }

    fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn delete(&mut self, key: &str) {
        self.entries.remove(key);
        self.persist();
    }
}

/// Shared media-allowance bookkeeping: one rules table for the whole app, as upstream's mediaRules is
/// a main-process singleton. The shell network layer queries `allows`/`follow_redirect` on the same
/// instance; mod unload drops the mod's entries through `remove_mod`.
pub struct SharedMediaRules {
    pub rules: Mutex<MediaRules<Box<dyn Fn() -> f64 + Send>>>,
}

impl Default for SharedMediaRules {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedMediaRules {
    pub fn new() -> Self {
        let now: Box<dyn Fn() -> f64 + Send> = Box::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_millis() as f64)
                .unwrap_or(0.0)
        });
        SharedMediaRules { rules: Mutex::new(MediaRules::new(now)) }
    }
}

/// What the host must know off the manifest, as upstream's main process closes over it.
#[derive(Clone, Default)]
struct ModDeclaration {
    secret_slots: Vec<String>,
    is_source: bool,
    legacy_keys: Vec<String>,
    permissions: Vec<String>,
    /// Partitions the source's trust-table row or claims reserve for it — they pass through verbatim
    /// instead of becoming `persist:folium.<mod>.<name>` (upstream `grants.partitions`).
    claimed_partitions: Vec<String>,
}

fn safe_mod_dir(user_data: &std::path::Path, mod_id: &str) -> PathBuf {
    let safe: String = mod_id
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') { ch } else { '_' })
        .collect();
    user_data.join("mods").join(safe)
}

/// One partition's isolated transport: the strict/insecure client pair carrying the partition's own
/// cookie jar, plus the proxy config `setProxy` last set (applied to clients built after it — upstream
/// applies to the session live; rebuilding the pair is the reqwest-shaped equivalent and matches
/// clearStorageData's reset semantics). The jar is persistent: upstream's sessions are all `persist:`
/// ones, so cookies survive restarts exactly as a sign-in must; the backing file is one JSON per
/// partition under `Partitions/`, after Electron's own layout.
struct PartitionTransport {
    strict: reqwest::Client,
    insecure: reqwest::Client,
    jar: Arc<reqwest_cookie_store::CookieStoreMutex>,
    cookies_path: PathBuf,
    proxy: Option<String>,
}

fn build_partition_clients(jar: &Arc<reqwest_cookie_store::CookieStoreMutex>, proxy: Option<&str>) -> Result<(reqwest::Client, reqwest::Client), String> {
    let build = |insecure: bool| {
        let mut builder = reqwest::Client::builder()
            .user_agent(concat!("Folia-mods/", env!("CARGO_PKG_VERSION")))
            .cookie_provider(jar.clone());
        if insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }
        if let Some(proxy) = proxy {
            let proxy = reqwest::Proxy::all(proxy).map_err(|_| format!("net-invalid-proxy:{proxy}"))?;
            builder = builder.proxy(proxy);
        }
        builder.build().map_err(|_| "net-unavailable".to_owned())
    };
    Ok((build(false)?, build(true)?))
}

/// A partition name as its backing file name — every character upstream's patterns allow is already
/// safe, but a claimed partition is verbatim input, so anything else flattens to `_`.
fn partition_file_name(partition: &str) -> String {
    partition.chars().map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') { ch } else { '_' }).collect()
}

impl PartitionTransport {
    /// Loads the partition's cookies off disk when they exist; a corrupt or unreadable file means
    /// starting empty, as a cleared partition would — never a startup failure.
    fn load(partitions_dir: &std::path::Path, partition: &str) -> Result<Self, String> {
        Self::load_at(partitions_dir.join(format!("{}.json", partition_file_name(partition))))
    }

    fn load_at(cookies_path: PathBuf) -> Result<Self, String> {
        let store = match std::fs::File::open(&cookies_path) {
            Ok(file) => cookie_store::serde::json::load_all(io::BufReader::new(file)).unwrap_or_default(),
            Err(_) => cookie_store::CookieStore::default(),
        };
        let jar = Arc::new(reqwest_cookie_store::CookieStoreMutex::new(store));
        let (strict, insecure) = build_partition_clients(&jar, None)?;
        Ok(Self { strict, insecure, jar, cookies_path, proxy: None })
    }

    /// An in-memory transport for when even the jar file's parent directory cannot be resolved —
    /// upstream shape would be a profile the OS refuses to write; requests still work, nothing
    /// persists.
    fn ephemeral() -> Result<Self, String> {
        let jar = Arc::new(reqwest_cookie_store::CookieStoreMutex::new(cookie_store::CookieStore::default()));
        let (strict, insecure) = build_partition_clients(&jar, None)?;
        Ok(Self { strict, insecure, jar, cookies_path: PathBuf::new(), proxy: None })
    }

    /// Flushes the jar to disk. Best-effort like every storage write of a network cache: a failure
    /// loses at most the cookies of one restart.
    fn save(&self) {
        if self.cookies_path.as_os_str().is_empty() {
            return;
        }
        if let Some(parent) = self.cookies_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(file) = std::fs::File::create(&self.cookies_path) {
            let store = self.jar.lock().unwrap();
            let _ = cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut io::BufWriter::new(file));
        }
    }
}

/// Upstream's `mods.sourcePartitions` electron-store record: the partitions each mod has used, so the
/// source's "clear data" knows what to clear — Electron cannot list partitions, and neither can we.
fn noted_partitions_path(user_data: &std::path::Path) -> PathBuf {
    user_data.join("mods.sourcePartitions.json")
}

fn load_noted_partitions(user_data: &std::path::Path) -> Mutex<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>> {
    let map = std::fs::read_to_string(noted_partitions_path(user_data))
        .ok()
        .and_then(|text| serde_json::from_str::<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>>(&text).ok())
        .unwrap_or_default();
    Mutex::new(map)
}

fn persist_noted_partitions(user_data: &std::path::Path, noted: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>) {
    if let Ok(text) = serde_json::to_string(noted) {
        let path = noted_partitions_path(user_data);
        let partial = path.with_extension("tmp");
        if std::fs::write(&partial, text).is_ok() {
            let _ = std::fs::rename(partial, &path);
        }
    }
}

/// The production main-entry host. One instance serves every mod in the process; per-mod state is
/// keyed by mod id and built lazily after `declare_mod` supplies the manifest facts.
/// The shell's hidden-window primitives behind `api.windows.hidden` (ytm's BotGuard
/// sandbox). Implemented by the shell (WebView2 on Windows); the default errors
/// `windows-hidden-unavailable`, upstream's shape when the feature cannot exist.
/// Ids are host-assigned; the mod-side facade keys everything by them.
pub trait HiddenWindowOps: Send + Sync {
    /// Open one hidden, neutered window for the partition; answers its id.
    fn create(&self, partition: &str) -> Result<u64, String>;
    /// Run one script in the page, resolving its JSON-encoded result; synchronous
    /// with the caller's timeout exactly like the mod runtime's other host calls.
    fn evaluate(&self, id: u64, code: &str, timeout: std::time::Duration) -> Result<String, String>;
    /// Navigate the page. The sandbox only ever loads its blank origin.
    fn navigate(&self, id: u64, url: &str) -> Result<(), String>;
    fn destroy(&self, id: u64);
    fn is_destroyed(&self, id: u64) -> bool;
}

struct NoHiddenWindows;

impl HiddenWindowOps for NoHiddenWindows {
    fn create(&self, _partition: &str) -> Result<u64, String> {
        Err("windows-hidden-unavailable".to_owned())
    }
    fn evaluate(&self, _id: u64, _code: &str, _timeout: std::time::Duration) -> Result<String, String> {
        Err("windows-hidden-unavailable".to_owned())
    }
    fn navigate(&self, _id: u64, _url: &str) -> Result<(), String> {
        Err("windows-hidden-unavailable".to_owned())
    }
    fn destroy(&self, _id: u64) {}
    fn is_destroyed(&self, _id: u64) -> bool {
        true
    }
}

enum FetchStreamItem {
    Chunk(Vec<u8>),
    Done,
    Error(String),
}

/// One live upstream response body. The producer thread applies backpressure through a bounded
/// channel; the mod worker receives on demand inside the web ReadableStream's pull callback.
struct FetchStreamState {
    mod_id: String,
    receiver: Mutex<mpsc::Receiver<FetchStreamItem>>,
}

pub struct ProductionMainEntryHost {
    user_data: PathBuf,
    /// The sessionless default transport. Upstream's default Electron session carries cookies
    /// (persisted in the profile); the jar lives outside `Partitions/` so no claimed partition
    /// name can ever collide with it.
    default_transport: PartitionTransport,
    sealer: OsSealer,
    data_stores: Mutex<HashMap<String, Arc<ModDataStore>>>,
    secrets: Mutex<HashMap<String, Arc<Mutex<ModSecrets<OsSealer>>>>>,
    legacy: Mutex<HashMap<String, Arc<Mutex<LegacyStore<FileLegacyBackend>>>>>,
    serve_tokens: Mutex<HashMap<String, HashMap<String, MediaServeToken>>>,
    declarations: Mutex<HashMap<String, ModDeclaration>>,
    media_rules: Arc<SharedMediaRules>,
    /// Resolved partition name -> its isolated transport state. Upstream an Electron session per
    /// partition; here one strict/insecure client pair per partition, so cookies (jar per client pair)
    /// and proxy config never cross partitions or mods — and a partition claimed by two sources shares
    /// its jar exactly as upstream's shared Electron session would.
    partitions: Mutex<HashMap<String, PartitionTransport>>,
    /// mod id -> partitions it has used, for the source's "clear data" (upstream `notePartition`:
    /// Electron cannot list partitions, and neither can we).
    partitions_by_mod: Mutex<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>>,
    /// intercept registrations: (partition, scheme) — bookkeeping for the shell contract; duplicates
    /// throw upstream's once-per-partition-and-scheme rule.
    intercepts: Mutex<std::collections::BTreeSet<(String, String)>>,
    permission_refusals: Mutex<std::collections::BTreeSet<String>>,
    send_to_client: Mutex<Arc<dyn Fn(&str, &str, Value) + Send + Sync>>,
    playback_snapshot: Mutex<Arc<dyn Fn() -> Value + Send + Sync>>,
    /// Full override of the export execution, for shell tests. None runs the ffmpeg pipe backend.
    export_video: Mutex<Option<Arc<dyn Fn(Value, Value) -> Value + Send + Sync>>>,
    export_running: Mutex<bool>,
    /// The shell's frame renderer: upstream's off-screen capture window. None until the shell wires one.
    export_frame_source: Mutex<Option<FrameSource>>,
    export_cancel: ExportCancel,
    ffmpeg_status: Mutex<Option<FfmpegStatus>>,
    export_dir_override: Mutex<Option<std::path::PathBuf>>,
    hidden_windows: Mutex<Arc<dyn HiddenWindowOps>>,
    locale: Mutex<String>,
    /// Hard cap on one transport body even when it streams; without it a hostile or broken origin
    /// could stream unbounded bytes through the host forever.
    /// Where the persistent cookie jars live (`Partitions/<partition>.json`), after Electron's layout.
    partitions_dir: PathBuf,
    max_transport_bytes: usize,
    fetch_streams: Mutex<HashMap<u64, Arc<FetchStreamState>>>,
    next_fetch_stream: AtomicU64,
}

impl ProductionMainEntryHost {
    pub fn new(user_data: PathBuf) -> Arc<Self> {
        Self::with_media_rules(user_data, Arc::new(SharedMediaRules::new()))
    }

    pub fn with_media_rules(user_data: PathBuf, media_rules: Arc<SharedMediaRules>) -> Arc<Self> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let noted_partitions = load_noted_partitions(&user_data);
        let partitions_dir = user_data.join("Partitions");
        let default_transport = PartitionTransport::load_at(user_data.join("default-session-cookies.json"))
            .or_else(|_| PartitionTransport::ephemeral())
            .expect("an in-memory transport always builds");
        Arc::new(Self {
            user_data,
            default_transport,
            sealer: OsSealer,
            data_stores: Mutex::new(HashMap::new()),
            secrets: Mutex::new(HashMap::new()),
            legacy: Mutex::new(HashMap::new()),
            serve_tokens: Mutex::new(HashMap::new()),
            declarations: Mutex::new(HashMap::new()),
            media_rules,
            partitions: Mutex::new(HashMap::new()),
            partitions_by_mod: noted_partitions,
            intercepts: Mutex::new(std::collections::BTreeSet::new()),
            permission_refusals: Mutex::new(std::collections::BTreeSet::new()),
            partitions_dir,
            send_to_client: Mutex::new(Arc::new(|_, _, _| {})),
            playback_snapshot: Mutex::new(Arc::new(|| Value::Null)),
            export_video: Mutex::new(None),
            export_running: Mutex::new(false),
            export_frame_source: Mutex::new(None),
            export_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ffmpeg_status: Mutex::new(None),
            export_dir_override: Mutex::new(None),
            hidden_windows: Mutex::new(Arc::new(NoHiddenWindows)),
            locale: Mutex::new("en".to_owned()),
            max_transport_bytes: 256 * 1024 * 1024,
            fetch_streams: Mutex::new(HashMap::new()),
            next_fetch_stream: AtomicU64::new(1),
        })
    }

    /// Wiring: the main-to-client rpc fan-out (`rpc.sendToClient`). Default drops with null, upstream's
    /// behavior when no client listens. Callable any time; the hook is read per call.
    pub fn set_send_to_client(&self, hook: Arc<dyn Fn(&str, &str, Value) + Send + Sync>) {
        *self.send_to_client.lock().unwrap() = hook;
    }

    /// Wiring: the shell's current public playback snapshot (`runtime.playbackSnapshot`). Null means
    /// the renderer-equivalent shell has not published one yet, exactly upstream.
    pub fn set_playback_snapshot(&self, hook: Arc<dyn Fn() -> Value + Send + Sync>) {
        *self.playback_snapshot.lock().unwrap() = hook;
    }

    /// Wiring: the shell's video exporter. It receives the normalized output spec plus the playback
    /// snapshot used to normalize it and answers the FoliumExportResult-shaped object.
    pub fn set_export_video(&self, hook: Arc<dyn Fn(Value, Value) -> Value + Send + Sync>) {
        *self.export_video.lock().unwrap() = Some(hook);
    }

    /// Wiring: the shell's off-screen frame renderer — upstream's parked transparent export window
    /// plus capturePage. Until one is set the execution answers `export-renderer-unavailable`,
    /// which is honest about which half is missing; ffmpeg itself is fully driven by the host.
    pub fn set_export_frame_source(&self, source: FrameSource) {
        *self.export_frame_source.lock().unwrap() = Some(source);
    }

    /// Wiring: where exports land, for tests and shell surfaces that manage their own library.
    /// Default is upstream's `<videos>/Folia Exports`.
    pub fn set_export_directory(&self, dir: std::path::PathBuf) {
        *self.export_dir_override.lock().unwrap() = Some(dir);
    }

    /// Upstream `cancelActiveExport('mod')`: the running pipe export ends with export-cancelled
    /// and its partial output is removed.
    pub fn cancel_export_video(&self) {
        self.export_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    fn export_ffmpeg_status(&self) -> Option<FfmpegStatus> {
        if let Some(status) = self.ffmpeg_status.lock().unwrap().clone() {
            return Some(status);
        }
        let binary = export_ffmpeg::resolve_ffmpeg(!cfg!(debug_assertions))?;
        let status = export_ffmpeg::probe_ffmpeg(&binary);
        *self.ffmpeg_status.lock().unwrap() = Some(status.clone());
        Some(status)
    }

    /// The export execution behind `render.exportVideo`: ffmpeg pipe plus the shell's frames.
    fn execute_export_video(&self, spec: Value, snapshot: Value) -> Value {
        let Some(status) = self.export_ffmpeg_status() else {
            return json!({"ok":false,"error":"export-ffmpeg-not-found"});
        };
        if !status.available {
            return json!({"ok":false,"error":"export-ffmpeg-not-found"});
        }
        let codec = spec.get("codec").and_then(Value::as_str).unwrap_or("vp9");
        if !status.formats.iter().any(|format| format == codec) {
            return json!({"ok":false,"error":"export-codec-unavailable"});
        }
        let frame_source = self.export_frame_source.lock().unwrap().clone();
        let Some(frames) = frame_source else {
            return json!({"ok":false,"error":"export-renderer-unavailable"});
        };
        let exports_dir = self.export_dir_override.lock().unwrap().clone().unwrap_or_else(|| exports_directory(&self.user_data));
        let _ = std::fs::create_dir_all(&exports_dir);
        let output = export_ffmpeg::build_default_output_path(&exports_dir, spec.get("songMeta").unwrap_or(&Value::Null), codec);
        self.export_cancel.store(false, std::sync::atomic::Ordering::SeqCst);
        let cancel = self.export_cancel.clone();
        export_ffmpeg::run_pipe_export(&status, &spec, &output, &frames, &cancel, &|_event| {
            // Progress fan-out to the client is a shell hook upstream throttles; the pipe
            // backend reports every frame and the shell surface decides what to show.
        })
    }

    /// Wiring: the shell's hidden-window primitives (`windows.hidden`). Default
    /// errors unavailable; callable any time, read per call.
    pub fn set_hidden_window_ops(&self, ops: Arc<dyn HiddenWindowOps>) {
        *self.hidden_windows.lock().unwrap() = ops;
    }

    pub fn set_locale(&self, locale: impl Into<String>) {
        *self.locale.lock().unwrap() = locale.into();
    }

    /// The shared media rules table, for the shell network layer to query.
    pub fn media_rules(&self) -> Arc<SharedMediaRules> {
        self.media_rules.clone()
    }

    /// Tell the host what the manifest says — secret slots, source class, legacy claims, permissions.
    pub fn declare_mod(&self, mod_id: &str, secret_slots: Vec<String>, is_source: bool, legacy_keys: Vec<String>, permissions: Vec<String>) {
        self.declarations.lock().unwrap().insert(
            mod_id.to_owned(),
            ModDeclaration { secret_slots, is_source, legacy_keys, permissions, claimed_partitions: Vec::new() },
        );
    }

    /// Trust-table partition claims of a source (upstream `grants.partitions`): names that resolve
    /// verbatim rather than into the mod's own partition namespace.
    pub fn declare_mod_partitions(&self, mod_id: &str, claimed_partitions: Vec<String>) {
        if let Some(declaration) = self.declarations.lock().unwrap().get_mut(mod_id) {
            declaration.claimed_partitions = claimed_partitions;
        }
    }

    fn declaration(&self, mod_id: &str) -> ModDeclaration {
        self.declarations.lock().unwrap().get(mod_id).cloned().unwrap_or_default()
    }

    fn data_store(&self, mod_id: &str) -> Arc<ModDataStore> {
        let mut stores = self.data_stores.lock().unwrap();
        if let Some(store) = stores.get(mod_id) {
            return store.clone();
        }
        let dir = safe_mod_dir(&self.user_data, mod_id);
        let declaration = self.declaration(mod_id);
        let store = if declaration.is_source { ModDataStore::source(dir) } else { ModDataStore::ordinary(dir) };
        let store = Arc::new(store);
        stores.insert(mod_id.to_owned(), store.clone());
        store
    }

    fn secrets_store(&self, mod_id: &str) -> Arc<Mutex<ModSecrets<OsSealer>>> {
        let mut stores = self.secrets.lock().unwrap();
        if let Some(store) = stores.get(mod_id) {
            return store.clone();
        }
        let declaration = self.declaration(mod_id);
        let dir = safe_mod_dir(&self.user_data, mod_id);
        let max_bytes = if declaration.is_source { SOURCE_SECRET_MAX_BYTES } else { SECRET_MAX_BYTES };
        let store = Arc::new(Mutex::new(ModSecrets::new(dir, self.sealer, declaration.secret_slots, max_bytes)));
        stores.insert(mod_id.to_owned(), store.clone());
        store
    }

    fn legacy_store(&self, mod_id: &str) -> Arc<Mutex<LegacyStore<FileLegacyBackend>>> {
        let mut stores = self.legacy.lock().unwrap();
        if let Some(store) = stores.get(mod_id) {
            return store.clone();
        }
        let declaration = self.declaration(mod_id);
        let backend = FileLegacyBackend::load(self.user_data.join("legacy-store.json"));
        let store = Arc::new(Mutex::new(LegacyStore::new(declaration.legacy_keys, backend)));
        stores.insert(mod_id.to_owned(), store.clone());
        store
    }

    /// Release every registration a stopping mod holds: served media names, media rules, legacy claims
    /// — upstream's unload ordering.
    pub fn release_mod(&self, mod_id: &str) {
        self.serve_tokens.lock().unwrap().remove(mod_id);
        self.fetch_streams.lock().unwrap().retain(|_, stream| stream.mod_id != mod_id);
        self.media_rules.rules.lock().unwrap().remove_mod(mod_id);
        if let Some(store) = self.legacy.lock().unwrap().get(mod_id) {
            store.lock().unwrap().release();
        }
    }

    /* ---- transport ---- */

    /// One synchronous HTTP round trip on a scratch current-thread runtime — the pattern
    /// `ProductionHost::fetch_call` established. `insecure` selects the rejectUnauthorized:false client,
    /// the only correct layering for per-request certificate policy in reqwest.
    /// The client pair a partitioned request travels on: the partition's own, creating it on first use —
    /// upstream's lazily-materialized Electron session. `reqwest::Client` clones share their cookie jar,
    /// which is exactly the isolation unit.
    fn partition_clients(&self, partition: &str) -> Result<(reqwest::Client, reqwest::Client), String> {
        let mut partitions = self.partitions.lock().unwrap();
        if let Some(transport) = partitions.get(partition) {
            return Ok((transport.strict.clone(), transport.insecure.clone()));
        }
        let transport = PartitionTransport::load(&self.partitions_dir, partition)?;
        let pair = (transport.strict.clone(), transport.insecure.clone());
        partitions.insert(partition.to_owned(), transport);
        Ok(pair)
    }

    /// `partitionOf`: claimed partitions verbatim, own ones `persist:folium.<mod>.<name>`; invalid names
    /// throw upstream's exact message. Remembered per mod for "clear data".
    fn resolve_session_partition(&self, mod_id: &str, name: &str) -> Result<String, String> {
        let declaration = self.declaration(mod_id);
        let partition = crate::main_host::resolve_partition(mod_id, name, &|candidate| {
            declaration.claimed_partitions.iter().any(|claimed| claimed == candidate)
        })?;
        {
            let mut noted = self.partitions_by_mod.lock().unwrap();
            if noted.entry(mod_id.to_owned()).or_default().insert(partition.clone()) {
                persist_noted_partitions(&self.user_data, &noted);
            }
        }
        Ok(partition)
    }

    /// Partitions a mod has used, upstream's notePartition record for "clear data".
    pub fn partitions_of(&self, mod_id: &str) -> Vec<String> {
        self.partitions_by_mod
            .lock()
            .unwrap()
            .get(mod_id)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Drops a partition's transport state wholesale — the shell's "clear data" for the partition.
    pub fn clear_partition(&self, partition: &str) {
        self.partitions.lock().unwrap().remove(partition);
        let _ = std::fs::remove_file(self.partitions_dir.join(format!("{}.json", partition_file_name(partition))));
    }

    fn round_trip(
        &self,
        mod_id: &str,
        insecure: bool,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
        timeout_ms: Option<u64>,
        partition: Option<&str>,
    ) -> Result<Value, String> {
        let parsed = url::Url::parse(url).map_err(|_| "net-invalid-url".to_owned())?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err("net-unsupported-protocol".to_owned());
        }
        // Verification observability: host + token-parameter presence + range presence + status,
        // never the URL itself — the query carries session artifacts (pot, signature) that must
        // not land in logs. This is the choke point every main-entry mod fetch travels, so the
        // poToken media chain can be evidenced from the log alone.
        let probe_host = parsed.host_str().unwrap_or_default().to_owned();
        let probe_pot = parsed.query_pairs().any(|(key, _)| key == "pot");
        let probe_range = headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("range"));
        let probe_mod = mod_id.to_owned();
        let probe_method = method.to_owned();
        let partition_pair;
        let client = match partition {
            Some(partition) => {
                partition_pair = Some(self.partition_clients(partition)?);
                let pair = partition_pair.as_ref().unwrap();
                if insecure { &pair.1 } else { &pair.0 }
            }
            None => {
                if insecure { &self.default_transport.insecure } else { &self.default_transport.strict }
            }
        };
        let method_typed: reqwest::Method = method.parse().map_err(|_| format!("net-unsupported-method:{method}"))?;
        let max_bytes = self.max_transport_bytes;
        let mut request = client.request(method_typed, parsed);
        for (name, value) in headers {
            if let (Ok(name), Ok(value)) = (
                name.parse::<reqwest::header::HeaderName>(),
                value.parse::<reqwest::header::HeaderValue>(),
            ) {
                request = request.header(name, value);
            }
        }
        if let Some(body) = body {
            request = request.body(body);
        }
        if let Some(timeout_ms) = timeout_ms.filter(|value| *value > 0) {
            request = request.timeout(std::time::Duration::from_millis(timeout_ms));
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "net-unavailable".to_owned())?;
        let partition = partition.map(str::to_owned);
        let result = runtime.block_on(async move {
            let response = request.send().await.map_err(|error| {
                // without_url before any formatting: reqwest's Display carries the URL, and the
                // query holds session artifacts (pot, signature) that must never reach logs.
                let timed_out = error.is_timeout();
                let stripped = error.without_url().to_string();
                tracing::info!(
                    target: "folia-mod-net",
                    mod_id = %probe_mod,
                    method = %probe_method,
                    host = %probe_host,
                    pot = probe_pot,
                    ranged = probe_range,
                    error = %stripped,
                    "mod net round trip failed"
                );
                if timed_out {
                    net_fetch::NET_TIMEOUT.to_owned()
                } else {
                    format!("net-transport-error:{stripped}")
                }
            })?;
            let status = response.status();
            tracing::info!(
                target: "folia-mod-net",
                mod_id = %probe_mod,
                method = %probe_method,
                host = %probe_host,
                pot = probe_pot,
                ranged = probe_range,
                status = status.as_u16(),
                "mod net round trip"
            );
            let mut headers = serde_json::Map::new();
            for (name, value) in response.headers() {
                if let Ok(value) = value.to_str() {
                    match headers.entry(name.as_str().to_owned()) {
                        serde_json::map::Entry::Vacant(entry) => {
                            entry.insert(Value::String(value.to_owned()));
                        }
                        serde_json::map::Entry::Occupied(mut entry) => {
                            if let Some(existing) = entry.get().as_str() {
                                let joined = format!("{existing}, {value}");
                                entry.insert(Value::String(joined));
                            }
                        }
                    }
                }
            }
            let bytes = response.bytes().await.map_err(|_| "net-transport-error:body".to_owned())?;
            if bytes.len() > max_bytes {
                return Err(net_fetch::NET_BODY_TOO_LARGE.to_owned());
            }
            use base64::Engine;
            Ok(json!({
                "status": status.as_u16(),
                "statusText": status.canonical_reason().unwrap_or(""),
                "headers": Value::Object(headers),
                "bodyBase64": base64::engine::general_purpose::STANDARD.encode(&bytes),
            }))
        });
        // persist: sessions write their cookies through — upstream's jar is on disk continuously,
        // and the default session is no exception (Electron persists it in the profile).
        match &partition {
            Some(partition) => {
                if let Some(transport) = self.partitions.lock().unwrap().get(partition) {
                    transport.save();
                }
            }
            None => self.default_transport.save(),
        }
        result
    }


    /// Streaming variant of the transport round trip: the initial call resolves at response headers,
    /// exactly as Electron's session.fetch does, while one dedicated producer thread reads the body
    /// incrementally into a bounded channel. The channel is the backpressure boundary — an unread
    /// media stream never materializes the whole track host-side either.
    #[allow(clippy::too_many_arguments)]
    fn round_trip_streaming(
        &self,
        mod_id: &str,
        insecure: bool,
        url: &str,
        method: &str,
        headers: &[(String, String)],
        body: Option<Vec<u8>>,
        timeout_ms: Option<u64>,
        partition: Option<&str>,
        max_body_bytes: Option<u64>,
    ) -> Result<Value, String> {
        let parsed = url::Url::parse(url).map_err(|_| "net-invalid-url".to_owned())?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err("net-unsupported-protocol".to_owned());
        }
        let probe_host = parsed.host_str().unwrap_or_default().to_owned();
        let probe_pot = parsed.query_pairs().any(|(key, _)| key == "pot");
        let probe_range = headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("range"));
        let probe_mod = mod_id.to_owned();
        let probe_method = method.to_owned();
        let partition_pair;
        let client = match partition {
            Some(partition) => {
                partition_pair = Some(self.partition_clients(partition)?);
                let pair = partition_pair.as_ref().unwrap();
                if insecure { pair.1.clone() } else { pair.0.clone() }
            }
            None => {
                if insecure { self.default_transport.insecure.clone() } else { self.default_transport.strict.clone() }
            }
        };
        let method_typed: reqwest::Method = method.parse().map_err(|_| format!("net-unsupported-method:{method}"))?;
        let max_bytes = max_body_bytes.unwrap_or(u64::MAX).min(self.max_transport_bytes as u64);
        let headers = headers.to_vec();
        let (head_tx, head_rx) = mpsc::channel::<Result<Value, String>>();
        let (chunk_tx, chunk_rx) = mpsc::sync_channel::<FetchStreamItem>(4);
        let thread_body = body;
        std::thread::Builder::new()
            .name("folia-mod-net-stream".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(runtime) => runtime,
                    Err(_) => {
                        let _ = head_tx.send(Err("net-unavailable".to_owned()));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let mut request = client.request(method_typed, parsed);
                    for (name, value) in headers {
                        if let (Ok(name), Ok(value)) = (
                            name.parse::<reqwest::header::HeaderName>(),
                            value.parse::<reqwest::header::HeaderValue>(),
                        ) {
                            request = request.header(name, value);
                        }
                    }
                    if let Some(body) = thread_body {
                        request = request.body(body);
                    }
                    if let Some(timeout_ms) = timeout_ms.filter(|value| *value > 0) {
                        request = request.timeout(std::time::Duration::from_millis(timeout_ms));
                    }
                    let mut response = match request.send().await {
                        Ok(response) => response,
                        Err(error) => {
                            let timed_out = error.is_timeout();
                            let stripped = error.without_url().to_string();
                            tracing::info!(
                                target: "folia-mod-net",
                                mod_id = %probe_mod,
                                method = %probe_method,
                                host = %probe_host,
                                pot = probe_pot,
                                ranged = probe_range,
                                error = %stripped,
                                "mod net round trip failed"
                            );
                            let message = if timed_out { net_fetch::NET_TIMEOUT.to_owned() } else { format!("net-transport-error:{stripped}") };
                            let _ = head_tx.send(Err(message));
                            return;
                        }
                    };
                    let status = response.status();
                    tracing::info!(
                        target: "folia-mod-net",
                        mod_id = %probe_mod,
                        method = %probe_method,
                        host = %probe_host,
                        pot = probe_pot,
                        ranged = probe_range,
                        status = status.as_u16(),
                        "mod net round trip"
                    );
                    let mut response_headers = serde_json::Map::new();
                    for (name, value) in response.headers() {
                        if let Ok(value) = value.to_str() {
                            match response_headers.entry(name.as_str().to_owned()) {
                                serde_json::map::Entry::Vacant(entry) => {
                                    entry.insert(Value::String(value.to_owned()));
                                }
                                serde_json::map::Entry::Occupied(mut entry) => {
                                    if let Some(existing) = entry.get().as_str() {
                                        let joined = format!("{existing}, {value}");
                                        entry.insert(Value::String(joined));
                                    }
                                }
                            }
                        }
                    }
                    if head_tx
                        .send(Ok(json!({
                            "status": status.as_u16(),
                            "statusText": status.canonical_reason().unwrap_or(""),
                            "headers": Value::Object(response_headers),
                        })))
                        .is_err()
                    {
                        return;
                    }
                    let mut received = 0u64;
                    loop {
                        match response.chunk().await {
                            Ok(Some(bytes)) => {
                                received = received.saturating_add(bytes.len() as u64);
                                if received > max_bytes {
                                    let _ = chunk_tx.send(FetchStreamItem::Error(net_fetch::NET_BODY_TOO_LARGE.to_owned()));
                                    break;
                                }
                                for piece in bytes.chunks(64 * 1024) {
                                    if piece.is_empty() {
                                        continue;
                                    }
                                    if chunk_tx.send(FetchStreamItem::Chunk(piece.to_vec())).is_err() {
                                        return;
                                    }
                                }
                            }
                            Ok(None) => {
                                let _ = chunk_tx.send(FetchStreamItem::Done);
                                break;
                            }
                            Err(error) => {
                                let timed_out = error.is_timeout();
                                let stripped = error.without_url().to_string();
                                let message = if timed_out { net_fetch::NET_TIMEOUT.to_owned() } else { format!("net-transport-error:{stripped}") };
                                let _ = chunk_tx.send(FetchStreamItem::Error(message));
                                break;
                            }
                        }
                    }
                });
            })
            .map_err(|_| "net-unavailable".to_owned())?;
        let mut head = head_rx.recv().map_err(|_| "net-unavailable".to_owned())??;
        match &partition {
            Some(partition) => {
                if let Some(transport) = self.partitions.lock().unwrap().get(*partition) {
                    transport.save();
                }
            }
            None => self.default_transport.save(),
        }
        let stream_id = self.next_fetch_stream.fetch_add(1, Ordering::Relaxed);
        self.fetch_streams.lock().unwrap().insert(
            stream_id,
            Arc::new(FetchStreamState { mod_id: mod_id.to_owned(), receiver: Mutex::new(chunk_rx) }),
        );
        if let Some(object) = head.as_object_mut() {
            object.insert("streaming".to_owned(), Value::Bool(true));
            object.insert("streamId".to_owned(), json!(stream_id));
        }
        Ok(head)
    }

    fn net_fetch_read(&self, payload: &Value) -> String {
        let stream_id = payload.get("streamId").and_then(Value::as_u64).unwrap_or(0);
        let state = self.fetch_streams.lock().unwrap().get(&stream_id).cloned();
        let Some(state) = state else {
            return err_envelope("net-stream-not-found");
        };
        // This read runs inside the mod's QuickJS worker. It must never park that thread waiting
        // for network I/O: media serving and every other mod command share the same worker, so an
        // empty producer answers `pending` and the JS stream retries through a timer instead.
        let item = state.receiver.lock().unwrap().try_recv();
        match item {
            Ok(FetchStreamItem::Chunk(bytes)) => {
                use base64::Engine;
                ok_envelope(json!({
                    "chunkBase64": base64::engine::general_purpose::STANDARD.encode(bytes),
                    "done": false,
                }))
            }
            Ok(FetchStreamItem::Done) => {
                self.fetch_streams.lock().unwrap().remove(&stream_id);
                ok_envelope(json!({ "done": true }))
            }
            Ok(FetchStreamItem::Error(message)) => {
                self.fetch_streams.lock().unwrap().remove(&stream_id);
                ok_envelope(json!({ "done": true, "error": message }))
            }
            Err(mpsc::TryRecvError::Empty) => ok_envelope(json!({ "pending": true })),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.fetch_streams.lock().unwrap().remove(&stream_id);
                ok_envelope(json!({ "done": true, "error": "net-transport-error:producer-ended" }))
            }
        }
    }

    fn net_fetch_cancel(&self, payload: &Value) -> String {
        let stream_id = payload.get("streamId").and_then(Value::as_u64).unwrap_or(0);
        self.fetch_streams.lock().unwrap().remove(&stream_id);
        ok_envelope(Value::Null)
    }

    fn net_request(&self, mod_id: &str, payload: &Value) -> String {
        let url = payload.get("url").and_then(Value::as_str).unwrap_or_default();
        // Source mods travel their named session's partition; other mods the shared transport, the same
        // rule `plan_net_fetch` applies to the session field.
        let partition = match payload.get("session").and_then(Value::as_str) {
            Some(name) if self.declaration(mod_id).is_source => match self.resolve_session_partition(mod_id, name) {
                Ok(partition) => Some(partition),
                Err(message) => return err_envelope(message),
            },
            _ => None,
        };
        let method = payload.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
        let headers: Vec<(String, String)> = payload
            .get("headers")
            .and_then(Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(name, value)| value.as_str().map(|value| (name.clone(), value.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let body = payload.get("bodyBase64").and_then(Value::as_str).and_then(|text| {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(text).ok()
        });
        let body = if matches!(method.as_str(), "GET" | "HEAD") { None } else { body };
        let timeout_ms = payload.get("timeoutMs").and_then(Value::as_u64);
        let insecure = payload.get("rejectUnauthorized").and_then(Value::as_bool) == Some(false);
        match self.round_trip(mod_id, insecure, url, &method, &headers, body, timeout_ms, partition.as_deref()) {
            Ok(result) => ok_envelope(result),
            Err(message) => err_envelope(message),
        }
    }

    fn net_fetch(&self, mod_id: &str, payload: &Value) -> String {
        let declaration = self.declaration(mod_id);
        let headers: Vec<(String, String)> = payload
            .get("headers")
            .and_then(Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(name, value)| value.as_str().map(|value| (name.clone(), value.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let plan = match plan_net_fetch(
            declaration.is_source,
            &declaration.permissions,
            payload.get("url").and_then(Value::as_str).unwrap_or_default(),
            payload.get("method").and_then(Value::as_str),
            payload.get("timeoutMs").and_then(Value::as_f64),
            &headers,
            payload.get("body").and_then(Value::as_str),
            payload.get("responseType").and_then(Value::as_str) == Some("base64"),
            payload.get("session").and_then(Value::as_str),
        ) {
            Ok(plan) => plan,
            Err(message) => return err_envelope(message),
        };
        let partition = match plan.session.as_deref() {
            Some(name) => match self.resolve_session_partition(mod_id, name) {
                Ok(partition) => Some(partition),
                Err(message) => return err_envelope(message),
            },
            None => None,
        };
        let body = plan.body.clone().map(String::into_bytes);
        // `api.net.session(name).fetch` is Electron session.fetch upstream, not the bounded
        // folium.net.fetch wrapper: no synthetic 15s whole-body deadline exists there. A reqwest
        // request timeout covers body consumption too, which would kill exactly the long-lived
        // media streams Electron allows. The bounded wrapper path keeps plan.timeout_ms.
        let timeout_ms = if payload.get("sessionDirect").and_then(Value::as_bool) == Some(true) { None } else { Some(plan.timeout_ms as u64) };
        let result = if payload.get("stream").and_then(Value::as_bool) == Some(true) {
            self.round_trip_streaming(
                mod_id,
                false,
                &plan.url,
                &plan.method,
                &plan.headers,
                body,
                timeout_ms,
                partition.as_deref(),
                plan.max_body_bytes,
            )
        } else {
            self.round_trip(mod_id, false, &plan.url, &plan.method, &plan.headers, body, timeout_ms, partition.as_deref())
        };
        match result {
            Ok(result) => ok_envelope(result),
            Err(message) => err_envelope(message),
        }
    }

    fn session_call(&self, mod_id: &str, action: &str, payload: &Value) -> String {
        match action {
            "partitionOf" => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or_default();
                match self.resolve_session_partition(mod_id, name) {
                    Ok(partition) => ok_envelope(Value::String(partition)),
                    Err(message) => err_envelope(message),
                }
            }
            "sessionResolveProxy" => {
                // Electron resolveProxy answers a PAC-style string; with no PAC evaluation in this host
                // the honest shapes are DIRECT, or the configured proxy when setProxy installed one.
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default();
                let proxy = self
                    .partitions
                    .lock()
                    .unwrap()
                    .get(partition)
                    .and_then(|transport| transport.proxy.clone());
                match proxy {
                    None => ok_envelope(Value::String("DIRECT".to_owned())),
                    Some(proxy) => {
                        let hostport = proxy.trim_start_matches("http://").trim_start_matches("https://").trim_start_matches("socks5://");
                        ok_envelope(Value::String(format!("PROXY {hostport}")))
                    }
                }
            }
            "sessionSetProxy" => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                let proxy = payload
                    .pointer("/config/proxyRules")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let mut partitions = self.partitions.lock().unwrap();
                let existing = partitions.remove(&partition);
                let (jar, cookies_path) = match existing {
                    Some(transport) => (transport.jar, transport.cookies_path),
                    None => {
                        let cookies_path = self.partitions_dir.join(format!("{}.json", partition_file_name(&partition)));
                        (Arc::new(reqwest_cookie_store::CookieStoreMutex::new(cookie_store::CookieStore::default())), cookies_path)
                    }
                };
                match build_partition_clients(&jar, proxy.as_deref()) {
                    Ok((strict, insecure)) => {
                        partitions.insert(partition, PartitionTransport { strict, insecure, jar, cookies_path, proxy });
                        ok_envelope(Value::Null)
                    }
                    Err(message) => err_envelope(message),
                }
            }
            "sessionClearStorage" => {
                // Upstream clears the partition's cookies and storage wholesale; the transport state of
                // this host IS the partition's storage, so the jar resets and the proxy config survives
                // (it is configuration, not storage).
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                let mut partitions = self.partitions.lock().unwrap();
                let proxy = partitions.get(&partition).and_then(|transport| transport.proxy.clone());
                let cookies_path = self.partitions_dir.join(format!("{}.json", partition_file_name(&partition)));
                // The jar resets wholesale — upstream's clearStorageData — and the backing file goes with it.
                let jar = Arc::new(reqwest_cookie_store::CookieStoreMutex::new(cookie_store::CookieStore::default()));
                let _ = std::fs::remove_file(&cookies_path);
                match build_partition_clients(&jar, proxy.as_deref()) {
                    Ok((strict, insecure)) => {
                        partitions.insert(partition, PartitionTransport { strict, insecure, jar, cookies_path, proxy });
                        ok_envelope(Value::Null)
                    }
                    Err(message) => err_envelope(message),
                }
            }
            "sessionIntercept" => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                let scheme = payload.get("scheme").and_then(Value::as_str).unwrap_or_default().to_owned();
                let mut intercepts = self.intercepts.lock().unwrap();
                if !intercepts.insert((partition.clone(), scheme.clone())) {
                    return err_envelope(format!("net.session().intercept: a handler already exists for {scheme} on this partition"));
                }
                ok_envelope(Value::Null)
            }
            "sessionUnintercept" => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                let scheme = payload.get("scheme").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.intercepts.lock().unwrap().remove(&(partition, scheme));
                ok_envelope(Value::Null)
            }
            // Upstream sets both permission handlers to refuse. The rune hidden-webview sandbox
            // already refuses every permission unconditionally; this bookkeeping mirrors the
            // upstream disposer lifecycle without weakening that enforcement.
            "sessionRefusePermissions" => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.permission_refusals.lock().unwrap().insert(partition);
                ok_envelope(Value::Null)
            }
            "sessionUnrefusePermissions" => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.permission_refusals.lock().unwrap().remove(&partition);
                ok_envelope(Value::Null)
            }
            _ => err_envelope(format!("net.{action} is unavailable in this host")),
        }
    }

    /* ---- storage family ---- */

    fn storage_call(&self, mod_id: &str, action: &str, payload: &Value) -> String {
        let store = self.data_store(mod_id);
        let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
        let result = match action {
            "get" => store.get(key).map(|value| value.unwrap_or(Value::Null)),
            "has" => store.has(key).map(Value::Bool),
            "set" => store.set(key, payload.get("value")).map(|()| Value::Null),
            "delete" => store.delete(key).map(|()| Value::Null),
            "keys" => Ok(json!(store.keys())),
            _ => Err(format!("storage.{action} is unavailable in this host")),
        };
        match result {
            Ok(value) => ok_envelope(value),
            Err(message) => err_envelope(message),
        }
    }

    fn secrets_call(&self, mod_id: &str, action: &str, payload: &Value) -> String {
        let store = self.secrets_store(mod_id);
        let mut store = store.lock().unwrap();
        let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
        let result: Result<Value, String> = match action {
            "get" => store.get(key).map(|value| value.map(Value::String).unwrap_or(Value::Null)),
            "has" => store.has(key).map(Value::Bool),
            "set" => {
                let value = match payload.get("value") {
                    Some(Value::String(text)) => Some(text.as_str()),
                    _ => None,
                };
                store.set(key, value).map(|()| Value::Null)
            }
            _ => Err(format!("secrets.{action} is unavailable in this host")),
        };
        match result {
            Ok(value) => ok_envelope(value),
            Err(message) => err_envelope(message),
        }
    }

    fn seal_call(&self, action: &str, payload: &Value) -> String {
        let service = SealService::new(self.sealer);
        let result: Result<Value, String> = match action {
            "available" => Ok(Value::Bool(service.available())),
            "seal" => service.seal(payload.get("text").and_then(Value::as_str).unwrap_or_default()).map(Value::String),
            "open" => service.open(payload.get("sealed").and_then(Value::as_str).unwrap_or_default()).map(Value::String),
            _ => Err(format!("seal.{action} is unavailable in this host")),
        };
        match result {
            Ok(value) => ok_envelope(value),
            Err(message) => err_envelope(message),
        }
    }

    fn legacy_call(&self, mod_id: &str, action: &str, payload: &Value) -> String {
        let store = self.legacy_store(mod_id);
        let mut store = store.lock().unwrap();
        let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
        let result = match action {
            "get" => store.get(key),
            "has" => store.has(key).map(Value::Bool),
            "set" => store.set(key, payload.get("value").cloned().unwrap_or(Value::Null)).map(|()| Value::Null),
            "delete" => store.delete(key).map(|()| Value::Null),
            _ => Err(format!("legacy.{action} is unavailable in this host")),
        };
        match result {
            Ok(value) => ok_envelope(value),
            Err(message) => err_envelope(message),
        }
    }

    /* ---- media bookkeeping ---- */

    fn media_rules_call(&self, mod_id: &str, action: &str, payload: &Value) -> String {
        let mut rules = self.media_rules.rules.lock().unwrap();
        match action {
            "allow" => {
                let hosts: Vec<String> = payload
                    .get("hosts")
                    .and_then(Value::as_array)
                    .map(|hosts| hosts.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let urls: Vec<String> = payload
                    .get("urls")
                    .and_then(Value::as_array)
                    .map(|urls| urls.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                // A mod-side test cannot be evaluated synchronously off the worker thread: the rule
                // registers without it (host-pattern matching only) — documented shell-contract gap.
                match rules.allow_tracked(
                    mod_id,
                    hosts,
                    None,
                    &urls,
                    payload.get("ttlMs").and_then(Value::as_f64),
                    payload.get("followRedirects").and_then(Value::as_bool).unwrap_or(false),
                    payload
                        .get("resourceTypes")
                        .and_then(Value::as_array)
                        .map(|types| types.iter().filter_map(Value::as_str).map(str::to_owned).collect()),
                ) {
                    Ok(id) => ok_envelope(json!({ "id": id })),
                    Err(message) => err_envelope(message),
                }
            }
            "addUrl" => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                let url = payload.get("url").and_then(Value::as_str).unwrap_or_default();
                ok_envelope(Value::Bool(rules.add_entry_url(mod_id, id, url)))
            }
            "remove" => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                rules.remove_entry(mod_id, id);
                ok_envelope(Value::Null)
            }
            _ => err_envelope(format!("mediaRules.{action} is unavailable in this host")),
        }
    }
}

impl MainEntryHost for ProductionMainEntryHost {
    fn invoke(&self, mod_id: &str, service: &str, action: &str, payload: &Value) -> String {
        match (service, action) {
            ("net", "request") => self.net_request(mod_id, payload),
            ("netFetch", "fetch") => self.net_fetch(mod_id, payload),
            ("netFetch", "read") => self.net_fetch_read(payload),
            ("netFetch", "cancel") => self.net_fetch_cancel(payload),
            ("net", "partitionOf") | ("net", "sessionResolveProxy") | ("net", "sessionSetProxy") | ("net", "sessionClearStorage") | ("net", "sessionIntercept") | ("net", "sessionUnintercept") | ("net", "sessionRefusePermissions") | ("net", "sessionUnrefusePermissions") => {
                self.session_call(mod_id, action, payload)
            }
            ("net", "resolveProxy") => ok_envelope(Value::String("DIRECT".to_owned())),
            ("storage", _) => self.storage_call(mod_id, action, payload),
            ("secrets", _) => self.secrets_call(mod_id, action, payload),
            ("seal", _) => self.seal_call(action, payload),
            ("legacy", _) => self.legacy_call(mod_id, action, payload),
            ("mediaRules", _) => self.media_rules_call(mod_id, action, payload),
            ("media", "serveRegistered") | ("media", "serveReleased") => {
                // Bookkeeping only: duplicate/validity enforcement is mod-side in the bootstrap, and
                // the dispatch itself lives in the runtime (`serve_media`). Tracked for unload order.
                let mut tokens = self.serve_tokens.lock().unwrap();
                let entries = tokens.entry(mod_id.to_owned()).or_default();
                let name = payload.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                if action == "serveRegistered" {
                    entries.insert(name.clone(), MediaServeToken { name, generation: entries.len() as u64 + 1 });
                } else {
                    entries.remove(&name);
                }
                ok_envelope(Value::Null)
            }
            ("rpc", "sendToClient") => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                let args = payload.get("args").cloned().unwrap_or(Value::Null);
                (self.send_to_client.lock().unwrap())(mod_id, &name, args);
                ok_envelope(Value::Null)
            }
            ("host", "locale") => ok_envelope(Value::String(self.locale.lock().unwrap().clone())),
            ("runtime", "playbackSnapshot") => {
                let snapshot = (self.playback_snapshot.lock().unwrap())();
                ok_envelope(snapshot)
            }
            ("render", "exportVideo") => {
                {
                    let mut running = self.export_running.lock().unwrap();
                    if *running {
                        return ok_envelope(json!({"ok":false,"error":"export-already-running"}));
                    }
                    *running = true;
                }
                let answer = (|| {
                    let snapshot = (self.playback_snapshot.lock().unwrap())();
                    let spec = payload.get("spec").cloned().unwrap_or(Value::Null);
                    match normalize_export_spec(&spec, &snapshot) {
                        Err(error) => json!({"ok":false,"error":error}),
                        Ok(normalized) => {
                            let override_hook = self.export_video.lock().unwrap().clone();
                            match override_hook {
                                Some(hook) => hook(normalized, snapshot),
                                None => self.execute_export_video(normalized, snapshot),
                            }
                        }
                    }
                })();
                *self.export_running.lock().unwrap() = false;
                ok_envelope(answer)
            }
            ("log", _) => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default();
                match action {
                    "error" => tracing::error!(target: "folia-mod", mod_id, "{message}"),
                    "warn" => tracing::warn!(target: "folia-mod", mod_id, "{message}"),
                    _ => tracing::info!(target: "folia-mod", mod_id, "{message}"),
                }
                ok_envelope(Value::Null)
            }
            ("errors", "report") => {
                let message = payload.get("message").and_then(Value::as_str).unwrap_or_default();
                let where_ = payload.get("where").and_then(Value::as_str).unwrap_or("?");
                tracing::error!(target: "folia-mod", mod_id, where_, "mod error: {message}");
                ok_envelope(Value::Null)
            }
            ("diagnostics", "snapshot") | ("diagnostics", "selfCheck") => ok_envelope(Value::Null),
            // The rune shell's main window exists for the whole lifetime of a running mod —
            // it is occluded or minimized at times but never destroyed while the process lives,
            // which is exactly upstream's `win && !win.isDestroyed()` being true. (A hardcoded
            // false here made every sandbox-gated mod evaluation report "sandbox is closed".)
            ("windows", "mainWindowPresent") => ok_envelope(Value::Bool(true)),
            ("windows", "createHidden") => {
                let partition = payload.get("partition").and_then(Value::as_str).unwrap_or_default();
                tracing::info!(target: "folia-mod", mod_id, partition, "hidden window create requested");
                match self.hidden_windows.lock().unwrap().create(partition) {
                    Ok(id) => ok_envelope(json!({ "id": id })),
                    Err(message) => err_envelope(message),
                }
            }
            ("windows", "evaluateHidden") => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                let code = payload.get("code").and_then(Value::as_str).unwrap_or_default();
                let timeout_ms = payload.get("timeoutMs").and_then(Value::as_u64).unwrap_or(15_000);
                // The call blocks the mod worker for the evaluation like upstream's
                // await does — the sandbox answers in milliseconds for BotGuard-shaped
                // scripts, and the timeout caps a hung page exactly as upstream's race.
                tracing::info!(target: "folia-mod", mod_id, id, code_len = code.len(), "hidden window evaluate requested");
                let outcome = self.hidden_windows.lock().unwrap().evaluate(id, code, std::time::Duration::from_millis(timeout_ms));
                tracing::info!(target: "folia-mod", mod_id, id, ok = outcome.is_ok(), "hidden window evaluate settled");
                match outcome {
                    Ok(result) => ok_envelope(json!({ "resultJson": result })),
                    Err(message) => err_envelope(message),
                }
            }
            ("windows", "navigateHidden") => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                let url = payload.get("url").and_then(Value::as_str).unwrap_or_default();
                tracing::info!(target: "folia-mod", mod_id, id, url, "hidden window navigate requested");
                match self.hidden_windows.lock().unwrap().navigate(id, url) {
                    Ok(()) => ok_envelope(Value::Null),
                    Err(message) => err_envelope(message),
                }
            }
            ("windows", "destroyHidden") => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                self.hidden_windows.lock().unwrap().destroy(id);
                ok_envelope(Value::Null)
            }
            ("windows", "hiddenIsDestroyed") => {
                let id = payload.get("id").and_then(Value::as_u64).unwrap_or(0);
                let gone = self.hidden_windows.lock().unwrap().is_destroyed(id);
                ok_envelope(Value::Bool(gone))
            }
            ("shell", "openExternal") => {
                // Web URLs only, upstream's exact gate; the actual open is best-effort OS shell.
                let url = payload.get("url").and_then(Value::as_str).unwrap_or_default();
                match require_web_url(url) {
                    Ok(url) => {
                        #[cfg(windows)]
                        {
                            let _ = std::process::Command::new("rundll32")
                                .args(["url.dll,FileProtocolHandler", &url])
                                .spawn();
                        }
                        ok_envelope(Value::Null)
                    }
                    Err(message) => err_envelope(message),
                }
            }
            ("cache", "dir") | ("cache", "legacyDir") => {
                let dir = self.user_data.join("cache").join(if action == "legacyDir" { "legacy" } else { "media" });
                let _ = std::fs::create_dir_all(&dir);
                ok_envelope(Value::String(dir.display().to_string()))
            }
            ("cache", "provideEntries") | ("cache", "requestPrune") => ok_envelope(Value::Null),
            ("paths", "userFolder") => {
                let name = payload.get("name").and_then(Value::as_str).unwrap_or_default();
                let base = std::env::var_os("USERPROFILE").map(PathBuf::from);
                let folder = base.and_then(|home| {
                    match name {
                        "music" => Some(home.join("Music")),
                        "downloads" => Some(home.join("Downloads")),
                        "documents" => Some(home.join("Documents")),
                        "pictures" => Some(home.join("Pictures")),
                        "videos" => Some(home.join("Videos")),
                        "desktop" => Some(home.join("Desktop")),
                        _ => None,
                    }
                });
                ok_envelope(folder.map(|path| Value::String(path.display().to_string())).unwrap_or(Value::Null))
            }
            ("native", "path") => err_envelope(format!(
                "native-not-in-mod:{}",
                payload.get("name").and_then(Value::as_str).unwrap_or_default()
            )),
            // Shell-facing without a shell backend wired yet: upstream-shaped null/unavailable.
            ("dialog", _) | ("windows", _) => {
                err_envelope(format!("{service}.{action} is unavailable in this host"))
            }
            _ => err_envelope(format!("{service}.{action} is unavailable in this host")),
        }
    }
}

/// Upstream `app.getPath('videos')/Folia Exports`: the user-facing videos folder, falling back to
/// the profile when the platform folders are unreadable.
fn exports_directory(user_data: &std::path::Path) -> std::path::PathBuf {
    let videos = if cfg!(windows) {
        std::env::var("USERPROFILE").ok().map(|home| std::path::PathBuf::from(home).join("Videos"))
    } else {
        std::env::var("HOME").ok().map(|home| std::path::PathBuf::from(home).join("Videos"))
    };
    match videos {
        Some(dir) if dir.is_dir() => dir.join("Folia Exports"),
        _ => user_data.join("exports"),
    }
}
