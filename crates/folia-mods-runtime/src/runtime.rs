// One isolated QuickJS worker per activated mod. The host-facing handle is a narrow,
// generation-scoped channel; executable JavaScript never crosses the thread boundary.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use folia_mods::Manifest;
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::{Context, Ctx, Exception, Function, Module, Object, Persistent, Promise, Runtime};
use serde_json::{Value, json};

use crate::error::RuntimeError;
use crate::host::{HostCall, RuntimeHost};
use crate::main_entry_host::{MainEntryHost, NullMainEntryHost, main_setup_info, ok_envelope, sha256_hex, random_bytes_pseudo};
use crate::registry::{RuntimeRegistries, SourceRegistration, SourceRuntimeState};

const BOOTSTRAP: &str = include_str!("bootstrap.js");
const NODE_SHIMS: &str = include_str!("node_shims.js");
const MAIN_BOOTSTRAP: &str = include_str!("main_bootstrap.js");
// Extracted shim surfaces (YTM-SANDBOX-AUDIT.md wall-5 ownership split): evaluated after
// node_shims.js in the same context, before the builtin export enumeration. Each installs a
// lazily-read global node_shims's __nodeBuiltin resolves.
const SHIM_STREAM_WEB: &str = include_str!("shims/stream_web.js");
const SHIM_FS: &str = include_str!("shims/fs.js");
const SHIM_MODULE_OS: &str = include_str!("shims/module_os.js");
const MAX_MAIN_BYTES: usize = 4 * 1024 * 1024;
// Upstream mains execute in the Electron main process — ordinary Node memory, effectively
// uncapped at this scale. The shim layer represents binary as JS arrays of numbers (~16 bytes
// per byte in the engine), so a single 2MB base64 transport response transiently costs ~35MB;
// youtubei.js session construction holds the library, the player script, and several such
// responses at once — and its player-script parser structuredClones large AST subtrees while
// analyzing the 2.8MB player, which empirically peaks above 256MB in this engine (at 256MB the
// parse dies mid-run with the engine's null out-of-memory exception; at 512MB the full
// session-build chain completes live). A cap, not an allocation — unused headroom costs nothing.
// The compact-binary representation that would relax this is documented future work in
// YTM-SANDBOX-AUDIT.md.
const DEFAULT_MEMORY_BYTES: usize = 512 * 1024 * 1024;
// youtubei.js parses the ~1MB player script with a recursive-descent parser whose depth
// follows expression nesting in the minified source. V8 upstream survives it because frames
// are small; a QuickJS frame costs several times more, so the Node-equivalent budget is
// proportionally larger. 512KB died at "Maximum call stack size exceeded" mid-parse inside
// Innertube.create; 8MB matches the amplification factor without removing the runaway-
// recursion protection the limit exists for.
const DEFAULT_STACK_BYTES: usize = 8 * 1024 * 1024;
const MAX_CLIENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_MODULE_BYTES: usize = 4 * 1024 * 1024;
// Upstream mains run in real Node where no size cap exists; youtubei.js's bundled vendor file
// outgrows the client module cap, so require(esm) reads get a wider valve (the runtime memory
// limit still caps the compiled engine total).
const MAX_VENDOR_BYTES: usize = 32 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
static NEXT_RUNTIME_GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeLimits {
    pub memory_bytes: usize,
    pub max_stack_bytes: usize,
    pub start_timeout: Duration,
    pub call_timeout: Duration,
}

impl Default for RuntimeLimits {
    fn default() -> Self {
        Self {
            memory_bytes: DEFAULT_MEMORY_BYTES,
            max_stack_bytes: DEFAULT_STACK_BYTES,
            start_timeout: Duration::from_secs(5),
            // Upstream mains execute in the Electron main process with no execution deadline at
            // all; youtubei.js's parser analyzing the 2.8MB player script is one uninterrupted
            // job of pure legitimate work that V8 chews through quickly but this engine needs
            // real seconds for (empirically interrupted at exactly 2.0s mid-parse, surfacing as
            // a null throw). The deadline exists only to catch genuinely runaway JS — 30s is
            // far beyond any upstream-legitimate single job while still finite. The per-job
            // refresh in the pump means this budgets continuous JavaScript, not wall time.
            call_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RuntimeContextKind {
    #[default]
    Main,
    Export,
}

impl RuntimeContextKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Export => "export",
        }
    }
}

#[derive(Clone)]
pub struct RuntimeConfig {
    pub context: RuntimeContextKind,
    pub host: Arc<dyn RuntimeHost>,
    pub registries: RuntimeRegistries,
    pub limits: RuntimeLimits,
    pub host_folium_version: String,
    pub host_folia_version: String,
    /// Manifest source local id -> resolved host id. Normally empty; ownership/takeover resolution fills it.
    pub source_host_ids: BTreeMap<String, String>,
    /// Manifest source local id -> enable/matching state.
    pub source_states: BTreeMap<String, SourceRuntimeState>,
    /// Main-entry host services (`api.*`). Defaults to closed.
    pub main_host: Arc<dyn MainEntryHost>,
    /// Shared client-to-main rpc routing table. When set, a started main entry registers itself here
    /// so the app shell can deliver `folium.rpc.call` from any thread; the registration weakly holds
    /// the worker, so it never keeps a dropped mod alive, and it refuses reentry from the mod runtime
    /// thread itself — the deadlock upstream's process split structurally prevents.
    pub main_rpc_router: Option<Arc<crate::main_entry_host::MainRpcRouter>>,
    /// Legacy store keys this mod's trust row or claims name (sourceApi.cjs `legacy.store`).
    pub legacy_store_keys: Vec<String>,
}

