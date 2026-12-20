//! Async HiFi mpv engine access for the pull-based rune host.
//!
//! `folia-hifi` owns the faithful mpv/session model. This module only adapts
//! its async methods to rune's frame pump and keeps the source-token lease
//! lifecycle in one place.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use folia_core::{PlaybackRoute, Track};
use folia_hifi::signal::{SignalPath, SourceSpec};
use folia_hifi::{
    BeginOutcome, HifiConfig, HifiEngine, HifiEngineError, HifiEngineSettings, HifiError, RuntimeStatus,
    playback_kind_of_track, source_spec,
};
use folia_hifi::session::HifiErrorCode;
use folia_omni::{NavidromeHifiStream, Omni};
use folia_store::{HifiDsdMode, HifiSettings};

fn wake() {
    if let Some(waker) = crate::SCAN_WAKER.get() {
        waker();
    }
}

struct Job<T> {
    rx: mpsc::Receiver<T>,
    join: tokio::task::JoinHandle<()>,
}

impl<T> Job<T> {
    fn poll(&mut self) -> Option<T> {
        match self.rx.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) | Err(mpsc::TryRecvError::Disconnected) => None,
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.join.abort();
    }
}

#[derive(Debug, Clone)]
pub struct HifiStart {
    pub track_key: String,
    pub source_token: String,
    pub source_spec: SourceSpec,
}

#[derive(Debug, Clone)]
pub struct HifiStartError {
    pub message: String,
    pub device_busy: bool,
}

impl std::fmt::Display for HifiStartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HifiStartError {}

/// Collision-safe playback identity, upstream `getPlaybackSongKey`: local and
/// Navidrome keys are kind-qualified media ids, while custom-source online
/// songs retain the extra `online:<provider>` prefix. The typed Track does
/// not carry upstream's sourceRef object, but these are exactly the kinds it
/// can represent.
pub fn song_key(track: &Track) -> String {
    match playback_kind_of_track(track) {
        folia_hifi::PlaybackKind::Local => format!("local:{}", track.id),
        folia_hifi::PlaybackKind::Navidrome => {
            format!("navidrome:{}", track.online.as_ref().map(|online| online.id.as_str()).unwrap_or_default())
        }
        folia_hifi::PlaybackKind::Online => {
            let online = track.online.as_ref();
            format!(
                "online:{}:{}",
                online.map(|online| online.provider.as_str()).unwrap_or_default(),
                online.map(|online| online.id.as_str()).unwrap_or_default()
            )
        }
        folia_hifi::PlaybackKind::Stage => {
            format!("stage:{}", track.online.as_ref().map(|online| online.id.as_str()).unwrap_or_default())
        }
    }
}

pub fn mime_type(path: &std::path::Path) -> String {
    match path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "opus" => "audio/opus",
        "m4a" | "mp4" => "audio/mp4",
        "aac" => "audio/aac",
        "dsf" | "dff" => "audio/x-dsd",
        _ => "application/octet-stream",
    }
    .to_owned()
}

pub fn config_for(settings: &HifiSettings, volume: f32, muted: bool) -> HifiConfig {
    folia_hifi::select_hifi_engine_config(
        &folia_hifi::HifiPreferenceSnapshot {
            mpv_path: settings.mpv_path.clone(),
            audio_device: settings.audio_device.clone(),
            exclusive: settings.exclusive,
            dsd_mode_dop: settings.dsd_mode == HifiDsdMode::Dop,
            software_volume: settings.software_volume,
        },
        f64::from(volume),
        muted,
    )
}

fn navidrome_source_spec(stream: &NavidromeHifiStream) -> SourceSpec {
    source_spec::navidrome_source_spec(&source_spec::NavidromeSourceFields {
        suffix: stream.suffix.clone(),
        content_type: stream.content_type.clone(),
        bit_rate: stream.bit_rate,
        bit_depth: stream.bit_depth,
        sampling_rate: stream.sampling_rate,
        channel_count: stream.channel_count,
    })
    .signal_spec()
}

