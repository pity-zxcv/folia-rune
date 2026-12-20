//! Internet jam rooms (`remote.jam_relay_url`): outbound JamClient sessions over the
//! self-hosted relay protocol. Nothing connects at startup; creating or joining a room is
//! an explicit user action from the Remote settings page or a `folia://jam/<code>` invite.

use std::sync::Mutex;
use std::time::Instant;

use folia_core::{AudioQuality, OnlineId, OnlineTrackInfo, Track};
use folia_jam::{
    JamArtistRef, JamClient, JamCommand, JamEvent, JamMember, JamOnlineInfo, JamState, JamTick, JamTrack,
    JamTrackSource, Stamped,
};
use folia_player::PlayerState;
use rune::{TextStyle, Tx};

use crate::state::AppState;

static CLIENT: Mutex<Option<JamClient>> = Mutex::new(None);

pub struct JamUiState {
    pub initialized: bool,
    pub relay_edit: rune::TextEdit,
    pub code_edit: rune::TextEdit,
    pub code: Option<String>,
    pub you: Option<String>,
    pub host: Option<String>,
    pub members: Vec<JamMember>,
    pub connected: bool,
    pub connecting: bool,
    pub control: bool,
    pub queue_permission: bool,
    pub status: String,
    pub notice: Option<String>,
    pub clock_offset_ms: i64,
    pub clock_rtt_ms: i64,
    host_revision: u64,
    host_signature: Option<String>,
    last_publish: Option<Instant>,
}

impl Default for JamUiState {
    fn default() -> Self {
        Self {
            initialized: false,
            relay_edit: rune::TextEdit::default(),
            code_edit: rune::TextEdit::default(),
            code: None,
            you: None,
            host: None,
            members: Vec::new(),
            connected: false,
            connecting: false,
            control: false,
            queue_permission: true,
            status: "Not connected".to_owned(),
            notice: None,
            clock_offset_ms: 0,
            clock_rtt_ms: 0,
            host_revision: 0,
            host_signature: None,
            last_publish: None,
        }
    }
}

impl JamUiState {
    pub fn is_host(&self) -> bool {
        self.connected && self.you.is_some() && self.you == self.host
    }

    pub fn is_guest(&self) -> bool {
        self.connected && self.you.is_some() && self.you != self.host
    }
}

fn clear_room_state(state: &mut AppState) {
    let jam = &mut state.jam;
    jam.code = None;
    jam.you = None;
    jam.host = None;
    jam.members.clear();
    jam.connected = false;
    jam.connecting = false;
    jam.control = false;
    jam.queue_permission = true;
    jam.host_revision = 0;
    jam.host_signature = None;
    jam.last_publish = None;
    jam.clock_offset_ms = 0;
    jam.clock_rtt_ms = 0;
}

fn seconds_ms(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1000.0).round() as u64
}

fn key_of_online(online: &OnlineId) -> String {
    format!("{}:{}", online.provider, online.id)
}

fn jam_online_info(info: &Option<OnlineTrackInfo>) -> JamOnlineInfo {
    let Some(info) = info else { return JamOnlineInfo::default() };
    JamOnlineInfo {
        album_id: info.album_id.clone(),
        artists: info.artists.iter().map(|artist| JamArtistRef { id: artist.id.clone(), name: artist.name.clone() }).collect(),
        audio_id: info.audio_id.clone(),
        quality_hashes: info.quality_hashes.iter().map(|(quality, hash)| (quality.id().to_owned(), hash.clone())).collect(),
    }
}

fn jam_track(track: &Track) -> JamTrack {
    let key = track.online.as_ref().map_or_else(|| format!("local:{}", track.id), key_of_online);
    let source = match &track.online {
        Some(online) => JamTrackSource::Online {
            provider: online.provider.clone(),
            id: online.id.clone(),
            info: jam_online_info(&track.online_info),
            cover_url: track.cover_url.clone(),
        },
        None => JamTrackSource::Local,
    };
    JamTrack {
        key,
        title: track.title.clone(),
        artist: track.artist.clone().unwrap_or_default(),
        album: track.album.clone().unwrap_or_default(),
        duration_ms: seconds_ms(track.duration),
        source,
    }
}