impl RuntimeConfig {
    pub fn new(host: Arc<dyn RuntimeHost>, registries: RuntimeRegistries) -> Self {
        Self {
            context: RuntimeContextKind::Main,
            host,
            registries,
            limits: RuntimeLimits::default(),
            host_folium_version: "2.2".to_owned(),
            host_folia_version: env!("CARGO_PKG_VERSION").to_owned(),
            source_host_ids: BTreeMap::new(),
            source_states: BTreeMap::new(),
            main_host: Arc::new(NullMainEntryHost),
            main_rpc_router: None,
            legacy_store_keys: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationState {
    Active,
    Stopped,
    Failed,
}

#[derive(Debug, Clone)]
pub struct ActivationReport {
    pub mod_id: String,
    pub state: ActivationState,
    pub client_entry: Option<String>,
    pub main_entry: Option<String>,
    /// The original host runs a mod's `main` entry in a privileged main process. This runtime deliberately
    /// does not execute it; the field stays false until a separately designed privileged host exists.
    pub main_executed: bool,
    pub duration_ms: u128,
    pub warnings: Vec<String>,
    pub sources: Vec<SourceRegistration>,
}

enum MainActivation {
    Settled(String),
    Pending(Persistent<Promise<'static>>),
}

#[derive(Debug, Clone, Copy)]
enum MainHookKind {
    PlayersOrphaned,
    MainWindowPresent,
    MainWindowGone,
}

enum RuntimeCommand {
    InvokeSource {
        token: String,
        capability: String,
        member: String,
        args: Value,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    InvokeCommand {
        token: String,
        values: Value,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    SettingsChanged {
        token: String,
        values: Value,
        reply: mpsc::SyncSender<Result<bool, RuntimeError>>,
    },
    SecretChanged {
        key: String,
        reply: mpsc::SyncSender<Result<bool, RuntimeError>>,
    },
    Emit {
        name: String,
        event: Value,
        reply: mpsc::SyncSender<Result<Vec<String>, RuntimeError>>,
    },
    EmitRpc {
        name: String,
        payload: Value,
        reply: mpsc::SyncSender<Result<Vec<String>, RuntimeError>>,
    },
    InvokeHook {
        token: String,
        event: Value,
        await_handler: bool,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    InvokeMainRpc {
        name: String,
        args: Value,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    InvokeMediaServe {
        name: String,
        request: Value,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    PullMediaStream {
        stream_id: u64,
        max_bytes: usize,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    CancelMediaStream {
        stream_id: u64,
        reply: mpsc::SyncSender<Result<Value, RuntimeError>>,
    },
    MainSettleHooks {
        quit: bool,
        reply: mpsc::SyncSender<Result<bool, RuntimeError>>,
    },
    MainHookEvent {
        kind: MainHookKind,
        reply: mpsc::SyncSender<Result<bool, RuntimeError>>,
    },
    Tick {
        now_ms: f64,
        reply: mpsc::SyncSender<Result<Vec<String>, RuntimeError>>,
    },
    Stop {
        reply: mpsc::SyncSender<Result<Vec<String>, RuntimeError>>,
    },
}

struct Worker {
    sender: mpsc::SyncSender<RuntimeCommand>,
    stopped: Arc<AtomicBool>,
    /// The runtime thread's id, set first thing after spawn: the rpc deadlock guard compares against it.
    thread_id: Arc<std::sync::OnceLock<std::thread::ThreadId>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

/// Cloneable handle to one mod activation. Dropping the last handle interrupts and releases its worker.
#[derive(Clone)]
pub struct ModRuntime {
    worker: Arc<Worker>,
    mod_id: String,
    registries: RuntimeRegistries,
    call_timeout: Duration,
    generation: u64,
    active: Arc<AtomicBool>,
    main_rpc_router: Option<Arc<crate::main_entry_host::MainRpcRouter>>,
}

impl ModRuntime {
    /// Starts and activates a mod. The client entry is read from `root` and evaluated as an ES module;
    /// relative imports are confined to that directory.
    pub fn start(manifest: Manifest, root: PathBuf, config: RuntimeConfig) -> Result<(Self, ActivationReport), RuntimeError> {
        // Upstream clientLoader: the start state is 'starting' from the activation's first moment
        // and settles as started(ms) or failed. Rune activates synchronously inside the start
        // timeout, so the late flag of upstream's queue-racing start never applies (cost.rs).
        let cost = config.registries.cost();
        cost.begin_start(&manifest.id);
        let started = Instant::now();
        let outcome = Self::start_inner(manifest.clone(), root, config);
        cost.finish_start(&manifest.id, started.elapsed().as_secs_f64() * 1000.0, outcome.is_err());
        if let Err(error) = &outcome {
            cost.report_issue(&manifest.id, "client activate", &error.to_string(), Some("start"));
        }
        outcome
    }

    fn start_inner(manifest: Manifest, root: PathBuf, config: RuntimeConfig) -> Result<(Self, ActivationReport), RuntimeError> {
        let started = Instant::now();
        let client_entry = manifest.client.clone().ok_or(RuntimeError::NoClientEntry)?;
        let client_path = safe_join(&root, &client_entry).ok_or_else(|| RuntimeError::Protocol(format!("client entry escapes the mod root: {client_entry}")))?;
        let client = std::fs::read_to_string(&client_path).map_err(|error| RuntimeError::Io {
            path: client_path.display().to_string(),
            message: error.to_string(),
        })?;
        if client.len() > MAX_CLIENT_BYTES {
            return Err(RuntimeError::Protocol("client.mjs exceeds the 4 MiB runtime limit".to_owned()));
        }

        let (sender, receiver) = mpsc::sync_channel(32);
        let (initialized, ready) = mpsc::sync_channel(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(true));
        let thread_id = Arc::new(std::sync::OnceLock::new());
        let worker = Arc::new(Worker { sender, stopped: stopped.clone(), thread_id: thread_id.clone() });
        let thread_manifest = manifest.clone();
        let thread_config = config.clone();
        let thread_stopped = stopped.clone();
        let thread_active = active.clone();
        let mod_id = manifest.id.clone();
        let generation = NEXT_RUNTIME_GENERATION.fetch_add(1, Ordering::Relaxed);
        let handle: Result<JoinHandle<()>, RuntimeError> = std::thread::Builder::new()
            .name(format!("folium-{mod_id}"))
            .spawn(move || {
                let thread_cost = thread_config.registries.cost();
                let cost_mod_id = thread_manifest.id.clone();
                let _ = thread_id.set(std::thread::current().id());
                let mut engine = match Engine::new(thread_manifest, root, client, generation, thread_config, thread_stopped.clone()) {
                    Ok(engine) => engine,
                    Err(error) => {
                        let _ = initialized.send(Err(error));
                        return;
                    }
                };
                match engine.initialize() {
                    Ok(sources) => {
                        let outcome = engine.main_outcome.clone();
                        if initialized.send(Ok((sources, outcome, engine.activation_warnings.clone()))).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        engine.cleanup_after_failed_start();
                        let _ = initialized.send(Err(error));
                        return;
                    }
                }
                while !engine.stopped.load(Ordering::Relaxed) {
                    match receiver.recv_timeout(Duration::from_millis(25)) {
                        Ok(command) => {
                            engine.set_deadline(engine.limits.call_timeout);
                            // Upstream guard.ts/guard.cjs: every call into the mod's code is timed
                            // with two clock reads around its synchronous part, counted per mod;
                            // the kind decides which counters it lands in.
                            let cost_kind = match &command {
                                RuntimeCommand::SettingsChanged { .. }
                                | RuntimeCommand::SecretChanged { .. }
                                | RuntimeCommand::Emit { .. }
                                | RuntimeCommand::EmitRpc { .. }
                                | RuntimeCommand::Tick { .. } => crate::cost::CallKind::Listener,
                                RuntimeCommand::InvokeMainRpc { .. }
                                | RuntimeCommand::InvokeMediaServe { .. }
                                | RuntimeCommand::PullMediaStream { .. }
                                | RuntimeCommand::CancelMediaStream { .. }
                                | RuntimeCommand::MainSettleHooks { .. }
                                | RuntimeCommand::MainHookEvent { .. } => crate::cost::CallKind::Main,
                                _ => crate::cost::CallKind::Plain,
                            };
                            let cost_place = match &command {
                                RuntimeCommand::InvokeSource { capability, member, .. } => format!("source {capability}.{member}"),
                                RuntimeCommand::InvokeCommand { .. } => "command".to_owned(),
                                RuntimeCommand::SettingsChanged { .. } => "settings changed".to_owned(),
                                RuntimeCommand::SecretChanged { .. } => "secret changed".to_owned(),
                                RuntimeCommand::Emit { name, .. } => format!("event {name}"),
                                RuntimeCommand::EmitRpc { name, .. } => format!("rpc event {name}"),
                                RuntimeCommand::InvokeHook { .. } => "hook".to_owned(),
                                RuntimeCommand::InvokeMainRpc { name, .. } => format!("main rpc {name}"),
                                RuntimeCommand::InvokeMediaServe { name, .. } => format!("media serve {name}"),
                                RuntimeCommand::PullMediaStream { .. } | RuntimeCommand::CancelMediaStream { .. } => "media stream".to_owned(),
                                RuntimeCommand::MainSettleHooks { .. } => "before unload".to_owned(),
                                RuntimeCommand::MainHookEvent { .. } => "main window event".to_owned(),
                                RuntimeCommand::Tick { .. } => "timers".to_owned(),
                                RuntimeCommand::Stop { .. } => "dispose".to_owned(),
                            };
                            let cost_origin = Instant::now();
                            let mut mod_fault: Option<String> = None;
                            let mut mod_faults: Vec<String> = Vec::new();
                            let fatal = match command {
                                RuntimeCommand::InvokeSource { token, capability, member, args, reply } => {
                                    let result = engine.invoke_source(&token, &capability, &member, &args);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::InvokeCommand { token, values, reply } => {
                                    let result = engine.invoke_command(&token, &values);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::SettingsChanged { token, values, reply } => {
                                    let result = engine.settings_changed(&token, &values);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::SecretChanged { key, reply } => {
                                    let result = engine.secret_changed(&key);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::Emit { name, event, reply } => {
                                    let result = engine.emit(&name, &event);
                                    if let Ok(errors) = &result {
                                        for fault in errors {
                                            mod_faults.push(fault.clone());
                                        }
                                    }
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::EmitRpc { name, payload, reply } => {
                                    let result = engine.emit_rpc(&name, &payload);
                                    if let Ok(errors) = &result {
                                        for fault in errors {
                                            mod_faults.push(fault.clone());
                                        }
                                    }
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::InvokeHook { token, event, await_handler, reply } => {
                                    let result = engine.invoke_hook(&token, &event, await_handler);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::InvokeMainRpc { name, args, reply } => {
                                    let result = engine.invoke_main_rpc_inner(&name, &args);
                                    if let Err(error) = &result {
                                        // A pump failure here abandons every in-flight chain in the mod
                                        // (the youtubei.js session build runs jobs parallel to the rpc's
                                        // own), so the error must be visible — the mod itself cannot log it.
                                        tracing::warn!(target: "folia-mod", %name, "main rpc invocation failed: {error}");
                                    }
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::InvokeMediaServe { name, request, reply } => {
                                    let result = engine.invoke_media_serve_inner(&name, &request);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::PullMediaStream { stream_id, max_bytes, reply } => {
                                    let result = engine.pull_media_stream_inner(stream_id, max_bytes);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::CancelMediaStream { stream_id, reply } => {
                                    let result = engine.cancel_media_stream_inner(stream_id);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::MainSettleHooks { quit, reply } => {
                                    let result = engine.settle_main_hooks(quit);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::MainHookEvent { kind, reply } => {
                                    let result = engine.main_hook_event(kind);
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    false
                                }
                                RuntimeCommand::Tick { now_ms, reply } => {
                                    let result = engine.tick(now_ms);
                                    let fatal = matches!(result, Err(RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }));
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    fatal
                                }
                                RuntimeCommand::Stop { reply } => {
                                    let result = engine.stop_activation();
                                    if let Err(error) = &result {
                                    if matches!(error, RuntimeError::Script { .. } | RuntimeError::Timeout { .. } | RuntimeError::Memory { .. }) {
                                        mod_fault = Some(error.to_string());
                                    }
                                }
                                let _ = reply.send(result);
                                    true
                                }
                            };
                            // The gate's count: elapsed synchronous time under the mod, failures
                            // (a throw, a rejection surfacing as a script error, a timeout) also on
                            // the failure record under the call's place.
                            let elapsed_ms = cost_origin.elapsed().as_secs_f64() * 1000.0;
                            let cost = thread_cost.clone();
                            // Upstream counts every failed call: one throw of a scalar call, or each
                            // listener that threw inside one emit (gateFoliumCallback counts per listener).
                            let failure_count = mod_faults.len() + usize::from(mod_fault.is_some());
                            cost.record_call(&cost_mod_id, cost_kind, elapsed_ms, mod_fault.is_some() || !mod_faults.is_empty());
                            if failure_count > 1 {
                                // Additional failed listeners of the same emit count as additional calls,
                                // exactly as upstream gates each listener invocation separately.
                                for _ in 1..failure_count {
                                    cost.record_call(&cost_mod_id, cost_kind, 0.0, true);
                                }
                            }
                            if let Some(fault) = mod_fault {
                                cost.report_issue(&cost_mod_id, &cost_place, &fault, None);
                            }
                            for fault in &mod_faults {
                                cost.report_issue(&cost_mod_id, &cost_place, fault, Some("listener"));
                            }
                            if fatal {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            engine.set_deadline(Duration::from_millis(100));
                            if engine.idle().is_err() {
                                break;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                thread_active.store(false, Ordering::Relaxed);
                engine.finish_thread();
            })
            .map_err(|error| RuntimeError::Protocol(format!("could not spawn mod runtime thread: {error}")));

        let _thread = handle?;
        let (sources, main_outcome, activation_warnings) = ready
            .recv_timeout(config.limits.start_timeout + Duration::from_secs(1))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => RuntimeError::Timeout { phase: "activation" },
                mpsc::RecvTimeoutError::Disconnected => RuntimeError::Stopped,
            })??;
        let mut warnings = activation_warnings;
        if let Some(warning) = main_outcome.warning() {
            warnings.push(warning);
        }
        let main_executed = matches!(main_outcome, MainOutcome::Activated);
        // Client-to-main rpc routing: the registration weakly holds the worker — a dropped mod
        // unregisters itself by absence (upgrade fails, upstream's `rpc-not-found` results), never by
        // leaking the runtime. Reentry from the runtime thread itself is refused rather than deadlocking,
        // the guarantee upstream's main/renderer process split gives structurally.
        if main_executed && let Some(router) = &config.main_rpc_router {
            let weak = Arc::downgrade(&worker);
            let thread_id = worker.thread_id.clone();
            let timeout = config.limits.call_timeout;
            let _ = timeout;
            router.register(
                &mod_id,
                Arc::new(move |name: String, args: Vec<Value>| {
                    let Some(worker) = weak.upgrade() else {
                        return Err("rpc-not-found".to_owned());
                    };
                    if worker.thread_id.get() == Some(&std::thread::current().id()) {
                        return Err("rpc-reentrant-on-runtime-thread".to_owned());
                    }
                    let (tx, rx) = mpsc::sync_channel(1);
                    if worker.sender.send(RuntimeCommand::InvokeMainRpc { name, args: Value::Array(args), reply: tx }).is_err() {
                        return Err("rpc-not-found".to_owned());
                    }
                    match rx.recv_timeout(Duration::from_secs(30)) {
                        Ok(Ok(value)) => Ok(value),
                        Ok(Err(error)) => {
                            // The engine wraps script failures with its phase prefix; upstream's rpc
                            // contract error is the bare tag the mod bridge raised.
                            let text = error.to_string();
                            let bare = text.strip_prefix("JavaScript error in main-rpc: ").unwrap_or(&text);
                            Err(bare.to_owned())
                        }
                        Err(_) => Err("rpc-timeout".to_owned()),
                    }
                }),
            );
        }
        let runtime = Self {
            worker,
            mod_id: mod_id.clone(),
            registries: config.registries.clone(),
            call_timeout: config.limits.call_timeout,
            generation,
            active,
            main_rpc_router: config.main_rpc_router.clone(),
        };
        let report = ActivationReport {
            mod_id,
            state: ActivationState::Active,
            client_entry: Some(client_entry),
            main_entry: manifest.main.clone(),
            main_executed,
            duration_ms: started.elapsed().as_millis(),
            warnings,
            sources,
        };
        Ok((runtime, report))
    }

    pub fn mod_id(&self) -> &str {
        &self.mod_id
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The current registration behind a source token. `handle.changed()` replaces the declarative half in
    /// the shared registry, so provider bridges must read through this rather than their startup copy.
    pub fn source_registration(&self, token: &str) -> Option<SourceRegistration> {
        self.registries.source_by_token(&self.mod_id, token)
    }

    /// The current registration occupying one host id, when it belongs to this runtime.
    pub fn source_registration_by_host_id(&self, host_id: &str) -> Option<SourceRegistration> {
        self.registries.source_by_host_id(host_id).filter(|source| source.mod_id == self.mod_id)
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed) && !self.worker.stopped.load(Ordering::Relaxed)
    }

    fn send<T>(
        &self,
        make: impl FnOnce(mpsc::SyncSender<Result<T, RuntimeError>>) -> RuntimeCommand,
    ) -> Result<T, RuntimeError> {
        if !self.is_active() {
            return Err(RuntimeError::Stopped);
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        self.worker.sender.try_send(make(sender)).map_err(|error| match error {
            mpsc::TrySendError::Full(_) => RuntimeError::Protocol("mod runtime command queue is full".to_owned()),
            mpsc::TrySendError::Disconnected(_) => RuntimeError::Stopped,
        })?;
        receiver
            .recv_timeout(self.call_timeout + Duration::from_millis(500))
            .map_err(|_| RuntimeError::Timeout { phase: "call" })?
    }

    /// Calls one function member of a registered source capability. Values cross the boundary as JSON.
    pub fn invoke_source(
        &self,
        source: &SourceRegistration,
        capability: &str,
        member: &str,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if source.mod_id != self.mod_id {
            return Err(RuntimeError::UnknownSource(source.host_id.clone()));
        }
        if capability != "$source"
            && !source
                .capabilities
                .get(capability)
                .is_some_and(|members| members.iter().any(|name| name == member))
        {
            return Err(RuntimeError::UnsupportedCapability { capability: capability.to_owned(), member: member.to_owned() });
        }
        self.send(|reply| RuntimeCommand::InvokeSource {
            token: source.token.clone(),
            capability: capability.to_owned(),
            member: member.to_owned(),
            args: Value::Array(args),
            reply,
        })
    }

    /// Invokes a command registration by registry token. Public callers normally resolve the token through
    /// `RuntimeRegistries::entry("commands", id)`.
    pub fn invoke_command_token(&self, token: &str, values: Value) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::InvokeCommand { token: token.to_owned(), values, reply })
    }

    /// Publishes host-edited settings values into one live settings-section registration.
    pub fn notify_settings_token(&self, token: &str, values: Value) -> Result<bool, RuntimeError> {
        self.send(|reply| RuntimeCommand::SettingsChanged { token: token.to_owned(), values, reply })
    }

    /// Publishes a host-side secret write into one live mod runtime. The key
    /// travels alone, exactly as upstream's secret-changed notice does.
    pub fn notify_secret_changed(&self, key: &str) -> Result<bool, RuntimeError> {
        self.send(|reply| RuntimeCommand::SecretChanged { key: key.to_owned(), reply })
    }

    pub fn emit(&self, name: &str, event: Value) -> Result<Vec<String>, RuntimeError> {
        self.send(|reply| RuntimeCommand::Emit { name: name.to_owned(), event, reply })
    }

    /// Delivers one JSON-RPC message payload to this activation's `folium.rpc.on` listeners.
    pub fn emit_rpc(&self, name: &str, payload: Value) -> Result<Vec<String>, RuntimeError> {
        self.send(|reply| RuntimeCommand::EmitRpc { name: name.to_owned(), payload, reply })
    }

    /// Invokes one hook registration and returns the sanitized mutated event report.
    /// `await_handler` distinguishes upstream's asynchronous beforePlay chain from the
    /// synchronous lyrics transform, whose promise-returning handlers are not awaited.
    pub fn invoke_hook_token(&self, token: &str, event: Value, await_handler: bool) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::InvokeHook { token: token.to_owned(), event, await_handler, reply })
    }

    /// Calls one `api.rpc.handle` registration of this mod's main entry. Values cross as JSON, upstream's
    /// client ↔ main channel shape. `rpc-not-found` when no main entry or no handler of that name.
    pub fn invoke_main_rpc(&self, name: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::InvokeMainRpc { name: name.to_owned(), args: Value::Array(args), reply })
    }

    /// Asks the main entry's `api.media.serve` handler of `name` for one read; the request carries
    /// upstream's { query, range, headers } shape. The answer is upstream's shaped response JSON.
    pub fn serve_media(&self, name: &str, request: Value) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::InvokeMediaServe { name: name.to_owned(), request, reply })
    }

    /// Pulls at most `max_bytes` from one streaming media response. `pending` means the mod has
    /// neither bytes nor EOF yet; callers retry from outside the runtime so other media readers
    /// and rpc work are never head-of-line blocked behind a stalled track.
    pub fn pull_media_stream(&self, stream_id: u64, max_bytes: usize) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::PullMediaStream { stream_id, max_bytes, reply })
    }

    /// Cancels one streaming media response, upstream's reader.cancel shape when the HTTP consumer
    /// goes away before EOF.
    pub fn cancel_media_stream(&self, stream_id: u64) -> Result<Value, RuntimeError> {
        self.send(|reply| RuntimeCommand::CancelMediaStream { stream_id, reply })
    }

    /// Settles the main entry's onBeforeUnload (or onBeforeQuit) handlers; false when they did not
    /// settle within upstream's 3 seconds (nodeEntry.cjs settleWithin).
    pub fn settle_main_before_unload(&self, quit: bool) -> Result<bool, RuntimeError> {
        self.send(|reply| RuntimeCommand::MainSettleHooks { quit, reply })
    }

    pub fn notify_players_orphaned(&self) -> Result<bool, RuntimeError> {
        self.send(|reply| RuntimeCommand::MainHookEvent { kind: MainHookKind::PlayersOrphaned, reply })
    }

    pub fn notify_main_window_changed(&self, present: bool) -> Result<bool, RuntimeError> {
        self.send(|reply| RuntimeCommand::MainHookEvent {
            kind: if present { MainHookKind::MainWindowPresent } else { MainHookKind::MainWindowGone },
            reply,
        })
    }

    pub fn tick(&self, now_ms: f64) -> Result<Vec<String>, RuntimeError> {
        self.send(|reply| RuntimeCommand::Tick { now_ms, reply })
    }

    /// Runs the mod disposer and scoped teardown, newest-first, then unregisters every live registration.
    pub fn stop(&self) -> Result<Vec<String>, RuntimeError> {
        if !self.is_active() {
            return Ok(Vec::new());
        }
        let result = self.send(|reply| RuntimeCommand::Stop { reply });
        self.active.store(false, Ordering::Relaxed);
        if let Some(router) = &self.main_rpc_router {
            router.unregister(&self.mod_id);
        }
        result
    }
}

impl Drop for ModRuntime {
    fn drop(&mut self) {
        // The worker itself owns the strong stopped flag. Only stop eagerly when this is the last runtime handle:
        // Arc's count includes the one being dropped, so two means no other clone remains outside the worker handle.
        if Arc::strong_count(&self.worker) == 1 && self.is_active() {
            let _ = self.stop();
        }
    }
}

/// Node builtins the main-entry shims implement (node_shims.js `__nodeBuiltin`). require(esm)'d vendor
/// bundles import them as externals; client bundles never contain them (upstream's build policy forbids
/// it), so resolving them here is a runtime widening only a hand-crafted client could reach — recorded
/// in the divergence notes of YTM-SANDBOX-AUDIT.md.
const SHIMMED_BUILTINS: [&str; 12] = ["crypto", "buffer", "http", "https", "stream", "url", "path", "os", "module", "fs/promises", "stream/web", "async_hooks"];

fn shimmed_builtin(spec: &str) -> Option<String> {
    let bare = spec.strip_prefix("node:").unwrap_or(spec);
    if bare.contains('/') && !matches!(bare, "stream/web" | "fs/promises") {
        return None;
    }
    SHIMMED_BUILTINS.contains(&bare).then(|| bare.to_owned())
}

/// The export-name table of each builtin shim, enumerated from the live objects after node_shims.js
/// installs them. ESM named exports are static in the source text, so the shim modules the loader
/// generates need these names up front.
type BuiltinKeys = Arc<Mutex<BTreeMap<String, Vec<String>>>>;

struct ModResolver;

impl Resolver for ModResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if let Some(bare) = shimmed_builtin(name) {
            return Ok(format!("#node:{bare}"));
        }
        if name.starts_with("node:") || name.starts_with("electron") || (!name.starts_with('.') && !name.starts_with('/')) {
            return Err(rquickjs::Error::new_loading_message(name, "bare and privileged imports are unavailable to Folium clients"));
        }
        let joined = if name.starts_with('/') {
            name.to_owned()
        } else {
            let base_dir = base.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
            format!("{base_dir}/{name}")
        };
        let mut parts = Vec::new();
        for part in joined.split(['/', '\\']) {
            match part {
                "" | "." => {}
                ".." => return Err(rquickjs::Error::new_loading_message(name, "module path escapes the mod directory")),
                _ if part.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')) => parts.push(part),
                _ => return Err(rquickjs::Error::new_loading_message(name, "unsupported module path character")),
            }
        }
        Ok(format!("/{}", parts.join("/")))
    }
}

struct ModLoader {
    root: PathBuf,
    builtin_keys: BuiltinKeys,
}

impl Loader for ModLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, rquickjs::module::Declared>> {
        if let Some(bare) = name.strip_prefix("#node:") {
            let keys = self.builtin_keys.lock().map(|table| table.get(bare).cloned().unwrap_or_default()).unwrap_or_default();
            let mut shim = format!("const __b = globalThis.__nodeBuiltin({}) || {{}};
export default __b;
", serde_json::to_string(bare).unwrap());
            for key in keys {
                let valid = !key.is_empty()
                    && key.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
                    && !key.chars().next().is_some_and(|ch| ch.is_ascii_digit());
                if valid && key != "default" {
                    shim.push_str(&format!("export const {key} = __b[{}];
", serde_json::to_string(&key).unwrap()));
                }
            }
            return Module::declare(ctx.clone(), name, shim);
        }
        let relative = name.trim_start_matches('/');
        let path = safe_join(&self.root, relative)
            .ok_or_else(|| rquickjs::Error::new_loading_message(name, "module path escapes the mod directory"))?;
        let canonical_root = self.root.canonicalize().unwrap_or_else(|_| self.root.clone());
        let canonical = path.canonicalize().map_err(|_| rquickjs::Error::new_loading(name))?;
        if !canonical.starts_with(&canonical_root) {
            return Err(rquickjs::Error::new_loading_message(name, "module symlink escapes the mod directory"));
        }
        let source = std::fs::read_to_string(&canonical).map_err(|_| rquickjs::Error::new_loading(name))?;
        if source.len() > MAX_MODULE_BYTES {
            return Err(rquickjs::Error::new_loading_message(name, "module exceeds the 4 MiB runtime limit"));
        }
        Module::declare(ctx.clone(), name, source)
    }
}

fn safe_join(root: &Path, relative: &str) -> Option<PathBuf> {
    let path = Path::new(relative);
    if path.is_absolute() {
        return None;
    }
    let mut out = root.to_path_buf();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

struct Engine {
    context: Context,
    main_context: Option<Context>,
    runtime: Runtime,
    root: PathBuf,
    manifest: Manifest,
    client: String,
    generation: u64,
    host: Arc<dyn RuntimeHost>,
    registries: RuntimeRegistries,
    config: RuntimeConfig,
    origin: Instant,
    deadline: Arc<AtomicU64>,
    stopped: Arc<AtomicBool>,
    limits: RuntimeLimits,
    locale_resources: BTreeMap<String, Value>,
    main_outcome: MainOutcome,
    builtin_keys: BuiltinKeys,
    /// Folium 2.0 S3: this running copy loses the client-side source exemptions when activation
    /// ends without registering any of its declared, non-disabled sources.
    source_exemptions_revoked: Arc<AtomicBool>,
    activation_warnings: Vec<String>,
    /// Client `folium.rpc.call`s enqueued mid-job by the runtime thread itself, drained by the
    /// pump: upstream's process boundary means a client rpc NEVER executes inline in the caller's
    /// own turn, so the port reproduces it as deferral rather than refusing (the old
    /// rpc-reentrant-on-runtime-thread) or deadlocking. Entries are (id, name, args-json).
    deferred_rpc: Arc<Mutex<VecDeque<(u64, String, String)>>>,
}

/// Where the main entry stands after activation, surfaced in the activation report.
#[derive(Debug, Clone)]
enum MainOutcome {
    None,
    Activated,
    Failed(String),
}

impl MainOutcome {
    fn warning(&self) -> Option<String> {
        match self {
            MainOutcome::None => None,
            MainOutcome::Activated => None,
            MainOutcome::Failed(message) => Some(format!("main entry failed: {message}")),
        }
    }
}

impl Engine {
    fn new(
        manifest: Manifest,
        root: PathBuf,
        client: String,
        generation: u64,
        config: RuntimeConfig,
        stopped: Arc<AtomicBool>,
    ) -> Result<Self, RuntimeError> {
        let locale_resources = load_mod_locale_resources(&manifest, &root);
        let runtime = Runtime::new().map_err(|_| RuntimeError::Engine)?;
        runtime.set_memory_limit(config.limits.memory_bytes);
        runtime.set_max_stack_size(config.limits.max_stack_bytes);
        let builtin_keys: BuiltinKeys = Arc::new(Mutex::new(BTreeMap::new()));
        runtime.set_loader(ModResolver, ModLoader { root: root.clone(), builtin_keys: builtin_keys.clone() });
        let origin = Instant::now();
        let deadline = Arc::new(AtomicU64::new(config.limits.start_timeout.as_millis() as u64));
        let interrupt_deadline = deadline.clone();
        let interrupt_stopped = stopped.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            interrupt_stopped.load(Ordering::Relaxed) || origin.elapsed().as_millis() as u64 >= interrupt_deadline.load(Ordering::Relaxed)
        })));
        let context = Context::full(&runtime).map_err(|_| RuntimeError::Engine)?;
        let engine = Self {
            builtin_keys,
            context,
            main_context: None,
            runtime,
            root,
            manifest,
            client: client.clone(),
            generation,
            host: config.host.clone(),
            registries: config.registries.clone(),
            limits: config.limits,
            config,
            origin,
            deadline,
            stopped,
            locale_resources,
            main_outcome: MainOutcome::None,
            source_exemptions_revoked: Arc::new(AtomicBool::new(false)),
            activation_warnings: Vec::new(),
            deferred_rpc: Arc::new(Mutex::new(VecDeque::new())),
        };
        engine.install(&client)?;
        Ok(engine)
    }

    fn install(&self, client: &str) -> Result<(), RuntimeError> {
        self.context.with(|ctx| {
            self.install_native(&ctx).map_err(|error| js_error(&ctx, error, "install"))?;
            ctx.eval::<(), _>(BOOTSTRAP).map_err(|error| js_error(&ctx, error, "install"))?;
            let info = self.mod_info();
            let setup: Function = ctx.globals().get("__foliumSetup").map_err(|error| js_error(&ctx, error, "install"))?;
            setup.call::<_, bool>((info.to_string(),)).map_err(|error| js_error(&ctx, error, "install"))?;
            // Compile the client now so a syntax error is an activation error; evaluation happens in initialize.
            if client.trim().is_empty() {
                return Err(RuntimeError::script("activation", "client.mjs is empty"));
            }
            Ok::<_, RuntimeError>(())
        })
    }

    fn install_native(&self, ctx: &Ctx<'_>) -> rquickjs::Result<()> {
        let host = self.host.clone();
        let manifest = self.manifest.clone();
        let locale_resources = self.locale_resources.clone();
        let invoke_deadline = self.deadline.clone();
        let invoke_origin = self.origin;
        let source_exemptions_revoked = self.source_exemptions_revoked.clone();
        let invoke = Function::new(ctx.clone(), move |service: String, action: String, payload: String| -> String {
            // The deadline guards against runaway JavaScript; time the thread spends blocked inside a
            // host effect (network roundtrips, webview evaluations — seconds for BotGuard-shaped chains)
            // is not JavaScript execution, so every host invocation pushes the deadline out by its own
            // duration. Without this a legitimate multi-roundtrip chain dies mid-flight, silently, at
            // the first job boundary after the budget is spent.
            let host_started = invoke_origin.elapsed();
            let guard = DeadlineCredit {
                deadline: &invoke_deadline,
                origin: invoke_origin,
                started: host_started,
            };
            let _guard = &guard;
            if service == "i18n" && action == "text" {
                let payload = serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null);
                let key = payload.get("key").and_then(Value::as_str).unwrap_or("");
                let params = payload.get("params").and_then(Value::as_object);
                let text = translate_mod_text(&locale_resources, &host.language_code(), key, params);
                return json!({"value": text}).to_string();
            }
            let source_exempt = manifest.is_source_mod() && !source_exemptions_revoked.load(Ordering::Relaxed);
            host_invoke_envelope(host.as_ref(), &manifest, source_exempt, &service, &action, &payload)
        })?;
        ctx.globals().set("__foliumInvoke", invoke)?;

        // Client rpc deferral: the bootstrap's rpc.call enqueues here mid-job and the pump drains
        // the queue as a later turn — see the deferred_rpc field for why inline execution is wrong.
        let deferred = self.deferred_rpc.clone();
        let rpc_defer = Function::new(ctx.clone(), move |id: f64, name: String, args: String| {
            deferred.lock().unwrap_or_else(|error| error.into_inner()).push_back((id as u64, name, args));
        })?;
        ctx.globals().set("__foliumRpcDefer", rpc_defer)?;

        let registries = self.registries.clone();
        let manifest = self.manifest.clone();
        let generation = self.generation;
        let register = Function::new(ctx.clone(), move |kind: String, token: String, definition: String, executable: String| -> String {
            let definition = serde_json::from_str::<Value>(&definition).unwrap_or(Value::Null);
            let executable = serde_json::from_str::<Value>(&executable).unwrap_or(Value::Null);
            match registries.register(&kind, &manifest, &token, generation, definition, Some(&executable)) {
                Ok(entry) => json!({"id":entry.id,"definition":entry.definition}).to_string(),
                Err(error) => registration_error_envelope(error),
            }
        })?;
        ctx.globals().set("__foliumRegister", register)?;

        let registries = self.registries.clone();
        let mod_id = self.manifest.id.clone();
        let unregister = Function::new(ctx.clone(), move |_kind: String, token: String| -> bool {
            registries.unregister(&mod_id, &token)
        })?;
        ctx.globals().set("__foliumUnregister", unregister)?;

        let registries = self.registries.clone();
        let manifest = self.manifest.clone();
        let host_ids = self.config.source_host_ids.clone();
        let states = self.config.source_states.clone();
        let generation = self.generation;
        let register_source = Function::new(ctx.clone(), move |token: String, definition: String| -> String {
            let mut definition = serde_json::from_str::<Value>(&definition).unwrap_or(Value::Null);
            let capabilities_value = definition.get("capabilities").cloned().unwrap_or_else(|| json!({}));
            let mut capabilities: BTreeMap<String, Vec<String>> = BTreeMap::new();
            if let Value::Object(map) = capabilities_value {
                for (key, members) in map {
                    let members = members
                        .as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>())
                        .unwrap_or_default();
                    capabilities.insert(key, members);
                }
            }
            // The declarative copy must not pretend to contain executable member arrays.
            if let Value::Object(object) = &mut definition {
                object.insert("capabilities".to_owned(), json!(capabilities));
            }
            match registries.register_source(&manifest, &token, generation, definition, capabilities, &host_ids, &states) {
                Ok(source) => {
                    if source.state == SourceRuntimeState::Disabled {
                        json!({"id":source.host_id,"inert":true}).to_string()
                    } else {
                        json!({"id":source.host_id}).to_string()
                    }
                }
                Err(error) => registration_error_envelope(error),
            }
        })?;
        ctx.globals().set("__foliumRegisterSource", register_source)?;

        let registries = self.registries.clone();
        let mod_id = self.manifest.id.clone();
        let change_source = Function::new(ctx.clone(), move |token: String, definition: String| -> bool {
            let mut definition = serde_json::from_str::<Value>(&definition).unwrap_or(Value::Null);
            let capabilities_value = definition.get("capabilities").cloned().unwrap_or_else(|| json!({}));
            let mut capabilities: BTreeMap<String, Vec<String>> = BTreeMap::new();
            if let Value::Object(map) = capabilities_value {
                for (key, members) in map {
                    let members = members
                        .as_array()
                        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>())
                        .unwrap_or_default();
                    capabilities.insert(key, members);
                }
            }
            if let Value::Object(object) = &mut definition {
                object.insert("capabilities".to_owned(), json!(capabilities.clone()));
            }
            registries.change_source(&mod_id, &token, definition, capabilities)
        })?;
        ctx.globals().set("__foliumChangeSource", change_source)?;

        let registries = self.registries.clone();
        let mod_id = self.manifest.id.clone();
        let unregister_source = Function::new(ctx.clone(), move |token: String| -> bool {
            registries.unregister_source(&mod_id, &token)
        })?;
        ctx.globals().set("__foliumUnregisterSource", unregister_source)?;

        let host = self.host.clone();
        let registries_for_events = self.registries.clone();
        let generation_for_events = self.generation;
        let mod_id = self.manifest.id.clone();
        let events = Function::new(ctx.clone(), move |op: String, name: String, token: Option<String>, priority: Option<String>| -> bool {
            if !matches!(op.as_str(), "subscribe" | "unsubscribe") || name.is_empty() {
                return false;
            }
            // Event subscription is advisory for the host-side publisher; local listener ownership and
            // experimental-hook gating have already been enforced in the bootstrap. The registry row is
            // the host's authoritative global ordering table for hooks.
            if let Some(token) = token.as_deref() {
                if op == "subscribe" {
                    registries_for_events.register_event(&mod_id, generation_for_events, &name, token, priority.as_deref().unwrap_or("normal"));
                } else {
                    registries_for_events.unregister_event(&mod_id, token);
                }
            }
            let _ = host.invoke(HostCall {
                mod_id: mod_id.clone(),
                service: "events".to_owned(),
                action: op,
                payload: json!({ "event": name, "token": token, "priority": priority }),
            });
            true
        })?;
        ctx.globals().set("__foliumEvent", events)?;

        let mod_id = self.manifest.id.clone();
        let log = Function::new(ctx.clone(), move |level: String, message: String| {
            match level.as_str() {
                "debug" => tracing::debug!(mod_id, "{message}"),
                "warn" => tracing::warn!(mod_id, "{message}"),
                "error" => tracing::error!(mod_id, "{message}"),
                _ => tracing::info!(mod_id, "{message}"),
            }
        })?;
        ctx.globals().set("__foliumLog", log)?;
        Ok(())
    }

    fn mod_info(&self) -> Value {
        let sources = self
            .manifest
            .sources
            .as_ref()
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| {
                        json!({
                            "id": source.id,
                            "hostId": self.config.source_host_ids.get(&source.id).cloned().unwrap_or_else(|| self.manifest.full_source_id(&source.id)),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        json!({
            "id": self.manifest.id,
            "instance": self.generation,
            "foliumVersion": self.manifest.folium,
            "hostFolium": self.config.host_folium_version,
            "hostFolia": self.config.host_folia_version,
            "context": self.config.context.as_str(),
            "experimental": self.manifest.experimental,
            "permissions": self.manifest.permissions,
            "isSourceMod": self.manifest.is_source_mod(),
            "sources": sources,
        })
    }

    /*
     * Main-entry execution (electron/modSystem/nodeEntry.cjs): the `main` of mod.json runs in its own
     * QuickJS context with the privileged `api` object, isolated from the client's globals as upstream's
     * process split isolates them. Both contexts share this worker's runtime, memory limit and pump.
     */
    fn start_main(&mut self, root: &Path) -> Result<Option<String>, RuntimeError> {
        let Some(main_entry) = self.manifest.main.clone() else { return Ok(None) };
        let main_path = safe_join(root, &main_entry).ok_or_else(|| RuntimeError::Protocol(format!("main entry escapes the mod root: {main_entry}")))?;
        let source = std::fs::read_to_string(&main_path).map_err(|error| RuntimeError::Io {
            path: main_path.display().to_string(),
            message: error.to_string(),
        })?;
        if source.len() > MAX_MAIN_BYTES {
            return Err(RuntimeError::Protocol("main entry exceeds the 4 MiB runtime limit".to_owned()));
        }
        let context = Context::full(&self.runtime).map_err(|_| RuntimeError::Engine)?;
        let host = self.config.main_host.clone();
        let mod_id = self.manifest.id.clone();
        let root_buf = root.to_path_buf();
        let esm_root = root.to_path_buf();
        let builtin_key_table = self.builtin_keys.clone();
        context.with(|ctx| {
            let invoke_deadline = self.deadline.clone();
            let invoke_origin = self.origin;
            let invoke = Function::new(ctx.clone(), move |service: String, action: String, payload: String| -> String {
                let host_started = invoke_origin.elapsed();
                let guard = DeadlineCredit {
                    deadline: &invoke_deadline,
                    origin: invoke_origin,
                    started: host_started,
                };
                let _guard = &guard;
                let payload_value = serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null);
                // `files.read` is the confined module loader and never reaches the host: the runtime
                // resolves it here against the same rules the client ES loader applies.
                if service == "files" && action == "read" {
                    let name = payload_value.get("path").and_then(Value::as_str).unwrap_or("");
                    let relative = name.trim_start_matches('/');
                    return match safe_join(&root_buf, relative) {
                        Some(path) if path.is_file() => match std::fs::read_to_string(&path) {
                            Ok(text) => ok_envelope(Value::String(text)),
                            Err(error) => crate::main_entry_host::err_envelope(format!("read failed: {error}")),
                        },
                        _ => crate::main_entry_host::err_envelope(format!("Cannot find module '{name}'")),
                    };
                }
                if service == "crypto" {
                    return match action.as_str() {
                        "sha256" => {
                            let hex = payload_value.get("hex").and_then(Value::as_str).unwrap_or("");
                            let mut bytes = Vec::with_capacity(hex.len() / 2);
                            let chars: Vec<char> = hex.chars().collect();
                            for pair in chars.chunks(2) {
                                if pair.len() == 2 {
                                    if let Ok(byte) = u8::from_str_radix(&pair.iter().collect::<String>(), 16) {
                                        bytes.push(byte);
                                    }
                                }
                            }
                            ok_envelope(Value::String(sha256_hex(&bytes)))
                        }
                        "randomBytes" => {
                            let size = payload_value.get("size").and_then(Value::as_u64).unwrap_or(0).min(1024) as usize;
                            ok_envelope(Value::String(base64_encode(&random_bytes_pseudo(size))))
                        }
                        _ => crate::main_entry_host::err_envelope(format!("crypto.{action} is unavailable")),
                    };
                }
                host.invoke(&mod_id, &service, &action, &payload_value)
            }).map_err(|error| js_error(&ctx, error, "main-install"))?;
            ctx.globals().set("__modhostInvoke", invoke).map_err(|error| js_error(&ctx, error, "main-install"))?;
            // require(esm) — Node 22 semantics for the vendor bundle: the ES module is compiled and
            // evaluated synchronously inside the same context, its namespace object returned through
            // require(). A graph with top-level await cannot settle synchronously and is rejected, as
            // Node's ERR_REQUIRE_ASYNC_MODULE does. Namespaces cache per resolved mod path.
            // The namespace object cannot cross the function FFI (lifetimes), so the native side
            // evaluates the module and stores its namespace into the plain JS registry object the
            // bootstrap created; require() reads it back from there. The registry is the cache:
            // present means evaluated, and every require of one file sees the identical object.
            let esm_require = Function::new(ctx.clone(), move |ctx: Ctx<'_>, path: String| -> rquickjs::Result<()> {
                if !path.ends_with(".mjs") {
                    return Err(Exception::throw_message(&ctx, &format!("require(esm) only applies to .mjs files: {path}")));
                }
                let registry: Object = ctx.globals().get("__esmRegistry")?;
                if registry.contains_key(&path)? {
                    return Ok(());
                }
                let relative = path.trim_start_matches('/');
                let Some(file) = safe_join(&esm_root, relative) else {
                    return Err(Exception::throw_message(&ctx, &format!("require: path escapes the mod directory: {path}")));
                };
                if !file.is_file() {
                    return Err(Exception::throw_message(&ctx, &format!("Cannot find module '{path}'")));
                }
                let source = std::fs::read_to_string(&file).map_err(|error| Exception::throw_message(&ctx, &format!("read failed: {error}")))?;
                if source.len() > MAX_VENDOR_BYTES {
                    return Err(Exception::throw_message(&ctx, &format!("vendor module exceeds the 32 MiB runtime limit: {path}")));
                }
                let declared = Module::declare(ctx.clone(), path.clone(), source)?;
                let (module, promise) = declared.eval()?;
                match promise.result::<rquickjs::Value>() {
                    None => Err(Exception::throw_message(
                        &ctx,
                        &format!("require() of ES module {path} is not supported because the module graph contains top-level await"),
                    )),
                    Some(Err(error)) => Err(error),
                    Some(Ok(_)) => {
                        let namespace = module.namespace()?;
                        registry.set(path, namespace)?;
                        Ok(())
                    }
                }
            }).map_err(|error| js_error(&ctx, error, "main-install"))?;
            ctx.globals().set("__esmRequireNative", esm_require).map_err(|error| js_error(&ctx, error, "main-install"))?;
            ctx.eval::<(), _>(NODE_SHIMS).map_err(|error| js_error(&ctx, error, "main-install"))?;
            for surface in [SHIM_STREAM_WEB, SHIM_FS, SHIM_MODULE_OS] {
                ctx.eval::<(), _>(surface).map_err(|error| js_error(&ctx, error, "main-install"))?;
            }
            // Enumerate the builtin shims' export names from the live objects node_shims just installed:
            // ESM named exports are static source text, so the loader's generated shim modules need them.
            for bare in SHIMMED_BUILTINS {
                let probe = format!(
                    "(function(n){{const o=globalThis.__nodeBuiltin(n);if(!o)return '[]';const s=new Set();let cur=o;while(cur&&cur!==Object.prototype){{for(const k of Object.getOwnPropertyNames(cur)){{if(k!=='constructor')s.add(k)}}cur=Object.getPrototypeOf(cur)}}return JSON.stringify([...s])}})({})",
                    serde_json::to_string(bare).unwrap(),
                );
                if let Ok(text) = ctx.eval::<String, _>(probe) {
                    if let Ok(keys) = serde_json::from_str::<Vec<String>>(&text) {
                        if let Ok(mut table) = builtin_key_table.lock() {
                            table.insert(bare.to_owned(), keys);
                        }
                    }
                }
            }
            ctx.eval::<(), _>(MAIN_BOOTSTRAP).map_err(|error| js_error(&ctx, error, "main-install"))?;
            let is_source = self.manifest.is_source_mod();
            let info = main_setup_info(&self.manifest, &self.config.host_folium_version, &self.config.host_folia_version, &self.config.legacy_store_keys, is_source);
            let setup: Function = ctx.globals().get("__mainSetup").map_err(|error| js_error(&ctx, error, "main-install"))?;
            setup.call::<_, bool>((info.to_string(),)).map_err(|error| js_error(&ctx, error, "main-install"))?;
            Ok::<_, RuntimeError>(())
        })?;
        // Activate: the bridge answers a JSON string synchronously for a sync activate, or a promise of
        // one for an async activate — followed, not awaited, exactly as upstream's load loop does. Here
        // the activation report waits for it so the runtime starts with a settled main state.
        let activation = context.with(|ctx| {
            let result = (|| {
                let function: Function = ctx.globals().get("__mainActivate")?;
                let value: rquickjs::Value = function.call((source.clone(),))?;
                if let Some(text) = value.as_string().and_then(|text| text.to_string().ok()) {
                    return Ok(MainActivation::Settled(text));
                }
                let promise = Promise::from_value(value).map_err(|_| rquickjs::Error::Exception)?;
                Ok(MainActivation::Pending(Persistent::save(&ctx, promise)))
            })();
            result.map_err(|error| js_error(&ctx, error, "main-activation"))
        });
        let activation = activation?;
        self.main_context = Some(context);
        let report_text = match activation {
            MainActivation::Settled(text) => text,
            MainActivation::Pending(promise) => self.wait_main_promise(promise, "main-activation")?,
        };
        let report = serde_json::from_str::<Value>(&report_text).map_err(|_| RuntimeError::Protocol("invalid main activation report".to_owned()))?;
        if report.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(Some(format!("main entry activated ({main_entry})")))
        } else {
            let message = report.get("error").and_then(Value::as_str).unwrap_or("unknown main activation failure");
            Err(RuntimeError::script("main-activation", message))
        }
    }

    fn wait_main_promise(&mut self, promise: Persistent<Promise<'static>>, phase: &'static str) -> Result<String, RuntimeError> {
        let context = self.main_context.clone().ok_or(RuntimeError::Stopped)?;
        loop {
            self.pump(phase)?;
            let result = context.with(|ctx| {
                let promise = promise.clone().restore(&ctx).map_err(|error| js_error(&ctx, error, phase))?;
                Ok::<_, RuntimeError>(promise.result::<String>().map(|result| result.map_err(|error| js_error(&ctx, error, phase))))
            })?;
            if let Some(result) = result {
                return result;
            }
        }
    }

    /// Drives one promise-returning `__main*` dispatch global to settlement and parses its JSON.
    fn drive_main_promise(&mut self, promise: Persistent<Promise<'static>>, phase: &'static str) -> Result<Value, RuntimeError> {
        let text = self.wait_main_promise(promise, phase)?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol(format!("{phase}: main dispatch did not return JSON")))
    }

    fn call_main_dispatch(&mut self, global: &str, args: Vec<Value>, phase: &'static str) -> Result<Value, RuntimeError> {
        let Some(context) = self.main_context.clone() else {
            return Err(RuntimeError::Protocol("no main entry is running".to_owned()));
        };
        let promise = context.with(|ctx| {
            let result = (|| {
                let function: Function = ctx.globals().get(global)?;
                let text_of = |value: &Value| -> String {
                    match value {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    }
                };
                let promise: Promise = match args.len() {
                    0 => function.call(())?,
                    1 => function.call((text_of(&args[0]),))?,
                    _ => function.call((text_of(&args[0]), text_of(&args[1])))?,
                };
                Ok(Persistent::save(&ctx, promise))
            })();
            result.map_err(|error| js_error(&ctx, error, phase))
        })?;
        self.drive_main_promise(promise, phase)
    }

    fn invoke_main_rpc_inner(&mut self, name: &str, args: &Value) -> Result<Value, RuntimeError> {
        if self.main_context.is_none() {
            return Err(RuntimeError::Protocol("rpc-not-found".to_owned()));
        }
        let report = self.call_main_dispatch("__mainRpcCall", vec![Value::String(name.to_owned()), Value::String(args.to_string())], "main-rpc")?;
        if report.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(report.get("result").cloned().unwrap_or(Value::Null))
        } else {
            Err(RuntimeError::script("main-rpc", report.get("error").and_then(Value::as_str).unwrap_or("rpc failed")))
        }
    }

    fn invoke_media_serve_inner(&mut self, name: &str, request: &Value) -> Result<Value, RuntimeError> {
        if self.main_context.is_none() {
            return Err(RuntimeError::Protocol("media-not-served".to_owned()));
        }
        self.call_main_dispatch("__mainMediaServe", vec![Value::String(name.to_owned()), Value::String(request.to_string())], "media-serve")
    }

    fn pull_media_stream_inner(&mut self, stream_id: u64, max_bytes: usize) -> Result<Value, RuntimeError> {
        if self.main_context.is_none() {
            return Err(RuntimeError::Protocol("media-stream-not-found".to_owned()));
        }
        // A bridge consumer polls this command every few milliseconds, so the worker may never hit
        // its idle timeout where timers normally advance. Media pulls are event-loop turns upstream:
        // advance due timers here or a streaming network body waiting through setTimeout would starve
        // precisely while the consumer is actively asking for bytes.
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
        let _ = self.tick(now);
        self.call_main_dispatch(
            "__mainMediaPull",
            vec![json!({ "streamId": stream_id, "maxBytes": max_bytes })],
            "media-stream-pull",
        )
    }

    fn cancel_media_stream_inner(&mut self, stream_id: u64) -> Result<Value, RuntimeError> {
        if self.main_context.is_none() {
            return Err(RuntimeError::Protocol("media-stream-not-found".to_owned()));
        }
        self.call_main_dispatch("__mainMediaCancel", vec![json!({ "streamId": stream_id })], "media-stream-cancel")
    }

    fn settle_main_hooks(&mut self, quit: bool) -> Result<bool, RuntimeError> {
        if self.main_context.is_none() {
            return Ok(true);
        }
        // upstream settleWithin: all handlers together get 3 seconds; here a pump timeout reports false
        // rather than killing the runtime.
        let global = if quit { "__mainBeforeQuit" } else { "__mainBeforeUnload" };
        match self.call_main_dispatch(global, vec![], "main-settle") {
            Ok(report) => Ok(report.get("settled").and_then(Value::as_bool) == Some(true)),
            Err(RuntimeError::Timeout { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn main_hook_event(&mut self, kind: MainHookKind) -> Result<bool, RuntimeError> {
        if self.main_context.is_none() {
            return Ok(true);
        }
        let (global, args): (&str, Vec<Value>) = match kind {
            MainHookKind::PlayersOrphaned => ("__mainPlayersOrphaned", vec![Value::String("window-closed".to_owned())]),
            MainHookKind::MainWindowPresent => ("__mainWindowChanged", vec![Value::Bool(true)]),
            MainHookKind::MainWindowGone => ("__mainWindowChanged", vec![Value::Bool(false)]),
        };
        let Some(context) = self.main_context.clone() else { return Ok(true) };
        context.with(|ctx| {
            let result = (|| -> rquickjs::Result<bool> {
                let function: Function = ctx.globals().get(global)?;
                match &args[0] {
                    Value::Bool(flag) => function.call::<_, bool>((*flag,)),
                    other => function.call::<_, bool>((other.to_string(),)),
                }
            })();
            result.map_err(|error| js_error(&ctx, error, "main-hook"))
        })
    }

    /// Runs the main entry's unload (disposers last-first, registries cleared) if one is running.
    fn unload_main(&mut self) {
        let Some(context) = self.main_context.clone() else { return };
        let _ = context.with(|ctx| -> rquickjs::Result<()> {
            let function: Function = ctx.globals().get("__mainUnload")?;
            function.call::<_, String>(())?;
            Ok(())
        });
        self.main_context = None;
    }

    fn initialize(&mut self) -> Result<Vec<SourceRegistration>, RuntimeError> {
        self.set_deadline(self.limits.start_timeout);
        let client_entry = self.manifest.client.clone().ok_or(RuntimeError::NoClientEntry)?;
        let module_name = format!("/{}", client_entry.replace('\\', "/"));
        let (module, evaluation) = self.context.with(|ctx| {
            let result = (|| {
                let declared = Module::declare(ctx.clone(), module_name.clone(), self.client.clone())?;
                let (module, promise) = declared.eval()?;
                let namespace = module.namespace()?;
                Ok((Persistent::save(&ctx, namespace), Persistent::save(&ctx, promise)))
            })();
            result.map_err(|error| js_error(&ctx, error, "module"))
        })?;
        self.wait_unit_promise(evaluation, "module")?;
        let activation = self.context.with(|ctx| {
            let result = (|| {
                let namespace = module.restore(&ctx)?;
                let activate: Function = namespace.get("default")?;
                let bridge: Function = ctx.globals().get("__foliumActivate")?;
                let promise: Promise = bridge.call((activate,))?;
                Ok(Persistent::save(&ctx, promise))
            })();
            result.map_err(|error| js_error(&ctx, error, "activation"))
        })?;
        let report = self.wait_string_promise(activation, "activation")?;
        let report = serde_json::from_str::<Value>(&report).map_err(|_| RuntimeError::Protocol("invalid activation report".to_owned()))?;
        if report.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(RuntimeError::script("activation", "activation bridge did not complete"));
        }
        let registered_ids = self.activation_source_ids()?;
        if self.manifest.is_source_mod() {
            let expected = self
                .manifest
                .sources
                .as_ref()
                .map(|sources| {
                    sources
                        .iter()
                        .filter(|source| self.config.source_states.get(&source.id).copied().unwrap_or_default() != SourceRuntimeState::Disabled)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for source in &expected {
                if !registered_ids.contains(&source.id) {
                    self.activation_warnings.push(format!(
                        "source {}: mod.json declares the source \"{}\" and activate ended without folium.sources.register for it",
                        source.id, source.id
                    ));
                }
            }
            if !expected.is_empty() && registered_ids.is_empty() {
                self.source_exemptions_revoked.store(true, Ordering::Relaxed);
                self.activation_warnings.push("registered none of the sources its mod.json declares: the source exemptions are taken back".to_owned());
            }
        }
        // The Node entry: upstream starts it at load independent of the client; a failure is recorded on
        // the mod's row, not a client-activation failure, so it is a warning here.
        let root = self.root.clone();
        let main_outcome = match self.start_main(&root) {
            Ok(Some(_)) => MainOutcome::Activated,
            Ok(None) => MainOutcome::None,
            Err(error) => MainOutcome::Failed(error.to_string()),
        };
        self.main_outcome = main_outcome;
        Ok(self.registries.sources_of(&self.manifest.id))
    }

    fn activation_source_ids(&mut self) -> Result<BTreeSet<String>, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumSnapshot").map_err(|error| js_error(&ctx, error, "activation"))?;
            function.call::<_, String>(()).map_err(|error| js_error(&ctx, error, "activation"))
        })?;
        let snapshot = serde_json::from_str::<Value>(&text).map_err(|_| RuntimeError::Protocol("invalid activation snapshot".to_owned()))?;
        Ok(snapshot
            .get("sources")
            .and_then(Value::as_array)
            .map(|sources| {
                sources
                    .iter()
                    .filter_map(|source| source.get("localId").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn cleanup_after_failed_start(&mut self) {
        let _ = self.stop_activation();
        self.registries.unregister_mod_generation(&self.manifest.id, self.generation);
    }

    fn finish_thread(&mut self) {
        self.registries.unregister_mod_generation(&self.manifest.id, self.generation);
    }

    fn set_deadline(&self, duration: Duration) {
        self.deadline.store((self.origin.elapsed() + duration).as_millis() as u64, Ordering::Relaxed);
    }

    fn check(&self, phase: &'static str) -> Result<(), RuntimeError> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(RuntimeError::Stopped);
        }
        if self.origin.elapsed().as_millis() as u64 >= self.deadline.load(Ordering::Relaxed) {
            return Err(RuntimeError::Timeout { phase });
        }
        Ok(())
    }

    /// Executes one deferred client rpc — enqueued mid-job on this very thread — as its own turn,
    /// then settles the client promise. Upstream's renderer-to-main crossing is exactly this: the
    /// answer always arrives in a later turn, never inline. Runs inside the pump so the waiting
    /// capability invocation (itself pump-driven) makes progress instead of deadlocking.
    fn drain_deferred_rpc(&mut self, phase: &'static str) -> Result<(), RuntimeError> {
        loop {
            let next = self.deferred_rpc.lock().unwrap_or_else(|error| error.into_inner()).pop_front();
            let Some((id, name, args_json)) = next else { return Ok(()); };
            let args = serde_json::from_str(&args_json).unwrap_or(Value::Array(Vec::new()));
            let result = self.invoke_main_rpc_inner(&name, &args);
            let (ok, text) = match result {
                Ok(value) => (true, value.to_string()),
                Err(error) => (false, error.to_string()),
            };
            let settle = self.context.with(|ctx| {
                let result = (|| {
                    let function: Function = ctx.globals().get("__foliumRpcSettle")?;
                    function.call::<_, ()>((id as f64, ok, text))?;
                    Ok(())
                })();
                result.map_err(|error| js_error(&ctx, error, phase))
            });
            // A settle failure is a broken bootstrap surface, not a mod error — surface it as the
            // pump's failure rather than dropping the awaiting client silently.
            settle?;
        }
    }

    fn pump(&mut self, phase: &'static str) -> Result<(), RuntimeError> {
        self.check(phase)?;
        std::thread::sleep(Duration::from_millis(1));
        self.drain_deferred_rpc(phase)?;
        for _ in 0..512 {
            self.check(phase)?;
            self.drain_deferred_rpc(phase)?;
            match self.runtime.execute_pending_job() {
                Ok(false) => break,
                Ok(true) => {
                    // The deadline exists to catch runaway JavaScript — a job that never finishes.
                    // Wall time between jobs (the pump sleeping, the worker waiting on host effects
                    // inside other jobs) is not JavaScript execution; neither is time inside host
                    // calls (credited back by DeadlineCredit). Refreshing the budget at each job
                    // boundary keeps the protection exact: a genuinely looping job still dies,
                    // IO-shaped chains (BotGuard's many roundtrips) no longer do.
                    self.set_deadline(self.limits.call_timeout);
                }
                Err(error) => {
                    let mapped = error.0.with(|ctx| js_error(&ctx, rquickjs::Error::Exception, phase));
                    self.check(phase)?;
                    return Err(mapped);
                }
            }
        }
        self.check(phase)
    }

    fn idle(&mut self) -> Result<(), RuntimeError> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64;
        let _ = self.tick(now);
        self.pump("idle")
    }

    fn wait_unit_promise(&mut self, promise: Persistent<Promise<'static>>, phase: &'static str) -> Result<(), RuntimeError> {
        loop {
            self.pump(phase)?;
            let result = self.context.with(|ctx| {
                let promise = promise.clone().restore(&ctx).map_err(|error| js_error(&ctx, error, phase))?;
                Ok::<_, RuntimeError>(promise.result::<()>().map(|result| result.map_err(|error| js_error(&ctx, error, phase))))
            })?;
            if let Some(result) = result {
                return result;
            }
        }
    }

    fn wait_string_promise(&mut self, promise: Persistent<Promise<'static>>, phase: &'static str) -> Result<String, RuntimeError> {
        loop {
            self.pump(phase)?;
            let result = self.context.with(|ctx| {
                let promise = promise.clone().restore(&ctx).map_err(|error| js_error(&ctx, error, phase))?;
                Ok::<_, RuntimeError>(promise.result::<String>().map(|result| result.map_err(|error| js_error(&ctx, error, phase))))
            })?;
            if let Some(result) = result {
                return result;
            }
        }
    }

    fn stop_activation(&mut self) -> Result<Vec<String>, RuntimeError> {
        self.unload_main();
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumStop").map_err(|error| js_error(&ctx, error, "stop"))?;
            function.call::<_, String>(()).map_err(|error| js_error(&ctx, error, "stop"))
        })?;
        self.registries.unregister_mod_generation(&self.manifest.id, self.generation);
        let value = serde_json::from_str::<Value>(&text).map_err(|_| RuntimeError::Protocol("invalid stop report".to_owned()))?;
        Ok(value
            .get("errors")
            .and_then(Value::as_array)
            .map(|errors| errors.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default())
    }

    fn invoke_source(&mut self, token: &str, capability: &str, member: &str, args: &Value) -> Result<Value, RuntimeError> {
        let promise = self.context.with(|ctx| {
            let result = (|| {
                let function: Function = ctx.globals().get("__foliumInvokeSource")?;
                let promise: Promise = function.call((token, capability, member, args.to_string()))?;
                Ok(Persistent::save(&ctx, promise))
            })();
            result.map_err(|error| js_error(&ctx, error, "source"))
        })?;
        let text = self.wait_string_promise(promise, "source")?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol("source returned a value that is not JSON".to_owned()))
    }

    fn invoke_hook(&mut self, token: &str, event: &Value, await_handler: bool) -> Result<Value, RuntimeError> {
        let promise = self.context.with(|ctx| {
            let result = (|| {
                let function: Function = ctx.globals().get("__foliumInvokeHook")?;
                let promise: Promise = function.call((token, event.to_string(), await_handler))?;
                Ok(Persistent::save(&ctx, promise))
            })();
            result.map_err(|error| js_error(&ctx, error, "hook"))
        })?;
        let text = self.wait_string_promise(promise, "hook")?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol("hook returned a value that is not JSON".to_owned()))
    }

    fn invoke_command(&mut self, token: &str, values: &Value) -> Result<Value, RuntimeError> {
        let promise = self.context.with(|ctx| {
            let result = (|| {
                let function: Function = ctx.globals().get("__foliumInvokeCommand")?;
                let promise: Promise = function.call((token, values.to_string()))?;
                Ok(Persistent::save(&ctx, promise))
            })();
            result.map_err(|error| js_error(&ctx, error, "command"))
        })?;
        let text = self.wait_string_promise(promise, "command")?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol("command returned a value that is not JSON".to_owned()))
    }

    fn settings_changed(&mut self, token: &str, values: &Value) -> Result<bool, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumSettingsChanged").map_err(|error| js_error(&ctx, error, "settings"))?;
            function.call::<_, String>((token, values.to_string())).map_err(|error| js_error(&ctx, error, "settings"))
        })?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol("settings change did not return JSON".to_owned()))
    }

    fn secret_changed(&mut self, key: &str) -> Result<bool, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumSecretChanged").map_err(|error| js_error(&ctx, error, "secrets"))?;
            function.call::<_, String>((key,)).map_err(|error| js_error(&ctx, error, "secrets"))
        })?;
        serde_json::from_str(&text).map_err(|_| RuntimeError::Protocol("secret change did not return JSON".to_owned()))
    }

    fn emit(&mut self, name: &str, event: &Value) -> Result<Vec<String>, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumEmit").map_err(|error| js_error(&ctx, error, "event"))?;
            function.call::<_, String>((name, event.to_string())).map_err(|error| js_error(&ctx, error, "event"))
        })?;
        parse_errors(&text)
    }