/// The mpv engine plus its Tokio executor. Public methods are synchronous
/// frame-pump seams; process control itself stays on runtime workers.
pub struct HifiHost {
    engine: Arc<HifiEngine>,
    runtime: tokio::runtime::Runtime,
    runtime_status: RuntimeStatus,
    settings: HifiSettings,
    start: Option<(String, Job<Result<HifiStart, HifiStartError>>)>,
    stale_start_jobs: Vec<Job<Result<HifiStart, HifiStartError>>>,
    playback_generation: Arc<AtomicU64>,
    loop_file: Arc<AtomicU64>,
    release: Option<Job<()>>,
    lease: Option<HifiStart>,
    devices: Vec<folia_hifi::HifiDevice>,
    devices_error: Option<String>,
    devices_job: Option<Job<Result<Vec<folia_hifi::HifiDevice>, String>>>,
    install_job: Option<Job<folia_hifi::HifiInstallResult>>,
    install_error: Option<String>,
    preload_desired: Option<(String, Instant)>,
    preload_attempted: Option<String>,
    preload: Option<(String, HifiStart)>,
    clearing_preload: Option<HifiStart>,
    preload_job: Option<(String, Job<Result<HifiStart, String>>)>,
    stale_preload_jobs: Vec<Job<Result<HifiStart, String>>>,
    gapless_ops: Arc<tokio::sync::Mutex<()>>,
    gapless_generation: Arc<AtomicU64>,
    config_key: (HifiSettings, u64, bool),
}

