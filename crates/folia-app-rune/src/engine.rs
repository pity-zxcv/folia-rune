//! The Stage 6 engine adapter: `folia_player::Player` behind the
//! [`PlaybackSource`] seam, replacing the mock clock with the real decoder
//! thread, output device and analyser tap.
//!
//! Scope of this slice (the rest is documented in RUNE-MIGRATION.md):
//! local file playback only — no casting, omni providers, automix, stem
//! mixing, normalization or DSP settings wiring yet. What IS wired: load +
//! play on track change, pause/resume/seek routing, volume from settings,
//! and the per-frame status/audio-frame pump.
//!
//! Ownership: the adapter lives in `AppState` as an `Option` because opening
//! an output device can fail (headless machines, no audio hardware) and the
//! headless tests must keep the mock clock. `run()` enables it; tests don't.

use std::path::PathBuf;

use folia_core::AudioInput;
use folia_omni::OmniError;
use folia_player::{Player, PlayerState};

use crate::playback::PlaybackView;

/// One online preparation failure waiting for the queue owner: upstream's
/// `OnlineFailure` case id (folia-omni `online_failure.rs`) plus the raw text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlinePlaybackFailure {
    pub case: &'static str,
    pub message: String,
}

/// Upstream `onlineFailureOf`/`mediaFailureOf` classification for the port's
/// typed omni error: refusal cases that stop playback vs unplayable / transport
/// failures.
pub fn classify_online_failure(error: &OmniError) -> &'static str {
    match error {
        OmniError::SubscriptionRequired => "subscription-required",
        OmniError::SignedOut => "sign-in-needed",
        OmniError::Unavailable => "audio-unplayable",
        OmniError::CustomSourceUnavailable => "not-configured",
        OmniError::AudioTimeout(_) | OmniError::Http(_) => "unreachable",
        OmniError::Response(message) => {
            let message = message.to_lowercase();
            if message.contains("preview") {
                "preview-only"
            } else if message.contains("region") || message.contains("country") {
                "region-restricted"
            } else if message.contains("purchase") || message.contains("paid") {
                "purchase-required"
            } else if message.contains("subscription") || message.contains("member") {
                "subscription-required"
            } else if message.contains("sign in") || message.contains("sign-in") || message.contains("signed out") || message.contains("login") {
                "sign-in-needed"
            } else if message.contains("taken down") || message.contains("unavailable") || message.contains("not playable") {
                "audio-unplayable"
            } else if message.contains("timed out") || message.contains("network") || message.contains("request failed") {
                "unreachable"
            } else {
                "unknown"
            }
        }
        OmniError::Unsupported(_) => "not-configured",
        _ => "unknown",
    }
}

/// The audio-shaping slice of the settings the adapter applies, in one
/// comparable snapshot: when any of these change in the settings domains
/// the next pump re-applies them — the same live effect as upstream's
/// usePlaybackAudioBridge subscribing to the settings stores.
#[derive(Clone, PartialEq)]
struct AppliedAudio {
    equalizer: folia_player::Parameters,
    crossfeed: folia_player::CrossfeedStrength,
    speed: f32,
}

impl AppliedAudio {
    fn of(audio: &folia_store::AudioSettings, playback: &folia_store::PlaybackSettings) -> Self {
        let crossfeed = match audio.crossfeed {
            folia_store::CrossfeedStrength::Off => folia_player::CrossfeedStrength::Off,
            folia_store::CrossfeedStrength::Light => folia_player::CrossfeedStrength::Light,
            folia_store::CrossfeedStrength::Strong => folia_player::CrossfeedStrength::Strong,
        };
        Self {
            equalizer: folia_player::Parameters::of(&audio.equalizer),
            crossfeed,
            speed: playback.speed,
        }
    }
}