    fn emit_rpc(&mut self, name: &str, payload: &Value) -> Result<Vec<String>, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumRpcMessage").map_err(|error| js_error(&ctx, error, "rpc"))?;
            function.call::<_, String>((name, payload.to_string())).map_err(|error| js_error(&ctx, error, "rpc"))
        })?;
        parse_errors(&text)
    }

    fn tick(&mut self, now_ms: f64) -> Result<Vec<String>, RuntimeError> {
        let text = self.context.with(|ctx| {
            let function: Function = ctx.globals().get("__foliumTick").map_err(|error| js_error(&ctx, error, "timer"))?;
            function.call::<_, String>((now_ms,)).map_err(|error| js_error(&ctx, error, "timer"))
        })?;
        let mut errors = parse_errors(&text)?;
        if let Some(main) = self.main_context.clone() {
            let main_text = main.with(|ctx| {
                let result = (|| -> rquickjs::Result<String> {
                    let function: Function = ctx.globals().get("__mainTick")?;
                    function.call::<_, String>((now_ms,))
                })();
                result.map_err(|error| js_error(&ctx, error, "timer"))
            });
            if let Ok(main_text) = main_text {
                errors.extend(parse_errors(&main_text).unwrap_or_default());
            }
        }
        Ok(errors)
    }
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn parse_errors(text: &str) -> Result<Vec<String>, RuntimeError> {
    let value = serde_json::from_str::<Value>(text).map_err(|_| RuntimeError::Protocol("invalid runtime JSON report".to_owned()))?;
    Ok(value
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| errors.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default())
}

