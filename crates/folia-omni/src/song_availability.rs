use crate::{OnlineMusicProviderRegistry, SourceState};
use folia_core::get_playback_source_ref;
use serde_json::{Value, json};

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false)) && value.as_str() != Some("") && value.as_f64() != Some(0.0)
}

fn online_provider<'a>(
    registry: &'a OnlineMusicProviderRegistry,
    song: &Value,
) -> Option<&'a crate::ProviderRegistration> {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return None;
    }
    registry.get(source.get("providerId").and_then(Value::as_str).unwrap_or(""))
}

pub fn get_song_availability(registry: &OnlineMusicProviderRegistry, song: &Value) -> Value {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return json!({"state":"playable"});
    }
    online_provider(registry, song)
        .and_then(|provider| provider.get_availability.as_ref())
        .map(|get| get(song))
        .filter(truthy)
        .unwrap_or_else(|| json!({"state":"unknown"}))
}

pub fn is_song_unavailable(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> bool {
    song.is_some_and(|song| {
        get_song_availability(registry, song).get("state").and_then(Value::as_str) == Some("unavailable")
    })
}

pub fn get_song_unavailable_label(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    fallback_label: &str,
) -> String {
    let Some(song) = song else { return fallback_label.to_owned() };
    get_song_availability(registry, song)
        .get("label")
        .and_then(Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or(fallback_label)
        .to_owned()
}

pub fn is_song_source_missing(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    state: SourceState,
) -> bool {
    let Some(song) = song else { return false };
    let source = get_playback_source_ref(song);
    source.get("kind").and_then(Value::as_str) == Some("online")
        && !(registry.get(source.get("providerId").and_then(Value::as_str).unwrap_or("")).is_some()
            && state == SourceState::Enabled)
}

pub fn is_song_shown_unplayable(
    registry: &OnlineMusicProviderRegistry,
    song: Option<&Value>,
    state: SourceState,
) -> bool {
    is_song_unavailable(registry, song) || is_song_source_missing(registry, song, state)
}

pub fn get_song_tag(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    state: SourceState,
    unavailable_label: &str,
    video_label: &str,
    source_missing_label: &str,
) -> String {
    if is_song_source_missing(registry, Some(song), state) {
        return source_missing_label.to_owned();
    }
    if is_song_unavailable(registry, Some(song)) {
        return get_song_unavailable_label(registry, Some(song), unavailable_label);
    }
    if song.get("isVideo").and_then(Value::as_bool) == Some(true) { video_label.to_owned() } else { String::new() }
}

pub async fn get_song_replacement(registry: &OnlineMusicProviderRegistry, song: &Value) -> Result<Value, Value> {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return Ok(Value::Null);
    }
    let Some(get) = online_provider(registry, song).and_then(|provider| provider.get_replacement.as_ref()) else {
        return Ok(Value::Null);
    };
    get(song.clone()).await.map(|value| if truthy(&value) { value } else { Value::Null })
}

pub async fn ask_played_song(registry: &OnlineMusicProviderRegistry, song: &Value) -> Option<Value> {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return None;
    }
    let get = online_provider(registry, song).and_then(|provider| provider.get_played_song.as_ref())?;
    Some(get(song.clone()).await.unwrap_or(Value::Null))
}