pub struct EngineAdapter {
    player: Player,
    /// The track id the engine currently holds, and its path — the reload
    /// check mirrors the iced controller: same id is the same song.
    loaded: Option<(i64, PathBuf)>,
    applied_audio: Option<AppliedAudio>,
    /// The transition armed into the decoder: the incoming track's id and
    /// path once `preload_input_with_plan` has been sent. Cleared on any
    /// explicit track change (the decoder's Load already drops the lane)
    /// and consumed by `complete_handoff` when the blend finishes.
    armed: Option<(i64, PathBuf)>,
    /// The live stem mixer controller (upstream useStemMixer), ticked from
    /// the pump exactly as the iced host's playback tick does.
    stem_controller: crate::stem_mixer::Controller,
    /// The stem mixer settings last pushed into the player — re-applied on
    /// change only, since configure queues a command onto the mixer thread.
    applied_stem: Option<folia_core::StemMixerSettings>,
    /// Bumped on every explicit seek; the controller re-arms failed tracks
    /// on a seek exactly as upstream's seeked listener does.
    seek_revision: u64,
    /// Session-restore state: the first load after priming starts at the
    /// saved position. Without launch autoplay it stays paused; HiFi goes
    /// further and defers the mpv load itself so the output device stays closed.
    restore_position: Option<(f64, bool)>,
    /// The cinema room-sound host, created lazily on the first sync with
    /// the cache directory — upstream initializes it at app start; the lazy
    /// init here differs only in timing, not semantics.
    room_sound: Option<crate::room_sound::RoomSoundHost>,
    /// The volume-balance play in flight (upstream balancePlay), plus the
    /// persisted learnings, loaded lazily on the first auto-mode pump.
    balance_play: Option<crate::balance::Play>,
    balance_records: Option<crate::balance::Records>,
    /// The normalization mode last pushed to the player. Owned by the pump
    /// now: ReplayGain 'auto' means the balance subsystem drives the
    /// loudness gain and the lanes stay neutral, exactly as upstream folds
    /// every compensation into the one replayGain node the balance writes.
    applied_normalization: Option<folia_player::NormalizationMode>,
    last_maintain_error: Option<String>,
    /// The online track currently being prepared/played. Upstream keeps this
    /// as the abortable audio task plus `activeInput`; rune polls the host's
    /// channel job once per frame.
    online_track: Option<i64>,
    /// Whether the current online track is deliberately stopped because its source is not enabled.
    online_blocked: bool,
    active_input: Option<AudioInput>,
    /// One online preparation failure waiting for the queue owner to apply
    /// upstream's failure traversal.
    online_failure: Option<OnlinePlaybackFailure>,
    /// Upstream lastAudioRecoverySourceRef keyed per playback start: the track
    /// (by id) whose audio resolution already had its one fresh-address retry.
    /// A first failure re-asks the platform once (tokens expire between resolve
    /// and play); a second failure of the same start is told and the retry stops.
    recovery_retried: Option<i64>,
    /// The track keyed to the HiFi start job/route. Unlike `loaded`, this is
    /// the desired mpv route, not proof that mpv has accepted it yet.
    hifi_track: Option<String>,
    /// A device-busy song held on the HiFi route without retrying every frame.
    hifi_busy: Option<String>,
    /// A paused session restore whose mpv load is deliberately deferred until
    /// the first play/seek intent, so startup does not hold an exclusive DAC.
    hifi_deferred: Option<String>,
    /// A deferred restore whose first seek/play intent has explicitly asked
    /// for the paused mpv load; distinct from launch restoration deferral.
    hifi_force_load: bool,
    /// Queue-end replay is armed after mpv has been stopped deliberately:
    /// the track remains on the HiFi route, but must not reload until play.
    hifi_queue_end: Option<String>,
    /// Web output is deliberately closed while mpv owns the device.
    web_output_yielded: bool,
    web_left_at: Option<std::time::Instant>,
}

/// upstream `getSourceState(providerId) === 'enabled'`: absent entries default enabled,
/// while both matching-only and disabled entries are hidden from playback.
fn source_shown(provider: &str, states: &std::collections::BTreeMap<String, String>) -> bool {
    states.get(provider).is_none_or(|state| state == "enabled")
}

impl EngineAdapter {
    pub fn active_clip_start_ms(&self) -> f64 {
        self.active_input.as_ref().and_then(|input| input.clip_start_ms).unwrap_or(0.0).max(0.0)
    }

    pub fn new() -> Result<Self, folia_player::PlayerError> {
        Ok(Self {
            player: Player::new()?,
            loaded: None,
            restore_position: None,
            applied_audio: None,
            armed: None,
            room_sound: None,
            stem_controller: crate::stem_mixer::Controller::default(),
            applied_stem: None,
            seek_revision: 0,
            balance_play: None,
            balance_records: None,
            last_maintain_error: None,
            applied_normalization: None,
            online_track: None,
            online_blocked: false,
            active_input: None,
            online_failure: None,
            recovery_retried: None,
            hifi_track: None,
            hifi_busy: None,
            hifi_deferred: None,
            hifi_force_load: false,
            hifi_queue_end: None,
            web_output_yielded: false,
            web_left_at: None,
        })
    }

    /// Pause while playing, resume otherwise — the capsule toggle. Mirrors
    /// the iced controller's transport semantics: with nothing loaded there
    /// is nothing to toggle (the caller gates on `current().is_some()`).
    pub fn toggle(&mut self, view: &PlaybackView) {
        match view.status().state {
            PlayerState::Playing => self.player.pause(),
            _ => self.player.resume(),
        }
    }

    /// Directional transport for the palette's Play/Pause commands —
    /// upstream's commands never toggle.
    /// Non-destructive callback/decoder counters (playback-stall diagnosis).
    pub fn diag_counters(&self) -> (u64, u64, bool) {
        self.player.diag_counters()
    }

    pub fn resume(&mut self) {
        self.player.resume();
    }