fn error_envelope(error: RuntimeError) -> String {
    json!({"error":{"code":error_code(&error),"message":error.to_string()}}).to_string()
}

fn registration_error_envelope(error: RuntimeError) -> String {
    let message = match &error {
        RuntimeError::Protocol(message) => message.clone(),
        _ => error.to_string(),
    };
    json!({"error":{"code":error_code(&error),"message":message}}).to_string()
}

fn error_code(error: &RuntimeError) -> String {
    match error {
        RuntimeError::PermissionDenied(permission) => format!("permission-denied:{permission}"),
        _ => error.to_string().split(':').next().unwrap_or("runtime-error").to_owned(),
    }
}


fn nested_locale_text<'a>(resources: &'a Value, key: &str) -> Option<&'a str> {
    let mut current = resources;
    for part in key.split('.') {
        current = current.get(part)?;
    }
    current.as_str()
}

fn interpolate_mod_text(text: &str, params: Option<&serde_json::Map<String, Value>>) -> String {
    let mut out = text.to_owned();
    if let Some(params) = params {
        for (key, value) in params {
            let replacement = match value {
                Value::String(text) => text.clone(),
                Value::Number(number) => number.to_string(),
                _ => continue,
            };
            out = out.replace(&["{{", key, "}}"].concat(), &replacement);
        }
    }
    out
}