fn quality_from_id(id: &str) -> Option<AudioQuality> {
    match id {
        "standard" => Some(AudioQuality::Standard),
        "high" => Some(AudioQuality::High),
        "ultra" => Some(AudioQuality::Ultra),
        "lossless" => Some(AudioQuality::Lossless),
        "hires" => Some(AudioQuality::Hires),
        _ => None,
    }
}

fn core_track_from_jam(track: &JamTrack) -> Option<Track> {
    let JamTrackSource::Online { provider, id, info, cover_url } = &track.source else { return None };
    let online = OnlineId { provider: provider.clone(), id: id.clone() };
    Some(Track {
        id: online.track_id(),
        path: std::path::PathBuf::new(),
        title: track.title.clone(),
        artist: (!track.artist.is_empty()).then(|| track.artist.clone()),
        album: (!track.album.is_empty()).then(|| track.album.clone()),
        duration: track.duration_ms as f64 / 1000.0,
        online: Some(online),
        online_info: Some(OnlineTrackInfo {
            album_id: info.album_id.clone(),
            artists: info.artists.iter().map(|artist| folia_core::ArtistRef { id: artist.id.clone(), name: artist.name.clone() }).collect(),
            audio_id: info.audio_id.clone(),
            isrc: None,
            original_name: None,
            quality_hashes: info
                .quality_hashes
                .iter()
                .filter_map(|(quality, hash)| quality_from_id(quality).map(|quality| (quality, hash.clone())))
                .collect(),
        }),
        cover_url: cover_url.clone(),
        ..Track::default()
    })
}

fn jam_queue(state: &AppState) -> Option<(Vec<JamTrack>, usize, String)> {
    let current_index = state.queue_index?;
    let current_key_id = *state.queue.get(current_index)?;
    let items: Vec<Track> = state
        .queue
        .iter()
        .filter_map(|id| state.queue_tracks.iter().find(|track| track.id == *id).cloned())
        .collect();
    if items.is_empty() {
        return None;
    }
    let start = current_index.saturating_sub(20);
    let end = (current_index.saturating_add(101)).min(items.len()).min(start + 128);
    let queue: Vec<JamTrack> = items[start..end].iter().map(jam_track).collect();
    let index = current_index.saturating_sub(start);
    let current_key = state
        .queue_tracks
        .iter()
        .find(|track| track.id == current_key_id)
        .map(jam_track)
        .map(|track| track.key)
        .unwrap_or_else(|| queue.get(index).map(|track| track.key.clone()).unwrap_or_default());
    Some((queue, index, current_key))
}

fn publish_host(state: &mut AppState) {
    if !state.jam.is_host() {
        return;
    }
    let status = *state.playback.status();
    let Some((queue, index, current_key)) = jam_queue(state) else { return };
    let signature = serde_json::to_string(&queue).unwrap_or_default();
    let tick = JamTick {
        current_key: current_key.clone(),
        position_ms: seconds_ms(status.position),
        at_server_ms: 0,
        playing: status.state == PlayerState::Playing,
        speed: 1.0,
        revision: state.jam.host_revision,
    };
    let changed = state.jam.host_signature.as_deref() != Some(signature.as_str());
    let tick_due = state.jam.last_publish.is_none_or(|at| at.elapsed().as_millis() >= 650);
    if !changed && !tick_due {
        return;
    }
    let client_guard = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(client) = client_guard.as_ref() else { return };
    let server_now = client.server_now_ms();
    if changed {
        state.jam.host_revision = state.jam.host_revision.wrapping_add(1);
        state.jam.host_signature = Some(signature);
        let jam_state = JamState {
            queue,
            index,
            current_key,
            position_ms: seconds_ms(status.position),
            at_server_ms: server_now,
            playing: status.state == PlayerState::Playing,
            speed: 1.0,
            revision: state.jam.host_revision,
        };
        if folia_jam::validate_state(&jam_state) {
            client.send_state(jam_state);
        }
    } else {
        let tick = JamTick { at_server_ms: server_now, revision: state.jam.host_revision, ..tick };
        if folia_jam::validate_tick(&tick) {
            client.send_tick(tick);
        }
    }
    state.jam.last_publish = Some(Instant::now());
}