impl HifiHost {
    pub fn new(settings: HifiSettings, volume: f32, muted: bool) -> Result<Self, String> {
        if let Ok(dirs) = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }) {
            folia_hifi::runtime::set_runtime_user_data_path(dirs.data.clone());
        }
        let engine_settings = HifiEngineSettings { enabled: settings.enabled, navidrome_enabled: settings.navidrome, supported: true };
        let engine = HifiEngine::new(config_for(&settings, volume, muted), engine_settings).map_err(|error| error.to_string())?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("folia-hifi")
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?;
        let engine = Arc::new(engine);
        let runtime_status = engine.refresh_runtime();
        let config_key = (settings.clone(), volume.to_bits() as u64, muted);
        let host = Self {
            engine,
            runtime,
            runtime_status,
            settings,
            start: None,
            stale_start_jobs: Vec::new(),
            playback_generation: Arc::new(AtomicU64::new(0)),
            loop_file: Arc::new(AtomicU64::new(0)),
            release: None,
            lease: None,
            devices: Vec::new(),
            devices_error: None,
            devices_job: None,
            install_job: None,
            install_error: None,
            preload_desired: None,
            preload_attempted: None,
            preload: None,
            clearing_preload: None,
            preload_job: None,
            stale_preload_jobs: Vec::new(),
            gapless_ops: Arc::new(tokio::sync::Mutex::new(())),
            gapless_generation: Arc::new(AtomicU64::new(0)),
            config_key,
        };
        host.apply_config(volume, muted);
        Ok(host)
    }

    pub fn engine(&self) -> &Arc<HifiEngine> {
        &self.engine
    }

    pub fn runtime_status(&self) -> &RuntimeStatus {
        &self.runtime_status
    }

    pub fn refresh_runtime(&mut self) {
        self.runtime_status = self.engine.refresh_runtime();
    }

    /// Upstream reads mpv's device list only on demand because doing so starts
    /// the mpv control process.
    pub fn refresh_devices(&mut self) {
        self.devices_job = None;
        self.devices_error = None;
        let engine = self.engine.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = engine.session().list_devices().await.map_err(|error| error.to_string());
            let _ = tx.send(result);
            wake();
        });
        self.devices_job = Some(Job { rx, join });
    }

    pub fn pump_devices(&mut self) {
        let Some(job) = self.devices_job.as_mut() else { return };
        let Some(result) = job.poll() else { return };
        self.devices_job = None;
        match result {
            Ok(devices) => {
                self.devices = devices;
                self.devices_error = None;
            }
            Err(error) => self.devices_error = Some(error),
        }
    }

    pub fn devices(&self) -> &[folia_hifi::HifiDevice] {
        &self.devices
    }

    pub fn devices_loading(&self) -> bool {
        self.devices_job.is_some()
    }

    pub fn devices_error(&self) -> Option<&str> {
        self.devices_error.as_deref()
    }

    pub fn install_runtime(&mut self) {
        if self.install_job.is_some() || folia_hifi::installing_now() {
            return;
        }
        self.install_error = None;
        let Ok(dirs) = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" }) else {
            self.install_error = Some("INSTALL_FAILED".to_owned());
            return;
        };
        let data = dirs.data.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = folia_hifi::install_runtime(data, std::env::consts::OS).await;
            let _ = tx.send(result);
            wake();
        });
        self.install_job = Some(Job { rx, join });
    }

    pub fn cancel_install(&mut self) {
        let _ = folia_hifi::cancel_install();
    }

    pub fn pump_install(&mut self) {
        let Some(job) = self.install_job.as_mut() else { return };
        let Some(result) = job.poll() else { return };
        self.install_job = None;
        if result.ok {
            self.install_error = None;
        } else {
            self.install_error = result.error_code.clone();
        }
        // Installation changes detection truth immediately: the downloaded
        // candidate becomes visible to the automatic runtime priority chain.
        self.refresh_runtime();
    }

    pub fn install_error(&self) -> Option<&str> {
        self.install_error.as_deref()
    }

    pub fn install_in_flight(&self) -> bool {
        self.install_job.is_some() || folia_hifi::installing_now()
    }

    pub fn update_settings(&mut self, settings: HifiSettings, volume: f32, muted: bool) {
        let key = (settings.clone(), volume.to_bits() as u64, muted);
        if key == self.config_key {
            return;
        }
        self.config_key = key;
        self.settings = settings;
        self.engine.set_settings(HifiEngineSettings {
            enabled: self.settings.enabled,
            navidrome_enabled: self.settings.navidrome,
            supported: true,
        });
        self.apply_config(volume, muted);
    }

    /// True when no mpv entry/start/stop bookkeeping remains; safe to drop
    /// after the setting has been disabled.
    pub fn idle(&self) -> bool {
        self.start.is_none() && self.release.is_none() && self.lease.is_none()
    }

    pub fn settings_enabled(&self) -> bool {
        self.settings.enabled
    }

    pub fn apply_config(&self, volume: f32, muted: bool) {
        let engine = self.engine.clone();
        let config = config_for(&self.settings, volume, muted);
        let _ = self.runtime.spawn(async move {
            let _ = engine.session().apply_config(config).await;
            wake();
        });
    }

    pub fn route_for_track(&self, track: &Track) -> PlaybackRoute {
        if !self.settings.enabled {
            return PlaybackRoute::Web;
        }
        self.engine.route_for_track(track, &song_key(track))
    }

    fn discard_preloaded_source(&self, start: HifiStart) {
        let engine = self.engine.clone();
        let ops = self.gapless_ops.clone();
        let _ = self.runtime.spawn(async move {
            // hifiGapless.ts serializes preload and clear operations. Removal
            // must then win before the bridge token disappears: revoking first
            // can cut the file underneath a still-queued mpv entry.
            let _guard = ops.lock().await;
            let _ = engine.session().clear_next().await;
            // If removal lost the race and mpv is now on this entry, it is no
            // longer a discarded preload: the adoption path will take over the
            // token as the live lease. Upstream makes the same check before
            // unregistering a clearing slot's file.
            if engine.session().snapshot().track_key.as_deref() != Some(start.track_key.as_str()) {
                engine.bridge().revoke(&start.source_token);
            }
            wake();
        });
    }

    pub fn clear_preload(&mut self) {
        self.gapless_generation.fetch_add(1, Ordering::AcqRel);
        self.preload_desired = None;
        self.preload_attempted = None;
        // Invalidating a request cannot retract a loadfile append that is
        // already in flight. Keep the job alive until its completion is known
        // so a late success is removed and its bridge token revoked instead of
        // leaking inside mpv.
        if let Some((_, job)) = self.preload_job.take() {
            self.stale_preload_jobs.push(job);
        }
        if let Some((_, start)) = self.preload.take() {
            // mpv can already be crossing into this entry while its removal
            // command is in flight. Keep the slot adoptable until the snapshot
            // proves whether promotion happened, upstream's `clearing` slot.
            self.clearing_preload = Some(start.clone());
            self.discard_preloaded_source(start);
        }
    }

    /// Whether upstream's two-second settled desire should now become the one
    /// preload attempt for `pair`. Any change in the desired pair invalidates
    /// the queued source and resets the settle timer, as the React effect does.
    pub fn update_preload_desire(&mut self, pair: Option<&str>) -> bool {
        if self.preload_desired.as_ref().map(|(pair, _)| pair.as_str()) != pair {
            self.clear_preload();
            self.preload_desired = pair.map(|pair| (pair.to_owned(), Instant::now()));
            return false;
        }
        let Some((pair, since)) = self.preload_desired.as_ref() else { return false };
        if self.preload.as_ref().is_some_and(|(ready, _)| ready == pair)
            || self.preload_job.as_ref().is_some_and(|(loading, _)| loading == pair)
            || self.preload_attempted.as_deref() == Some(pair.as_str())
            || since.elapsed() < Duration::from_millis(folia_hifi::GAPLESS_PRELOAD_DELAY_MS)
        {
            return false;
        }
        self.preload_attempted = Some(pair.clone());
        true
    }

    /// Preload the next track through mpv's weak gapless playlist mechanism.
    /// Source resolution mirrors `start` but neither device-handover retries
    /// nor user-facing errors exist upstream: failure simply leaves the next
    /// song to load when the current one ends.
    pub fn start_preload(&mut self, track: &Track, pair: &str, omni: Option<Omni>) {
        let track = track.clone();
        let engine = self.engine.clone();
        let pair = pair.to_owned();
        let song_key = song_key(&track);
        let mime = mime_type(&track.path);
        let navidrome = playback_kind_of_track(&track) == folia_hifi::PlaybackKind::Navidrome;
        let generation = self.gapless_generation.load(Ordering::Acquire);
        let generations = self.gapless_generation.clone();
        let ops = self.gapless_ops.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = async move {
                // React resolves the source outside the serialized operation
                // queue, exactly like loadQueuedSongHifiSource. If the desire
                // changed while that read was in flight the preload call is
                // never made; do the same before any bridge/mpv mutation.
                let resolved = if navidrome {
                    let Some(omni) = omni else { return Err("Navidrome is unavailable".to_owned()) };
                    let Some(online) = track.online.clone() else {
                        return Err("Navidrome song id is missing".to_owned());
                    };
                    let stream = omni.navidrome_hifi_stream(&online.id).await.map_err(|error| error.to_string())?;
                    let spec = navidrome_source_spec(&stream);
                    Some((stream, spec))
                } else {
                    None
                };
                if generations.load(Ordering::Acquire) != generation {
                    return Err("gapless preload cancelled".to_owned());
                }
                let _guard = ops.lock().await;
                if generations.load(Ordering::Acquire) != generation {
                    return Err("gapless preload cancelled".to_owned());
                }
                let (loaded, spec) = if let Some((stream, spec)) = resolved {
                    (engine.preload_next_remote(&stream.url, &song_key, stream.file_name.as_deref()).await, spec)
                } else {
                    let spec = source_spec::read_local_source_spec(&track.path).signal_spec();
                    (engine.preload_next_local(&track.path, &song_key, &mime).await, spec)
                };
                loaded
                    .map(|(track_key, source)| HifiStart {
                        track_key,
                        source_token: source.token,
                        source_spec: spec,
                    })
                    .map_err(|error| error.to_string())
            }
            .await;
            let _ = tx.send(result);
            wake();
        });
        self.preload_job = Some((pair, Job { rx, join }));
    }

    pub fn pump_preload(&mut self) {
        self.pump_stale_starts();
        let mut index = 0;
        while index < self.stale_preload_jobs.len() {
            let result = self.stale_preload_jobs[index].poll();
            let Some(result) = result else {
                index += 1;
                continue;
            };
            self.stale_preload_jobs.remove(index);
            match result {
                Ok(start) => self.discard_preloaded_source(start),
                Err(error) if error == "gapless preload cancelled" => {}
                Err(error) => tracing::warn!(%error, "a superseded HiFi preload failed"),
            }
        }
        let Some((pair, job)) = self.preload_job.as_mut() else { return };
        let Some(result) = job.poll() else { return };
        let pair = pair.clone();
        self.preload_job = None;
        match result {
            Ok(start) => {
                if self.preload_desired.as_ref().is_some_and(|(desired, _)| *desired == pair) {
                    self.preload = Some((pair, start));
                } else {
                    self.discard_preloaded_source(start);
                }
            }
            Err(error) if error == "gapless preload cancelled" => {}
            Err(error) => tracing::warn!(%error, "preloading the next HiFi song failed"),
        }
    }

    /// Adopt the preloaded lease after mpv itself advanced its playlist. The
    /// token must not be revoked: it is now the live source. The previous
    /// lease is retired exactly as a normal replacement would be.
    pub fn adopt_preload(&mut self, track_key: &str) -> bool {
        let start = if self.preload.as_ref().is_some_and(|(_, start)| start.track_key == track_key) {
            self.preload.take().map(|(_, start)| start)
        } else if self.clearing_preload.as_ref().is_some_and(|start| start.track_key == track_key) {
            self.clearing_preload.take()
        } else {
            None
        };
        let Some(start) = start else { return false };
        self.preload_desired = None;
        self.preload_attempted = None;
        self.clearing_preload = None;
        if let Some(previous) = self.lease.replace(start) {
            self.engine.bridge().revoke(&previous.source_token);
        }
        true
    }

    pub fn preload_track_key(&self) -> Option<&str> {
        self.preload
            .as_ref()
            .map(|(_, start)| start.track_key.as_str())
            .or(self.clearing_preload.as_ref().map(|start| start.track_key.as_str()))
    }

    /// Invalidate the current playback attempt without dropping ownership of
    /// an mpv load whose completion may already be racing the invalidation.
    fn retire_start_job(&mut self) {
        self.playback_generation.fetch_add(1, Ordering::AcqRel);
        // Upstream invalidates the attempt but cannot cancel a main-process
        // mpv load already in flight. Keep the job until its outcome is known;
        // the task itself owns the stop/revoke cleanup for a late success.
        if let Some((_, job)) = self.start.take() {
            self.stale_start_jobs.push(job);
        }
    }

    /// Start a HiFi route for `track`. The async job mirrors upstream's
    /// device-handover retries and keeps attempt invalidation inside the load.
    pub fn start(&mut self, track: &Track, start_sec: f64, omni: Option<Omni>, handover_recent: bool) {
        self.retire_start_job();
        let generation = self.playback_generation.load(Ordering::Acquire);
        let generations = self.playback_generation.clone();
        let loop_file_state = self.loop_file.clone();
        let track = track.clone();
        let engine = self.engine.clone();
        let key = song_key(&track);
        let job_key = key.clone();
        let mime = mime_type(&track.path);
        let navidrome = playback_kind_of_track(&track) == folia_hifi::PlaybackKind::Navidrome;
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let result = async move {
                let runtime = engine.refresh_runtime();
                if !runtime.available || !runtime.supported {
                    return Err(HifiStartError { message: "mpv runtime unavailable".to_owned(), device_busy: false });
                }
                let mut retries = if handover_recent { 3 } else { 0 };
                loop {
                    if generations.load(Ordering::Acquire) != generation {
                        return Err(HifiStartError { message: "hifi playback superseded".to_owned(), device_busy: false });
                    }
                    let mut spec = None;
                    let loop_file = loop_file_state.load(Ordering::Acquire) != 0;
                    let begin = if navidrome {
                        let Some(omni) = omni.clone() else {
                            return Err(HifiStartError { message: "Navidrome is unavailable".to_owned(), device_busy: false });
                        };
                        let Some(online) = track.online.clone() else {
                            return Err(HifiStartError { message: "Navidrome song id is missing".to_owned(), device_busy: false });
                        };
                        match omni.navidrome_hifi_stream(&online.id).await {
                            Ok(stream) => {
                                spec = Some(navidrome_source_spec(&stream));
                                engine.begin_remote_stream(&track, &key, &stream.url, stream.file_name.as_deref(), start_sec, loop_file).await
                            }
                            Err(error) => {
                                return Err(HifiStartError { message: error.to_string(), device_busy: false });
                            }
                        }
                    } else {
                        spec = Some(source_spec::read_local_source_spec(&track.path).signal_spec());
                        engine.begin_local_file(&track, &key, start_sec, &mime, loop_file).await
                    };
                    match begin {
                        Ok(BeginOutcome::Hifi { track_key, source }) => {
                            if generations.load(Ordering::Acquire) != generation {
                                // The load won its race after a newer attempt replaced it.
                                // Upstream writes nothing in that case; the Rust host must
                                // additionally undo mpv/bridge ownership because both live
                                // in this process rather than behind Electron IPC.
                                let _ = engine.session().stop_entry().await;
                                engine.bridge().revoke(&source.token);
                                return Err(HifiStartError { message: "hifi playback superseded".to_owned(), device_busy: false });
                            }
                            return Ok(HifiStart {
                                track_key,
                                source_token: source.token,
                                source_spec: spec.unwrap_or_default(),
                            });
                        }
                        Ok(BeginOutcome::Web) => {
                            return Err(HifiStartError { message: "track is not eligible for the HiFi route".to_owned(), device_busy: false });
                        }
                        Err(error) => {
                            let busy = matches!(error, HifiEngineError::Session(HifiError::Load(HifiErrorCode::DeviceBusy)));
                            if busy && retries > 0 {
                                retries -= 1;
                                tokio::time::sleep(Duration::from_millis(1500)).await;
                                continue;
                            }
                            return Err(HifiStartError { message: error.to_string(), device_busy: busy });
                        }
                    }
                }
            }
            .await;
            let _ = tx.send(result);
            wake();
        });
        self.start = Some((job_key, Job { rx, join }));
    }

    pub fn poll_start(&mut self, track_key: &str) -> Option<Result<HifiStart, HifiStartError>> {
        let (_, job) = self.start.as_mut().filter(|(key, _)| key == track_key)?;
        let result = job.poll()?;
        self.start = None;
        Some(result)
    }

    pub fn cancel_start(&mut self) {
        self.retire_start_job();
    }

    fn pump_stale_starts(&mut self) {
        let mut index = 0;
        while index < self.stale_start_jobs.len() {
            let result = self.stale_start_jobs[index].poll();
            let Some(result) = result else {
                index += 1;
                continue;
            };
            self.stale_start_jobs.remove(index);
            if let Ok(start) = result {
                // A success can pass the in-task generation check moments before
                // the UI thread invalidates the attempt. The stale terminal sweep
                // is the second upstream `isCurrentAttempt` gate: because Rust owns
                // mpv in-process, the gate must undo the late ownership too.
                let engine = self.engine.clone();
                self.runtime.spawn(async move {
                    let _ = engine.session().stop_entry().await;
                    engine.bridge().revoke(&start.source_token);
                });
            }
        }
    }

    pub fn accept_start(&mut self, started: HifiStart) {
        if let Some(previous) = self.lease.replace(started) {
            self.engine.bridge().revoke(&previous.source_token);
        }
    }

    pub fn lease(&self) -> Option<&HifiStart> {
        self.lease.as_ref()
    }

    pub fn signal_path(&self) -> SignalPath {
        self.engine.signal_path(self.lease.as_ref().map(|lease| &lease.source_spec), None)
    }

    /// Stop mpv before Web output may reopen. Completion is explicit because
    /// that ordering is the route's mutual-exclusion invariant.
    pub fn begin_release(&mut self) {
        if self.release.is_some() {
            return;
        }
        self.retire_start_job();
        let engine = self.engine.clone();
        let (tx, rx) = mpsc::channel();
        let join = self.runtime.spawn(async move {
            let _ = engine.session().stop_entry().await;
            let _ = tx.send(());
            wake();
        });
        self.release = Some(Job { rx, join });
    }

    pub fn poll_release(&mut self) -> bool {
        let Some(job) = self.release.as_mut() else { return false };
        if job.poll().is_none() {
            return false;
        }
        self.release = None;
        if let Some(lease) = self.lease.take() {
            self.engine.bridge().revoke(&lease.source_token);
        }
        true
    }

    pub fn release_in_flight(&self) -> bool {
        self.release.is_some()
    }

    /// Upstream syncs loop-file live because a change while mpv is still
    /// starting must win over the value captured by the load request.
    pub fn sync_loop_file(&mut self, enabled: bool) {
        let enabled_bits = u64::from(enabled);
        if self.loop_file.swap(enabled_bits, Ordering::AcqRel) == enabled_bits {
            return;
        }
        let engine = self.engine.clone();
        let _ = self.runtime.spawn(async move {
            let _ = engine.session().set_loop_file(enabled).await;
            wake();
        });
    }

    pub fn pause(&self) {
        let engine = self.engine.clone();
        let _ = self.runtime.spawn(async move {
            let _ = engine.session().pause().await;
            wake();
        });
    }

    pub fn resume(&self) {
        let engine = self.engine.clone();
        let _ = self.runtime.spawn(async move {
            let _ = engine.session().resume().await;
            wake();
        });
    }

    pub fn seek(&self, position: f64) {
        let engine = self.engine.clone();
        let _ = self.runtime.spawn(async move {
            let _ = engine.session().seek(position).await;
            wake();
        });
    }

    pub fn snapshot(&self) -> folia_hifi::HifiSnapshot {
        self.engine.session().snapshot()
    }
}

