// Public Stage-player snapshot construction; wall-clock sampling is injected.

use crate::{OnlineMusicProviderRegistry, get_provider_song_metadata};
use folia_core::{
    get_playback_song_source, is_local_playback_song, is_navidrome_playback_song, is_stage_playback_song, js_string,
    resolve_navidrome_playback_carrier,
};
use serde_json::{Map, Value, json};

fn json_js_number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn finite(value: Option<f64>) -> bool {
    value.is_some_and(f64::is_finite)
}

fn truthy_number(value: Option<f64>) -> bool {
    value.is_some_and(|number| number != 0.0 && !number.is_nan())
}

fn non_empty(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|value| !value.is_empty()).map(str::to_owned)
}

fn song_artists(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> String {
    let Some(song) = song else { return String::new() };
    let metadata = get_provider_song_metadata(registry, Some(song), None);
    let primary = metadata
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    if !primary.is_empty() {
        return primary;
    }
    resolve_navidrome_playback_carrier(song)
        .and_then(|carrier| carrier.get("artists"))
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn song_album(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> String {
    let Some(song) = song else { return String::new() };
    let metadata = get_provider_song_metadata(registry, Some(song), None);
    let primary = metadata.get("album").and_then(|album| album.get("name")).and_then(Value::as_str).unwrap_or("");
    if !primary.is_empty() {
        return primary.to_owned();
    }
    resolve_navidrome_playback_carrier(song)
        .and_then(|carrier| carrier.get("album"))
        .and_then(|album| album.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn song_source(song: Option<&Value>) -> String {
    let Some(song) = song else { return "unknown".to_owned() };
    if is_stage_playback_song(song) {
        return "stage-session".to_owned();
    }
    if is_local_playback_song(song) {
        return "local".to_owned();
    }
    if is_navidrome_playback_song(song) {
        return "navidrome".to_owned();
    }
    get_playback_song_source(song).unwrap_or_default()
}

fn song_id_string(song: &Value) -> Option<String> {
    let id = song.get("id")?;
    if id.is_null() { None } else { Some(js_string(Some(id))) }
}

pub fn build_stage_player_queue_item_id(registry: &OnlineMusicProviderRegistry, song: &Value, index: usize) -> String {
    let _ = registry;
    let source = song_source(Some(song));
    let id = song_id_string(song).unwrap_or_else(|| format!("{source}-{index}"));
    format!("{source}:{id}:{index}")
}

pub fn resolve_stage_player_queue_item_index(
    registry: &OnlineMusicProviderRegistry,
    queue: &[Value],
    queue_item_id: Option<&str>,
) -> isize {
    let Some(queue_item_id) = queue_item_id.filter(|id| !id.is_empty()) else { return -1 };
    let first = queue_item_id.find(':').map(|index| index as isize).unwrap_or(-1);
    let last = queue_item_id.rfind(':').map(|index| index as isize).unwrap_or(-1);
    if first <= 0 || last <= first {
        return -1;
    }
    let encoded_source = &queue_item_id[..first as usize];
    let encoded_song_id = &queue_item_id[first as usize + 1..last as usize];
    let Ok(encoded_index) = queue_item_id[last as usize + 1..].parse::<f64>() else { return -1 };
    if encoded_index.fract() != 0.0 || encoded_index < 0.0 || encoded_index as usize >= queue.len() {
        return -1;
    }
    let index = encoded_index as usize;
    let queued_song = &queue[index];
    let current_source = song_source(Some(queued_song));
    let current_song_id = song_id_string(queued_song).unwrap_or_else(|| "undefined".to_owned());
    if current_source == encoded_source && current_song_id == encoded_song_id { index as isize } else { -1 }
}

fn song_duration_ms(registry: &OnlineMusicProviderRegistry, song: Option<&Value>, fallback_ms: f64) -> f64 {
    let Some(song) = song else { return fallback_ms.floor().max(0.0) };
    let metadata = get_provider_song_metadata(registry, Some(song), None);
    let metadata_duration = metadata.get("durationMs").and_then(Value::as_f64);
    let chosen = if truthy_number(metadata_duration) {
        metadata_duration.unwrap_or(0.0)
    } else if truthy_number(Some(fallback_ms)) {
        fallback_ms
    } else {
        0.0
    };
    chosen.floor().max(0.0)
}

fn queue_item(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    index: usize,
    fallback_cover_url: Option<&str>,
) -> Value {
    let source = song_source(Some(song));
    let id = song_id_string(song).unwrap_or_else(|| format!("{source}-{index}"));
    let metadata = get_provider_song_metadata(registry, Some(song), None);
    let cover_url = non_empty(metadata.get("coverUrl"))
        .or_else(|| fallback_cover_url.filter(|cover| !cover.is_empty()).map(str::to_owned));
    json!({
        "queueItemId": build_stage_player_queue_item_id(registry, song, index),
        "id": id,
        "source": source,
        "title": song.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or("Unknown Song"),
        "artist": song_artists(registry, Some(song)),
        "album": song_album(registry, Some(song)),
        "durationMs": json_js_number(song_duration_ms(registry, Some(song), 0.0)),
        "coverUrl": cover_url,
    })
}

fn playback_context(active_context: &str, external_active: bool, current_song: Option<&Value>) -> &'static str {
    if external_active {
        "external-playback-source"
    } else if active_context == "stage" || current_song.is_some_and(is_stage_playback_song) {
        "stage-session"
    } else {
        "normal-playback"
    }
}

pub struct StagePlayerPositionInput<'a> {
    pub active_playback_context: &'a str,
    pub is_external_playback_source_active: bool,
    pub audio_current_time_sec: Option<f64>,
    pub motion_current_time_sec: f64,
    pub synthetic_stage_lyrics_time_sec: Option<f64>,
}

pub fn resolve_stage_player_position_sec(input: StagePlayerPositionInput<'_>) -> f64 {
    if finite(input.audio_current_time_sec) {
        return input.audio_current_time_sec.unwrap_or(0.0).max(0.0);
    }
    if input.active_playback_context == "stage"
        && !input.is_external_playback_source_active
        && finite(input.synthetic_stage_lyrics_time_sec)
    {
        return input.synthetic_stage_lyrics_time_sec.unwrap_or(0.0).max(0.0);
    }
    if input.motion_current_time_sec.is_finite() {
        return input.motion_current_time_sec.max(0.0);
    }
    0.0
}

pub struct StagePlayerSnapshotInput<'a> {
    pub active_playback_context: &'a str,
    pub is_external_playback_source_active: bool,
    pub current_song: Option<&'a Value>,
    pub play_queue: &'a [Value],
    pub player_state: &'a str,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub can_go_previous: bool,
    pub can_go_next: bool,
    pub cover_url: Option<&'a str>,
    pub now_ms: f64,
}

pub fn build_stage_player_snapshot(
    registry: &OnlineMusicProviderRegistry,
    input: StagePlayerSnapshotInput<'_>,
) -> Value {
    let context =
        playback_context(input.active_playback_context, input.is_external_playback_source_active, input.current_song);
    let current_source = song_source(input.current_song);
    let current_id = input.current_song.and_then(song_id_string).unwrap_or_default();
    let queue_items = input
        .play_queue
        .iter()
        .enumerate()
        .map(|(index, song)| queue_item(registry, song, index, input.cover_url))
        .collect::<Vec<_>>();
    let current_index = if input.current_song.is_some() {
        queue_items
            .iter()
            .position(|item| {
                item.get("source").and_then(Value::as_str) == Some(current_source.as_str())
                    && item.get("id").and_then(Value::as_str) == Some(current_id.as_str())
            })
            .map(|index| index as isize)
            .unwrap_or(-1)
    } else {
        -1
    };
    let has_current = input.current_song.is_some();
    let can_control_transport = context != "external-playback-source" && has_current;
    let can_edit_queue = context == "normal-playback";
    let safe_duration_ms = if input.duration_ms.is_finite() && input.duration_ms > 0.0 {
        input.duration_ms.floor().max(0.0)
    } else {
        song_duration_ms(registry, input.current_song, 0.0)
    };
    let current = input.current_song.map(|song| {
        let metadata = get_provider_song_metadata(registry, Some(song), None);
        let cover_url = input
            .cover_url
            .filter(|cover| !cover.is_empty())
            .map(str::to_owned)
            .or_else(|| non_empty(metadata.get("coverUrl")));
        json!({
            "id": current_id,
            "source": current_source,
            "title": song.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()).unwrap_or("Unknown Song"),
            "artist": song_artists(registry, Some(song)),
            "album": song_album(registry, Some(song)),
            "durationMs": json_js_number(safe_duration_ms),
            "coverUrl": cover_url,
        })
    });
    let mut result = Map::new();
    result.insert("playbackContext".to_owned(), json!(context));
    result.insert("current".to_owned(), current.unwrap_or(Value::Null));
    result.insert("playerState".to_owned(), json!(input.player_state));
    result.insert("positionMs".to_owned(), json_js_number(input.position_ms.floor().max(0.0)));
    result.insert("durationMs".to_owned(), json_js_number(safe_duration_ms));
    result.insert("sampledAtMs".to_owned(), json_js_number(input.now_ms));
    result.insert("updatedAt".to_owned(), json_js_number(input.now_ms));
    result.insert(
        "controlCapabilities".to_owned(),
        json!({
            "play": can_control_transport,
            "pause": can_control_transport,
            "resume": can_control_transport,
            "seek": can_control_transport,
            "previous": context == "normal-playback" && input.can_go_previous,
            "next": context == "normal-playback" && input.can_go_next,
        }),
    );
    result.insert(
        "queueCapabilities".to_owned(),
        json!({
            "append": can_edit_queue,
            "insertNext": can_edit_queue,
            "remove": can_edit_queue,
            "move": can_edit_queue,
            "select": can_edit_queue,
            "clear": can_edit_queue,
        }),
    );
    result.insert(
        "queue".to_owned(),
        json!({"items": queue_items, "currentIndex": current_index, "length": input.play_queue.len()}),
    );
    Value::Object(result)
}