fn apply_host_request(state: &mut AppState, command: JamCommand) {
    if state.jam.control || !command.is_playback_control() && !state.jam.queue_permission {
        if !state.jam.control && command.is_playback_control() {
            return;
        }
        if !state.jam.control && !state.jam.queue_permission {
            return;
        }
    }
    match command {
        JamCommand::Toggle => {
            if matches!(state.playback.status().state, PlayerState::Playing) {
                state.pause_playback();
            } else {
                state.resume_playback();
            }
        }
        JamCommand::Next => state.advance_queue(true),
        JamCommand::Previous => state.advance_queue(false),
        JamCommand::Seek { position_ms } => state.seek_to_time(position_ms as f64 / 1000.0, false),
        JamCommand::Jump { index } => state.play_queue_position(index),
        JamCommand::Add { track } | JamCommand::PlayNext { track } => {
            if state.jam.queue_permission
                && state.queue_tracks.len() < folia_jam::MAX_QUEUE_ITEMS
                && let Some(core) = core_track_from_jam(&track)
            {
                state.queue.push(core.id);
                state.queue_tracks.push(core);
                state.queue_revision = state.queue_revision.wrapping_add(1);
            }
        }
    }
}

fn follow_guest_state(state: &mut AppState, added: Stamped<JamState>, tick: Option<&Stamped<JamTick>>, has_tick: bool) {
    if !state.jam.is_guest() {
        return;
    }
    let Ok(client) = CLIENT.lock().map(|guard| guard.as_ref().map(|client| (client.server_now_ms(), client.clock_offset_ms()))) else {
        return;
    };
    let _ = client;
    let tracks: Vec<Track> = added.value.queue.iter().filter_map(core_track_from_jam).collect();
    if tracks.len() == added.value.queue.len() && !tracks.is_empty() {
        let current_index = added.value.index.min(tracks.len().saturating_sub(1));
        let current_key = added.value.current_key.clone();
        let ids: Vec<i64> = tracks.iter().map(|track| track.id).collect();
        if state.queue != ids || state.queue_index != Some(current_index) {
            state.fm_provider = None;
            state.queue_tracks = tracks.clone();
            state.queue = ids;
            state.queue_revision = state.queue_revision.wrapping_add(1);
            state.queue_index = Some(current_index);
            if added.value.playing {
                state.play_queue_current();
            }
        }
        let position_ms = tick
            .map(|tick| tick.value.position_at(tick.ts))
            .unwrap_or(added.value.position_ms);
        if (state.playback.status().position - position_ms as f64 / 1000.0).abs() > 2.0 {
            state.seek_to_time(position_ms as f64 / 1000.0, false);
        }
        // Keep the current key in status text for debugging/tests.
        let _ = current_key;
        state.jam.notice = Some(format!("Following host · {} tracks", state.queue.len()));
        let _ = has_tick;
    }
}

impl AppState {
    fn jam_initialize(&mut self) {
        if !self.jam.initialized {
            self.jam.initialized = true;
            self.jam.relay_edit = rune::TextEdit::new(self.settings.remote.jam_relay_url.clone());
            self.jam.code_edit = rune::TextEdit::default();
            if self.remote_phone_port_edit.text.is_empty() {
                self.remote_phone_port_edit = rune::TextEdit::new(self.settings.remote.phone_port.to_string());
            }
        }
    }

