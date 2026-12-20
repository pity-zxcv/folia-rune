//! Current-online-song metadata hydration state machine (`useOnlineSongMetadataHydration`).

use folia_core::js_string;
use serde_json::{Map, Value};

pub fn is_same_online_song(left: Option<&Value>, right: &Value) -> bool {
    let Some(left_ref) = left.and_then(|song| song.pointer("/sourceRef")) else {
        return false;
    };
    let Some(right_ref) = right.pointer("/sourceRef") else {
        return false;
    };
    left_ref.get("kind").and_then(Value::as_str) == Some("online")
        && right_ref.get("kind").and_then(Value::as_str) == Some("online")
        && left_ref.get("providerId") == right_ref.get("providerId")
        && js_string(left_ref.get("mediaId")) == js_string(right_ref.get("mediaId"))
}

pub fn online_song_key(song: &Value) -> Option<String> {
    let source_ref = song.pointer("/sourceRef")?;
    if source_ref.get("kind").and_then(Value::as_str) != Some("online") {
        return None;
    }
    Some(format!(
        "{}:{}",
        source_ref.get("providerId").and_then(Value::as_str).unwrap_or_default(),
        js_string(source_ref.get("mediaId"))
    ))
}

fn shallow_merge(first: &Value, second: &Value) -> Value {
    let mut merged = Map::new();
    if let Some(object) = first.as_object() {
        for (key, value) in object {
            merged.insert(key.clone(), value.clone());
        }
    }
    if let Some(object) = second.as_object() {
        for (key, value) in object {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged.into()
}

/// The hydrated song shape upstream writes: resolved top-level fields win, while album is merged
/// existing-then-resolved so provider hydration does not drop locally known album fields.
pub fn merge_hydrated_online_song(existing: &Value, resolved: &Value) -> Value {
    let mut merged = shallow_merge(existing, resolved);
    if let Some(object) = merged.as_object_mut() {
        object.insert(
            "album".to_owned(),
            shallow_merge(existing.get("album").unwrap_or(&Value::Null), resolved.get("album").unwrap_or(&Value::Null)),
        );
    }
    merged
}

pub struct OnlineSongMetadataHydration {
    hydrated_song_key: Option<String>,
    next_generation: u64,
    active_generation: u64,
}

impl Default for OnlineSongMetadataHydration {
    fn default() -> Self {
        Self { hydrated_song_key: None, next_generation: 0, active_generation: 0 }
    }
}

impl OnlineSongMetadataHydration {
    /// One dependency-changing effect pass. Returns `(generation, songKey)` when the host should ask
    /// omni to resolve catalog refs. Every pass invalidates the previous effect's callback.
    pub fn begin_effect(&mut self, current_song: Option<&Value>, can_resolve_album: bool) -> Option<(u64, String)> {
        self.active_generation = 0;
        let song = current_song?;
        let song_key = online_song_key(song)?;
        if self.hydrated_song_key.as_deref() == Some(song_key.as_str()) || !can_resolve_album {
            return None;
        }
        self.next_generation += 1;
        self.active_generation = self.next_generation;
        Some((self.next_generation, song_key))
    }

    /// A successful resolution. Cancelled generations are ignored. The key is marked hydrated before
    /// the same-object/current-song checks, exactly as upstream.
    pub fn resolve_success(
        &mut self,
        generation: u64,
        song_key: &str,
        current_at_resolve: Option<&Value>,
        original_song: &Value,
        resolved_song: &Value,
        same_object: bool,
    ) -> Option<Value> {
        if generation != self.active_generation {
            return None;
        }
        self.hydrated_song_key = Some(song_key.to_owned());
        if same_object || !is_same_online_song(current_at_resolve, original_song) {
            return None;
        }
        Some(merge_hydrated_online_song(current_at_resolve?, resolved_song))
    }

    pub fn resolve_error(&mut self, generation: u64) -> bool {
        generation == self.active_generation
    }
}
