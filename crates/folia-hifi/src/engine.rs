// Integration-facing HiFi engine facade: route decisions, tokenized source registration, mpv session control and signal state.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use folia_core::{PlaybackRoute, Track};
use ring::rand::{SecureRandom, SystemRandom};

use crate::route::{HifiRouteContext, PlaybackKind, playback_kind_of_track, resolve_playback_route};
use crate::runtime::RuntimeStatus;
use crate::session::{HifiConfig, HifiError, HifiSession, HifiSnapshot};
use crate::signal::{
    MpvAudioParams, OutputProbe, SignalMpvState, SignalPath, SignalSettings, SourceSpec, build_signal_path,
};
use crate::source_bridge::{RegisteredSource, SourceBridge, SourceBridgeError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HifiEngineSettings {
    pub enabled: bool,
    pub navidrome_enabled: bool,
    pub supported: bool,
}

impl Default for HifiEngineSettings {
    fn default() -> Self {
        Self { enabled: false, navidrome_enabled: false, supported: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeginOutcome {
    /// The song must stay on the existing Web pipeline.
    Web,
    /// The mpv engine accepted the source.
    Hifi { track_key: String, source: RegisteredSource },
}

#[derive(Debug, thiserror::Error)]
pub enum HifiEngineError {
    #[error(transparent)]
    Session(#[from] HifiError),
    #[error(transparent)]
    Bridge(#[from] SourceBridgeError),
    #[error("the track is not eligible for the HiFi route")]
    NotHifiRoute,
}

/// A second playback engine facade. It deliberately does not own or mutate folia-player; callers decide the route per track start.
pub struct HifiEngine {
    session: HifiSession,
    bridge: SourceBridge,
    settings: Mutex<HifiEngineSettings>,
    runtime: Mutex<Option<RuntimeStatus>>,
    forced_web: Mutex<HashSet<String>>,
}

fn device_busy(error: &HifiError) -> bool {
    matches!(error, HifiError::Load(crate::session::HifiErrorCode::DeviceBusy))
}

impl HifiEngine {
    pub fn new(config: HifiConfig, settings: HifiEngineSettings) -> Result<Self, SourceBridgeError> {
        Ok(Self {
            session: HifiSession::new(config),
            bridge: SourceBridge::start()?,
            settings: Mutex::new(settings),
            runtime: Mutex::new(None),
            forced_web: Mutex::new(HashSet::new()),
        })
    }

    pub fn session(&self) -> &HifiSession {
        &self.session
    }

    pub fn bridge(&self) -> &SourceBridge {
        &self.bridge
    }

    pub fn refresh_runtime(&self) -> RuntimeStatus {
        let status = self.session.runtime_status();
        *lock(&self.runtime) = Some(status.clone());
        status
    }

    pub fn runtime_status(&self) -> RuntimeStatus {
        lock(&self.runtime).clone().unwrap_or_else(|| self.refresh_runtime())
    }

    pub fn set_settings(&self, settings: HifiEngineSettings) {
        *lock(&self.settings) = settings;
    }

    pub fn is_forced_web(&self, song_key: &str) -> bool {
        lock(&self.forced_web).contains(song_key)
    }

    pub fn force_web(&self, song_key: impl Into<String>) {
        lock(&self.forced_web).insert(song_key.into());
    }

    pub fn route_for(&self, kind: PlaybackKind, song_key: &str) -> PlaybackRoute {
        let settings = *lock(&self.settings);
        let runtime = self.runtime_status();
        let runtime_available = runtime.available && runtime.supported;
        resolve_playback_route(
            kind,
            HifiRouteContext {
                supported: settings.supported,
                enabled: settings.enabled,
                navidrome_enabled: settings.navidrome_enabled,
                runtime_available,
                circuit_open: self.session.snapshot().circuit_open,
                forced_web: self.is_forced_web(song_key),
            },
        )
    }

    pub fn route_for_track(&self, track: &Track, song_key: &str) -> PlaybackRoute {
        self.route_for(playback_kind_of_track(track), song_key)
    }

    fn track_key(song_key: &str) -> String {
        let mut bytes = [0_u8; 6];
        let suffix = if SystemRandom::new().fill(&mut bytes).is_ok() {
            bytes.iter().map(|byte| format!("{byte:02x}")).collect()
        } else {
            format!(
                "{:x}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|time| time.as_nanos())
                    .unwrap_or(0)
            )
        };
        format!("{song_key}#{suffix}")
    }

    /// Registers a local file behind a bridge token and loads that tokenized URL into mpv.
    pub async fn begin_local_file(
        &self,
        track: &Track,
        song_key: &str,
        start_sec: f64,
        mime_type: &str,
        loop_file: bool,
    ) -> Result<BeginOutcome, HifiEngineError> {
        if self.route_for_track(track, song_key) != PlaybackRoute::Hifi
            || playback_kind_of_track(track) != PlaybackKind::Local
        {
            return Ok(BeginOutcome::Web);
        }
        let source = self.bridge.register_local_file(&track.path, mime_type)?;
        let track_key = Self::track_key(song_key);
        // Upstream's load request is always paused; play intent is applied
        // only after the output-open settle, never by loading unpaused.
        match self.session.load_with_kind(track_key.clone(), &source.url, start_sec, "local", true, loop_file).await {
            Ok(()) => Ok(BeginOutcome::Hifi { track_key, source }),
            Err(error) => {
                let _ = self.session.stop_entry().await;
                self.bridge.revoke(&source.token);
                if !device_busy(&error) {
                    self.force_web(song_key);
                }
                Err(error.into())
            }
        }
    }

    /// Registers a Navidrome/authenticated remote stream without placing its credentials in mpv process arguments.
    pub async fn begin_remote_stream(
        &self,
        track: &Track,
        song_key: &str,
        stream_url: &str,
        file_name: Option<&str>,
        start_sec: f64,
        loop_file: bool,
    ) -> Result<BeginOutcome, HifiEngineError> {
        if self.route_for_track(track, song_key) != PlaybackRoute::Hifi
            || playback_kind_of_track(track) != PlaybackKind::Navidrome
        {
            return Ok(BeginOutcome::Web);
        }
        let source = self.bridge.register_remote(stream_url, file_name)?;
        let track_key = Self::track_key(song_key);
        match self.session.load_with_kind(track_key.clone(), &source.url, start_sec, "navidrome", true, loop_file).await {
            Ok(()) => Ok(BeginOutcome::Hifi { track_key, source }),
            Err(error) => {
                let _ = self.session.stop_entry().await;
                self.bridge.revoke(&source.token);
                if !device_busy(&error) {
                    self.force_web(song_key);
                }
                Err(error.into())
            }
        }
    }

    /// Preloads a local next file for mpv weak gapless playback. The caller keeps ownership of queue advancement.
    pub async fn preload_next_local(
        &self,
        path: &Path,
        song_key: &str,
        mime_type: &str,
    ) -> Result<(String, RegisteredSource), HifiEngineError> {
        let source = self.bridge.register_local_file(path, mime_type)?;
        let track_key = Self::track_key(song_key);
        if let Err(error) = self.session.preload_next_with_kind(track_key.clone(), &source.url, "local").await {
            self.bridge.revoke(&source.token);
            return Err(error.into());
        }
        Ok((track_key, source))
    }

    /// Preloads a Navidrome original-file stream without exposing its credentials to mpv or logs.
    pub async fn preload_next_remote(
        &self,
        stream_url: &str,
        song_key: &str,
        file_name: Option<&str>,
    ) -> Result<(String, RegisteredSource), HifiEngineError> {
        let source = self.bridge.register_remote(stream_url, file_name)?;
        let track_key = Self::track_key(song_key);
        if let Err(error) = self.session.preload_next_with_kind(track_key.clone(), &source.url, "navidrome").await {
            self.bridge.revoke(&source.token);
            return Err(error.into());
        }
        Ok((track_key, source))
    }

    /// Maps the current mpv snapshot into the pure signal-path verdict. PipeWire probing is optional evidence, never proof of DAC delivery.
    pub fn signal_path(&self, source_spec: Option<&SourceSpec>, probe: Option<&OutputProbe>) -> SignalPath {
        let snapshot = self.session.snapshot();
        let config_exclusive = self.session.config();
        let state = signal_state_from_snapshot(&snapshot, config_exclusive.clone());
        build_signal_path(
            source_spec,
            Some(&state),
            SignalSettings {
                exclusive: config_exclusive.exclusive,
                dsd_mode_dop: config_exclusive.dsd_mode == "dop",
                software_volume: config_exclusive.software_volume,
            },
            probe,
        )
    }
}

fn audio_params(value: &serde_json::Value) -> Option<MpvAudioParams> {
    Some(MpvAudioParams {
        samplerate: value.get("samplerate").and_then(serde_json::Value::as_u64)? as u32,
        channel_count: value
            .get("channel-count")
            .or_else(|| value.get("channelCount"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32,
        channels: value.get("channels").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
        format: value.get("format").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
    })
}

pub fn signal_state_from_snapshot(snapshot: &HifiSnapshot, fallback_config: HifiConfig) -> SignalMpvState {
    SignalMpvState {
        source_kind: snapshot.source_kind.clone(),
        audio_params: snapshot.audio_params.as_ref().and_then(audio_params),
        audio_out_params: snapshot.audio_out_params.as_ref().and_then(audio_params),
        current_ao: snapshot.current_ao.clone(),
        audio_device: snapshot.audio_device.clone(),
        exclusive: fallback_config.exclusive,
        spdif: (fallback_config.dsd_mode == "dop").then(|| "dsd".to_owned()),
        volume: if fallback_config.software_volume { fallback_config.volume } else { 100.0 },
        track: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::OnlineId;

    fn engine() -> HifiEngine {
        let engine = HifiEngine::new(
            HifiConfig::default(),
            HifiEngineSettings { enabled: true, navidrome_enabled: true, supported: true },
        )
        .expect("engine bridge starts");
        *lock(&engine.runtime) = Some(RuntimeStatus {
            available: true,
            supported: true,
            dop_capable: false,
            path: None,
            version: Some("0.41.0".into()),
            raw_version_line: None,
            source: None,
            error_code: None,
            manual_path_rejected: false,
            download: Default::default(),
        });
        engine
    }

    #[test]
    fn route_uses_cached_runtime_and_forced_web_memory() {
        let engine = engine();
        let track =
            Track { online: Some(OnlineId { provider: "navidrome".into(), id: "42".into() }), ..Default::default() };
        assert_eq!(engine.route_for_track(&track, "song"), PlaybackRoute::Hifi);
        engine.force_web("song");
        assert_eq!(engine.route_for_track(&track, "song"), PlaybackRoute::Web);
    }

    #[test]
    fn online_and_disabled_settings_stay_on_web() {
        let engine = engine();
        let online =
            Track { online: Some(OnlineId { provider: "netease".into(), id: "42".into() }), ..Default::default() };
        assert_eq!(engine.route_for_track(&online, "song"), PlaybackRoute::Web);
        engine.set_settings(HifiEngineSettings { enabled: false, navidrome_enabled: true, supported: true });
        let local = Track { path: "x.flac".into(), ..Default::default() };
        assert_eq!(engine.route_for_track(&local, "song"), PlaybackRoute::Web);
    }
}
