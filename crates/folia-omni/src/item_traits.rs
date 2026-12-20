use crate::{OnlineMusicProviderRegistry, SourceState, can_play_song_externally, plays_song_on_surface};
use folia_core::get_playback_source_ref;
use serde_json::{Value, json};

pub fn song_traits(route: &str) -> Value {
    json!({"kind":"song","lyrics":"match","likable":true,"reported":true,"route":route})
}

fn route_of(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    provider_id: &str,
    source_state: SourceState,
) -> &'static str {
    if source_state != SourceState::Enabled || !can_play_song_externally(registry, song) {
        return "audio";
    }
    if plays_song_on_surface(registry, song) { "surface" } else { "external" }
}

pub fn item_traits(registry: &OnlineMusicProviderRegistry, song: &Value, source_state: SourceState) -> Value {
    let source = get_playback_source_ref(song);
    if source.get("kind").and_then(Value::as_str) != Some("online") {
        return song_traits("audio");
    }
    let provider_id = source.get("providerId").and_then(Value::as_str).unwrap_or("");
    let route = route_of(registry, song, provider_id, source_state);
    let kind = song.get("itemKind").and_then(Value::as_str).filter(|kind| !kind.is_empty()).unwrap_or("song");
    if kind == "song" {
        return song_traits(route);
    }
    let Some(declared) =
        registry.get(provider_id).and_then(|provider| provider.item_kinds.as_ref()).and_then(|kinds| kinds.get(kind))
    else {
        return song_traits(route);
    };
    json!({
        "kind": kind,
        "lyrics": declared.get("lyrics").filter(|value| !value.is_null()).cloned().unwrap_or(json!("match")),
        "likable": declared.get("likable").filter(|value| !value.is_null()).cloned().unwrap_or(json!(true)),
        "reported": declared.get("reported").filter(|value| !value.is_null()).cloned().unwrap_or(json!(true)),
        "route": route,
    })
}

pub fn sounds_in_host(registry: &OnlineMusicProviderRegistry, song: &Value, source_state: SourceState) -> bool {
    item_traits(registry, song, source_state).get("route").and_then(Value::as_str) == Some("audio")
}
