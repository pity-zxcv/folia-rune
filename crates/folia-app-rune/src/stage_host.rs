//! Desktop Stage-source client supervision.
//!
//! Upstream `usePlayerCapSource` starts the reducer while the desktop Stage mode selects
//! PlayerCap, independently of whether the Stage player is currently on screen. This host owns
//! that process boundary for the rune app; playback-context switching is a separate layer.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use base64::Engine as _;
use folia_stage::{
    NowPlayingEvent, NowPlayingLyricPayload, NowPlayingTrackSnapshot, PlayerCapClientEvent, PlayerCapSessionState,
    SourceClientHandle, SourceConnectionStatus, build_now_playing_content_load_key, clamp_now_playing_time_sec,
    initial_player_cap_session, map_all_lyrics_to_lyric_data, reduce_playercap_event,
    resolve_now_playing_anchor_time, should_apply_now_playing_progress_correction, start_now_playing_client,
    start_playercap_client, StageServerConfig, StageServerHandle, StageServerSnapshot, StageSource,
};
use serde_json::Value;


#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NowPlayingClockState {
    pub base_time_sec: f64,
    pub started_at_ms: Option<f64>,
    pub duration_sec: f64,
}

impl Default for NowPlayingClockState {
    fn default() -> Self {
        Self { base_time_sec: 0.0, started_at_ms: None, duration_sec: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageLyricsClockState {
    pub start_time_sec: f64,
    pub end_time_sec: f64,
    pub base_time_sec: f64,
    pub started_at_ms: Option<f64>,
}

impl Default for StageLyricsClockState {
    fn default() -> Self {
        Self { start_time_sec: 0.0, end_time_sec: 0.0, base_time_sec: 0.0, started_at_ms: None }
    }
}

struct NowPlayingProgressQueryResult {
    generation: u64,
    paused: bool,
    only_if_drifted: bool,
    progress_ms: u64,
    rtt_ms: f64,
}

pub struct StageHost {
    pub player_backend: crate::stage_player_backend::RuneStagePlayerBackend,
    pub player_backend_commands: mpsc::Receiver<crate::stage_player_backend::StagePlayerCommand>,
    pub provider_lookup_sender: mpsc::Sender<crate::stage_player_backend::StageProviderLookupResult>,
    pub provider_lookup_receiver: mpsc::Receiver<crate::stage_player_backend::StageProviderLookupResult>,
    pub player_track_key: Option<String>,
    pub player_queue_key: Option<String>,
    pub player_playback_key: Option<String>,
    player_cap: Option<(SourceClientHandle, mpsc::Receiver<PlayerCapClientEvent>)>,
    player_cap_signature: Option<String>,
    pub player_cap_session: PlayerCapSessionState,
    pub player_cap_connection: SourceConnectionStatus,
    pub player_cap_players: Vec<String>,
    last_all_lyrics: Option<Value>,
    player_cap_basis: Option<&'static str>,
    pub player_cap_song_key: String,
    pub player_cap_song_id: i64,
    pub player_cap_current_song: Value,
    now_playing: Option<(SourceClientHandle, mpsc::Receiver<NowPlayingEvent>)>,
    pub now_playing_connection: SourceConnectionStatus,
    pub now_playing_track: Option<NowPlayingTrackSnapshot>,
    pub now_playing_lyric_payload: Option<NowPlayingLyricPayload>,
    pub now_playing_progress_ms: u64,
    pub now_playing_progress_precise: bool,
    pub now_playing_paused: bool,
    pub now_playing_clock: NowPlayingClockState,
    now_playing_content_key: Option<String>,
    now_playing_query: Option<mpsc::Receiver<NowPlayingProgressQueryResult>>,
    now_playing_query_generation: u64,
    now_playing_last_pause_state: Option<bool>,
    now_playing_last_poll_ms: f64,
    pub now_playing_current_song: Value,
    pub now_playing_lyrics: Option<folia_core::Lyrics>,
    stage_api: Option<StageServerHandle>,
    stage_api_signature: Option<String>,
    pub stage_api_snapshot: Option<StageServerSnapshot>,
    pub stage_api_port: Option<u16>,
    pub stage_api_current_song: Value,
    pub stage_api_lyrics: Option<folia_core::Lyrics>,
    pub stage_api_clock: StageLyricsClockState,
    pub stage_api_playing: bool,
    pub stage_api_duration_sec: f64,
    pub stage_api_media_audio_path: Option<std::path::PathBuf>,
    stage_api_entry_key: Option<String>,
    stage_api_clock_key: Option<String>,
    stage_api_open_ended: bool,
}


impl Default for StageHost {
    fn default() -> Self {
        let (player_backend, player_backend_commands) = crate::stage_player_backend::RuneStagePlayerBackend::channel();
        let (provider_lookup_sender, provider_lookup_receiver) = mpsc::channel();
        Self {
            player_backend,
            player_backend_commands,
            provider_lookup_sender,
            provider_lookup_receiver,
            player_track_key: None,
            player_queue_key: None,
            player_playback_key: None,
            player_cap: None,
            player_cap_signature: None,
            player_cap_session: initial_player_cap_session(),
            player_cap_connection: SourceConnectionStatus::Idle,
            player_cap_players: Vec::new(),
            last_all_lyrics: None,
            player_cap_basis: None,
            player_cap_song_key: String::new(),
            // Upstream initializes the ref to -1 and decrements before assigning the first song.
            player_cap_song_id: -1,
            player_cap_current_song: Value::Null,
            now_playing: None,
            now_playing_connection: SourceConnectionStatus::Idle,
            now_playing_track: None,
            now_playing_lyric_payload: None,
            now_playing_progress_ms: 0,
            now_playing_progress_precise: false,
            now_playing_paused: true,
            now_playing_clock: NowPlayingClockState::default(),
            now_playing_content_key: None,
            now_playing_query: None,
            now_playing_query_generation: 0,
            now_playing_last_pause_state: Some(true),
            now_playing_last_poll_ms: 0.0,
            now_playing_current_song: Value::Null,
            now_playing_lyrics: None,
            stage_api: None,
            stage_api_signature: None,
            stage_api_snapshot: None,
            stage_api_port: None,
            stage_api_current_song: Value::Null,
            stage_api_lyrics: None,
            stage_api_clock: StageLyricsClockState::default(),
            stage_api_playing: false,
            stage_api_duration_sec: 0.0,
            stage_api_media_audio_path: None,
            stage_api_entry_key: None,
            stage_api_clock_key: None,
            stage_api_open_ended: false,
        }
    }
}

impl StageHost {
    pub fn broadcast_player_event(&self, event: &str, payload: Value) {
        if let Some(server) = self.stage_api.as_ref() {
            server.broadcast_player_event(event, payload);
        }
    }

    fn player_cap_signature(settings: &folia_store::StageSettings) -> String {
        format!("{}\u{0}{}", settings.player_cap_host, settings.player_cap_player)
    }

    /// `usePlayerCapSource`'s start/restart condition: desktop Stage mode must select PlayerCap.
    pub fn sync(&mut self, settings: &folia_store::StageSettings) {
        let wanted = settings.mode_enabled && settings.stage_mode_source() == "playercap" && settings.enable_playercap_stage;
        if !wanted {
            self.player_cap = None;
            self.player_cap_signature = None;
            self.player_cap_session = initial_player_cap_session();
            self.player_cap_connection = SourceConnectionStatus::Idle;
            self.player_cap_players.clear();
            self.last_all_lyrics = None;
            self.player_cap_basis = None;
            self.player_cap_song_key.clear();
            self.player_cap_current_song = Value::Null;
            return;
        }
        let signature = Self::player_cap_signature(settings);
        if self.player_cap_signature.as_deref() == Some(signature.as_str()) && self.player_cap.is_some() {
            return;
        }
        let player = (!settings.player_cap_player.is_empty()).then(|| settings.player_cap_player.clone());
        self.player_cap = Some(start_playercap_client(settings.player_cap_host.clone(), player, Duration::from_secs(2)));
        self.player_cap_signature = Some(signature);
        self.player_cap_session = initial_player_cap_session();
        self.player_cap_connection = SourceConnectionStatus::Idle;
        self.player_cap_players.clear();
        self.last_all_lyrics = None;
        self.player_cap_basis = None;
        self.player_cap_song_key.clear();
        self.player_cap_current_song = Value::Null;
    }

    /// Drain queued websocket frames in reception order. `time_basis` and sticky mode are user
    /// settings of the reducer, so changing either restarts interpretation from the next frame,
    /// exactly like upstream's callback dependencies rebuilding the hook subscription.
    pub fn pump_player_cap(&mut self, settings: &folia_store::StageSettings, now_ms: f64) {
        self.sync(settings);
        let Some((_, receiver)) = &self.player_cap else { return };
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        let basis = match settings.player_cap_time_basis {
            folia_store::PlayerCapTimeBasis::Timestamp => "timestamp",
            folia_store::PlayerCapTimeBasis::PlayTime => "play_time",
        };
        if self.player_cap_basis.is_some() && self.player_cap_basis != Some(basis) {
            if let Some(raw) = &self.last_all_lyrics {
                self.player_cap_session.lyrics = map_all_lyrics_to_lyric_data(raw, basis);
            }
        }
        self.player_cap_basis = Some(basis);
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                PlayerCapClientEvent::ConnectionStatus(status) => {
                    self.player_cap_connection = status;
                    self.player_cap_session.connection_status = status_label(status).to_owned();
                }
                PlayerCapClientEvent::ServiceStatus(status) => {
                    self.player_cap_players = service_players(&status);
                }
                PlayerCapClientEvent::Frame(frame) => {
                    if frame.kind == "all_lyrics" {
                        self.last_all_lyrics = Some(frame.data.clone());
                    } else if frame.kind == "player_clear" {
                        if !settings.player_cap_sticky {
                            self.last_all_lyrics = None;
                        }
                    } else if frame.kind == "player_switch" {
                        let to = frame.data.get("to").and_then(Value::as_str).unwrap_or("");
                        if !to.is_empty() || !settings.player_cap_sticky {
                            self.last_all_lyrics = None;
                        }
                    }
                    self.player_cap_session = reduce_playercap_event(
                        &self.player_cap_session,
                        &frame,
                        folia_stage::PlayerCapReduceOptions {
                            time_basis: basis,
                            now_ms,
                            sticky: settings.player_cap_sticky,
                        },
                    );
                }
                PlayerCapClientEvent::Disconnect => {
                    self.player_cap_session.connection_status = "disconnected".to_owned();
                    self.player_cap_connection = SourceConnectionStatus::Disconnected;
                }
            }
        }
    }

    fn reset_stage_api(&mut self) {
        self.stage_api = None;
        self.stage_api_signature = None;
        self.stage_api_snapshot = None;
        self.stage_api_port = None;
        self.stage_api_current_song = Value::Null;
        self.stage_api_lyrics = None;
        self.stage_api_clock = StageLyricsClockState::default();
        self.stage_api_playing = false;
        self.stage_api_duration_sec = 0.0;
        self.stage_api_media_audio_path = None;
        self.stage_api_entry_key = None;
        self.stage_api_clock_key = None;
        self.stage_api_open_ended = false;
    }

    fn generate_stage_token() -> Option<String> {
        let mut bytes = [0_u8; 32];
        getrandom::getrandom(&mut bytes).ok()?;
        Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
    }

    /// Main-process syncStageModeState for the Stage API source.
    /// Returns true when a new bearer token must be persisted.
    pub fn sync_stage_api(
        &mut self,
        settings: &mut folia_store::StageSettings,
        cache_dir: Option<&std::path::Path>,
        data_dir: Option<&std::path::Path>,
    ) -> bool {
        let wanted = settings.mode_enabled && settings.stage_mode_source() == "stage-api";
        if !wanted {
            self.reset_stage_api();
            return false;
        }
        let mut generated = false;
        if settings.api_token.as_deref().map(str::is_empty).unwrap_or(true) {
            if let Some(token) = Self::generate_stage_token() {
                settings.api_token = Some(token);
                generated = true;
            }
        }
        let Some(token) = settings.api_token.clone().filter(|token| !token.is_empty()) else {
            self.reset_stage_api();
            return generated;
        };
        let asset_dir = cache_dir.unwrap_or_else(|| std::path::Path::new(".")).join("stage-assets");
        let connection_file_path = data_dir.map(|dir| {
            let runtime = if std::env::consts::OS == "linux" { std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) } else { None };
            folia_stage::resolve_connection_file_path(std::env::consts::OS, runtime.as_deref(), dir)
        });
        let connection_key = connection_file_path.as_ref().map(|path| path.display().to_string()).unwrap_or_default();
        let signature = format!("{}\u{0}{}\u{0}{}\u{0}{}", settings.api_port, token, asset_dir.display(), connection_key);
        if self.stage_api_signature.as_deref() == Some(signature.as_str()) && self.stage_api.is_some() {
            self.stage_api_snapshot = self.stage_api.as_ref().map(StageServerHandle::snapshot);
            return generated;
        }
        let _ = std::fs::create_dir_all(&asset_dir);
        let mut config = StageServerConfig::new(token, asset_dir);
        config.port = settings.api_port;
        config.player = Arc::new(self.player_backend.clone());
        config.enabled = true;
        config.mode_enabled = true;
        config.source = Some(StageSource::StageApi);
        config.connection_file_path = connection_file_path;
        match StageServerHandle::start(config) {
            Ok(handle) => {
                self.stage_api_port = Some(handle.port());
                self.stage_api_snapshot = Some(handle.snapshot());
                self.stage_api = Some(handle);
                self.stage_api_signature = Some(signature);
            }
            Err(_) => self.reset_stage_api(),
        }
        generated
    }

