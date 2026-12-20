// Shared playback publisher models before protocol-specific host adaptation.

use crate::{
    OnlineMusicProviderRegistry, StagePlayerSnapshotInput, build_stage_player_snapshot, queue_index_of,
    resolve_playback_neighbors, resolve_playback_song_artist, resolve_playback_song_cover_url,
};
use folia_core::get_playback_song_key;
use serde_json::{Map, Value, json};

fn clamp_finite_number(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value.filter(|value| !value.is_empty()).map(str::to_owned)
}

fn playback_sync_bridge_cover_url(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    cover_url: Option<&str>,
    cached_cover_url: Option<&str>,
) -> Option<String> {
    non_empty(cover_url)
        .or_else(|| non_empty(cached_cover_url))
        .or_else(|| resolve_playback_song_cover_url(registry, song))
}

#[derive(Clone, Debug)]
pub struct PlaybackSyncBridgeModel {
    pub active_playback_context: String,
    pub current_song: Option<Value>,
    pub play_queue: Vec<Value>,
    pub has_track: bool,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub cover_url: Option<String>,
    pub current_index: isize,
    pub current_time_sec: f64,
    pub stage_position_sec: f64,
    pub duration_sec: f64,
    pub stage_duration_sec: f64,
    pub player_state: String,
    pub loop_mode: String,
    pub is_fm_mode: bool,
    pub can_go_previous: bool,
    pub can_go_next: bool,
    pub controls_disabled: bool,
    pub is_stage_active: bool,
    pub transparent_mode_enabled: bool,
    pub main_window_click_through_enabled: bool,
    pub main_window_always_on_top: bool,
    pub main_window_border_visible: bool,
    pub player_chrome_hidden: bool,
    pub export_state: Value,
    pub is_daylight: bool,
    pub is_liked: bool,
    pub main_window_width: f64,
    pub main_window_height: f64,
    pub lyric_offset_ms: Option<f64>,
    pub sampled_at: f64,
}

pub struct PlaybackSyncBridgeInput<'a> {
    pub active_playback_context: &'a str,
    pub current_song: Option<&'a Value>,
    pub play_queue: &'a [Value],
    pub current_time_sec: f64,
    pub stage_position_sec: Option<f64>,
    pub duration_sec: f64,
    pub stage_duration_sec: Option<f64>,
    pub player_state: &'a str,
    pub cover_url: Option<&'a str>,
    pub cached_cover_url: Option<&'a str>,
    pub effective_loop_mode: &'a str,
    pub is_fm_mode: bool,
    pub is_stage_active: bool,
    pub controls_disabled: bool,
    pub transparent_mode_enabled: bool,
    pub main_window_click_through_enabled: bool,
    pub main_window_always_on_top: bool,
    pub main_window_border_visible: bool,
    pub player_chrome_hidden: bool,
    pub export_state: Value,
    pub is_daylight: bool,
    pub is_liked: bool,
    pub main_window_width: f64,
    pub main_window_height: f64,
    pub lyric_offset_ms: Option<f64>,
    pub sampled_at: f64,
}

pub fn build_playback_sync_bridge_model(
    registry: &OnlineMusicProviderRegistry,
    input: PlaybackSyncBridgeInput<'_>,
) -> PlaybackSyncBridgeModel {
    let has_track = !input.is_stage_active && input.current_song.is_some();
    let current_index = queue_index_of(input.play_queue, input.current_song);
    let neighbors = resolve_playback_neighbors(
        registry,
        input.play_queue,
        input.current_song,
        input.effective_loop_mode,
        input.is_fm_mode,
        input.is_stage_active,
        false,
    );
    let safe_current_time_sec = clamp_finite_number(input.current_time_sec, 0.0).max(0.0);
    let safe_duration_sec = clamp_finite_number(input.duration_sec, 0.0).max(0.0);
    PlaybackSyncBridgeModel {
        active_playback_context: input.active_playback_context.to_owned(),
        current_song: input.current_song.cloned(),
        play_queue: input.play_queue.to_vec(),
        has_track,
        title: input.current_song.and_then(|song| song.get("name")).and_then(Value::as_str).map(str::to_owned),
        artist: resolve_playback_song_artist(registry, input.current_song),
        cover_url: playback_sync_bridge_cover_url(
            registry,
            input.current_song,
            input.cover_url,
            input.cached_cover_url,
        ),
        current_index,
        current_time_sec: safe_current_time_sec,
        stage_position_sec: clamp_finite_number(input.stage_position_sec.unwrap_or(safe_current_time_sec), 0.0)
            .max(0.0),
        duration_sec: safe_duration_sec,
        stage_duration_sec: clamp_finite_number(input.stage_duration_sec.unwrap_or(safe_duration_sec), 0.0).max(0.0),
        player_state: input.player_state.to_owned(),
        loop_mode: input.effective_loop_mode.to_owned(),
        is_fm_mode: input.is_fm_mode,
        can_go_previous: neighbors.prev.can_go,
        can_go_next: neighbors.next.can_go,
        controls_disabled: input.controls_disabled || !has_track,
        is_stage_active: input.is_stage_active,
        transparent_mode_enabled: input.transparent_mode_enabled,
        main_window_click_through_enabled: input.main_window_click_through_enabled,
        main_window_always_on_top: input.main_window_always_on_top,
        main_window_border_visible: input.main_window_border_visible,
        player_chrome_hidden: input.player_chrome_hidden,
        export_state: input.export_state,
        is_daylight: input.is_daylight,
        is_liked: input.is_liked,
        main_window_width: input.main_window_width,
        main_window_height: input.main_window_height,
        lyric_offset_ms: input.lyric_offset_ms,
        sampled_at: input.sampled_at,
    }
}

