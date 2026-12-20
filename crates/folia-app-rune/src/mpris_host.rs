//! Linux MPRIS media-session host (upstream `main.cjs:362-365` + `folia-media`).
//! On Linux this feeds the real D-Bus MPRIS object server with playback metadata
//! and applies remote play/pause/next/previous/seek/volume commands; other
//! platforms are no-ops.

#![cfg(target_os = "linux")]

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use folia_media::{Command, Metadata, Snapshot, Status};
use folia_media::mpris::Service;
use tokio::sync::{mpsc, watch};

use crate::state::AppState;

struct MprisHost {
    states: watch::Sender<Snapshot>,
    commands: mpsc::Receiver<Command>,
}

static HOST: OnceLock<Mutex<Option<MprisHost>>> = OnceLock::new();

fn host_slot() -> &'static Mutex<Option<MprisHost>> {
    HOST.get_or_init(|| Mutex::new(None))
}

fn ensure(cache_dir: std::path::PathBuf) {
    let mut guard = host_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_some() {
        return;
    }
    let (states, state_rx) = watch::channel(Snapshot::default());
    let (command_tx, command_rx) = mpsc::channel(32);
    let service = Service::new(cache_dir);
    std::thread::Builder::new()
        .name("folia-mpris".to_owned())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::warn!(%error, "MPRIS runtime unavailable");
                    return;
                }
            };
            runtime.block_on(service.run(None, state_rx, command_tx));
        })
        .ok();
    *guard = Some(MprisHost { states, commands: command_rx });
}

fn apply(state: &mut AppState, command: Command) {
    match command {
        Command::Raise => state.open_collection(),
        Command::Play => state.resume_playback(),
        Command::Pause => state.pause_playback(),
        Command::PlayPause => {
            if state.playback.status().state == folia_player::PlayerState::Playing {
                state.pause_playback();
            } else {
                state.resume_playback();
            }
        }
        Command::Stop => state.pause_playback(),
        Command::Next => state.advance_queue(true),
        Command::Previous => state.advance_queue(false),
        Command::Volume(volume) => state.set_volume(volume.clamp(0.0, 1.0) as f32),
        Command::Seek(seconds) => state.seek_to_time(seconds.max(0.0), true),
        Command::SeekBy(delta) => state.seek_by(delta),
    }
}

pub fn sync(state: &mut AppState) {
    let cache = state.cache_dir.clone().unwrap_or_else(|| std::env::temp_dir().join("folia-cache"));
    ensure(cache);
    let mut guard = host_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(host) = guard.as_mut() else { return };
    while let Ok(command) = host.commands.try_recv() {
        apply(state, command);
    }
    let status = state.playback.status();
    let snapshot = Snapshot {
        metadata: state.playback.current().map(|track| Metadata::from_track(track, status.duration)),
        artwork: None,
        status: match status.state {
            folia_player::PlayerState::Playing => Status::Playing,
            folia_player::PlayerState::Paused => Status::Paused,
            _ => Status::Stopped,
        },
        volume: state.settings.playback.volume as f64,
        position: folia_media::microseconds(status.position),
        sampled_at: Instant::now(),
        advancing: matches!(status.state, folia_player::PlayerState::Playing),
        seek_revision: state.queue_revision,
        can_next: state.queue_index.is_some_and(|index| index + 1 < state.queue.len() || matches!(state.loop_mode, folia_ui_rune::slots::LoopMode::All)),
        can_previous: state.queue_index.is_some(),
    };
    let _ = host.states.send(snapshot);
}

#[cfg(not(target_os = "linux"))]
pub fn sync(_state: &mut AppState) {}
