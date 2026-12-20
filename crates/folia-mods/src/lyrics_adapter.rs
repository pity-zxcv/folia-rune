use crate::source_adapter_kit::{source_finite, source_list};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub const ARTIST_ALIASES_READ_PER_ARTIST: usize = 8;
pub const ARTIST_ALIAS_MAX_LENGTH_UTF16: usize = 100;

pub fn folium_chorus_ranges(value: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for item in source_list(value) {
        let Some(range) = item.as_object() else { continue };
        let (Some(start), Some(end)) = (source_finite(range.get("startTime").unwrap_or(&Value::Null)), source_finite(range.get("endTime").unwrap_or(&Value::Null))) else { continue };
        if start >= 0.0 && start < end { out.push(json!({"startTime":start,"endTime":end})); }
    }
    out
}

fn js_key(value: &Value) -> String {
    match value { Value::String(value) => value.clone(), Value::Number(value) => value.to_string(), _ => String::new() }
}

/// getArtistAliases answer normalization: only artist ids present on the host songs, trimmed distinct names.
pub fn folium_artist_aliases(value: &Value, songs: &[Value]) -> Value {
    let Some(answer) = value.as_object() else { return json!({}) };
    let mut ids = Vec::<String>::new();
    let mut seen_ids = HashSet::new();
    for song in songs {
        for artist in song.get("artists").map(source_list).unwrap_or_default() {
            let id = artist.as_object().and_then(|artist| artist.get("id")).map(js_key).unwrap_or_default();
            if !id.is_empty() && seen_ids.insert(id.clone()) { ids.push(id); }
        }
    }
    let mut out = Map::new();
    for id in ids {
        let Some(names_value) = answer.get(&id) else { continue };
        let mut names = Vec::new();
        let mut seen_names = HashSet::new();
        for name in source_list(names_value) {
            let Some(name) = name.as_str().map(str::trim) else { continue };
            if name.is_empty() || name.encode_utf16().count() > ARTIST_ALIAS_MAX_LENGTH_UTF16 || !seen_names.insert(name.to_owned()) { continue }
            names.push(json!(name));
            if names.len() == ARTIST_ALIASES_READ_PER_ARTIST { break }
        }
        if !names.is_empty() { out.insert(id, Value::Array(names)); }
    }
    Value::Object(out)
}

pub fn folium_search_alias(song: &Value, value: &Value) -> Option<Value> {
    let answer = value.as_object()?;
    let title = answer.get("title").and_then(Value::as_str)?;
    let artist = answer.get("artist").and_then(Value::as_str)?;
    let mut out = json!({"song":song,"title":title,"artist":artist});
    if let Some(album) = answer.get("album").and_then(Value::as_str) { out["album"] = json!(album); }
    Some(out)
}

pub fn folium_alternate_artist_name(value: &Value) -> Option<String> {
    value.as_str().filter(|value| !value.is_empty()).map(str::to_owned)
}

pub fn folium_prefers_own_word_by_word(lyrics: &Value) -> bool {
    lyrics.get("prefersOwnWordByWord") == Some(&Value::Bool(true))
}
