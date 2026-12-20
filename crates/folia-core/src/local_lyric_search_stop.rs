// Automatic local-lyric search stop bookkeeping; durable song storage is a host boundary.

use crate::js_string;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const LOCAL_LYRIC_SEARCH_MISS_LIMIT: u64 = 2;
pub const LOCAL_LYRIC_SEARCH_MISS_GAP_MS: f64 = 30.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct LocalLyricSearchAsk {
    pub inputs: String,
    pub sources: Vec<String>,
    pub best_lyric: bool,
}

pub fn local_lyric_search_inputs(context: &Value, song: &Value) -> String {
    let candidate = context.get("metadataCandidate").filter(|candidate| !candidate.is_null()).map(|candidate| {
        json!([candidate.get("source").cloned().unwrap_or(Value::Null), js_string(candidate.get("songId")),])
    });
    serde_json::to_string(&json!([
        context.get("title").cloned().unwrap_or(Value::Null),
        context.get("artist").cloned().unwrap_or(Value::Null),
        context.get("album").cloned().unwrap_or(Value::Null),
        context.get("durationMs").cloned().unwrap_or(Value::Null),
        candidate.unwrap_or(Value::Null),
        song.get("fileSignature").cloned().unwrap_or(Value::Null),
    ]))
    .unwrap_or_default()
}

fn read_misses(value: Option<&Value>) -> Option<Value> {
    let object = value?.as_object()?;
    let inputs = object.get("inputs")?.as_str()?;
    let count = object.get("count")?.as_f64()?;
    if count.fract() != 0.0 || count <= 0.0 {
        return None;
    }
    let mut result = serde_json::Map::new();
    result.insert("inputs".to_owned(), json!(inputs));
    result.insert("count".to_owned(), json!(count));
    if let Some(sources) = object.get("sources").and_then(Value::as_array) {
        if sources.iter().all(|source| source.is_string()) {
            result.insert("sources".to_owned(), Value::Array(sources.clone()));
        }
    }
    if let Some(best) = object.get("bestLyric").and_then(Value::as_bool) {
        result.insert("bestLyric".to_owned(), json!(best));
    }
    if let Some(at) = object.get("at").and_then(Value::as_f64).filter(|at| at.is_finite()) {
        result.insert("at".to_owned(), json!(at));
    }
    Some(Value::Object(result))
}

fn asks_more(misses: &Value, ask: &LocalLyricSearchAsk) -> bool {
    let source_added = misses
        .get("sources")
        .and_then(Value::as_array)
        .is_some_and(|asked| ask.sources.iter().any(|source| !asked.iter().any(|held| held.as_str() == Some(source))));
    let best_turned_on = misses.get("bestLyric").and_then(Value::as_bool) == Some(false) && ask.best_lyric;
    source_added || best_turned_on
}

fn misses_to_count_on(song: &Value, ask: &LocalLyricSearchAsk) -> Option<Value> {
    let misses = read_misses(song.get("lyricSearchMisses"))?;
    if misses.get("inputs").and_then(Value::as_str) == Some(ask.inputs.as_str()) && !asks_more(&misses, ask) {
        Some(misses)
    } else {
        None
    }
}

pub fn lyric_search_misses_for(song: &Value, ask: &LocalLyricSearchAsk) -> u64 {
    misses_to_count_on(song, ask)
        .and_then(|misses| misses.get("count").and_then(Value::as_f64).map(|count| count as u64))
        .unwrap_or(0)
}

pub fn is_lyric_search_stopped_for(song: &Value, ask: &LocalLyricSearchAsk) -> bool {
    lyric_search_misses_for(song, ask) >= LOCAL_LYRIC_SEARCH_MISS_LIMIT
}

pub fn has_stopping_lyric_search_misses(song: &Value) -> bool {
    read_misses(song.get("lyricSearchMisses"))
        .and_then(|misses| misses.get("count").and_then(Value::as_f64).map(|count| count as u64))
        .unwrap_or(0)
        >= LOCAL_LYRIC_SEARCH_MISS_LIMIT
}

pub fn next_lyric_search_misses(song: &Value, ask: &LocalLyricSearchAsk, now: f64) -> Option<Value> {
    let before = misses_to_count_on(song, ask);
    if let Some(at) = before.as_ref().and_then(|misses| misses.get("at")).and_then(Value::as_f64) {
        if now >= at && now - at < LOCAL_LYRIC_SEARCH_MISS_GAP_MS {
            return None;
        }
    }
    let count =
        before.as_ref().and_then(|misses| misses.get("count")).and_then(Value::as_f64).unwrap_or(0.0) as u64 + 1;
    Some(json!({
        "inputs": ask.inputs.clone(),
        "count": count,
        "sources": ask.sources.clone(),
        "bestLyric": ask.best_lyric,
        "at": now,
    }))
}

#[derive(Default)]
pub struct LocalLyricSearchStopState {
    clear_count: u64,
    last_clear_of_all: u64,
    last_clear_of: HashMap<String, u64>,
}

