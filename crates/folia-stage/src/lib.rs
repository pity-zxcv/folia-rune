// Source-neutral Stage state and protocol primitives; transport servers/clients build on these types.

use std::fs;
use std::path::{Path, PathBuf};

mod clients;
pub mod now_playing_clock;
pub mod playercap_session;
mod server;
pub mod stage_helpers;

pub use clients::{
    NowPlayingEvent, PlayerCapClientEvent, SourceClientHandle, SourceConnectionStatus, normalize_now_playing_lyric,
    normalize_now_playing_track, start_now_playing_client, start_playercap_client,
};
pub use now_playing_clock::{
    NOW_PLAYING_PROGRESS_CORRECTION_THRESHOLD_SEC, NOW_PLAYING_PROGRESS_POLL_INTERVAL_MS,
    NOW_PLAYING_PROGRESS_QUERY_URL, build_now_playing_content_load_key, clamp_now_playing_time_sec,
    parse_now_playing_progress_response_ms, resolve_now_playing_anchor_time,
    should_apply_now_playing_progress_correction, should_apply_now_playing_progress_correction_with_threshold,
};
pub use playercap_session::{
    PlayerCapClock, PlayerCapReduceOptions, PlayerCapSessionState, build_lyric_lines, current_position,
    initial_player_cap_session, map_all_lyrics_to_lyric_data, map_song_info_to_track, map_status_to_playback_state,
    reduce_playercap_event, to_cover_src,
};
pub use stage_helpers::{
    build_stage_entry_key, get_stage_lyrics_session_timeline, get_stage_lyrics_timeline_bounds,
    latest_stage_lyrics_clock, stage_lyrics_clock_time_sec, with_latest_stage_lyrics_clock,
};
pub use server::{
    BoxFuture, NullPlayerBackend, StageBackendError, StagePlayerBackend, StageServerConfig, StageServerHandle, StageServerSnapshot,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StageSource {
    StageApi,
    NowPlaying,
    Playercap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageLyricsClock {
    pub position_ms: u64,
    pub paused: bool,
    /// Host milliseconds when the position was sampled; extrapolation starts there.
    pub sampled_at_ms: u64,
}

impl StageLyricsClock {
    /// The external player's position at `now_ms`, clamped at zero but not at duration (the source may lag).
    pub fn position_at(&self, now_ms: u64) -> u64 {
        if self.paused { self.position_ms } else { self.position_ms + now_ms.saturating_sub(self.sampled_at_ms) }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageLyricsSession {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub lyric_source: Option<serde_json::Value>,
    pub duration_ms: Option<u64>,
    pub cover_url: Option<String>,
    pub clock: Option<StageLyricsClock>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageLyricsClockUpdate {
    pub session_updated_at: u64,
    pub clock: StageLyricsClock,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageMediaSession {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub cover_url: Option<String>,
    pub cover_art_url: Option<String>,
    pub audio_url: Option<String>,
    pub audio_src: String,
    pub audio_mime_type: Option<String>,
    pub cover_mime_type: Option<String>,
    pub lyrics_text: Option<String>,
    pub lyrics_format: Option<String>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageState {
    pub source: Option<StageSource>,
    pub lyrics_session: Option<StageLyricsSession>,
    pub media_session: Option<StageMediaSession>,
}

/// Applies a clock update only to the session it was written for; mismatches are the server's 409 case.
pub fn apply_clock_update(state: &mut StageState, update: &StageLyricsClockUpdate) -> Result<(), ClockUpdateConflict> {
    let Some(session) = &mut state.lyrics_session else { return Err(ClockUpdateConflict) };
    if session.updated_at != update.session_updated_at {
        return Err(ClockUpdateConflict);
    }
    session.clock = Some(update.clock);
    if update.duration_ms.is_some() {
        session.duration_ms = update.duration_ms;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the clock update belongs to another lyrics session")]
pub struct ClockUpdateConflict;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageConnectionFile {
    pub version: u32,
    pub pid: u32,
    pub port: u16,
    pub base_url: String,
    pub token: String,
}

pub fn resolve_connection_file_path(platform: &str, xdg_runtime_dir: Option<&Path>, user_data_dir: &Path) -> PathBuf {
    if platform == "linux" && xdg_runtime_dir.is_some_and(|path| path.is_absolute()) {
        return xdg_runtime_dir.unwrap_or_else(|| Path::new("")).join("folia/stage.json");
    }
    user_data_dir.join("stage/connection.json")
}

/// Atomic-ish connection-file write. Unix permissions are set to user-only; Windows relies on the profile ACL.
pub fn write_connection_file(path: &Path, port: u16, token: &str, pid: u32) -> std::io::Result<()> {
    let body = serde_json::to_string_pretty(&StageConnectionFile {
        version: 1,
        pid,
        port,
        base_url: format!("http://127.0.0.1:{port}"),
        token: token.to_owned(),
    })
    .map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("{pid}.tmp"));
    fs::write(&temporary, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(temporary, path)
}

/// Removes only the connection file this process wrote, never another live Folia instance's file.
pub fn remove_connection_file(path: &Path, pid: u32) -> std::io::Result<bool> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let current: StageConnectionFile = serde_json::from_str(&text).map_err(std::io::Error::other)?;
    if current.pid != pid {
        return Ok(false);
    }
    fs::remove_file(path)?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingTrackSnapshot {
    pub id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub duration_ms: Option<u64>,
    pub is_video: Option<bool>,
    pub is_advertisement: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlayingLyricPayload {
    pub source: Option<String>,
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    pub has_lyric: bool,
    pub has_translated_lyric: bool,
    pub has_karaoke_lyric: bool,
    pub lrc: Option<String>,
    pub translated_lyric: Option<String>,
    pub karaoke_lyric: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerCapEvent {
    #[serde(rename = "type")]
    pub kind: String,
    pub player: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerCapSongInfo {
    pub name: String,
    pub singer: String,
    pub title: String,
    pub cover: String,
    pub cover_base64: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerCapPlayback {
    /// Real playback seconds, independent of lyric display offset.
    pub position: f64,
    pub progress: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerCapLyricUpdate {
    /// `-1` means instrumental/no lyrics; text must not be used as the presence test.
    pub index: i32,
    pub text: String,
    pub sub_text: String,
    pub timestamp: f64,
    /// Lyric display timeline after PlayerCap's offset; not the playback position.
    pub play_time: f64,
    pub position: f64,
    pub progress: f64,
}

/// Source-neutral ingest snapshot for both external-player protocols.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPlaybackSnapshot {
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
    pub duration_ms: Option<u64>,
    pub position_ms: u64,
    pub paused: bool,
    pub lyric_index: Option<i32>,
}

pub fn apply_playercap_event(snapshot: &mut ExternalPlaybackSnapshot, event: &PlayerCapEvent) {
    match event.kind.as_str() {
        "song_info_update" => {
            if let Ok(song) = serde_json::from_value::<PlayerCapSongInfo>(event.data.clone()) {
                snapshot.title = song.name;
                snapshot.artist = song.singer;
                snapshot.cover_url = if song.cover.is_empty() { None } else { Some(song.cover) };
                snapshot.lyric_index = None;
            }
        }
        "lyric_update" => {
            if let Ok(lyric) = serde_json::from_value::<PlayerCapLyricUpdate>(event.data.clone()) {
                snapshot.position_ms = (lyric.position.max(0.0) * 1000.0) as u64;
                snapshot.lyric_index = (lyric.index >= 0).then_some(lyric.index);
            }
        }
        "playback_pause" => {
            if let Ok(playback) = serde_json::from_value::<PlayerCapPlayback>(event.data.clone()) {
                snapshot.position_ms = (playback.position.max(0.0) * 1000.0) as u64;
                snapshot.paused = true;
            }
        }
        "playback_resume" => {
            if let Ok(playback) = serde_json::from_value::<PlayerCapPlayback>(event.data.clone()) {
                snapshot.position_ms = (playback.position.max(0.0) * 1000.0) as u64;
                snapshot.paused = false;
            }
        }
        "player_clear" => {
            *snapshot = ExternalPlaybackSnapshot::default();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn clocks_extrapolate_only_while_unpaused() {
        let clock = StageLyricsClock { position_ms: 1000, paused: false, sampled_at_ms: 5000 };
        assert_eq!(clock.position_at(7000), 3000);
        assert_eq!(StageLyricsClock { paused: true, ..clock }.position_at(9000), 1000);
    }

    #[test]
    fn stale_clock_updates_conflict() {
        let mut state = StageState {
            lyrics_session: Some(StageLyricsSession {
                title: None,
                artist: None,
                album: None,
                lyric_source: None,
                duration_ms: None,
                cover_url: None,
                clock: None,
                updated_at: 10,
            }),
            ..StageState::default()
        };
        let update = StageLyricsClockUpdate {
            session_updated_at: 11,
            clock: StageLyricsClock { position_ms: 1, paused: false, sampled_at_ms: 2 },
            duration_ms: None,
        };
        assert_eq!(apply_clock_update(&mut state, &update), Err(ClockUpdateConflict));
    }

    #[test]
    fn connection_file_roundtrip_and_pid_guard() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("folia-stage-test-{}", std::process::id()));
        let path = dir.join("stage.json");
        write_connection_file(&path, 12345, "secret", 42)?;
        let parsed: StageConnectionFile = serde_json::from_str(&fs::read_to_string(&path)?)?;
        assert_eq!(parsed.base_url, "http://127.0.0.1:12345");
        assert!(!remove_connection_file(&path, 43)?);
        assert!(remove_connection_file(&path, 42)?);
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }
}