fn nullable_string(value: Option<&str>) -> Value {
    value.map(|value| json!(value)).unwrap_or(Value::Null)
}

pub fn playback_sync_bridge_model_value(model: &PlaybackSyncBridgeModel) -> Value {
    let mut result = Map::new();
    result.insert("activePlaybackContext".to_owned(), json!(model.active_playback_context));
    result.insert("currentSong".to_owned(), model.current_song.clone().unwrap_or(Value::Null));
    result.insert("playQueue".to_owned(), json!(model.play_queue));
    result.insert("hasTrack".to_owned(), json!(model.has_track));
    result.insert("title".to_owned(), nullable_string(model.title.as_deref()));
    result.insert("artist".to_owned(), nullable_string(model.artist.as_deref()));
    result.insert("coverUrl".to_owned(), nullable_string(model.cover_url.as_deref()));
    result.insert("currentIndex".to_owned(), json!(model.current_index));
    result.insert("currentTimeSec".to_owned(), json!(model.current_time_sec));
    result.insert("stagePositionSec".to_owned(), json!(model.stage_position_sec));
    result.insert("durationSec".to_owned(), json!(model.duration_sec));
    result.insert("stageDurationSec".to_owned(), json!(model.stage_duration_sec));
    result.insert("playerState".to_owned(), json!(model.player_state));
    result.insert("loopMode".to_owned(), json!(model.loop_mode));
    result.insert("isFmMode".to_owned(), json!(model.is_fm_mode));
    result.insert("canGoPrevious".to_owned(), json!(model.can_go_previous));
    result.insert("canGoNext".to_owned(), json!(model.can_go_next));
    result.insert("controlsDisabled".to_owned(), json!(model.controls_disabled));
    result.insert("isStageActive".to_owned(), json!(model.is_stage_active));
    result.insert("transparentModeEnabled".to_owned(), json!(model.transparent_mode_enabled));
    result.insert("mainWindowClickThroughEnabled".to_owned(), json!(model.main_window_click_through_enabled));
    result.insert("mainWindowAlwaysOnTop".to_owned(), json!(model.main_window_always_on_top));
    result.insert("mainWindowBorderVisible".to_owned(), json!(model.main_window_border_visible));
    result.insert("playerChromeHidden".to_owned(), json!(model.player_chrome_hidden));
    result.insert("exportState".to_owned(), model.export_state.clone());
    result.insert("isDaylight".to_owned(), json!(model.is_daylight));
    result.insert("isLiked".to_owned(), json!(model.is_liked));
    result.insert("mainWindowWidth".to_owned(), json!(model.main_window_width));
    result.insert("mainWindowHeight".to_owned(), json!(model.main_window_height));
    if let Some(offset) = model.lyric_offset_ms {
        result.insert("lyricOffsetMs".to_owned(), json!(offset));
    }
    result.insert("sampledAt".to_owned(), json!(model.sampled_at));
    Value::Object(result)
}

pub struct RemoteControlSnapshotOptions<'a> {
    pub lyrics: Option<&'a Value>,
    pub include_lyrics: bool,
    pub player_chrome_visibility_mode: &'a str,
    pub subtitle_content_mode: &'a str,
    pub track_transition: Option<&'a Value>,
}

