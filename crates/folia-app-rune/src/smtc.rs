//! Windows System Media Transport Controls publication — upstream's free
//! Chromium `navigator.mediaSession` (useMediaSessionBridge.ts): the lock
//! screen / volume OSD media panel shows the playing track and drives the
//! transport. The port reuses the iced shell's proven souvlaki bridge
//! (folia-ui/src/shell/windows_media.rs) — same crate, same event mapping,
//! same second-resolution diffing — with the rune shell's wake discipline
//! on top: souvlaki's callback lands on its own thread, and a paused,
//! idle window runs no tick, so the callback wakes the poll chain exactly
//! like the library scan thread does.
//!
//! Upstream surface (useMediaSessionBridge): play/pause/previoustrack/
//! nexttrack handlers plus metadata and the position state. souvlaki's
//! wider event set (seek, volume, stop) follows the iced shell's mapping —
//! a strict superset the OS panel may or may not emit.

#![cfg(windows)]

use std::sync::Mutex;
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};

use crate::state::AppState;

fn push(event: MediaControlEvent) {
    tracing::info!(?event, "[MediaSession] button event received");
    // Rune's poll is frame-driven and a paused, idle window commits no
    // frames, so a poll-drained queue would never run — exactly the deadlock
    // the strict-zero idle design creates for any passive listener. The
    // debug server answers the same shape with `AppHandle::update`: the
    // designed cross-thread mutation path, applied inside the event loop
    // with the real state. Hidden windows must answer too (the lock screen
    // pausing music is the core case), so this is the unconditional update,
    // not the visibility-gated one.
    let Some(handle) = crate::debug_probe::handle() else { return };
    handle.update(move |state, _tx| apply_event(state, event));
}

/// One system-panel event applied to the transport — the iced bridge's
/// exact mapping (windows_media.rs translate), on the same state methods
/// the hardware media keys use.
fn apply_event(state: &mut AppState, event: MediaControlEvent) {
    tracing::info!(?event, "[MediaSession] applying on UI thread");
    match event {
        MediaControlEvent::Play => state.resume_playback(),
        MediaControlEvent::Pause => state.pause_playback(),
        MediaControlEvent::Toggle => {
            if state.playback.status().state == folia_player::PlayerState::Playing {
                state.pause_playback();
            } else {
                state.resume_playback();
            }
        }
        MediaControlEvent::Next => state.advance_queue(true),
        MediaControlEvent::Previous => state.advance_queue(false),
        MediaControlEvent::Stop => state.pause_playback(),
        MediaControlEvent::SetPosition(position) => {
            state.seek_to_time(position.0.as_secs_f64(), true);
        }
        MediaControlEvent::SeekBy(direction, amount) => {
            let amount = amount.as_secs_f64();
            state.seek_by(if direction == SeekDirection::Forward { amount } else { -amount });
        }
        MediaControlEvent::Seek(direction) => {
            state.seek_by(if direction == SeekDirection::Forward { 10.0 } else { -10.0 });
        }
        MediaControlEvent::SetVolume(volume) => state.set_volume(volume as f32),
        _ => {}
    }
}

struct Bridge {
    controls: Option<MediaControls>,
    /// The publication version the diff compares against — the iced shell's
    /// exact fields: identity, playing flag, whole-second clock and cover,
    /// so the per-tick sync is a comparison in the common case.
    track: Option<i64>,
    playing: bool,
    position_seconds: i64,
    duration_seconds: u64,
    cover: Option<String>,
    fresh: bool,
}

static BRIDGE: Mutex<Option<Bridge>> = Mutex::new(None);

fn ensure(hwnd: isize) {
    let mut guard = BRIDGE.lock().unwrap_or_else(|p| p.into_inner());
    if guard.as_ref().is_some_and(|bridge| bridge.controls.is_some()) {
        return;
    }
    match MediaControls::new(PlatformConfig {
        display_name: "Folia Rune",
        dbus_name: "folia",
        hwnd: Some(hwnd as *mut core::ffi::c_void),
    }) {
        Ok(mut controls) => {
            if let Err(error) = controls.attach(push) {
                tracing::warn!(%error, "[MediaSession] event attach failed");
            }
            tracing::info!("[MediaSession] SMTC session created");
            *guard = Some(Bridge {
                controls: Some(controls),
                track: None,
                playing: false,
                position_seconds: -1,
                duration_seconds: 0,
                cover: None,
                fresh: true,
            });
        }
        Err(error) => {
            // A permanent failure (older Windows, no media panel) must not
            // retry every tick: mark the bridge present with no controls.
            tracing::warn!(%error, "[MediaSession] SMTC unavailable");
            *guard = Some(Bridge {
                controls: None,
                track: None,
                playing: false,
                position_seconds: -1,
                duration_seconds: 0,
                cover: None,
                fresh: false,
            });
        }
    }
}

/// The per-tick publication sync — the iced bridge's diff shape exactly:
/// metadata republishes on track/duration/cover change, the playback status
/// and progress on everything else. Cheap in the common case.
pub fn sync(state: &AppState) {
    if !state.settings.desktop.native_smtc_enabled {
        return;
    }
    let hwnd = state.shared.hwnd.load(std::sync::atomic::Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    ensure(hwnd);
    let mut guard = BRIDGE.lock().unwrap_or_else(|p| p.into_inner());
    let Some(bridge) = guard.as_mut() else { return };
    let Some(controls) = bridge.controls.as_mut() else { return };

    let status = state.playback.status();
    let track = state.playback.current();
    let playing = matches!(status.state, folia_player::PlayerState::Playing);
    let version = (
        track.map(|track| track.id),
        playing,
        status.position.round() as i64,
        status.duration.max(0.0).round() as u64,
        track.and_then(|track| track.cover_url.clone()),
    );
    let current = (bridge.track, bridge.playing, bridge.position_seconds, bridge.duration_seconds, bridge.cover.clone());
    if !bridge.fresh && current == version {
        return;
    }
    let same_track = bridge.track == version.0;
    let metadata_changed = bridge.duration_seconds != version.3 || bridge.cover != version.4;
    if let Some(track) = track {
        if !same_track || metadata_changed || bridge.fresh {
            let metadata = MediaMetadata {
                title: Some(track.title.as_str()),
                album: track.album.as_deref(),
                artist: track.artist.as_deref(),
                cover_url: track.cover_url.as_deref(),
                duration: (version.3 > 0).then(|| Duration::from_secs(version.3)),
            };
            if let Err(error) = controls.set_metadata(metadata) {
                tracing::warn!(%error, "[MediaSession] metadata update failed");
            }
        }
        let progress = Some(MediaPosition(Duration::from_secs_f64(status.position.max(0.0))));
        let playback = if playing {
            MediaPlayback::Playing { progress }
        } else {
            MediaPlayback::Paused { progress }
        };
        if let Err(error) = controls.set_playback(playback) {
            tracing::warn!(%error, "[MediaSession] playback update failed");
        }
    } else if let Err(error) = controls.set_playback(MediaPlayback::Stopped) {
        tracing::warn!(%error, "[MediaSession] playback clear failed");
    }
    bridge.track = version.0;
    bridge.playing = version.1;
    bridge.position_seconds = version.2;
    bridge.duration_seconds = version.3;
    bridge.cover = version.4;
    bridge.fresh = false;
}