fn translate_mod_text(
    resources: &BTreeMap<String, Value>,
    language: &str,
    key: &str,
    params: Option<&serde_json::Map<String, Value>>,
) -> String {
    let mut languages = vec![language];
    if language != "en" {
        languages.push("en");
    }
    for language in languages {
        if let Some(resource) = resources.get(language) && let Some(text) = nested_locale_text(resource, key) {
            return interpolate_mod_text(text, params);
        }
    }
    String::new()
}

fn load_mod_locale_resources(manifest: &Manifest, root: &std::path::Path) -> BTreeMap<String, Value> {
    let mut resources = BTreeMap::new();
    if manifest.folium != 2 {
        return resources;
    }
    let Some(locales) = manifest.locales.as_deref() else { return resources };
    let folder = locales.trim_start_matches(['.', '/']).trim_end_matches('/');
    if folder.is_empty() {
        return resources;
    }
    for language in ["en", "zh-CN", "zh-TW", "in", "vi"] {
        let relative = format!("{folder}/{language}.json");
        let Some(path) = safe_join(root, &relative) else { continue };
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let Ok(value) = serde_json::from_str::<Value>(&text) else { continue };
        if value.is_object() {
            resources.insert(language.to_owned(), value);
        }
    }
    resources
}

/// Drop guard crediting host-effect wall time back into the interrupt deadline: the guard's lifetime
/// spans one synchronous host invocation, and on drop the deadline advances by however long the host
/// kept the thread. JavaScript execution time is what the deadline measures; host IO is not JavaScript.
struct DeadlineCredit<'a> {
    deadline: &'a AtomicU64,
    origin: Instant,
    started: Duration,
}