impl crate::state::AppState {
    /// Keep the optional mpv host aligned with the versioned settings domain.
    /// Disabling first flips the route off and keeps the host alive until the
    /// explicit mpv-stop completion has let Web output reopen.
    pub(crate) fn sync_hifi_settings(&mut self) {
        let settings = self.settings.hifi.clone();
        let volume = self.settings.playback.volume;
        let muted = self.settings.playback.muted;
        if self.hifi.is_none() {
            match HifiHost::new(settings.clone(), volume, muted) {
                Ok(host) => self.hifi = Some(host),
                Err(error) => tracing::warn!(%error, "HiFi engine unavailable"),
            }
        }
        if let Some(host) = self.hifi.as_mut() {
            host.update_settings(settings.clone(), volume, muted);
            host.pump_devices();
            host.pump_install();
            host.pump_preload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;

    #[test]
    fn playback_keys_match_upstream_source_ref_shapes() {
        let local = Track { id: 42, path: "song.flac".into(), ..Default::default() };
        assert_eq!(song_key(&local), "local:42");
        let navidrome = Track {
            online: Some(OnlineId { provider: "navidrome".into(), id: "nd-1".into() }),
            ..Default::default()
        };
        assert_eq!(song_key(&navidrome), "navidrome:nd-1");
        let online = Track {
            online: Some(OnlineId { provider: "netease".into(), id: "99".into() }),
            ..Default::default()
        };
        assert_eq!(song_key(&online), "online:netease:99");
        let stage = Track {
            online: Some(OnlineId { provider: "stage".into(), id: "session-1".into() }),
            ..Default::default()
        };
        assert_eq!(song_key(&stage), "stage:session-1");
    }
}