    pub fn apply_remote_phone_port(&mut self) {
        let raw = self.remote_phone_port_edit.text.trim();
        match raw.parse::<u16>() {
            Ok(port) if (1024..=65535).contains(&port) => {
                self.settings.remote.phone_port = port;
                self.settings.remote.normalize();
                self.settings.save_remote();
                self.remote_phone.error = None;
            }
            _ => self.remote_phone.error = Some("Port must be 1024–65535".to_owned()),
        }
    }

    /// Save the typed relay URL (validated as ws:// or wss://) before creating/joining.
    pub fn apply_jam_relay(&mut self) -> Option<String> {
        let normalized = folia_jam::normalize_relay_url(&self.jam.relay_edit.text)?;
        self.jam.relay_edit = rune::TextEdit::new(normalized.clone());
        self.settings.remote.jam_relay_url = normalized.clone();
        self.settings.save_remote();
        Some(normalized)
    }

    pub fn jam_create_room(&mut self) -> bool {
        self.jam_initialize();
        if !self.settings.remote.jam_enabled {
            self.jam.notice = Some("Enable internet jam first (off by default).".to_owned());
            return false;
        }
        let Some(relay) = self.apply_jam_relay() else {
            self.jam.notice = Some("Relay URL must be wss:// (ws:// is loopback-only)".to_owned());
            return false;
        };
        let code = folia_jam::new_code();
        self.start_jam_client(relay, code, true, "Host")
    }

    pub fn jam_join_room(&mut self) -> bool {
        self.jam_initialize();
        if !self.settings.remote.jam_enabled {
            self.jam.notice = Some("Enable internet jam first (off by default).".to_owned());
            return false;
        }
        let Some(relay) = self.apply_jam_relay() else {
            self.jam.notice = Some("Relay URL must be wss:// (ws:// is loopback-only)".to_owned());
            return false;
        };
        let Some(code) = folia_jam::normalize_code(&self.jam.code_edit.text) else {
            self.jam.notice = Some("Enter the six-character room code".to_owned());
            return false;
        };
        self.start_jam_client(relay, code, false, "Guest")
    }

    fn start_jam_client(&mut self, relay: String, code: String, create: bool, name: &str) -> bool {
        self.jam_leave();
        match JamClient::start(relay, code.clone(), create, name.to_owned()) {
            Ok(client) => {
                *CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(client);
                self.jam.code = Some(code);
                self.jam.connecting = true;
                self.jam.connected = false;
                self.jam.status = "Connecting…".to_owned();
                self.jam.notice = None;
                self.jam.code_edit = rune::TextEdit::new(self.jam.code.clone().unwrap_or_default());
                self.jam.initialized = true;
                true
            }
            Err(error) => {
                self.jam.notice = Some(error);
                false
            }
        }
    }

    pub fn jam_leave(&mut self) {
        let client = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(client) = client {
            client.leave();
        }
        clear_room_state(self);
        self.jam.status = "Not connected".to_owned();
    }

    pub fn jam_end(&mut self) {
        let client = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(client) = client {
            client.end();
        }
        clear_room_state(self);
        self.jam.status = "Not connected".to_owned();
    }

    pub fn jam_set_control(&mut self, control: bool) {
        self.jam.control = control;
        if let Some(client) = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref() {
            client.set_control(control, self.jam.queue_permission);
        }
    }

    pub fn jam_set_queue_permission(&mut self, queue: bool) {
        self.jam.queue_permission = queue;
        if let Some(client) = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref() {
            client.set_control(self.jam.control, queue);
        }
    }

    /// `folia://jam/<code>?relay=` deep link: prefill the Remote settings form; the user still
    /// presses Join (nothing connects automatically).
    pub fn jam_prefill_invite(&mut self, code: &str, relay: Option<&str>) {
        self.jam_initialize();
        if let Some(normalized) = relay.and_then(folia_jam::normalize_relay_url) {
            self.jam.relay_edit = rune::TextEdit::new(normalized.clone());
            self.settings.remote.jam_relay_url = normalized;
            self.settings.save_remote();
        }
        let code = folia_jam::normalize_code(code).unwrap_or_else(|| code.trim().chars().take(16).collect::<String>().to_ascii_uppercase());
        self.jam.code_edit = rune::TextEdit::new(code.clone());
        self.jam.notice = Some(format!("Invited to room {code}: press Join to enter."));
        self.settings_open = Some(crate::settings_ui::SettingsSection::Remote);
    }
}