    pub fn pause(&mut self) {
        self.player.pause();
    }

    pub fn seek_to(&mut self, seconds: f64) {
        self.player.seek(seconds);
        self.seek_revision = self.seek_revision.wrapping_add(1);
    }

    /// Restart the loaded track from zero — loop-one replay and re-activation
    /// of the already-loaded song. The reload check keys on the track id, so
    /// a same-id "change" never re-decodes; replay is the explicit path.
    pub fn replay(&mut self) {
        self.player.seek(0.0);
        self.player.resume();
        self.seek_revision = self.seek_revision.wrapping_add(1);
    }

    /// Prime the session restore: the next track load starts at `position`
    /// seconds and does not auto-play.
    pub fn prime_restore(&mut self, position: f64, auto_play: bool) {
        self.restore_position = Some((position, auto_play));
    }

    fn yield_web_output(&mut self) {
        self.player.yield_output();
        if !self.web_output_yielded {
            self.web_left_at = Some(std::time::Instant::now());
        }
        self.web_output_yielded = true;
    }

    fn resume_web_output(&mut self) {
        if !self.web_output_yielded {
            return;
        }
        self.web_output_yielded = false;
        if let Err(error) = self.player.resume_output() {
            tracing::warn!(%error, "Web audio output resume failed");
        }
    }

    /// Whether the mpv route currently owns the playback surface.
    pub fn hifi_active(&self) -> bool {
        self.hifi_track.is_some() || self.web_output_yielded
    }

    /// A user retry after a device-busy hold, or the first play of a deferred
    /// restore: forget the desired mpv song so the next pump starts it once at
    /// the visible clock position, rather than retrying every frame.
    pub fn retry_hifi(&mut self, position: Option<f64>) {
        if let Some(position) = position {
            self.restore_position = Some((position, true));
        }
        self.hifi_busy = None;
        self.hifi_deferred = None;
        self.hifi_force_load = true;
        self.hifi_queue_end = None;
        self.hifi_track = None;
    }

    /// Gapless adoption swaps the host lease without a begin job; reconcile
    /// the adapter's song-key memory so the next pump does not reload the
    /// track mpv is already playing.
    pub fn note_hifi_track(&mut self, song_key: String) {
        self.hifi_queue_end = None;
        self.hifi_track = Some(song_key);
        self.hifi_busy = None;
    }

    /// Remember that this HiFi track reached the queue end and mpv was then
    /// stopped to release the device. The song key stays current for the
    /// route, but the ordinary reconciliation must not resurrect playback.
    pub fn arm_hifi_queue_end(&mut self, song_key: String) {
        self.hifi_queue_end = Some(song_key.clone());
        self.hifi_track = Some(song_key);
        self.hifi_busy = None;
        self.hifi_deferred = None;
    }

    pub fn hifi_deferred_is(&self, song_key: &str) -> bool {
        self.hifi_deferred.as_deref() == Some(song_key)
    }

    pub fn hifi_busy_is(&self, song_key: &str) -> bool {
        self.hifi_busy.as_deref() == Some(song_key)
    }

    /// Load a deferred restored track without play intent. Upstream's seek
    /// path starts that load paused; unlike launch restoration it is no longer
    /// deferred once the intent exists.
    pub fn load_deferred_hifi(&mut self, position: f64) {
        self.restore_position = Some((position, false));
        self.hifi_busy = None;
        self.hifi_deferred = None;
        self.hifi_force_load = true;
        self.hifi_queue_end = None;
        self.hifi_track = None;
    }

    /// The analysis models directory for the stem separation scheduler,
    /// handed down once at startup — upstream's model discovery.
    pub fn set_stem_models(&mut self, models: std::path::PathBuf) {
        self.stem_controller.set_models(models);
    }

    /// A cloneable handle to the controller's shared separation scheduler —
    /// upstream runs the automix window preparer and the live mixer on the
    /// one worker. Spawns on first use, so a machine that never uses stems
    /// pays nothing.
    pub fn stem_scheduler(&mut self) -> Option<folia_analysis::stem_mixer::StemScheduler> {
        self.stem_controller.scheduler()
    }

    /// The one-line stem mixer status of the audio effect window.
    pub fn stem_mixer_phase(&self) -> crate::stem_mixer::StemMixerPhase {
        self.stem_controller.phase()
    }

    pub fn set_normalization(&self, mode: folia_player::NormalizationMode) {
        self.player.set_normalization(mode);
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.player.set_volume(volume.clamp(0.0, 1.0));
    }

    pub fn set_playback_fade(&mut self, enabled: bool) {
        self.player.set_transport_fade_enabled(enabled);
    }