    fn clear_stage_api_mirror(&mut self) {
        self.stage_api_current_song = Value::Null;
        self.stage_api_lyrics = None;
        self.stage_api_clock = StageLyricsClockState::default();
        self.stage_api_playing = false;
        self.stage_api_duration_sec = 0.0;
        self.stage_api_entry_key = None;
        self.stage_api_clock_key = None;
        self.stage_api_open_ended = false;
    }

    fn sync_stage_api_clock(&mut self, time_sec: f64, end_time_sec: f64, playing: bool, start_time_sec: f64, now_ms: f64) {
        let safe_start = start_time_sec.max(0.0);
        let safe_end = if end_time_sec > 0.0 {
            end_time_sec.max(safe_start)
        } else if self.stage_api_open_ended {
            f64::INFINITY
        } else {
            safe_start
        };
        let safe_time = time_sec.max(safe_start).min(safe_end);
        self.stage_api_clock = StageLyricsClockState {
            start_time_sec: safe_start,
            end_time_sec: safe_end,
            base_time_sec: safe_time,
            started_at_ms: playing.then_some(now_ms),
        };
        self.stage_api_playing = playing;
    }

    pub fn stage_api_display_time(&self, now_ms: f64) -> f64 {
        let clock = self.stage_api_clock;
        let base = if let Some(started) = clock.started_at_ms {
            clock.base_time_sec + ((now_ms - started) / 1000.0).max(0.0)
        } else {
            clock.base_time_sec
        };
        base.max(clock.start_time_sec).min(clock.end_time_sec)
    }

