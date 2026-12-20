// Stored online-lyrics state decisions; persistence and lyric render-hint migration are host boundaries.

use folia_core::{SongResourceKind, get_song_resource_cache_key};
use serde_json::{Map, Value, json};

pub const ONLINE_LYRICS_STATE_SUFFIX: &str = "_state";

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) | Some(Value::Bool(true)) => true,
    }
}

pub fn get_online_lyrics_state_cache_key(song: &Value) -> String {
    format!("{}{ONLINE_LYRICS_STATE_SUFFIX}", get_song_resource_cache_key(SongResourceKind::Lyric, song))
}

pub fn resolve_online_lyrics(state: Option<&Value>, fallback_lyrics: Option<&Value>) -> Value {
    let fallback = fallback_lyrics.cloned().unwrap_or(Value::Null);
    let Some(state) = state else { return fallback };
    if state.get("lyricsSource").and_then(Value::as_str) == Some("imported") && truthy(state.get("importedLyrics")) {
        return state.get("importedLyrics").cloned().unwrap_or(Value::Null);
    }
    if truthy(state.get("hasOnlineOverride")) {
        return state.get("onlineOverrideLyrics").cloned().unwrap_or(Value::Null);
    }
    fallback
}

/// Stored online-match verdict wins; otherwise the caller's text classifier decides.
pub fn resolve_online_lyrics_pure_music(
    state: Option<&Value>,
    lyrics_text: &str,
    is_pure_music_text: impl FnOnce(&str) -> bool,
) -> bool {
    if state.is_some_and(|state| state.get("lyricsSource").and_then(Value::as_str) == Some("online")) {
        if let Some(value) = state.and_then(|state| state.get("matchedIsPureMusic")).and_then(Value::as_bool) {
            return value;
        }
    }
    is_pure_music_text(lyrics_text)
}

pub fn get_online_lyrics_source_label(state: Option<&Value>) -> &'static str {
    if state.and_then(|state| state.get("lyricsSource")).and_then(Value::as_str) == Some("imported") {
        "imported"
    } else {
        "online"
    }
}

/// Persist an instrumental verdict without erasing an imported selection or unrelated fields.
pub fn mark_online_lyrics_pure_music(previous: Option<&Value>) -> Value {
    let mut object = previous.and_then(Value::as_object).cloned().unwrap_or_else(Map::new);
    let source =
        object.get("lyricsSource").filter(|value| !value.is_null()).cloned().unwrap_or_else(|| json!("online"));
    object.insert("lyricsSource".to_owned(), source);
    object.insert("hasOnlineOverride".to_owned(), json!(true));
    object.insert("onlineOverrideLyrics".to_owned(), Value::Null);
    object.insert("matchedIsPureMusic".to_owned(), json!(true));
    Value::Object(object)
}