    /// Arm a planned transition into the next queue track. Idempotent per
    /// track: re-arming the same incoming id is a no-op so the host can ask
    /// every frame without restarting the decoder's preparation.
    pub fn arm_transition(
        &mut self,
        track_id: i64,
        path: PathBuf,
        plan: folia_player::automix::planner::TransitionPlan,
        crossfade_seconds: f64,
    ) {
        if self.armed.as_ref().map(|armed| armed.0) == Some(track_id) {
            return;
        }
        self.player.preload_input_with_plan(AudioInput::from(path.clone()), crossfade_seconds, None, Some(plan));
        self.armed = Some((track_id, path));
    }

    /// Drop any armed transition — the queue moved under the plan, or the
    /// master switch turned off mid-track.
    pub fn disarm_transition(&mut self) {
        if self.armed.take().is_some() {
            self.player.clear_preload();
        }
    }

    pub fn transition_cue(&self) -> Option<(u64, f64, f64, f64, bool, u64)> {
        self.player.transition_cue()
    }

    /// Consume one online-source preparation failure. The queue owner advances
    /// with its consecutive-failure budget exactly as upstream `fail()`.
    pub fn take_online_failure(&mut self) -> Option<OnlinePlaybackFailure> {
        self.online_failure.take()
    }

    pub fn cue_flush_epoch(&self) -> u64 {
        self.player.cue_flush_epoch()
    }

    pub fn handoff_serial(&self) -> u64 {
        self.player.handoff_serial()
    }

    /// The blend finished and the incoming track is now the audible one:
    /// adopt the armed identity as what the engine holds so the pump's
    /// reload check does not re-decode the song already playing. Returns
    /// the armed track id for the host's queue advance.
    pub fn complete_handoff(&mut self) -> Option<i64> {
        let armed = self.armed.take()?;
        self.loaded = Some(armed.clone());
        Some(armed.0)
    }

    /// The per-frame pump: reconcile the engine with the view's track, then
    /// push the authoritative status and analyser frame back. Pumped from
    /// `visualizer_scene` — the one place already called with `&mut` state
    /// every drawn frame. While the shell does not draw (occlusion, Game
    /// Mode) nothing pumps, but nothing reads the view either.
    /// The cinema acoustics sync — scene_sound.rs semantics over the frame
    /// pump. `active` is the caller's AND of the cinema scene selection and
    /// the room-sound toggle; the rune window is always the now-playing
    /// surface, so upstream's `playing_page` conjunct is constant true.
    pub fn sync_room_sound(
        &mut self,
        active: bool,
        seat: Option<&str>,
        output: folia_core::RoomOutput,
        cache_dir: &std::path::Path,
    ) {
        let host = self.room_sound.get_or_insert_with(|| crate::room_sound::RoomSoundHost::new(cache_dir.to_path_buf()));
        host.sync(&mut self.player, active, seat, output);
    }

    /// The online preparation slice of the pump. Upstream's abortable prepare
    /// task settles independent of rendering; the rune shell therefore needs
    /// this half on the transport poll as well as on drawn frames. The method
    /// is idempotent — a frame-side second call observes the same job key and
    /// an empty completion channel.
    pub fn pump_online_audio(
        &mut self,
        view: &mut PlaybackView,
        playback: &folia_store::PlaybackSettings,
        source_states: &std::collections::BTreeMap<String, String>,
        online: Option<&mut crate::online_host::OnlineHost>,
    ) -> bool {
        // Online playback: upstream starts an abortable prepare task, stops
        // the decoded deck while it resolves, then loads the returned
        // progressive-download AudioInput. Rune keeps the same order with a
        // channel job polled here. `online_track` double-checks the job key
        // because a stale completion must never overwrite a newer activation.
        let mut online_mode = false;
        if let Some(host) = online {
            if let Some(track) = view.current().filter(|track| track.online.is_some()).cloned() {
                online_mode = true;
                let source_shown = track
                    .online
                    .as_ref()
                    .is_none_or(|online| source_shown(&online.provider, source_states));
                if !source_shown {
                    // upstream omni.isSourceSwitchedOn: matching-only and disabled sources never play,
                    // even from a kept cache copy. They stay registered for matching, but this shell
                    // simply leaves the deck stopped until the source is enabled again.
                    if !self.online_blocked {
                        host.cancel_audio();
                        self.player.stop();
                        self.loaded = None;
                        self.armed = None;
                        self.active_input = None;
                        self.online_track = Some(track.id);
                        self.online_blocked = true;
                    }
                } else {
                if self.online_blocked {
                    self.online_blocked = false;
                    self.online_track = None;
                }
                if self.online_track != Some(track.id) {
                    host.cancel_audio();
                    host.start_audio(&track, playback.audio_quality);
                    self.player.stop();
                    self.loaded = None;
                    self.armed = None;
                    self.active_input = None;
                    self.online_track = Some(track.id);
                }
                if let Some(result) = host.poll_audio(track.id) {
                    match result {
                        Ok(input) => {
                            self.recovery_retried = None;
                            self.active_input = Some(input.clone());
                            let restore = self.restore_position.take();
                            let position = restore.map(|(position, _)| position).unwrap_or(0.0);
                            self.player.load_input_at_with_gain(input.clone(), position, track.replay_gain);
                            // The online delivery resolves after the activation,
                            // but the restore contract is the local branch's
                            // verbatim: upstream brings the session back PAUSED
                            // unless folia_auto_play_on_launch is on, no matter
                            // how late the prepared media lands. A plain
                            // activation carries no restore and keeps playing.
                            if restore.is_some_and(|(_, auto_play)| !auto_play) {
                                self.player.pause();
                            }
                            self.loaded = Some((track.id, input.path.clone()));
                        }
                        Err(error) => {
                            if self.recovery_retried != Some(track.id) {
                                // Upstream recoverOnlinePlaybackSource: the first failure asks the
                                // platform for a fresh address once. Omni's cache serves a still-valid
                                // copy; an expired-token resolution mints a new one.
                                tracing::warn!(track = %track.display_name(), %error, "online track failed; attempting source recovery");
                                self.recovery_retried = Some(track.id);
                                self.online_track = None;
                            } else {
                                tracing::warn!(track = %track.display_name(), %error, "online track unavailable after recovery");
                                self.player.stop();
                                self.loaded = None;
                                self.active_input = None;
                                self.recovery_retried = None;
                                self.online_failure = Some(OnlinePlaybackFailure {
                                    case: classify_online_failure(&error),
                                    message: error.to_string(),
                                });
                            }
                        }
                    }
                }
                }
            } else if self.online_track.take().is_some() {
                host.cancel_audio();
                self.active_input = None;
                self.online_blocked = false;
            }
        }
        online_mode
    }