impl Drop for DeadlineCredit<'_> {
    fn drop(&mut self) {
        let inside_host = (self.origin.elapsed() - self.started).as_millis() as u64;
        if inside_host > 0 {
            self.deadline.fetch_add(inside_host, Ordering::Relaxed);
        }
    }
}

fn host_invoke_envelope(
    host: &dyn RuntimeHost,
    manifest: &Manifest,
    source_exempt: bool,
    service: &str,
    action: &str,
    payload_text: &str,
) -> String {
    if payload_text.len() > MAX_PAYLOAD_BYTES {
        return json!({"error":{"code":"host-payload-too-large","message":"host invocation payload exceeds 8 MiB"}}).to_string();
    }
    let mut payload = match serde_json::from_str::<Value>(payload_text) {
        Ok(payload) => payload,
        Err(_) => return json!({"error":{"code":"runtime-protocol","message":"host invocation payload is not JSON"}}).to_string(),
    };
    if (service == "secrets" || service == "folium.secrets")
        && let Some(object) = payload.as_object_mut()
    {
        object.insert("slots".to_owned(), serde_json::json!(manifest.secrets));
    }
    if matches!(service, "net" | "storage" | "secrets") && let Some(object) = payload.as_object_mut() {
        // The running copy, not the mod-controlled payload, decides whether upstream's source-mod exemptions apply.
        object.insert("_sourceExempt".to_owned(), serde_json::json!(source_exempt));
    }
    if service == "experimental.platform" && let Some(object) = payload.as_object_mut() {
        // Endpoint write access is known only after the host asks the provider's raw@1 table;
        // carry the trusted manifest permission set so the host can finish upstream's check there.
        object.insert("_permissions".to_owned(), serde_json::json!(manifest.permissions));
    }
    if (service == "secrets" || service == "folium.secrets") && !source_exempt && let Some(object) = payload.as_object_mut() {
        // Revocation empties the manifest-declared source slots for this running copy, exactly as
        // upstream's slotsOf; declarations made explicitly through folium.secrets still apply.
        object.insert("slots".to_owned(), serde_json::json!([]));
    }
    let result = validate_service_call(manifest, source_exempt, service, action, &payload).and_then(|()| {
        host.invoke(HostCall {
            mod_id: manifest.id.clone(),
            service: service.to_owned(),
            action: action.to_owned(),
            payload,
        })
        .map_err(RuntimeError::host)
    });
    match result {
        Ok(value) => json!({"value":value}).to_string(),
        Err(error) => error_envelope(error),
    }
}

