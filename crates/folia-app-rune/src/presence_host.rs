//! Discord Rich Presence playback coupling (upstream `discordPresence.cjs`,
//! ported through `folia-presence`'s local Discord IPC client). Presence is
//! opt-in (`presence.toml` `discord_enabled` defaults false) and additionally
//! requires a Discord application client id (`FOLIA_DISCORD_CLIENT_ID` or the
//! build-time value) so no IPC worker starts until both are present.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use folia_presence::discord::{DiscordCommand, client_id};
use folia_presence::PresenceTrack;
use serde_json::{Value, json};

use crate::state::AppState;

struct DiscordWorker {
    tx: Sender<DiscordCommand>,
    configured_when_paused: bool,
    configured_buttons: bool,
    last_key: Option<String>,
    last_sent: Option<Instant>,
    paused_cleared: bool,
}

#[derive(Default)]
struct DiscordStatus {
    running: bool,
    client_id_configured: bool,
    updates_sent: u64,
    clears_sent: u64,
    last_identity: Option<String>,
    when_paused: bool,
    buttons: bool,
}

static WORKER: Mutex<Option<DiscordWorker>> = Mutex::new(None);
static STATUS: OnceLock<Mutex<DiscordStatus>> = OnceLock::new();

fn status_slot() -> &'static Mutex<DiscordStatus> {
    STATUS.get_or_init(|| Mutex::new(DiscordStatus::default()))
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |duration| duration.as_secs() as i64)
}

/// Snapshot for the debug API / E2E verification.
pub fn snapshot() -> Value {
    let worker_running = WORKER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_some();
    let status = status_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    json!({
        "running": worker_running && status.running,
        "client_id_configured": client_id().is_some(),
        "updates_sent": status.updates_sent,
        "clears_sent": status.clears_sent,
        "last_identity": status.last_identity,
        "when_paused": status.when_paused,
        "buttons": status.buttons,
    })
}

fn stop_worker(clear: bool) {
    let removed = WORKER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
    if let Some(worker) = removed {
        if clear {
            let _ = worker.tx.send(DiscordCommand::Clear);
            status_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clears_sent += 1;
        }
        let _ = worker.tx.send(DiscordCommand::Shutdown);
    }
    let mut status = status_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    status.running = false;
    status.last_identity = None;
}

/// Transport-tick sync: start/stop the opt-in worker, configure when-paused and
/// button options, and publish a fresh activity only when the track or pause
/// state changes or five seconds have elapsed on the same card.
pub fn sync(state: &mut AppState) {
    let enabled = state.settings.presence.discord_enabled;
    let client_id = client_id();
    let when_paused = state.settings.presence.discord_when_paused;
    let buttons = state.settings.presence.discord_buttons;
    {
        let mut status = status_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        status.client_id_configured = client_id.is_some();
        status.when_paused = when_paused;
        status.buttons = buttons;
    }
    if !enabled || client_id.is_none() {
        stop_worker(true);
        return;
    }
    let client_id = client_id.unwrap_or_default();
    {
        let mut worker_slot = WORKER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if worker_slot.is_none() {
            let (tx, rx) = channel();
            let spawned = std::thread::Builder::new()
                .name("folia-discord-presence".to_owned())
                .spawn(move || folia_presence::discord::run(rx, client_id));
            if spawned.is_ok() {
                *worker_slot = Some(DiscordWorker {
                    tx,
                    configured_when_paused: !when_paused,
                    configured_buttons: !buttons,
                    last_key: None,
                    last_sent: None,
                    paused_cleared: false,
                });
            }
        }
    }
    let status = state.playback.status();
    let paused = state.playback.status().state != folia_player::PlayerState::Playing;
    let current = state
        .playback
        .current()
        .and_then(|track| PresenceTrack::capture(track, status.position, 1.0, paused, unix_now()));
    let mut worker_slot = WORKER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(worker) = worker_slot.as_mut() else {
        return;
    };
    if worker.configured_when_paused != when_paused || worker.configured_buttons != buttons {
        let _ = worker.tx.send(DiscordCommand::Configure { when_paused, buttons });
        worker.configured_when_paused = when_paused;
        worker.configured_buttons = buttons;
    }
    let mut status_out = status_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    status_out.running = true;
    let suppress_paused = paused && !when_paused;
    let desired_key = current
        .as_ref()
        .filter(|_| !suppress_paused)
        .map(|track| format!("{}|{}|{}", track.scrobble.track, track.scrobble.artist, track.paused));
    if current.is_none() || suppress_paused {
        if !worker.paused_cleared {
            let _ = worker.tx.send(DiscordCommand::Clear);
            worker.paused_cleared = true;
            worker.last_key = None;
            worker.last_sent = None;
            status_out.clears_sent += 1;
            status_out.last_identity = None;
        }
        return;
    }
    worker.paused_cleared = false;
    let due = worker.last_key.as_deref() != desired_key.as_deref()
        || worker.last_sent.is_none_or(|at| at.elapsed() >= Duration::from_secs(5));
    if due {
        if let Some(track) = current {
            let identity = desired_key.clone().unwrap_or_default();
            if worker.tx.send(DiscordCommand::Update(Box::new(track))).is_ok() {
                worker.last_key = desired_key;
                worker.last_sent = Some(Instant::now());
                status_out.updates_sent += 1;
                status_out.last_identity = Some(identity);
            }
        }
    }
}

/// Configure through the same settings methods the UI's Discord rows call.
impl AppState {
    pub fn set_discord_presence_enabled(&mut self, on: bool) {
        self.settings.presence.discord_enabled = on;
        self.settings.save_presence();
        sync(self);
    }

    pub fn set_discord_presence_when_paused(&mut self, on: bool) {
        self.settings.presence.discord_when_paused = on;
        self.settings.save_presence();
        sync(self);
    }

    pub fn set_discord_presence_buttons(&mut self, on: bool) {
        self.settings.presence.discord_buttons = on;
        self.settings.save_presence();
        sync(self);
    }
}