    pub fn pump(
        &mut self,
        view: &mut PlaybackView,
        wall_ms: f64,
        audio: &folia_store::AudioSettings,
        playback: &folia_store::PlaybackSettings,
        profiles: &std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Option<folia_player::automix::TrackProfile>>>>,
        source_states: &std::collections::BTreeMap<String, String>,
        mut online: Option<&mut crate::online_host::OnlineHost>,
        hifi: Option<&mut crate::hifi_host::HifiHost>,
    ) {
        let wanted_audio = AppliedAudio::of(audio, playback);
        let wanted_speed = wanted_audio.speed;
        if self.applied_audio.as_ref() != Some(&wanted_audio) {
            self.player.set_equalizer(wanted_audio.equalizer);
            self.player.set_crossfeed(wanted_audio.crossfeed);
            self.player.set_speed(wanted_audio.speed);
            self.applied_audio = Some(wanted_audio);
        }
        // The output device follows the setting — upstream useAudioOutputDevice
        // re-sinks the live audio context on the picked device (system default
        // when unset). The port reopens the pipeline on the named CPAL device;
        // the decoder thread survives the reopen, so playback continues.
        let wanted_device = if audio.output_device.is_empty() { None } else { Some(audio.output_device.as_str()) };
        if self.player.output_device() != wanted_device
            && let Err(error) = self.player.reopen_output(wanted_device)
        {
            tracing::warn!(%error, "output device reopen failed");
        }
        // The iced shell's per-tick maintain_output, upstream's device-follow
        // behavior the explicit pick alone does not cover: when nothing is
        // picked the output follows the OS default device, an unplugged device
        // reopens on recovery, and the stream rate follows the source. The
        // device check inside is rate-limited; the error log is deduped so a
        // persistent failure does not spam every frame.
        if let Err(error) = self.player.maintain_output() {
            let text = error.to_string();
            if self.last_maintain_error.as_deref() != Some(text.as_str()) {
                tracing::warn!(%error, "output maintenance failed");
                self.last_maintain_error = Some(text);
            }
        } else {
            self.last_maintain_error = None;
        }
        // Normalization ownership: upstream's 'auto' is the volume balance,
        // a whole subsystem that writes the one gain node itself — the lanes
        // stay neutral so the meter and the correction never measure their
        // own effect. The other modes keep the lane gain they always had.
        let lane_mode = match audio.replay_gain_mode {
            folia_store::ReplayGainMode::Auto | folia_store::ReplayGainMode::Off => folia_player::NormalizationMode::Off,
            folia_store::ReplayGainMode::Track => folia_player::NormalizationMode::Track,
            folia_store::ReplayGainMode::Album => folia_player::NormalizationMode::Album,
        };
        if self.applied_normalization != Some(lane_mode) {
            self.player.set_normalization(lane_mode);
            self.applied_normalization = Some(lane_mode);
        }
        // HiFi route arbitration precedes every Web/online load: mpv and the
        // decoded engine must never own the output device together. The mpv
        // stop completion is therefore the only point where Web output may
        // reopen, exactly as upstream's HifiReleaseFinished message.
        let omni_handle = online.as_ref().map(|host| host.omni().clone());
        let current_for_route = view.current().cloned();
        let mut hifi_mode = false;
        let mut waiting_hifi_release = false;
        if let Some(host) = hifi {
            host.sync_loop_file(matches!(playback.repeat, folia_core::Repeat::One));
            let route_hifi = current_for_route
                .as_ref()
                .is_some_and(|track| host.route_for_track(track) == folia_core::PlaybackRoute::Hifi);
            if route_hifi && !host.release_in_flight() {
                let track = current_for_route.clone().unwrap_or_default();
                hifi_mode = true;
                if let Some(online_host) = online.as_deref_mut()
                    && self.online_track.take().is_some()
                {
                    online_host.cancel_audio();
                    self.active_input = None;
                }
                if !self.web_output_yielded {
                    self.player.stop();
                    self.yield_web_output();
                }
                let hifi_key = crate::hifi_host::song_key(&track);
                if self.hifi_queue_end.as_deref() != Some(hifi_key.as_str())
                    && self.hifi_track.as_deref() != Some(hifi_key.as_str())
                {
                    self.hifi_queue_end = None;
                    host.cancel_start();
                    let restore = self.restore_position.take();
                    let force_load = self.hifi_force_load;
                    self.hifi_force_load = false;
                    let start = restore.map(|(position, _)| position).unwrap_or(0.0);
                    if restore.is_some_and(|(_, auto_play)| !auto_play) && !force_load {
                        // Upstream defers a paused HiFi restore instead of
                        // opening mpv's output device at launch. The track and
                        // clock are visible immediately; first play re-enters
                        // this branch through retry_hifi with an explicit
                        // auto-playing restore position.
                        let start = folia_hifi::hifi_load_start_sec(
                            start,
                            (track.duration > 0.0).then_some(track.duration),
                        );
                        self.hifi_track = Some(hifi_key.clone());
                        self.hifi_deferred = Some(hifi_key.clone());
                        self.hifi_busy = None;
                        self.loaded = None;
                        self.armed = None;
                        self.active_input = None;
                        view.apply_status(folia_player::Status {
                            state: PlayerState::Paused,
                            position: start,
                            duration: track.duration,
                        });
                    } else {
                        let auto_play = restore.map(|(_, auto_play)| auto_play).unwrap_or(true);
                        let handover_recent =
                            self.web_left_at.is_some_and(|at| at.elapsed() <= std::time::Duration::from_secs(6));
                        host.start(&track, start, omni_handle.clone(), handover_recent);
                        self.hifi_track = Some(hifi_key.clone());
                        self.hifi_deferred = None;
                        self.hifi_busy = None;
                        self.loaded = None;
                        self.armed = None;
                        self.active_input = None;
                        view.apply_status(folia_player::Status {
                            state: if auto_play { PlayerState::Playing } else { PlayerState::Paused },
                            position: start,
                            duration: track.duration,
                        });
                    }
                }
                if let Some(result) = host.poll_start(&hifi_key) {
                    match result {
                        Ok(started) => {
                            host.accept_start(started);
                            // mpv loads paused upstream. Playback intent is the
                            // live intent at settle time: pausing during the
                            // load must not be overridden by a stale start request.
                            if view.status().state == PlayerState::Playing {
                                host.resume();
                            }
                            self.hifi_busy = None;
                        }
                        Err(error) => {
                            let key = crate::hifi_host::song_key(&track);
                            if error.device_busy && std::env::consts::OS != "linux" {
                                tracing::warn!(%error, "HiFi output device busy; holding the track on the HiFi route");
                                self.hifi_busy = Some(key);
                                view.apply_status(folia_player::Status {
                                    state: PlayerState::Paused,
                                    position: view.status().position,
                                    duration: track.duration,
                                });
                            } else {
                                tracing::warn!(%error, "HiFi playback failed; falling back to Web engine");
                                host.engine().force_web(key);
                                self.hifi_busy = None;
                                self.hifi_deferred = None;
                                self.hifi_queue_end = None;
                                self.hifi_track = None;
                                self.restore_position = Some((view.status().position, true));
                                // A failed begin has already awaited mpv's
                                // stop inside the engine; upstream reopens
                                // Web output immediately rather than waiting
                                // for another release job.
                                self.resume_web_output();
                                hifi_mode = false;
                            }
                        }
                    }
                }
                if let Some(_lease) = host.lease() {
                    let snapshot = host.snapshot();
                    let state = match snapshot.status {
                        folia_hifi::HifiStatus::Playing | folia_hifi::HifiStatus::Loading | folia_hifi::HifiStatus::Starting => {
                            PlayerState::Playing
                        }
                        folia_hifi::HifiStatus::Paused | folia_hifi::HifiStatus::Idle => PlayerState::Paused,
                        folia_hifi::HifiStatus::Ended => PlayerState::Ended,
                        folia_hifi::HifiStatus::Error => PlayerState::Failed,
                        folia_hifi::HifiStatus::Stopped => PlayerState::Idle,
                    };
                    view.apply_status(folia_player::Status {
                        state,
                        position: snapshot.position_sec,
                        duration: snapshot.duration_sec.unwrap_or(track.duration),
                    });
                }
            }

            if !hifi_mode {
                self.hifi_deferred = None;
                self.hifi_queue_end = None;
                if self.hifi_track.take().is_some() {
                    host.cancel_start();
                    host.begin_release();
                } else if host.lease().is_some() && !host.release_in_flight() {
                    host.begin_release();
                }
                if host.release_in_flight() {
                    waiting_hifi_release = true;
                    if host.poll_release() {
                        self.resume_web_output();
                        waiting_hifi_release = false;
                        self.web_left_at = None;
                    }
                }
            }
        }
        if hifi_mode || waiting_hifi_release {
            // mpv owns audible output, so the decoded player's analyser is
            // intentionally silent and automix/stem/balance bookkeeping must
            // not advance against its stopped clock.
            view.set_audio(folia_core::AudioFrame::SILENT);
            view.automix_handoff_progress = None;
            view.blend_outgoing_position = None;
            return;
        }
        let online_mode = self.pump_online_audio(view, playback, source_states, online.as_mut().map(|host| &mut **host));
        let wanted = view.current().map(|track| (track.id, track.path.clone()));
        if !online_mode && wanted != self.loaded {
            match &wanted {
                Some((_, path)) => {
                    match self.restore_position.take() {
                        // Session restore: load at the saved position, paused.
                        Some((position, auto_play)) => {
                            self.player.load_input_at(AudioInput::from(path.clone()), position);
                            // folia_auto_play_on_launch: the restored session
                            // resumes by itself — upstream arms autoplay
                            // before the source lands, same effect here.
                            // `load_input_at` always starts the clock, so the
                            // paused restore must re-pause explicitly:
                            // upstream brings the session back PAUSED unless
                            // the setting is on.
                            if auto_play {
                                self.player.resume();
                            } else {
                                self.player.pause();
                            }
                        }
                        // Track change means "play this now" — the host only sets
                        // a track as an activation. Load and start immediately,
                        // exactly as the iced controller's play path does.
                        None => {
                            self.player.load_input(AudioInput::from(path.clone()));
                            self.player.resume();
                        }
                    }
                }
                None => self.player.stop(),
            }
            self.loaded = wanted;
            self.active_input = None;
            // Any change the reconcile itself performs is an explicit track
            // change (activation, skip, stop): the armed plan no longer
            // describes the future. The decoder's Load has already dropped
            // the lane; this drops the bookkeeping.
            self.armed = None;
        }
        // The live stem mixer (upstream useStemMixer): settings re-apply on
        // change, then the controller follows the playhead on this pump,
        // exactly as the iced host's playback tick does. The media gain is
        // unity: upstream mirrors the lane's replaygain scale here, and the
        // rust player applies normalization inside the decode chain without
        // exposing the scale — a documented approximation that is exact
        // whenever normalization is off (the default).
        let stem_settings = audio.stem_mixer.normalized();
        if self.applied_stem.as_ref() != Some(&stem_settings) {
            self.player.set_stem_mixer(stem_settings, 1.0);
            self.applied_stem = Some(stem_settings);
        }
        let mut status = self.player.status();
        if status.duration <= 0.0
            && let Some(track) = view.current().filter(|track| track.duration > 0.0)
        {
            // Streaming WebM/Opus can omit the container duration even when the
            // catalog row knows it exactly; keep the catalog length until the
            // decoder can publish a real one.
            status.duration = track.duration;
        }
        let playing = status.state == PlayerState::Playing;
        {
            let head = (status.position * crate::stem_mixer::STEM_RATE).max(0.0) as usize;
            let duration = (status.duration > 0.0).then_some((status.duration * crate::stem_mixer::STEM_RATE) as usize);
            let input = self
                .active_input
                .clone()
                .or_else(|| view.current().map(|track| AudioInput::from(track.path.clone())));
            let local_file = view.current().is_some_and(|track| track.online.is_none());
            self.stem_controller.tick(crate::stem_mixer::TickContext {
                player: Some(&mut self.player),
                head,
                duration,
                input,
                local_file,
                enabled: stem_settings.enabled,
                automix: audio.transition_mode == folia_store::TransitionMode::Automix,
                // Upstream bypasses on speed or transpose; rune has no
                // transpose control, so speed alone decides.
                bypassed: (wanted_speed - 1.0).abs() > f32::EPSILON,
                playing,
                seek_revision: self.seek_revision,
            });
        }
        // The volume balance (upstream 智能平衡, ReplayGain 'auto'): the meter
        // drains every frame, the play advances on the media clock, whole
        // plays are learned, and the reading tiers decide the one gain.
        self.player.drain_balance_meter();
        let auto = audio.replay_gain_mode == folia_store::ReplayGainMode::Auto;
        if !auto {
            if self.balance_play.take().is_some() {
                // Upstream's reset: switching the balance off forgets the
                // play; the gain returns to neutral with it.
                self.player.set_loudness_gain_db(0.0);
            }
        } else if let Some(track) = view.current() {
            let key = format!("{}", track.path.display());
            if self.balance_records.is_none() {
                let dirs = folia_store::AppDirs::new(if cfg!(debug_assertions) { "Folia-rust-dev" } else { "Folia-rust" });
                self.balance_records = Some(crate::balance::Records::load(
                    &dirs.map(|dirs| dirs.data).unwrap_or_else(|_| std::path::PathBuf::from(".")),
                ));
            }
            let track_duration = (status.duration > 0.0).then_some(status.duration);
            // A new song, or a loop back to the start of the same one:
            // upstream keys the play on the song and starts it again when the
            // deck comes round — the rust adaptation keys on the path and the
            // decoder's own wrap, seen as the position falling back near zero.
            let wrapped = self.balance_play.as_ref().is_some_and(|play| {
                play.key == key
                    && track_duration.is_some_and(|duration| {
                        play.to >= duration - 2.0 && status.position <= 2.0 && status.position < play.to
                    })
            });
            let new_song = self.balance_play.as_ref().is_none_or(|play| play.key != key);
            if new_song || wrapped {
                // Close the play that just ended: the meter's measurement of
                // it is only worth keeping when it heard the song whole.
                if let Some(closed) = self.balance_play.take() {
                    if !closed.key.is_empty() {
                        let (loudness, peak) = {
                            let meter = self.player.balance_meter();
                            (meter.loudness(), meter.peak())
                        };
                        if let (Some(duration), Some(records)) = (closed.duration, self.balance_records.as_mut()) {
                            if closed.why_not_whole(loudness, peak, duration).is_none() {
                                records.note_whole_reading(&closed.key, loudness, (peak > 0.0).then_some(peak));
                                records.flush();
                            }
                        }
                    }
                }
                // Upstream resets the meter on a new source: filters, steps
                // and peak all start again.
                self.player.balance_meter().reset();
                self.balance_play = Some(crate::balance::Play::fresh(key.clone()));
            }
            if let Some(play) = self.balance_play.as_mut() {
                play.duration = track_duration;
                play.advance(status.position, playing);
                let (profile, head) = {
                    let cache = profiles.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let full = cache
                        .get(&format!("audio:{}:full", track.path.display()))
                        .cloned()
                        .flatten();
                    let head = cache
                        .get(&format!("audio:{}:head", track.path.display()))
                        .cloned()
                        .flatten();
                    let whole = full.filter(|profile| !profile.partial);
                    (
                        whole.and_then(|profile| profile.program_loudness.map(|loudness| (loudness, profile.peak))),
                        head.and_then(|profile| profile.program_loudness),
                    )
                };
                let live = self.player.balance_meter().live_loudness();
                let context = crate::balance::BalanceContext {
                    key: key.clone(),
                    tag: track.replay_gain.and_then(|gain| gain.track_db).map(|db| (f64::from(db), None)),
                    profile,
                    head,
                    live,
                    transition_audible: self.armed.is_some(),
                };
                if let Some(records) = self.balance_records.as_mut() {
                    crate::balance::apply(play, records, &context, &self.player);
                }
            }
        }
        view.apply_status(status);
        let frame = self.player.audio_frame(playing, wall_ms);
        view.set_audio(frame);
        // The blend's progress feeds the visualizer's handoff effects
        // (monet's portrait layer stack, the text crossover at 0.5); `None`
        // outside a blend exactly as upstream's absence of a handoff.
        view.automix_handoff_progress = self.player.automix_handoff_progress();
        view.blend_outgoing_position = self.player.blend_outgoing_position();
    }
}

fn wall_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

impl crate::playback::PlaybackSource for EngineAdapter {
    fn refresh(&mut self, view: &mut PlaybackView) {
        let audio = folia_store::AudioSettings::default();
        let playback = folia_store::PlaybackSettings::default();
        let profiles = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
        self.pump(view, wall_ms(), &audio, &playback, &profiles, &std::collections::BTreeMap::new(), None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::source_shown;

    #[test]
    fn only_an_enabled_source_is_shown_for_playback() {
        let mut states = std::collections::BTreeMap::new();
        assert!(source_shown("netease", &states));
        states.insert("netease".to_owned(), "enabled".to_owned());
        assert!(source_shown("netease", &states));
        states.insert("netease".to_owned(), "matching".to_owned());
        assert!(!source_shown("netease", &states));
        states.insert("netease".to_owned(), "disabled".to_owned());
        assert!(!source_shown("netease", &states));
    }
}
