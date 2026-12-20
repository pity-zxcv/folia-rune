//! Local-song lyric-match context decisions from upstream `localSongMatchContext.ts`.
//! Participation/readiness and platform-source registration are host-injected.

use serde_json::{Value, json};

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}
fn strip_audio_extension(file_name: &str) -> String {
    regex::Regex::new(r"(?i)\.(mp3|flac|m4a|wav|ogg|opus|aac)$").unwrap().replace(file_name, "").to_string()
}
fn text(value: Option<&Value>) -> String { value.and_then(Value::as_str).unwrap_or("").to_string() }
fn artist_names(value: Option<&Value>) -> String {
    value.and_then(Value::as_array).map(|artists| artists.iter().map(|artist| text(artist.get("name"))).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

pub struct LocalSongMatchHost<'a> {
    pub ready_sources: &'a [String],
    pub paused_sources: &'a [String],
    pub sources_settled: bool,
    pub platform_sources: &'a Value,
}

impl LocalSongMatchHost<'_> {
    fn takes_part_now(&self, source: &str) -> bool { self.ready_sources.iter().any(|id| id == source) }
    fn out_for_now(&self, source: &str) -> bool {
        !self.sources_settled || self.paused_sources.iter().any(|id| id == source)
    }
    fn platform_source(&self, provider: &str) -> Option<&Value> {
        self.platform_sources.get(provider).filter(|source| source.get("platform").and_then(Value::as_bool) != Some(false))
    }
}

pub fn build_local_song_lyric_match_context(song: &Value, resolved_metadata: Option<&Value>, host: &LocalSongMatchHost) -> Value {
    let title0 = text(song.get("title"));
    let title = if !title0.is_empty() { title0 } else { strip_audio_extension(&text(song.get("fileName"))) };
    let resolved_artist = resolved_metadata.and_then(|meta| meta.get("artistNames")).and_then(Value::as_array).map(|names| names.iter().map(|name| text(Some(name))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let online = song.get("onlineMetadata");
    let online_artist = online.map(|meta| artist_names(meta.get("artists"))).unwrap_or_default();
    let imported_artist = song.get("importedMetadata").and_then(|meta| meta.get("artistNames")).and_then(Value::as_array).map(|names| names.iter().map(|name| text(Some(name))).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let artist = [resolved_artist, online_artist, imported_artist].into_iter().find(|value| !value.is_empty()).unwrap_or_default();
    let resolved_album = resolved_metadata.and_then(|meta| meta.get("albumName")).and_then(Value::as_str).unwrap_or("");
    let online_album = online.and_then(|meta| meta.get("album")).and_then(|album| album.get("name")).and_then(Value::as_str).unwrap_or("");
    let imported_album = song.get("importedMetadata").and_then(|meta| meta.get("albumName")).and_then(Value::as_str).unwrap_or("");
    let album = [resolved_album, online_album, imported_album].into_iter().find(|value| !value.is_empty()).unwrap_or("");

    let provider = online.and_then(|meta| meta.get("source")).and_then(Value::as_str).unwrap_or("");
    let source = if provider.is_empty() { None } else { host.platform_source(provider) };
    let song_id = online.and_then(|meta| meta.get("songId"));
    let has_selected_identity = source.is_some_and(|entry| entry.get("localMetadataIdentity").and_then(Value::as_bool) == Some(true))
        && source.is_some_and(|entry| host.takes_part_now(provider) || host.out_for_now(provider))
        && song_id.is_some_and(|id| !id.is_null())
        && song_id.is_some_and(|id| if id.is_string() { !id.as_str().unwrap().trim().is_empty() } else { true });

    let duration = song.get("duration").and_then(Value::as_f64).filter(|duration| *duration != 0.0).unwrap_or(0.0);
    let duration_value = if duration.fract() == 0.0 && duration.abs() <= 9_007_199_254_740_991.0 { json!(duration as i64) } else { json!(duration) };
    let mut out = json!({
        "title": title,
        "artist": artist,
        "album": album,
        "durationMs": duration_value,
    });
    if has_selected_identity {
        out["metadataCandidate"] = json!({"source": provider, "songId": song_id.cloned().unwrap_or(Value::Null)});
    }
    out
}

pub fn should_run_local_song_automatic_match(song: &Value, host: &LocalSongMatchHost) -> bool {
    if !truthy(song.get("noAutoMatch")) { return true; }
    let context = build_local_song_lyric_match_context(song, None, host);
    context.get("metadataCandidate").and_then(|candidate| candidate.get("source")).and_then(Value::as_str).is_some_and(|source| host.takes_part_now(source))
}

pub fn should_refresh_local_song_lyrics_from_metadata(song: &Value, host: &LocalSongMatchHost) -> bool {
    let context = build_local_song_lyric_match_context(song, None, host);
    let candidate_ready = context.get("metadataCandidate").and_then(|candidate| candidate.get("source")).and_then(Value::as_str).is_some_and(|source| host.takes_part_now(source));
    !truthy(song.get("markedPureMusic"))
        && !truthy(song.get("hasManualLyricSelection"))
        && candidate_ready
        && (truthy(song.get("matchedLyrics")) || truthy(song.get("matchedIsPureMusic")))
        && !song.as_object().is_some_and(|object| object.contains_key("matchedLyricsSongId"))
}
