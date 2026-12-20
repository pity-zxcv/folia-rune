// Playback-facing song display fields shared by current and neighbor tracks.

use crate::{OnlineMusicProviderRegistry, get_provider_song_metadata};
use serde_json::Value;

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) | Some(Value::Bool(true)) => true,
    }
}

fn resolve_navidrome_playback_carrier(song: &Value) -> Option<&Value> {
    let navidrome_data = song.get("navidromeData");
    if truthy(navidrome_data)
        && navidrome_data.and_then(|value| value.get("isNavidrome")).and_then(Value::as_bool) == Some(true)
    {
        return navidrome_data;
    }
    if song.get("isNavidrome").and_then(Value::as_bool) == Some(true) && truthy(navidrome_data) {
        return Some(song);
    }
    None
}

fn artist_names<'a>(value: Option<&'a Value>) -> Vec<&'a str> {
    value
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| artist.get("name").and_then(Value::as_str))
                .filter(|name| !name.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Artist: provider metadata first, then the Navidrome carrier's own artists.
pub fn resolve_playback_song_artist(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> Option<String> {
    let song = song?;
    let metadata = get_provider_song_metadata(registry, Some(song), None);
    let primary = artist_names(metadata.get("artists"));
    if !primary.is_empty() {
        return Some(primary.join(", "));
    }
    let carrier = resolve_navidrome_playback_carrier(song)?;
    let fallback = artist_names(carrier.get("artists"));
    if fallback.is_empty() { None } else { Some(fallback.join(", ")) }
}

/// Cover: the song's own metadata only, not the player's realtime/cache cover.
pub fn resolve_playback_song_cover_url(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> Option<String> {
    let metadata = get_provider_song_metadata(registry, Some(song?), None);
    let cover = metadata.get("coverUrl").and_then(Value::as_str)?;
    if cover.is_empty() { None } else { Some(cover.to_owned()) }
}