fn require_permission(manifest: &Manifest, permission: &str) -> Result<(), RuntimeError> {
    if manifest.permissions.iter().any(|candidate| candidate == permission) {
        Ok(())
    } else {
        Err(RuntimeError::PermissionDenied(permission.to_owned()))
    }
}

fn validate_service_call(manifest: &Manifest, source_exempt: bool, service: &str, action: &str, payload: &Value) -> Result<(), RuntimeError> {
    let valid = match service {
        "playback" => match action {
            "getState" => true,
            "play" | "pause" | "toggle" | "seek" | "seekToLyricTime" | "setVolume" | "setMuted"
            | "next" | "previous" | "setLoopMode" | "shuffleQueue" | "toggleLike" | "playSongRef" | "enqueueSongRef" | "playQueueItem" => {
                require_permission(manifest, "playback.control")?;
                true
            }
            "replaceQueue" => {
                require_permission(manifest, "playback.queue")?;
                true
            }
            "getQueue" | "getVolume" | "getLoopMode" => true,
            _ => false,
        },
        "ui" => match action {
            "icon" | "notify" | "toast" | "openVolume" | "openPlayerPanel" | "openHomeTab" | "navigate" | "back" => true,
            "embed" => {
                require_permission(manifest, "net.embed")?;
                true
            }
            _ => false,
        },
        "net" if action == "fetch" => {
            if !source_exempt {
                require_permission(manifest, "net.fetch")?;
            }
            validate_fetch_payload(payload)?;
            true
        }
        "folium.params" => matches!(action, "get" | "set" | "reset"),
        "pageStore" => manifest.is_source_mod() && matches!(action, "create" | "get" | "set" | "keys"),
        "storage" => match action {
            "get" | "set" | "has" | "delete" | "keys" | "clear" => {
                if !source_exempt {
                    require_permission(manifest, "filesystem.data")?;
                }
                true
            }
            _ => false,
        },
        "secrets" => match action {
            "get" | "has" => validate_secret_key(payload).is_ok(),
            "set" => {
                validate_secret_key(payload)?;
                validate_secret_value(manifest, source_exempt, payload)?;
                true
            }
            _ => false,
        },
        "folium.secrets" => matches!(action, "declare"),
        "equalizer" => match action {
            "getState" => true,
            "setMode" | "applyCurve" | "releaseCurve" => {
                require_permission(manifest, "equalizer.control")?;
                true
            }
            _ => false,
        },
        "visualizer" => match action {
            "listModes" | "getMode" | "getTuning" | "getBeatEffects" | "listBackgrounds" | "getBackground" | "getAnimationIntensity" | "getRenderQuality" => true,
            "setMode" | "setTuning" => {
                require_permission(manifest, if action == "setMode" { "visualizer.mode" } else { "visualizer.tuning" })?;
                true
            }
            "setBeatEffects" => {
                require_permission(manifest, "visualizer.beatEffects")?;
                true
            }
            "setBackground" => {
                require_permission(manifest, "visualizer.background")?;
                true
            }
            "setAnimationIntensity" => {
                require_permission(manifest, "visualizer.animationIntensity")?;
                true
            }
            "setRenderQuality" => {
                require_permission(manifest, "visualizer.renderQuality")?;
                true
            }
            _ => false,
        },
        "theme" => match action {
            "getCurrent" | "getOverride" | "fromColors" => true,
            "apply" | "release" => {
                require_permission(manifest, "theme.write")?;
                true
            }
            _ => false,
        },
        "lyrics" => matches!(
            action,
            "parse" | "getLines" | "refresh" | "getLineRenderEndTime" | "segmentWords" | "getRecentCompletedLine"
                | "getUpcomingLine" | "getUpcomingLines" | "isPureMusicText"
        ),
        "i18n" => action == "text",
        "account" => action == "getState",
        "omni" | "rpc" => true,
        "experimental.omni" => manifest.experimental.iter().any(|entry| entry == "omni.providers"),
        "experimental.ponder" => manifest.experimental.iter().any(|entry| entry == "ponder.targets"),
        "experimental.layout" => manifest.experimental.iter().any(|entry| entry == "player.layout"),
        "experimental.remote" => manifest.experimental.iter().any(|entry| entry == "remote.actions"),
        "experimental.platform" => {
            if !manifest.experimental.iter().any(|entry| entry == "platform.raw") {
                return Err(RuntimeError::PermissionDenied("platform.raw".to_owned()));
            }
            if action == "request" {
                let provider = payload.get("provider").and_then(Value::as_str).unwrap_or_default();
                if !provider.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_') {
                    return Err(RuntimeError::Protocol("experimental.platform.request: invalid provider id".to_owned()));
                }
                require_permission(manifest, &format!("platform.{provider}.read"))?;
            }
            matches!(action, "describe" | "request")
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err(RuntimeError::Protocol(format!("unknown host service {service}.{action}")))
    }
}