    fn stage_api_format(format: &str) -> folia_lyrics::Format {
        match format {
            "enhanced-lrc" => folia_lyrics::Format::EnhancedLrc,
            "vtt" => folia_lyrics::Format::Vtt,
            "ttml" => folia_lyrics::Format::Ttml,
            "yrc" => folia_lyrics::Format::Yrc,
            "qrc" => folia_lyrics::Format::Qrc,
            "krc" => folia_lyrics::Format::Krc,
            _ => folia_lyrics::Format::Lrc,
        }
    }

    fn typed_from_lyric_data(data: &Value) -> Option<folia_core::Lyrics> {
        let lines = crate::mod_hooks::lines_from_host_json(data.get("lines").unwrap_or(&Value::Null));
        if lines.is_empty() { return None; }
        Some(folia_core::Lyrics {
            lines,
            title: data.get("title").and_then(Value::as_str).map(str::to_owned),
            artist: data.get("artist").and_then(Value::as_str).map(str::to_owned),
            word_timed: data.get("isWordByWord").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    fn parse_detected(content: &str, translation: &str, romanization: &str) -> folia_core::Lyrics {
        folia_lyrics::parse(folia_lyrics::Format::detect(content), content, translation, romanization)
    }

    /// `LocalFileLyricAdapter.parse`: `.fia` first, then the authoritative awlrc container,
    /// explicit `formatHint`, and combined-timeline splitting before content detection.
    fn parse_stage_local_source(source: &Value) -> Option<folia_core::Lyrics> {
        let content = source.get("lrcContent").and_then(Value::as_str).unwrap_or("");
        if content.is_empty() { return None; }
        if let Some(document) = folia_lyrics::parse_fia(content) { return Some(document); }
        let translation_hint = source.get("tLrcContent").and_then(Value::as_str).unwrap_or("");
        let romanization_hint = source.get("rLrcContent").and_then(Value::as_str).unwrap_or("");
        if let Some(container) = folia_lyrics::extract_awlrc_container(content) {
            if container.awlrc.is_some() || container.lrc.is_some() {
                let translation = if !translation_hint.is_empty() { translation_hint.to_owned() } else { container.tlrc.clone().unwrap_or_default() };
                let romanization = if !romanization_hint.is_empty() { romanization_hint.to_owned() } else { container.rlrc.clone().unwrap_or_default() };
                return Some(if let Some(awlrc) = container.awlrc.as_deref() {
                    folia_lyrics::parse_awlrc(awlrc, &translation, &romanization)
                } else {
                    folia_lyrics::parse(folia_lyrics::Format::Lrc, container.lrc.as_deref().unwrap_or_default(), &translation, &romanization)
                });
            }
        }
        let mut main = content.to_owned();
        let mut translation = translation_hint.to_owned();
        let mut romanization = romanization_hint.to_owned();
        let mut format = source.get("formatHint").and_then(Value::as_str).map(Self::stage_api_format).unwrap_or_else(|| folia_lyrics::Format::detect(&main));
        if format != folia_lyrics::Format::Ttml {
            let split = folia_lyrics::split_combined_timeline(&main);
            main = split.main;
            if translation.is_empty() { translation = split.trans; }
            if romanization.is_empty() { romanization = split.romanization; }
            format = source.get("formatHint").and_then(Value::as_str).map(Self::stage_api_format).unwrap_or_else(|| folia_lyrics::Format::detect(&main));
        }
        Some(folia_lyrics::parse(format, &main, &translation, &romanization))
    }

    fn parse_stage_netease_source(source: &Value) -> Option<folia_core::Lyrics> {
        let payload = folia_lyrics::extract_netease_lyric_payload(Some(source));
        if payload.get("isPureMusic").and_then(Value::as_bool).unwrap_or(false) { return None; }
        let yrc = payload.get("yrcLrc").and_then(Value::as_str).filter(|text| !text.is_empty());
        let main = payload.get("mainLrc").and_then(Value::as_str).filter(|text| !text.is_empty());
        let primary = yrc.or(main)?;
        let translation = payload.get("transLrc").and_then(Value::as_str).unwrap_or("");
        let romanization = payload.get("romanizationLrc").and_then(Value::as_str).unwrap_or("");
        let format = if yrc.is_some() { folia_lyrics::Format::Yrc } else { folia_lyrics::Format::detect(primary) };
        let mut lyrics = folia_lyrics::parse(format, primary, translation, romanization);
        if yrc.is_some() { lyrics.word_timed = true; }
        Some(lyrics)
    }

    fn parse_stage_navidrome_source(source: &Value) -> Option<folia_core::Lyrics> {
        if let Some(structured) = source.get("structuredLyrics") {
            if folia_lyrics::is_navidrome_structured_lyric_collection(structured) {
                let parsed = folia_lyrics::parse_navidrome_structured_lyrics_collection(structured, true);
                if let Some(lyrics) = Self::typed_from_lyric_data(&parsed) { return Some(lyrics); }
                let main_entry = folia_lyrics::select_preferred_navidrome_structured_lyric(Some(structured), "main");
                let translation_entry = folia_lyrics::select_preferred_navidrome_structured_lyric(Some(structured), "translation");
                let normalized_main = folia_lyrics::normalize_embedded_structured_lyrics(main_entry.get("line"));
                let translation = if !translation_entry.is_null() {
                    folia_lyrics::normalize_embedded_structured_lyrics(translation_entry.get("line")).main
                } else {
                    normalized_main.translation.clone()
                };
                return Some(Self::parse_detected(&normalized_main.main, &translation, ""));
            }
            if structured.is_object() {
                let parsed = folia_lyrics::parse_navidrome_structured_lyrics(structured, true);
                if let Some(lyrics) = Self::typed_from_lyric_data(&parsed) { return Some(lyrics); }
                let normalized = folia_lyrics::normalize_embedded_structured_lyrics(structured.get("line"));
                return Some(Self::parse_detected(&normalized.main, &normalized.translation, ""));
            }
            if structured.as_array().is_some_and(|rows| !rows.is_empty()) {
                let normalized = folia_lyrics::normalize_embedded_structured_lyrics(Some(structured));
                return Some(Self::parse_detected(&normalized.main, &normalized.translation, ""));
            }
        }
        let plain = source.get("plainLyrics").and_then(Value::as_str).unwrap_or("");
        if plain.is_empty() { return None; }
        let normalized = folia_lyrics::normalize_embedded_lrc_text(plain, "");
        Some(Self::parse_detected(&normalized.main, &normalized.translation, ""))
    }

    fn parse_stage_lyric_source(source: &Value) -> Option<folia_core::Lyrics> {
        let parsed = match source.get("type").and_then(Value::as_str)? {
            "local" => Self::parse_stage_local_source(source)?,
            "qrc" => {
                let content = source.get("qrcContent").and_then(Value::as_str).unwrap_or("");
                if content.trim().is_empty() { return None; }
                folia_lyrics::parse(
                    folia_lyrics::Format::Qrc,
                    content,
                    source.get("translationContent").and_then(Value::as_str).unwrap_or(""),
                    "",
                )
            },
            "embedded" => {
                if let Some(tags) = source.get("usltTags").and_then(Value::as_array).filter(|tags| !tags.is_empty()) {
                    let tags = tags.iter().map(|tag| folia_lyrics::UsltTag {
                        language: tag.get("language").and_then(Value::as_str),
                        descriptor: tag.get("descriptor").and_then(Value::as_str),
                        text: tag.get("text").and_then(Value::as_str).unwrap_or(""),
                    }).collect::<Vec<_>>();
                    folia_lyrics::parse_embedded_uslt(&tags)
                } else {
                    folia_lyrics::parse_embedded(
                        source.get("textContent").and_then(Value::as_str).unwrap_or(""),
                        source.get("translationContent").and_then(Value::as_str).unwrap_or(""),
                    )
                }
            }
            "navidrome" => Self::parse_stage_navidrome_source(source)?,
            "netease" => Self::parse_stage_netease_source(source)?,
            _ => return None,
        };
        renderable_typed_lyrics(parsed)
    }

    fn stage_entry_key(kind: Option<&str>, lyrics: Option<&folia_stage::StageLyricsSession>, media: Option<&folia_stage::StageMediaSession>) -> Option<String> {
        if kind == Some("lyrics") {
            if let Some(session) = lyrics {
                return Some(format!("lyrics::{}::{}::{}", session.updated_at, session.lyric_source.as_ref().and_then(|source| source.get("type")).and_then(Value::as_str).unwrap_or("none"), session.title.as_deref().unwrap_or("")));
            }
        }
        if kind == Some("media") {
            if let Some(session) = media {
                return Some(format!("media::{}::{}::{}", session.id, session.audio_src, session.updated_at));
            }
        }
        None
    }

    fn load_stage_api_lyrics(&mut self, session: &folia_stage::StageLyricsSession, now_ms: f64) {
        let parsed = session.lyric_source.as_ref().and_then(Self::parse_stage_lyric_source);
        let shows_track = session.clock.is_some() || session.duration_ms.is_some() || session.cover_url.is_some() || session.lyric_source.is_none();
        if parsed.is_none() && !shows_track {
            self.clear_stage_api_mirror();
            return;
        }
        let first_start = parsed.as_ref().and_then(|lyrics| lyrics.lines.first()).map(|line| line.start.max(0.0)).unwrap_or(0.0);
        let lyric_end = parsed.as_ref().map(|lyrics| lyrics.lines.iter().map(|line| line.end).fold(first_start, f64::max)).unwrap_or(0.0);
        let duration_sec = session.duration_ms.filter(|duration| *duration > 0).map(|duration| duration as f64 / 1000.0).unwrap_or(0.0);
        let (start, end, resolved_duration) = if session.clock.is_some() {
            (0.0, duration_sec, duration_sec)
        } else {
            let end = lyric_end.max(duration_sec);
            (first_start, end, end)
        };
        let playing = session.clock.map(|clock| !clock.paused).unwrap_or(true);
        let unclamped = session.clock.map(|clock| (clock.position_ms as f64 + if clock.paused { 0.0 } else { (now_ms - clock.sampled_at_ms as f64).max(0.0) }) / 1000.0).unwrap_or(start);
        let initial = if end > 0.0 { unclamped.min(end) } else { unclamped };
        let id = -(session.updated_at.max(1) as i64);
        let title = session.title.as_deref().filter(|value| !value.is_empty())
            .or_else(|| parsed.as_ref().and_then(|lyrics| lyrics.title.as_deref()).filter(|value| !value.is_empty()))
            .unwrap_or("Stage Lyrics");
        let artist = session.artist.as_deref().filter(|value| !value.is_empty())
            .or_else(|| parsed.as_ref().and_then(|lyrics| lyrics.artist.as_deref()).filter(|value| !value.is_empty()))
            .unwrap_or("Stage");
        self.stage_api_current_song = serde_json::json!({
            "id": id,
            "name": title,
            "artists": [{"id": 0, "name": artist}],
            "album": {"id": 0, "name": session.album.as_deref().unwrap_or("Stage"), "coverUrl": session.cover_url},
            "durationMs": (resolved_duration.max(0.0) * 1000.0).floor() as i64,
            "sourceType": "cloud",
            "isStage": true,
            "sourceRef": {"kind":"stage","mediaId":session.updated_at.to_string()},
        });
        self.stage_api_lyrics = parsed;
        self.stage_api_duration_sec = resolved_duration;
        self.stage_api_open_ended = session.clock.is_some() && end <= 0.0;
        self.sync_stage_api_clock(initial, end, playing, start, now_ms);
    }

    fn load_stage_api_media(&mut self, session: &folia_stage::StageMediaSession, now_ms: f64) {
        let source = serde_json::json!({"type":"local","lrcContent":session.lyrics_text,"formatHint":session.lyrics_format});
        let parsed = session.lyrics_text.as_deref().filter(|text| !text.trim().is_empty()).and_then(|_| Self::parse_stage_lyric_source(&source));
        let duration = session.duration_ms.unwrap_or(0) as f64 / 1000.0;
        self.stage_api_current_song = serde_json::json!({
            "id": -((session.updated_at.max(1)) as i64),
            "name": if session.title.is_empty() { "Stage Session" } else { session.title.as_str() },
            "artists": [{"id": 0, "name": if session.artist.is_empty() { "Stage" } else { session.artist.as_str() }}],
            "album": {"id": 0, "name": session.album.as_deref().unwrap_or("Stage"), "coverUrl": session.cover_art_url.as_ref().or(session.cover_url.as_ref())},
            "durationMs": session.duration_ms.unwrap_or(0) as i64,
            "sourceType": "cloud",
            "isStage": true,
            "sourceRef": {"kind":"stage","mediaId":session.id},
        });
        self.stage_api_lyrics = parsed;
        self.stage_api_duration_sec = duration.max(0.0);
        self.stage_api_open_ended = false;
        self.sync_stage_api_clock(0.0, self.stage_api_duration_sec, true, 0.0, now_ms);
    }

    /// Renderer active-entry projection for the loopback Stage API. Entry keys dedupe loads and
    /// external clock updates re-anchor the synthetic clock independently, as upstream does.
    pub fn sync_stage_api_mirror(&mut self, active: bool, now_ms: f64) {
        if !active {
            self.clear_stage_api_mirror();
            return;
        }
        let Some(snapshot) = self.stage_api_snapshot.clone() else {
            self.clear_stage_api_mirror();
            return;
        };
        self.stage_api_media_audio_path = if snapshot.active_entry_kind.as_deref() == Some("media") {
            snapshot.media_audio_path.clone()
        } else {
            None
        };
        let key = Self::stage_entry_key(snapshot.active_entry_kind.as_deref(), snapshot.stage.lyrics_session.as_ref(), snapshot.stage.media_session.as_ref());
        if key != self.stage_api_entry_key {
            self.stage_api_entry_key = key.clone();
            self.stage_api_clock_key = None;
            match (snapshot.active_entry_kind.as_deref(), snapshot.stage.lyrics_session.as_ref(), snapshot.stage.media_session.as_ref()) {
                (Some("lyrics"), Some(session), _) => self.load_stage_api_lyrics(session, now_ms),
                (Some("media"), _, Some(session)) => self.load_stage_api_media(session, now_ms),
                _ => self.clear_stage_api_mirror(),
            }
        }
        if snapshot.active_entry_kind.as_deref() == Some("lyrics") {
            if let Some(session) = snapshot.stage.lyrics_session.as_ref() {
                if let Some(clock) = session.clock {
                    let clock_key = format!("{}:{}:{}:{}:{}", session.updated_at, clock.position_ms, clock.paused, clock.sampled_at_ms, session.duration_ms.unwrap_or(0));
                    if self.stage_api_clock_key.as_deref() != Some(clock_key.as_str()) {
                        self.stage_api_clock_key = Some(clock_key);
                        let duration = session.duration_ms.filter(|duration| *duration > 0).map(|duration| duration as f64 / 1000.0).unwrap_or(0.0);
                        if duration > 0.0 { self.stage_api_open_ended = false; }
                        let end = if duration > 0.0 { duration } else { self.stage_api_clock.end_time_sec };
                        let reported = (clock.position_ms as f64 + if clock.paused { 0.0 } else { (now_ms - clock.sampled_at_ms as f64).max(0.0) }) / 1000.0;
                        let next = if end.is_finite() && end > 0.0 { reported.min(end) } else { reported };
                        self.stage_api_duration_sec = if duration > 0.0 { duration } else { self.stage_api_duration_sec };
                        self.sync_stage_api_clock(next, end, !clock.paused, 0.0, now_ms);
                    }
                }
            }
        }
    }

    fn reset_now_playing(&mut self) {
        self.now_playing = None;
        self.now_playing_connection = SourceConnectionStatus::Idle;
        self.now_playing_track = None;
        self.now_playing_lyric_payload = None;
        self.now_playing_progress_ms = 0;
        self.now_playing_progress_precise = false;
        self.now_playing_paused = true;
        self.now_playing_clock = NowPlayingClockState::default();
        self.now_playing_content_key = None;
        self.now_playing_query = None;
        self.now_playing_query_generation += 1;
        self.now_playing_last_pause_state = Some(true);
        self.now_playing_last_poll_ms = 0.0;
        self.now_playing_current_song = Value::Null;
        self.now_playing_lyrics = None;
    }

    pub fn now_playing_duration_sec(&self) -> f64 {
        ((self.now_playing_track.as_ref().and_then(|track| track.duration_ms))
            .or(self.now_playing_lyric_payload.as_ref().and_then(|lyric| lyric.duration_ms))
            .unwrap_or(0) as f64 / 1000.0).max(0.0)
    }

    /// Upstream `syncNowPlayingClock`: anchors wall-clock extrapolation only while unpaused.
    pub fn sync_now_playing_clock(&mut self, progress_sec: f64, duration_sec: f64, paused: bool, now_ms: f64) {
        let safe_duration = duration_sec.max(0.0);
        self.now_playing_clock = NowPlayingClockState {
            base_time_sec: progress_sec.max(0.0).min(if safe_duration == 0.0 { progress_sec } else { safe_duration }),
            started_at_ms: (!paused).then_some(now_ms),
            duration_sec: safe_duration,
        };
    }

    /// Upstream `getNowPlayingDisplayTime` with the epoch clock substituted for performance.now.
    pub fn now_playing_display_time(&self, now_ms: f64) -> f64 {
        let clock = self.now_playing_clock;
        let Some(started_at_ms) = clock.started_at_ms else {
            return clock.base_time_sec.max(0.0).min(if clock.duration_sec == 0.0 { clock.base_time_sec } else { clock.duration_sec });
        };
        let elapsed = ((now_ms - started_at_ms) / 1000.0).max(0.0);
        let next = clock.base_time_sec + elapsed;
        next.max(0.0).min(if clock.duration_sec == 0.0 { next } else { clock.duration_sec })
    }

    fn apply_now_playing_precise_anchor(&mut self, progress_ms: u64, paused: bool, rtt_ms: f64, only_if_drifted: bool, now_ms: f64) -> bool {
        let duration = self.now_playing_duration_sec();
        let candidate = resolve_now_playing_anchor_time(progress_ms as f64, rtt_ms, paused, duration);
        let display = self.now_playing_display_time(now_ms);
        if only_if_drifted && !should_apply_now_playing_progress_correction(display, candidate) {
            return false;
        }
        self.sync_now_playing_clock(candidate, duration.max(candidate), paused, now_ms);
        true
    }

    fn fetch_now_playing_progress_once() -> Option<(u64, f64)> {
        let started = std::time::Instant::now();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        runtime.block_on(async {
            let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build().ok()?;
            let response = client.get(folia_stage::NOW_PLAYING_PROGRESS_QUERY_URL).send().await.ok()?;
            if !response.status().is_success() { return None; }
            let payload = response.json::<Value>().await.ok()?;
            let progress_ms = folia_stage::parse_now_playing_progress_response_ms(payload.get("progress")?)?;
            Some((progress_ms, started.elapsed().as_secs_f64() * 1000.0))
        })
    }

    fn start_now_playing_progress_query(&mut self, paused: bool, only_if_drifted: bool) {
        self.now_playing_query_generation += 1;
        let generation = self.now_playing_query_generation;
        let (sender, receiver) = mpsc::channel();
        self.now_playing_query = Some(receiver);
        std::thread::spawn(move || {
            if let Some((progress_ms, rtt_ms)) = Self::fetch_now_playing_progress_once() {
                let _ = sender.send(NowPlayingProgressQueryResult { generation, paused, only_if_drifted, progress_ms, rtt_ms });
            }
        });
    }

    fn pump_now_playing_progress_queries(&mut self, active: bool, now_ms: f64) {
        let mut results = Vec::new();
        if let Some(receiver) = &self.now_playing_query {
            while let Ok(result) = receiver.try_recv() { results.push(result); }
        }
        for result in results {
            if result.generation == self.now_playing_query_generation {
                let _ = self.apply_now_playing_precise_anchor(result.progress_ms, result.paused, result.rtt_ms, result.only_if_drifted, now_ms);
            }
        }
        let has_content = self.now_playing_track.is_some() || self.now_playing_lyric_payload.is_some() || self.now_playing_progress_ms != 0;
        let previous_pause = self.now_playing_last_pause_state.replace(self.now_playing_paused);
        if previous_pause.is_some_and(|previous| previous != self.now_playing_paused) && has_content {
            self.start_now_playing_progress_query(self.now_playing_paused, false);
        }
        if !active || self.now_playing_paused {
            self.now_playing_last_poll_ms = 0.0;
            return;
        }
        if self.now_playing_last_poll_ms == 0.0 {
            // window.setInterval first fires after the interval, not when the effect is installed.
            self.now_playing_last_poll_ms = now_ms;
        } else if now_ms - self.now_playing_last_poll_ms >= folia_stage::NOW_PLAYING_PROGRESS_POLL_INTERVAL_MS as f64 {
            self.now_playing_last_poll_ms = now_ms;
            self.start_now_playing_progress_query(false, true);
        }
    }

    /// `NowPlayingProvider` lifecycle and event reduction. The provider starts whenever the
    /// desktop source is selected, even before the Stage playback context is entered.
    pub fn pump_now_playing(&mut self, settings: &folia_store::StageSettings, now_ms: f64, active: bool) {
        let wanted = settings.mode_enabled && settings.stage_mode_source() == "now-playing";
        if !wanted {
            self.reset_now_playing();
            return;
        }
        if self.now_playing.is_none() {
            self.now_playing = Some(start_now_playing_client("ws://localhost:9863/api/ws/lyric", Duration::from_secs(2)));
            self.now_playing_connection = SourceConnectionStatus::Connecting;
        }
        let mut events = Vec::new();
        if let Some((_, receiver)) = &self.now_playing {
            while let Ok(event) = receiver.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                NowPlayingEvent::ConnectionStatus(status) => self.now_playing_connection = status,
                NowPlayingEvent::Track(track) => {
                    self.now_playing_track = track;
                    let display = self.now_playing_display_time(now_ms);
                    let duration = self.now_playing_duration_sec();
                    self.sync_now_playing_clock(display, duration.max(display), self.now_playing_paused, now_ms);
                }
                NowPlayingEvent::Lyric(lyric) => {
                    self.now_playing_lyric_payload = lyric;
                    let display = self.now_playing_display_time(now_ms);
                    let duration = self.now_playing_duration_sec();
                    self.sync_now_playing_clock(display, duration.max(display), self.now_playing_paused, now_ms);
                }
                NowPlayingEvent::PauseState(paused) => {
                    self.now_playing_paused = paused;
                    let duration = self.now_playing_duration_sec();
                    let display = clamp_now_playing_time_sec(
                        self.now_playing_display_time(now_ms),
                        if duration == 0.0 { self.now_playing_display_time(now_ms) } else { duration },
                    );
                    self.sync_now_playing_clock(display, duration.max(display), paused, now_ms);
                }
                NowPlayingEvent::Progress { progress_ms, precise, .. } => {
                    self.now_playing_progress_ms = progress_ms;
                    self.now_playing_progress_precise = precise;
                    if precise {
                        let _ = self.apply_now_playing_precise_anchor(progress_ms, self.now_playing_paused, 0.0, true, now_ms);
                    }
                }
            }
        }
    }

    fn parse_now_playing_lyrics(payload: &NowPlayingLyricPayload) -> Option<folia_core::Lyrics> {
        let value = serde_json::to_value(payload).ok()?;
        let source = folia_lyrics::build_now_playing_lyric_source(&value);
        if source.is_null() {
            return None;
        }
        let translation = source.get("tLrcContent").or_else(|| source.get("translationContent")).and_then(Value::as_str).unwrap_or("");
        let parsed = match source.get("type").and_then(Value::as_str) {
            Some("qrc") => folia_lyrics::parse(
                folia_lyrics::Format::Qrc,
                source.get("qrcContent").and_then(Value::as_str).unwrap_or(""),
                translation,
                "",
            ),
            Some("local") => {
                let format = match source.get("formatHint").and_then(Value::as_str).unwrap_or("lrc") {
                    "enhanced-lrc" => folia_lyrics::Format::EnhancedLrc,
                    "vtt" => folia_lyrics::Format::Vtt,
                    "yrc" => folia_lyrics::Format::Yrc,
                    "ttml" => folia_lyrics::Format::Ttml,
                    _ => folia_lyrics::Format::Lrc,
                };
                folia_lyrics::parse(format, source.get("lrcContent").and_then(Value::as_str).unwrap_or(""), translation, "")
            }
            _ => return None,
        };
        renderable_typed_lyrics(parsed)
    }

    /// The active-context content-load effect: content keys dedupe reloads, lyrics are parsed,
    /// and the fallback SongResult receives upstream's Date.now-derived negative id.
    pub fn sync_now_playing_mirror(&mut self, active: bool, now_ms: f64) {
        if !active {
            return;
        }
        let key = build_now_playing_content_load_key(self.now_playing_track.as_ref(), self.now_playing_lyric_payload.as_ref());
        let Some(key) = key else { return };
        if self.now_playing_content_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.now_playing_content_key = Some(key);
        let parsed = self.now_playing_lyric_payload.as_ref().and_then(Self::parse_now_playing_lyrics);
        let duration_sec = self.now_playing_duration_sec().max(0.0);
        let timeline_end = parsed.as_ref().map(|lyrics| lyrics.lines.iter().map(|line| line.end).fold(0.0, f64::max)).unwrap_or(0.0);
        let resolved_duration = if duration_sec > 0.0 { duration_sec } else { timeline_end };
        let track = self.now_playing_track.as_ref();
        let payload = self.now_playing_lyric_payload.as_ref();
        let title = track.map(|track| track.title.as_str()).filter(|value| !value.is_empty())
            .or_else(|| payload.map(|lyric| lyric.title.as_str()).filter(|value| !value.is_empty()))
            .unwrap_or("Now Playing");
        let artist = track.map(|track| track.artist.as_str()).filter(|value| !value.is_empty())
            .or_else(|| payload.map(|lyric| lyric.artist.as_str()).filter(|value| !value.is_empty()))
            .unwrap_or("Now Playing");
        let album = track.map(|track| track.album.clone()).unwrap_or_default();
        let cover = track.and_then(|track| track.cover_url.clone());
        let media_id = track.and_then(|track| track.id.clone()).unwrap_or_else(|| format!("{title}|{artist}"));
        self.now_playing_current_song = serde_json::json!({
            "id": -((now_ms.floor() as i64).max(1)),
            "name": title,
            "artists": [{"id": 0, "name": artist}],
            "album": {"id": 0, "name": if album.is_empty() { "Now Playing" } else { album.as_str() }, "coverUrl": cover.filter(|value| !value.is_empty())},
            "durationMs": (resolved_duration.max(0.0) * 1000.0).floor() as i64,
            "sourceType": "cloud",
            "isStage": true,
            "sourceRef": {"kind":"stage","mediaId":media_id},
        });
        self.now_playing_lyrics = parsed;
    }

    /// The passive PlayerCap mirror's stable negative song id and exact online-song DTO shape.
    /// `active` is upstream's `activePlaybackContext === 'stage'` effect guard.
    pub fn sync_player_cap_mirror(&mut self, active: bool) {
        if !active {
            return;
        }
        let track = &self.player_cap_session.track;
        let lyrics = &self.player_cap_session.lyrics;
        if track.is_null() && lyrics.is_null() && self.player_cap_session.active_player.is_some() {
            return;
        }
        let key = format!(
            "{}|{}|{}",
            track.get("title").and_then(Value::as_str).unwrap_or(""),
            track.get("name").and_then(Value::as_str).unwrap_or(""),
            track.get("artist").and_then(Value::as_str).unwrap_or("")
        );
        if key != self.player_cap_song_key {
            self.player_cap_song_key = key.clone();
            self.player_cap_song_id -= 1;
        }
        self.player_cap_current_song = if !track.is_null() || !lyrics.is_null() {
            let duration_ms = (self.player_cap_session.clock.duration_sec.max(0.0) * 1000.0).floor() as i64;
            serde_json::json!({
                "id": self.player_cap_song_id,
                "name": track.get("name").and_then(Value::as_str).filter(|value| !value.is_empty())
                    .or_else(|| track.get("title").and_then(Value::as_str)).unwrap_or("PlayerCap"),
                "artists": [{"id": 0, "name": track.get("artist").and_then(Value::as_str).unwrap_or("")}],
                "album": {
                    "id": 0,
                    "name": "",
                    "coverUrl": track.get("coverUrl").and_then(Value::as_str).filter(|value| !value.is_empty()),
                },
                "durationMs": duration_ms,
                "sourceType": "cloud",
                "isStage": true,
                "sourceRef": {"kind":"stage","mediaId":key},
            })
        } else {
            Value::Null
        };
    }
}


fn renderable_typed_lyrics(lyrics: folia_core::Lyrics) -> Option<folia_core::Lyrics> {
    (!lyrics.lines.is_empty()
        && lyrics.lines.iter().any(|line| {
            !line.text.trim().is_empty() || line.translation.as_deref().is_some_and(|text| !text.trim().is_empty())
        }))
    .then_some(lyrics)
}

fn status_label(status: SourceConnectionStatus) -> &'static str {
    match status {
        SourceConnectionStatus::Idle => "idle",
        SourceConnectionStatus::Probing => "probing",
        SourceConnectionStatus::Connecting => "connecting",
        SourceConnectionStatus::Connected => "connected",
        SourceConnectionStatus::Disconnected => "disconnected",
        SourceConnectionStatus::Unreachable => "unreachable",
        SourceConnectionStatus::Error => "error",
    }
}

fn service_players(status: &Value) -> Vec<String> {
    status
        .get("player_support")
        .and_then(Value::as_array)
        .map(|players| players.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_source_resets_session_and_uses_upstream_status_labels() {
        let mut host = StageHost::default();
        host.player_cap_session.connection_status = "connected".to_owned();
        host.player_cap_players.push("one".to_owned());
        host.sync(&folia_store::StageSettings::default());
        assert_eq!(host.player_cap_session, initial_player_cap_session());
        assert_eq!(host.player_cap_connection, SourceConnectionStatus::Idle);
        assert!(host.player_cap_players.is_empty());
        assert_eq!(status_label(SourceConnectionStatus::Unreachable), "unreachable");
    }

    #[test]
    fn service_status_reads_player_names() {
        assert_eq!(service_players(&serde_json::json!({"player_support":["a","b",3]})), vec!["a", "b"]);
    }
    #[test]
    fn precise_anchor_force_and_drift_modes_match_upstream() {
        let mut host = StageHost::default();
        host.now_playing_track = Some(NowPlayingTrackSnapshot {
            id: None,
            title: "Song".to_owned(),
            artist: String::new(),
            album: String::new(),
            cover_url: None,
            duration_ms: Some(10_000),
            is_video: None,
            is_advertisement: None,
        });
        host.sync_now_playing_clock(1.0, 10.0, false, 1000.0);
        assert!(!host.apply_now_playing_precise_anchor(1050, false, 0.0, true, 1000.0), "small drift is skipped in poll/progress mode");
        assert!(host.apply_now_playing_precise_anchor(1050, false, 0.0, false, 1000.0), "pause/resume boundary queries are not drift-gated");
        assert_eq!(host.now_playing_clock.base_time_sec, 1.05);
        assert!(host.apply_now_playing_precise_anchor(1000, false, 200.0, false, 1000.0));
        assert_eq!(host.now_playing_clock.base_time_sec, 1.1, "unpaused queries add half the measured RTT");
        assert!(host.apply_now_playing_precise_anchor(2000, true, 200.0, false, 1000.0));
        assert_eq!(host.now_playing_clock.base_time_sec, 2.0, "paused queries do not add RTT");
    }
}

#[cfg(test)]
mod stage_api_tests {
    use super::*;

    #[test]
    fn stage_api_lifecycle_generates_token_starts_server_and_removes_connection_file() {
        let root = std::env::temp_dir().join(format!("folia-stage-host-{}", std::process::id()));
        let cache = root.join("cache");
        let data = root.join("data");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let mut settings = folia_store::StageSettings { mode_enabled: true, api_port: 0, ..folia_store::StageSettings::default() };
        settings.set_stage_mode_source("stage-api");
        let mut host = StageHost::default();
        assert!(host.sync_stage_api(&mut settings, Some(&cache), Some(&data)));
        assert_eq!(settings.api_token.as_deref().map(str::len), Some(43));
        assert!(host.stage_api_port.is_some());
        let connection = data.join("stage/connection.json");
        assert!(connection.exists());
        assert!(!host.sync_stage_api(&mut settings, Some(&cache), Some(&data)), "existing token is reused");
        settings.mode_enabled = false;
        assert!(!host.sync_stage_api(&mut settings, Some(&cache), Some(&data)));
        assert!(host.stage_api_port.is_none());
        assert!(!connection.exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