pub fn build_remote_control_snapshot_from_playback_sync_bridge(
    registry: &OnlineMusicProviderRegistry,
    model: &PlaybackSyncBridgeModel,
    options: RemoteControlSnapshotOptions<'_>,
) -> Value {
    let neighbors = resolve_playback_neighbors(
        registry,
        &model.play_queue,
        model.current_song.as_ref(),
        &model.loop_mode,
        model.is_fm_mode,
        model.is_stage_active,
        true,
    );
    let track_key = if model.has_track { model.current_song.as_ref().map(get_playback_song_key) } else { None };
    let mut result = Map::new();
    result.insert("hasTrack".to_owned(), json!(model.has_track));
    result.insert("trackKey".to_owned(), track_key.map(|value| json!(value)).unwrap_or(Value::Null));
    result.insert("title".to_owned(), nullable_string(model.title.as_deref()));
    result.insert("artist".to_owned(), nullable_string(model.artist.as_deref()));
    result.insert("coverUrl".to_owned(), nullable_string(model.cover_url.as_deref()));
    result.insert("currentTime".to_owned(), json!(model.current_time_sec));
    result.insert("duration".to_owned(), json!(model.duration_sec));
    result.insert("playerState".to_owned(), json!(model.player_state));
    result.insert("loopMode".to_owned(), json!(model.loop_mode));
    result.insert("canGoPrevious".to_owned(), json!(model.can_go_previous));
    result.insert("canGoNext".to_owned(), json!(model.can_go_next));
    for (prefix, neighbor) in [("prev", &neighbors.prev), ("next", &neighbors.next)] {
        result.insert(format!("{prefix}TrackKey"), nullable_string(neighbor.key.as_deref()));
        result.insert(format!("{prefix}TrackTitle"), nullable_string(neighbor.title.as_deref()));
        result.insert(format!("{prefix}TrackArtist"), nullable_string(neighbor.artist.as_deref()));
        result.insert(format!("{prefix}TrackCoverUrl"), nullable_string(neighbor.cover_url.as_deref()));
    }
    result.insert("trackTransition".to_owned(), options.track_transition.cloned().unwrap_or(Value::Null));
    result.insert("controlsDisabled".to_owned(), json!(model.controls_disabled));
    result.insert("isStageActive".to_owned(), json!(model.is_stage_active));
    result.insert("transparentModeEnabled".to_owned(), json!(model.transparent_mode_enabled));
    result.insert("mainWindowClickThroughEnabled".to_owned(), json!(model.main_window_click_through_enabled));
    result.insert("mainWindowAlwaysOnTop".to_owned(), json!(model.main_window_always_on_top));
    result.insert("mainWindowBorderVisible".to_owned(), json!(model.main_window_border_visible));
    result.insert("playerChromeHidden".to_owned(), json!(model.player_chrome_hidden));
    result.insert("playerChromeVisibilityMode".to_owned(), json!(options.player_chrome_visibility_mode));
    result.insert("exportState".to_owned(), model.export_state.clone());
    result.insert("isDaylight".to_owned(), json!(model.is_daylight));
    if options.include_lyrics {
        result.insert("lyrics".to_owned(), options.lyrics.cloned().unwrap_or(Value::Null));
    }
    if let Some(offset) = model.lyric_offset_ms {
        result.insert("lyricOffsetMs".to_owned(), json!(offset));
    }
    result.insert("subtitleContentMode".to_owned(), json!(options.subtitle_content_mode));
    result.insert("isLiked".to_owned(), json!(model.is_liked));
    result.insert("updatedAt".to_owned(), json!(model.sampled_at));
    result.insert("mainWindowWidth".to_owned(), json!(model.main_window_width));
    result.insert("mainWindowHeight".to_owned(), json!(model.main_window_height));
    Value::Object(result)
}

pub fn build_stage_player_snapshot_from_playback_sync_bridge(
    registry: &OnlineMusicProviderRegistry,
    model: &PlaybackSyncBridgeModel,
) -> Value {
    build_stage_player_snapshot(
        registry,
        StagePlayerSnapshotInput {
            active_playback_context: &model.active_playback_context,
            is_external_playback_source_active: model.is_stage_active,
            current_song: model.current_song.as_ref(),
            play_queue: &model.play_queue,
            player_state: &model.player_state,
            position_ms: model.stage_position_sec * 1000.0,
            duration_ms: model.stage_duration_sec * 1000.0,
            can_go_previous: model.can_go_previous,
            can_go_next: model.can_go_next,
            cover_url: model.cover_url.as_deref(),
            now_ms: model.sampled_at,
        },
    )
}

pub fn build_discord_presence_snapshot_from_playback_sync_bridge(model: &PlaybackSyncBridgeModel) -> Value {
    json!({
        "hasTrack": model.has_track,
        "title": model.title,
        "artist": model.artist,
        "coverUrl": model.cover_url,
        "currentTime": model.current_time_sec,
        "duration": model.duration_sec,
        "playerState": model.player_state,
        "updatedAt": model.sampled_at,
    })
}

pub fn build_taskbar_controls_from_playback_sync_bridge(model: &PlaybackSyncBridgeModel) -> Value {
    json!({
        "hasActiveTrack": model.has_track,
        "canGoPrevious": model.can_go_previous,
        "canGoNext": model.can_go_next,
        "isPlaying": model.has_track && model.player_state == "PLAYING",
    })
}
