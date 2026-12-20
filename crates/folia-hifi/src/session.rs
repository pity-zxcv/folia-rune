// mpv session process control: launch, JSON IPC, playback commands, clock state, idle exit and circuit breaking.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use tokio::process::Child;
use tokio::sync::watch;

use crate::args::{IpcKind, build_loadfile_command, build_mpv_args, effective_exclusive, sanitize_audio_device};
use crate::ipc::MpvIpcClient;
use crate::runtime::{RuntimeStatus, detect_mpv};

const IDLE_EXIT: Duration = Duration::from_secs(300);
const CRASH_WINDOW: Duration = Duration::from_secs(60);
const CRASH_LIMIT: usize = 3;
const CLOCK_INTERVAL: Duration = Duration::from_millis(250);
const CONNECT_ATTEMPTS: usize = 100;
const CONNECT_DELAY: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HifiConfig {
    pub mpv_path: Option<PathBuf>,
    pub audio_device: String,
    pub exclusive: bool,
    pub dsd_mode: String,
    pub software_volume: bool,
    pub volume: f64,
    pub muted: bool,
    /// Test-only output override such as `null`; production startup leaves this absent.
    pub ao: Option<String>,
}

impl Default for HifiConfig {
    fn default() -> Self {
        Self {
            mpv_path: None,
            audio_device: "auto".to_owned(),
            exclusive: false,
            dsd_mode: "pcm".to_owned(),
            software_volume: false,
            volume: 100.0,
            muted: false,
            ao: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HifiStatus {
    Stopped,
    Starting,
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HifiSnapshot {
    pub status: HifiStatus,
    pub process_running: bool,
    pub circuit_open: bool,
    pub track_key: Option<String>,
    pub source_kind: Option<String>,
    pub duration_sec: Option<f64>,
    pub position_sec: f64,
    pub paused: bool,
    pub paused_for_cache: bool,
    pub loop_file: bool,
    pub audio_params: Option<Value>,
    pub audio_out_params: Option<Value>,
    pub current_ao: Option<String>,
    pub audio_device: Option<String>,
    pub error: Option<String>,
}

impl Default for HifiSnapshot {
    fn default() -> Self {
        Self {
            status: HifiStatus::Stopped,
            process_running: false,
            circuit_open: false,
            track_key: None,
            source_kind: None,
            duration_sec: None,
            position_sec: 0.0,
            paused: true,
            paused_for_cache: false,
            loop_file: false,
            audio_params: None,
            audio_out_params: None,
            current_ao: None,
            audio_device: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HifiDevice {
    pub name: String,
    pub description: String,
    pub driver: String,
    pub direct: bool,
}

fn parse_device_list(value: &Value, platform: &str) -> Vec<HifiDevice> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item.get("name").and_then(Value::as_str)?.to_owned();
            if name.is_empty() {
                return None;
            }
            let driver = name.split_once('/').map_or(name.as_str(), |(driver, _)| driver).to_owned();
            let direct = (platform == "linux") && name.starts_with("alsa/hw:");
            Some(HifiDevice {
                description: item.get("description").and_then(Value::as_str).unwrap_or(&name).to_owned(),
                name,
                driver,
                direct,
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn alsa_hw_devices() -> Vec<HifiDevice> {
    let cards_text = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
    let pcm_text = std::fs::read_to_string("/proc/asound/pcm").unwrap_or_default();
    let mut cards = std::collections::HashMap::new();
    for line in cards_text.lines() {
        let line = line.trim_start();
        let Some((number, rest)) = line.split_once('[') else { continue };
        let Ok(card) = number.trim().parse::<u32>() else { continue };
        let Some((id, name)) = rest.split_once(']') else { continue };
        let id = id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            continue;
        }
        let name = name.trim().strip_prefix('-').unwrap_or(name.trim()).trim();
        cards.insert(card, (id.to_owned(), if name.is_empty() { id.to_owned() } else { name.to_owned() }));
    }
    let mut devices = Vec::new();
    for line in pcm_text.lines() {
        let Some((front, rest)) = line.split_once(':').map(|(a, b)| (a.trim(), b.trim())) else { continue };
        let Some((card, device)) = front.split_once('-') else { continue };
        let (Ok(card), Ok(device)) = (card.parse::<u32>(), device.parse::<u32>()) else { continue };
        if !rest.split(" : ").any(|part| part.trim().starts_with("playback ")) {
            continue;
        }
        let Some((card_id, card_name)) = cards.get(&card) else { continue };
        let label = rest
            .split(" : ")
            .next()
            .unwrap_or_default()
            .split(':')
            .next_back()
            .unwrap_or_default()
            .trim()
            .trim_end_matches("(*)")
            .trim();
        devices.push(HifiDevice {
            name: format!("alsa/hw:CARD={card_id},DEV={device}"),
            description: if label.is_empty() { card_name.clone() } else { format!("{card_name}, {label}") },
            driver: "alsa".to_owned(),
            direct: true,
        });
    }
    devices
}

#[cfg(not(target_os = "linux"))]
fn alsa_hw_devices() -> Vec<HifiDevice> {
    Vec::new()
}

fn merge_alsa_hw_devices(mut devices: Vec<HifiDevice>, hw: Vec<HifiDevice>, platform: &str) -> Vec<HifiDevice> {
    if platform != "linux" || hw.is_empty() || !devices.iter().any(|device| device.driver == "alsa") {
        return devices;
    }
    let known =
        devices.iter().map(|device| device.name.to_ascii_lowercase()).collect::<std::collections::BTreeSet<_>>();
    let added = hw.into_iter().filter(|device| !known.contains(&device.name.to_ascii_lowercase())).collect::<Vec<_>>();
    if added.is_empty() {
        return devices;
    }
    let at = devices.iter().position(|device| device.name == "auto").map_or(0, |index| index + 1);
    devices.splice(at..at, added);
    devices
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HifiErrorCode {
    DeviceBusy,
    DeviceUnavailable,
    SourceUnreachable,
    SourceRejected,
    FormatUnsupported,
    LoadFailed,
}

impl HifiErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DeviceBusy => "DEVICE_BUSY",
            Self::DeviceUnavailable => "DEVICE_UNAVAILABLE",
            Self::SourceUnreachable => "SOURCE_UNREACHABLE",
            Self::SourceRejected => "SOURCE_REJECTED",
            Self::FormatUnsupported => "FORMAT_UNSUPPORTED",
            Self::LoadFailed => "LOAD_FAILED",
        }
    }
}

fn failure_level(level: Option<&str>) -> bool {
    matches!(level, Some("fatal" | "error" | "warn"))
}

fn output_stream_lost(prefix: Option<&str>, text: &str) -> bool {
    let prefix = prefix.unwrap_or_default();
    let audio_output = prefix == "ao" || prefix.starts_with("ao/") || prefix == "pipewire" || prefix == "pulse";
    let lower = text.to_ascii_lowercase();
    audio_output
        && (lower.contains("no target node available")
            || lower.contains("stream in error state")
            || lower.contains("dropping frame due to pin disconnect"))
}

/// Classifies one mpv log line. This is the upstream `hifiErrors.cjs` rule: WASAPI, ALSA and
/// CoreAudio occupancy plus PipeWire/Pulse stream loss all mean the device is busy.
pub fn classify_log_line(prefix: Option<&str>, level: Option<&str>, text: &str) -> Option<HifiErrorCode> {
    if !failure_level(level) {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let busy = lower.contains("audclnt_e_device_in_use")
        || lower.contains("device or resource busy")
        || lower.contains("device busy")
        || lower.contains("device is busy")
        || lower.contains("device in use")
        || lower.contains("device is in use")
        || (lower.contains("exclusive mode")
            && (lower.contains("busy") || lower.contains("in use") || lower.contains("denied")))
        || lower.contains("hog mode")
        || lower.contains("hogmode");
    (busy || output_stream_lost(prefix, text)).then_some(HifiErrorCode::DeviceBusy)
}

/// Classifies mpv's end-file error using the nearby warn/error lines, mirroring upstream.
pub fn classify_end_file(file_error: Option<&str>, recent_busy: bool) -> HifiErrorCode {
    let file_error = file_error.unwrap_or_default();
    let lower = file_error.to_ascii_lowercase();
    if lower.contains("audio output initialization failed") {
        return if recent_busy { HifiErrorCode::DeviceBusy } else { HifiErrorCode::DeviceUnavailable };
    }
    if lower.contains("loading failed") {
        return HifiErrorCode::SourceUnreachable;
    }
    if lower.contains("unrecognized file format")
        || lower.contains("no audio or video data played")
        || lower.contains("failed to recognize")
    {
        return HifiErrorCode::FormatUnsupported;
    }
    HifiErrorCode::LoadFailed
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HifiError {
    #[error("mpv runtime is unavailable")]
    RuntimeUnavailable,
    #[error("mpv circuit is open after repeated crashes")]
    CircuitOpen,
    #[error("mpv process is not running")]
    NotRunning,
    #[error("mpv cannot queue a next file in its current state")]
    PreloadRefused,
    #[error("mpv IPC failed: {0}")]
    Ipc(String),
    #[error("mpv process could not start: {0}")]
    Spawn(String),
    #[error("mpv load failed: {0}")]
    Load(HifiErrorCode),
}

impl std::fmt::Display for HifiErrorCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl From<crate::ipc::IpcError> for HifiError {
    fn from(error: crate::ipc::IpcError) -> Self {
        Self::Ipc(error.to_string())
    }
}

#[derive(Default)]
struct Props {
    time_pos: Option<f64>,
    duration: Option<f64>,
    paused: bool,
    paused_for_cache: bool,
    eof_reached: bool,
    audio_params: Option<Value>,
    audio_out_params: Option<Value>,
    current_ao: Option<String>,
    audio_device: Option<String>,
    loop_file: bool,
}

struct Shared {
    child: Option<Arc<tokio::sync::Mutex<Child>>>,
    client: Option<MpvIpcClient>,
    props: Props,
    current: Option<CurrentEntry>,
    preload: Option<PreloadEntry>,
    crashes: VecDeque<Instant>,
    circuit_open: bool,
    error: Option<String>,
    load_error: Option<HifiErrorCode>,
    recent_logs: VecDeque<(Option<String>, Option<String>, String)>,
    last_active: Instant,
    stopping: bool,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            child: None,
            client: None,
            props: Props::default(),
            current: None,
            preload: None,
            crashes: VecDeque::new(),
            circuit_open: false,
            error: None,
            load_error: None,
            recent_logs: VecDeque::new(),
            last_active: Instant::now(),
            stopping: false,
        }
    }
}

struct CurrentEntry {
    track_key: String,
    source_kind: String,
    start_sec: f64,
    loaded: bool,
}

#[derive(Clone)]
struct PreloadEntry {
    track_key: String,
    source_kind: String,
    mpv_id: Option<u64>,
}

/// Owns one mpv child process. It is deliberately independent from folia-player; selecting this engine is an app-level route decision.
pub struct HifiSession {
    shared: Arc<Mutex<Shared>>,
    state: watch::Sender<HifiSnapshot>,
    config: Arc<Mutex<HifiConfig>>,
    platform: String,
}

impl HifiSession {
    pub fn new(config: HifiConfig) -> Self {
        let (state, _) = watch::channel(HifiSnapshot::default());
        Self {
            shared: Arc::new(Mutex::new(Shared::default())),
            state,
            config: Arc::new(Mutex::new(config)),
            platform: std::env::consts::OS.to_owned(),
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<HifiSnapshot> {
        self.state.subscribe()
    }

    pub fn snapshot(&self) -> HifiSnapshot {
        let shared = lock(&self.shared);
        snapshot_of(&shared)
    }

    pub fn config(&self) -> HifiConfig {
        lock(&self.config).clone()
    }

    pub fn runtime_status(&self) -> RuntimeStatus {
        let config = lock(&self.config);
        detect_mpv(config.mpv_path.as_deref(), &self.platform)
    }

    pub async fn ensure_started(&self) -> Result<(), HifiError> {
        if lock(&self.shared).client.is_some() {
            return Ok(());
        }
        if lock(&self.shared).circuit_open {
            return Err(HifiError::CircuitOpen);
        }
        let config = lock(&self.config).clone();
        let runtime = detect_mpv(config.mpv_path.as_deref(), &self.platform);
        let Some(path) = runtime.path else { return Err(HifiError::RuntimeUnavailable) };
        if !runtime.supported {
            return Err(HifiError::RuntimeUnavailable);
        }
        let endpoint = ipc_endpoint(&self.platform)?;
        let args = build_mpv_args(&self.platform, &endpoint, config.exclusive, &config.dsd_mode, config.ao.as_deref())
            .map_err(|error| HifiError::Spawn(error.to_string()))?;
        let child = tokio::process::Command::new(&path)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| HifiError::Spawn(error.to_string()))?;
        let child = Arc::new(tokio::sync::Mutex::new(child));
        let client = connect_with_retries(&endpoint).await.ok_or(HifiError::NotRunning)?;
        client.command(&["request_log_messages", "warn"]).await?;
        for (id, property) in observed_properties().iter().enumerate() {
            client.observe_property(id as u64 + 1, property).await?;
        }
        {
            let mut shared = lock(&self.shared);
            shared.child = Some(Arc::clone(&child));
            shared.client = Some(client.clone());
            shared.props = Props::default();
            shared.error = None;
            shared.last_active = Instant::now();
            shared.stopping = false;
        }
        self.spawn_event_task(client.clone());
        self.spawn_clock_task(client.clone());
        self.spawn_exit_task(child);
        self.publish();
        Ok(())
    }

    /// Starts mpv if necessary and replaces the current file. URLs must already be safe local/bridge URLs;
    /// online credentials are never embedded by this crate.
    pub async fn load(&self, track_key: impl Into<String>, url: &str, start_sec: f64) -> Result<(), HifiError> {
        self.load_with_kind(track_key, url, start_sec, "local", true, false).await
    }

    /// Loads a source and records its route kind for state consumers and signal-path reporting.
    pub async fn load_with_kind(
        &self,
        track_key: impl Into<String>,
        url: &str,
        start_sec: f64,
        source_kind: &str,
        paused: bool,
        loop_file: bool,
    ) -> Result<(), HifiError> {
        self.ensure_started().await?;
        let track_key = track_key.into();
        let command =
            build_loadfile_command(url, "replace", start_sec).map_err(|error| HifiError::Ipc(error.to_string()))?;
        {
            let mut shared = lock(&self.shared);
            shared.current = Some(CurrentEntry {
                track_key: track_key.clone(),
                source_kind: source_kind.to_owned(),
                start_sec,
                loaded: false,
            });
            shared.preload = None;
            shared.props.time_pos = Some(start_sec.max(0.0));
            shared.props.paused = paused;
            shared.props.loop_file = loop_file;
            shared.props.eof_reached = false;
            shared.props.audio_params = None;
            shared.props.audio_out_params = None;
            shared.error = None;
            shared.load_error = None;
            shared.recent_logs.clear();
            shared.last_active = Instant::now();
        }
        self.publish();
        // Upstream loads every HiFi source paused first; playback intent is
        // applied only after audio output has really opened. loop-file is the
        // mpv enum value, not the boolean JSON form of the host setting.
        self.client()?.set_property("pause", Value::Bool(paused)).await?;
        // A set-loop-file call landing while this load is still opening mpv
        // supersedes the request's captured value, exactly as upstream reads
        // the session value at send time rather than the request snapshot.
        let loop_file_now = lock(&self.shared).props.loop_file;
        self.client()?.set_property("loop-file", Value::String(if loop_file_now { "inf" } else { "no" }.to_owned())).await?;
        self.client()?.command_values(command).await?;
        self.wait_for_output_or_load_error(&track_key).await
    }

    /// Upstream settles a load only when mpv has really opened audio output (`audio-out-params`).
    /// A negative end-file is classified with the warn/error lines mpv emitted around the open.
    async fn wait_for_output_or_load_error(&self, track_key: &str) -> Result<(), HifiError> {
        let started = Instant::now();
        loop {
            {
                let shared = lock(&self.shared);
                if shared.client.is_none() {
                    return Err(HifiError::NotRunning);
                }
                if let Some(code) = shared.load_error {
                    return Err(HifiError::Load(code));
                }
                let current = shared.current.as_ref().is_some_and(|entry| entry.track_key == track_key);
                if current && shared.props.audio_out_params.is_some() {
                    return Ok(());
                }
            }
            if started.elapsed() >= Duration::from_secs(10) {
                return Err(HifiError::Load(HifiErrorCode::LoadFailed));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Appends the next file for mpv's weak gapless support.
    pub async fn preload_next(&self, track_key: impl Into<String>, url: &str) -> Result<(), HifiError> {
        self.preload_next_with_kind(track_key, url, "local").await
    }

    /// Appends a next file and remembers its route kind so an automatic mpv promotion can be adopted.
    pub async fn preload_next_with_kind(
        &self,
        track_key: impl Into<String>,
        url: &str,
        source_kind: &str,
    ) -> Result<(), HifiError> {
        self.ensure_started().await?;
        // Upstream refuses to append once the current file is at keep-open's
        // end: mpv would carry its pause state into the queued file, so the
        // renderer must use the ordinary load path when playback advances.
        {
            let shared = lock(&self.shared);
            let current_loaded = shared.current.as_ref().is_some_and(|entry| entry.loaded);
            if !current_loaded || shared.props.eof_reached {
                return Err(HifiError::PreloadRefused);
            }
        }
        let command = build_loadfile_command(url, "append", 0.0).map_err(|error| HifiError::Ipc(error.to_string()))?;
        let reply = self.client()?.command_values(command).await?;
        let mpv_id = reply.get("playlist_entry_id").and_then(Value::as_u64);
        lock(&self.shared).preload =
            Some(PreloadEntry { track_key: track_key.into(), source_kind: source_kind.to_owned(), mpv_id });
        Ok(())
    }

    /// Removes a queued gapless file if mpv has not already started it.
    pub async fn clear_next(&self) -> Result<(), HifiError> {
        let playlist = lock(&self.shared).preload.clone();
        if let Some(entry) = playlist {
            let client = self.client()?;
            if let Some(mpv_id) = entry.mpv_id {
                // loadfile returns the playlist-entry id upstream uses. Look
                // up its live index and leave it alone when mpv has already
                // promoted it; removing by fixed position can hit the wrong
                // entry after a replace/append race.
                if let Ok(playlist) = client.get_property("playlist").await
                    && let Some(entries) = playlist.as_array()
                    && let Some((index, item)) = entries.iter().enumerate().find(|(_, item)| {
                        item.get("id").and_then(Value::as_u64) == Some(mpv_id)
                    })
                    && !item.get("current").and_then(Value::as_bool).unwrap_or(false)
                    && !item.get("playing").and_then(Value::as_bool).unwrap_or(false)
                {
                    let _ = client.command_values(vec!["playlist-remove".into(), (index as u64).into()]).await;
                }
            } else {
                let _ = client.command(&["playlist-remove", "1"]).await;
            }
            let mut shared = lock(&self.shared);
            if shared.preload.as_ref().is_some_and(|current| current.track_key == entry.track_key) {
                shared.preload = None;
            }
        }
        Ok(())
    }

    /// mpv's output device table. On Linux the direct ALSA hw entries mpv filters out are
    /// supplemented from /proc exactly as upstream does.
    pub async fn list_devices(&self) -> Result<Vec<HifiDevice>, HifiError> {
        self.ensure_started().await?;
        let value = self.client()?.get_property("audio-device-list").await?;
        let devices = parse_device_list(&value, &self.platform);
        Ok(merge_alsa_hw_devices(devices, alsa_hw_devices(), &self.platform))
    }

    pub async fn pause(&self) -> Result<(), HifiError> {
        self.client()?.set_property("pause", Value::Bool(true)).await?;
        lock(&self.shared).props.paused = true;
        self.publish();
        Ok(())
    }

    pub async fn resume(&self) -> Result<(), HifiError> {
        self.client()?.set_property("pause", Value::Bool(false)).await?;
        lock(&self.shared).props.paused = false;
        lock(&self.shared).last_active = Instant::now();
        self.publish();
        Ok(())
    }

    pub async fn seek(&self, position_sec: f64) -> Result<(), HifiError> {
        let position = position_sec.max(0.0);
        self.client()?.set_property("time-pos", Value::from(position)).await?;
        {
            let mut shared = lock(&self.shared);
            shared.props.time_pos = Some(position);
            shared.last_active = Instant::now();
        }
        self.publish();
        Ok(())
    }

    pub async fn set_loop_file(&self, enabled: bool) -> Result<(), HifiError> {
        // Upstream records the desired value even while mpv is absent or
        // still starting; a concurrent load then reads this session value.
        let client = {
            let mut shared = lock(&self.shared);
            shared.props.loop_file = enabled;
            shared.client.clone()
        };
        if let Some(client) = client {
            client.set_property("loop-file", Value::String(if enabled { "inf" } else { "no" }.to_owned())).await?;
        }
        self.publish();
        Ok(())
    }

    pub async fn stop_entry(&self) -> Result<(), HifiError> {
        if lock(&self.shared).preload.is_some() {
            let _ = self.client()?.command(&["playlist-remove", "1"]).await;
        }
        self.client()?.command(&["stop"]).await?;
        {
            let mut shared = lock(&self.shared);
            shared.current = None;
            shared.preload = None;
            shared.props.time_pos = None;
        }
        self.publish();
        Ok(())
    }

    /// Applies runtime playback settings through IPC. `softwareVolume=false` keeps mpv pinned at 100.
    pub async fn apply_config(&self, config: HifiConfig) -> Result<(), HifiError> {
        *lock(&self.config) = config.clone();
        if let Some(client) = { lock(&self.shared).client.clone() } {
            let volume = if config.software_volume { config.volume.min(100.0) } else { 100.0 };
            client.set_property("volume", Value::from(volume)).await?;
            client.set_property("mute", Value::Bool(config.muted)).await?;
            let device = sanitize_audio_device(Some(&config.audio_device));
            if device == "auto" || self.device_list_contains(&client, &device).await {
                client.set_property("audio-device", Value::from(device.clone())).await?;
                lock(&self.shared).props.audio_device = Some(device);
            }
        }
        self.publish();
        Ok(())
    }

    async fn device_list_contains(&self, client: &MpvIpcClient, wanted: &str) -> bool {
        let Ok(Value::Array(items)) = client.get_property("audio-device-list").await else { return false };
        items.iter().any(|item| item.get("name").and_then(Value::as_str) == Some(wanted))
    }

    pub async fn quit(&self) {
        if let Some(client) = { lock(&self.shared).client.clone() } {
            let _ = client.command(&["quit"]).await;
        }
        if let Some(child) = { lock(&self.shared).child.clone() } {
            let mut child = child.lock().await;
            let _ = child.start_kill();
        }
        {
            let mut shared = lock(&self.shared);
            shared.stopping = true;
            shared.client = None;
            shared.child = None;
            shared.current = None;
            shared.preload = None;
        }
        self.publish();
    }

    fn client(&self) -> Result<MpvIpcClient, HifiError> {
        lock(&self.shared).client.clone().ok_or(HifiError::NotRunning)
    }

    fn spawn_event_task(&self, client: MpvIpcClient) {
        let shared = Arc::clone(&self.shared);
        let state = self.state.clone();
        let mut events = client.subscribe_events();
        tokio::spawn(async move {
            loop {
                let Ok(event) = events.recv().await else { break };
                if event.get("event").and_then(Value::as_str) != Some("property-change") {
                    match event.get("event").and_then(Value::as_str) {
                        Some("log-message") => {
                            let prefix = event.get("prefix").and_then(Value::as_str).map(str::to_owned);
                            let level = event.get("level").and_then(Value::as_str).map(str::to_owned);
                            let text = event.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
                            let mut shared = lock(&shared);
                            shared.recent_logs.push_back((prefix, level, text));
                            while shared.recent_logs.len() > 24 {
                                shared.recent_logs.pop_front();
                            }
                        }
                        Some("end-file") => {
                            let reason = event.get("reason").and_then(Value::as_str);
                            let mut shared = lock(&shared);
                            if reason == Some("error") {
                                let recent_busy = shared.recent_logs.iter().any(|(prefix, level, text)| {
                                    classify_log_line(prefix.as_deref(), level.as_deref(), text)
                                        == Some(HifiErrorCode::DeviceBusy)
                                });
                                let file_error =
                                    event.get("file_error").or_else(|| event.get("fileError")).and_then(Value::as_str);
                                let code = classify_end_file(file_error, recent_busy);
                                shared.load_error = Some(code);
                                shared.error = Some(code.as_str().to_owned());
                            }
                            shared.props.eof_reached = true;
                            if reason != Some("error")
                                && let Some(preload) = shared.preload.take()
                            {
                                shared.current = Some(CurrentEntry {
                                    track_key: preload.track_key,
                                    source_kind: preload.source_kind,
                                    start_sec: 0.0,
                                    loaded: true,
                                });
                                shared.props.time_pos = Some(0.0);
                                shared.props.duration = None;
                                shared.props.eof_reached = false;
                                shared.props.audio_params = None;
                                shared.props.audio_out_params = None;
                            }
                        }
                        _ => {}
                    }
                    let snapshot = snapshot_of(&lock(&shared));
                    let _ = state.send_replace(snapshot);
                    continue;
                }
                let id = event.get("id").and_then(Value::as_u64).unwrap_or(0);
                let data = event.get("data").cloned().unwrap_or(Value::Null);
                {
                    let mut shared = lock(&shared);
                    match observed_properties().get(id.saturating_sub(1) as usize).copied() {
                        Some("time-pos") => shared.props.time_pos = data.as_f64(),
                        Some("pause") => shared.props.paused = data.as_bool().unwrap_or(false),
                        Some("paused-for-cache") => shared.props.paused_for_cache = data.as_bool().unwrap_or(false),
                        Some("duration") => shared.props.duration = data.as_f64(),
                        Some("eof-reached") => shared.props.eof_reached = data.as_bool().unwrap_or(false),
                        Some("audio-params") => shared.props.audio_params = (!data.is_null()).then_some(data),
                        Some("audio-out-params") => shared.props.audio_out_params = (!data.is_null()).then_some(data),
                        Some("current-ao") => shared.props.current_ao = data.as_str().map(str::to_owned),
                        Some("audio-device") => shared.props.audio_device = data.as_str().map(str::to_owned),
                        Some("loop-file") => shared.props.loop_file = loop_file_on(&data),
                        _ => {}
                    }
                    if let Some(current) = &mut shared.current {
                        current.loaded = true;
                    }
                    shared.last_active = Instant::now();
                }
                let snapshot = snapshot_of(&lock(&shared));
                state.send_replace(snapshot);
            }
        });
    }

    fn spawn_clock_task(&self, client: MpvIpcClient) {
        let shared = Arc::clone(&self.shared);
        let state = self.state.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CLOCK_INTERVAL).await;
                if client.is_closed() {
                    break;
                }
                if let Ok(value) = client.get_property("time-pos").await
                    && let Some(position) = value.as_f64()
                {
                    lock(&shared).props.time_pos = Some(position);
                    state.send_replace(snapshot_of(&lock(&shared)));
                }
                let idle = {
                    let shared = lock(&shared);
                    shared.current.is_none() && shared.last_active.elapsed() >= IDLE_EXIT
                };
                if idle {
                    let _ = client.command(&["quit"]).await;
                    break;
                }
            }
        });
    }

    fn spawn_exit_task(&self, child: Arc<tokio::sync::Mutex<Child>>) {
        let shared = Arc::clone(&self.shared);
        let state = self.state.clone();
        tokio::spawn(async move {
            let status = child.lock().await.wait().await;
            let mut shared = lock(&shared);
            let intentional = shared.stopping;
            shared.client = None;
            shared.child = None;
            if !intentional {
                record_crash(&mut shared);
                shared.error = status.err().map(|error| error.to_string());
            }
            let _ = state.send_replace(snapshot_of(&shared));
        });
    }

    fn publish(&self) {
        let snapshot = snapshot_of(&lock(&self.shared));
        self.state.send_replace(snapshot);
    }
}

impl Drop for HifiSession {
    fn drop(&mut self) {
        let child = lock(&self.shared).child.clone();
        if let Some(child) = child
            && let Ok(mut child) = child.try_lock()
        {
            let _ = child.start_kill();
        }
    }
}

fn observed_properties() -> &'static [&'static str] {
    &[
        "time-pos",
        "pause",
        "paused-for-cache",
        "duration",
        "eof-reached",
        "audio-params",
        "audio-out-params",
        "current-ao",
        "audio-device",
        "loop-file",
    ]
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn snapshot_of(shared: &Shared) -> HifiSnapshot {
    let playing_entry = shared.current.is_some();
    let ended = shared.props.eof_reached;
    let status = if shared.error.is_some() {
        HifiStatus::Error
    } else if shared.client.is_none() {
        HifiStatus::Stopped
    } else if !playing_entry {
        HifiStatus::Idle
    } else if ended {
        HifiStatus::Ended
    } else if shared.props.paused {
        HifiStatus::Paused
    } else if shared.current.as_ref().is_some_and(|entry| entry.loaded) {
        HifiStatus::Playing
    } else {
        HifiStatus::Loading
    };
    HifiSnapshot {
        status,
        process_running: shared.child.is_some(),
        circuit_open: shared.circuit_open,
        track_key: shared.current.as_ref().map(|entry| entry.track_key.clone()),
        source_kind: shared.current.as_ref().map(|entry| entry.source_kind.clone()),
        duration_sec: shared.props.duration,
        position_sec: shared
            .props
            .time_pos
            .or(shared.current.as_ref().map(|entry| entry.start_sec))
            .unwrap_or(0.0)
            .max(0.0),
        paused: !playing_entry || shared.props.paused,
        paused_for_cache: shared.props.paused_for_cache,
        loop_file: shared.props.loop_file,
        audio_params: shared.props.audio_params.clone(),
        audio_out_params: shared.props.audio_out_params.clone(),
        current_ao: shared.props.current_ao.clone(),
        audio_device: shared.props.audio_device.clone(),
        error: shared.error.clone(),
    }
}

fn record_crash(shared: &mut Shared) {
    let now = Instant::now();
    while shared.crashes.front().is_some_and(|instant| now.duration_since(*instant) > CRASH_WINDOW) {
        shared.crashes.pop_front();
    }
    shared.crashes.push_back(now);
    if shared.crashes.len() >= CRASH_LIMIT {
        shared.circuit_open = true;
    }
}

fn loop_file_on(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(text) => text != "no",
        _ => false,
    }
}

fn random_hex() -> String {
    let mut bytes = [0_u8; 8];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
        return format!("{:016x}", nanos);
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn ipc_endpoint(platform: &str) -> Result<IpcKind, HifiError> {
    let hex = random_hex();
    if platform == "windows" || platform == "win32" {
        crate::args::build_pipe_name(&hex).map(IpcKind::Pipe).map_err(|error| HifiError::Spawn(error.to_string()))
    } else {
        Ok(IpcKind::Pipe(std::env::temp_dir().join(format!("folia-hifi-{hex}.sock")).to_string_lossy().into_owned()))
    }
}

async fn connect_with_retries(endpoint: &IpcKind) -> Option<MpvIpcClient> {
    let IpcKind::Pipe(path) = endpoint else { return None };
    for _ in 0..CONNECT_ATTEMPTS {
        #[cfg(windows)]
        {
            if let Ok(client) = crate::ipc::connect_named_pipe(path).await {
                return Some(client);
            }
        }
        #[cfg(unix)]
        {
            if let Ok(client) = crate::ipc::connect_unix(std::path::Path::new(path)).await {
                return Some(client);
            }
        }
        tokio::time::sleep(CONNECT_DELAY).await;
    }
    None
}

pub fn exclusive_for_platform(platform: &str, exclusive: bool) -> bool {
    effective_exclusive(platform, exclusive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_breaker_opens_at_three_crashes_in_sixty_seconds() {
        let mut shared = Shared::default();
        record_crash(&mut shared);
        record_crash(&mut shared);
        assert!(!shared.circuit_open);
        record_crash(&mut shared);
        assert!(shared.circuit_open);
    }

    #[test]
    fn snapshots_report_idle_processes_and_positions() {
        let mut shared = Shared::default();
        shared.props.time_pos = Some(12.5);
        assert_eq!(snapshot_of(&shared).status, HifiStatus::Stopped);
        shared.current =
            Some(CurrentEntry { track_key: "track".into(), source_kind: "local".into(), start_sec: 1.0, loaded: true });
        shared.client = None;
        assert_eq!(snapshot_of(&shared).position_sec, 12.5);
    }
    #[test]
    fn mpv_output_occupancy_lines_classify_as_device_busy() {
        assert_eq!(
            classify_log_line(Some("ao/wasapi"), Some("error"), "AUDCLNT_E_DEVICE_IN_USE"),
            Some(HifiErrorCode::DeviceBusy)
        );
        assert_eq!(
            classify_log_line(Some("ao/pipewire"), Some("warn"), "no target node available"),
            Some(HifiErrorCode::DeviceBusy)
        );
        assert_eq!(classify_log_line(Some("ao"), Some("info"), "device busy"), None);
    }

    #[test]
    fn output_open_failure_uses_recent_busy_evidence() {
        assert_eq!(classify_end_file(Some("audio output initialization failed"), true), HifiErrorCode::DeviceBusy);
        assert_eq!(
            classify_end_file(Some("audio output initialization failed"), false),
            HifiErrorCode::DeviceUnavailable
        );
        assert_eq!(classify_end_file(Some("loading failed"), false), HifiErrorCode::SourceUnreachable);
    }
}