impl LocalLyricSearchStopState {
    pub fn clear_epoch_of(&self, song_id: &str) -> u64 {
        self.last_clear_of_all.max(self.last_clear_of.get(song_id).copied().unwrap_or(0))
    }

    fn note_clear(&mut self, song_ids: Option<&[String]>) {
        self.clear_count += 1;
        if let Some(song_ids) = song_ids {
            for song_id in song_ids {
                self.last_clear_of.insert(song_id.clone(), self.clear_count);
            }
        } else {
            self.last_clear_of_all = self.clear_count;
        }
    }

    pub fn note_songs_cleared(&mut self, song_ids: &[String]) {
        self.note_clear(Some(song_ids));
    }

    pub fn note_all_cleared(&mut self) {
        self.note_clear(None);
    }
}

pub fn apply_stored_lyric_search_misses(songs: &mut [Value], records: &[Value]) {
    for song in songs {
        let Some(id) = song.get("id") else { continue };
        let Some(record) = records.iter().find(|record| record.get("id") == Some(id)) else { continue };
        if let Some(misses) = record.get("lyricSearchMisses").filter(|misses| !misses.is_null()) {
            song["lyricSearchMisses"] = misses.clone();
        } else if let Some(object) = song.as_object_mut() {
            object.remove("lyricSearchMisses");
        }
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

pub fn sanitize_local_song_for_storage(song: &Value) -> Value {
    let Some(object) = song.as_object() else { return song.clone() };
    let mut persisted = serde_json::Map::new();
    for (key, value) in object {
        if key != "fileHandle" && key != "embeddedCover" && key != "albumContextKey" {
            persisted.insert(key.clone(), value.clone());
        }
    }
    let mut persisted = Value::Object(persisted);
    if let Some(album_key) = crate::get_local_song_album_context_key(&persisted) {
        persisted["albumContextKey"] = json!(album_key);
    }
    persisted
}

pub trait LocalLyricSearchSongStore {
    fn get_song(&mut self, song_id: &str) -> Option<Value>;
    fn put_song(&mut self, song: &Value);
    fn bulk_get_songs(&mut self, song_ids: &[String]) -> Vec<Option<Value>>;
    fn bulk_put_songs(&mut self, songs: &[Value]);
    fn all_songs(&mut self) -> Vec<Value>;
    fn notify_stop_changed(&mut self, song_ids: &[String]);
}

pub fn record_local_song_lyric_search_miss(
    state: &LocalLyricSearchStopState,
    store: &mut dyn LocalLyricSearchSongStore,
    song_id: &str,
    ask: &LocalLyricSearchAsk,
    epoch: u64,
    now: f64,
) -> Option<Value> {
    if state.clear_epoch_of(song_id) != epoch {
        return None;
    }
    let song = store.get_song(song_id)?;
    if truthy(song.get("matchedLyrics"))
        || truthy(song.get("matchedIsPureMusic"))
        || truthy(song.get("markedPureMusic"))
    {
        return None;
    }
    let misses = next_lyric_search_misses(&song, ask, now)?;
    let mut updated = song.clone();
    updated["lyricSearchMisses"] = misses.clone();
    store.put_song(&sanitize_local_song_for_storage(&updated));
    if misses.get("count").and_then(Value::as_f64).is_some_and(|count| count == LOCAL_LYRIC_SEARCH_MISS_LIMIT as f64) {
        store.notify_stop_changed(&[song_id.to_owned()]);
    }
    Some(misses)
}

fn dedupe_ids(ids: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    ids.iter().filter(|id| seen.insert((*id).clone())).cloned().collect()
}

pub fn forget_local_song_lyric_search_misses(
    state: &mut LocalLyricSearchStopState,
    store: &mut dyn LocalLyricSearchSongStore,
    song_ids: Option<&[String]>,
) -> Vec<String> {
    match song_ids {
        None => state.note_all_cleared(),
        Some(ids) => state.note_songs_cleared(ids),
    }
    let songs = if let Some(ids) = song_ids {
        store
            .bulk_get_songs(&dedupe_ids(ids))
            .into_iter()
            .flatten()
            .filter(|song| song.as_object().is_some_and(|object| object.contains_key("lyricSearchMisses")))
            .collect::<Vec<_>>()
    } else {
        store
            .all_songs()
            .into_iter()
            .filter(|song| song.as_object().is_some_and(|object| object.contains_key("lyricSearchMisses")))
            .collect::<Vec<_>>()
    };
    if songs.is_empty() {
        return Vec::new();
    }
    let cleared = songs
        .iter()
        .map(|song| {
            let mut song = song.clone();
            if let Some(object) = song.as_object_mut() {
                object.remove("lyricSearchMisses");
            }
            sanitize_local_song_for_storage(&song)
        })
        .collect::<Vec<_>>();
    store.bulk_put_songs(&cleared);
    let ids =
        cleared.iter().filter_map(|song| song.get("id").and_then(Value::as_str).map(str::to_owned)).collect::<Vec<_>>();
    store.notify_stop_changed(&ids);
    ids
}