/// Per-tick jam pump: events from the relay client, host state/tick publishing, and
/// permission/host changes.
pub fn sync(state: &mut AppState, tx: &mut Tx) {
    state.jam_initialize();
    if !state.settings.remote.jam_enabled {
        let client = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(client) = client {
            client.leave();
        }
        if state.jam.connected || state.jam.connecting {
            clear_room_state(state);
            state.jam.status = "Not connected".to_owned();
            state.jam.notice = Some("Internet jam is off.".to_owned());
        }
        return;
    }
    let mut events = Vec::new();
    let active = {
        let guard = CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(client) = guard.as_ref() {
            while let Some(event) = client.try_recv() {
                events.push(event);
            }
            true
        } else {
            false
        }
    };
    for event in events {
        match event {
            JamEvent::Welcome { you, host, control, queue, members, state: initial, tick } => {
                state.jam.connecting = false;
                state.jam.connected = true;
                state.jam.you = Some(you);
                state.jam.host = Some(host);
                state.jam.control = control;
                state.jam.queue_permission = queue;
                state.jam.members = members;
                state.jam.notice = None;
                if let Some(initial) = initial {
                    follow_guest_state(state, initial, tick.as_ref(), tick.is_some());
                }
            }
            JamEvent::Members { host, members } => {
                let was_host = state.jam.is_host();
                state.jam.host = Some(host);
                state.jam.members = members;
                if !was_host && state.jam.is_host() {
                    state.jam.host_signature = None;
                    state.jam.notice = Some("You are now the jam host.".to_owned());
                }
            }
            JamEvent::Control { control, queue } => {
                state.jam.control = control;
                state.jam.queue_permission = queue;
            }
            JamEvent::State(added) => {
                follow_guest_state(state, added, None, false);
            }
            JamEvent::Tick(tick) => {
                if let Some(host) = state.jam.host.clone() {
                    let _ = host;
                }
                state.jam.notice = Some(format!("Following host · position {}s", tick.value.position_ms / 1000));
            }
            JamEvent::Request { cmd, .. } if state.jam.is_host() => apply_host_request(state, cmd),
            JamEvent::Request { .. } => {}
            JamEvent::Clock { offset_ms, rtt_ms, .. } => {
                state.jam.clock_offset_ms = offset_ms;
                state.jam.clock_rtt_ms = rtt_ms;
            }
            JamEvent::Notice { message, .. } => state.jam.notice = Some(message),
            JamEvent::Reconnecting => {
                state.jam.connecting = true;
                state.jam.notice = Some("Reconnecting to the jam relay.".to_owned());
            }
            JamEvent::Closed(reason) => {
                *CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                state.jam.connected = false;
                state.jam.connecting = false;
                state.jam.notice = Some(reason);
                clear_room_state(state);
                state.jam.status = "Not connected".to_owned();
            }
        }
    }
    if !state.jam.status.is_empty() {
        state.jam.status = if state.jam.connected {
            match (state.jam.code.as_ref(), state.jam.is_host()) {
                (Some(code), true) => format!("{code} · host · {} people", state.jam.members.len().max(1)),
                (Some(code), false) => format!("{code} · guest · {} people", state.jam.members.len().max(1)),
                _ => "Not connected".to_owned(),
            }
        } else if state.jam.connecting {
            "Connecting…".to_owned()
        } else {
            "Not connected".to_owned()
        };
    }
    publish_host(state);
    if active || state.jam.connecting || state.jam.connected {
        tx.wake_after(std::time::Duration::from_millis(300));
    }
}

pub fn _style_hint() -> TextStyle {
    TextStyle::new(11.0, 400.0)
}