fn validate_fetch_payload(payload: &Value) -> Result<(), RuntimeError> {
    let url = payload.get("url").and_then(Value::as_str).unwrap_or_default();
    let parsed = url::Url::parse(url).map_err(|_| RuntimeError::Protocol("net.fetch: url must be an absolute URL".to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(RuntimeError::Protocol("net.fetch: only http(s) URLs are allowed".to_owned()));
    }
    let method = payload.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD") {
        return Err(RuntimeError::Protocol("net.fetch: unsupported method".to_owned()));
    }
    Ok(())
}

fn validate_secret_key(payload: &Value) -> Result<(), RuntimeError> {
    let key = payload.get("key").and_then(Value::as_str).unwrap_or_default();
    if !key.is_empty() && key.len() <= 128 {
        Ok(())
    } else {
        Err(RuntimeError::Protocol("secret key must be a non-empty string of at most 128 characters".to_owned()))
    }
}

fn validate_secret_value(_manifest: &Manifest, source_exempt: bool, payload: &Value) -> Result<(), RuntimeError> {
    match payload.get("value") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(value)) => {
            let max_bytes = if source_exempt { 64 * 1024 } else { folia_mods::FOLIUM_SECRET_MAX_BYTES };
            if value.len() <= max_bytes { Ok(()) } else { Err(RuntimeError::Protocol(format!("secret-too-large:{max_bytes}"))) }
        }
        _ => Err(RuntimeError::Protocol("secret value must be a string or null".to_owned())),
    }
}

fn js_error(ctx: &Ctx<'_>, error: rquickjs::Error, phase: &'static str) -> RuntimeError {
    if matches!(error, rquickjs::Error::Allocation) {
        return RuntimeError::Memory { phase };
    }
    let value = ctx.catch();
    let message = value
        .as_exception()
        .map(|exception| {
            let message = exception.message().unwrap_or_default();
            let code = exception.as_object().get::<_, Option<String>>("code").ok().flatten();
            let message = match code {
                Some(code) if !code.is_empty() && !message.starts_with(&format!("{code}:")) => format!("{code}:{message}"),
                _ => message,
            };
            let stack = exception.stack().unwrap_or_default();
            if stack.is_empty() { message } else { format!("{message}
{stack}") }
        })
        .or_else(|| value.as_string().and_then(|text| text.to_string().ok()))
        .unwrap_or_else(|| format!("{error:?}"));
    RuntimeError::script(phase, message)
}
