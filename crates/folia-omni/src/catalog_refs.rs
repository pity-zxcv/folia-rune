use crate::provider_registry::{OnlineMusicProviderRegistry, ProviderRegistration};
use serde_json::{Value, json};

fn object(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

fn source_provider_id(song: &Value) -> Option<&str> {
    let source = song.get("sourceRef")?;
    (source.get("kind").and_then(Value::as_str) == Some("online"))
        .then(|| source.get("providerId").and_then(Value::as_str))
        .flatten()
}

fn is_matching_ref(reference: Option<&Value>, provider_id: &str, kind: &str) -> bool {
    reference.is_some_and(|reference| {
        object(reference).is_some()
            && reference.get("providerId").and_then(Value::as_str) == Some(provider_id)
            && reference.get("kind").and_then(Value::as_str) == Some(kind)
            && reference.get("id").and_then(Value::as_str) != Some("")
    })
}

fn js_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(boolean) => *boolean,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn id_is_empty_string(value: &Value) -> bool {
    value.get("id").and_then(Value::as_str) == Some("")
}

fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}

fn strict_json_same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => left == right,
    }
}

fn artists(song: &Value) -> &[Value] {
    song.get("artists").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn target_name(target: &Value) -> &str {
    target.get("name").and_then(Value::as_str).unwrap_or("")
}

fn original_artist_index_of(song: &Value, kind: &str, requested: &Value) -> isize {
    if kind != "artist" {
        return -1;
    }
    artists(song)
        .iter()
        .position(|artist| {
            std::ptr::eq(artist, requested)
                || strict_json_same(
                    artist.get("id").unwrap_or(&Value::Null),
                    requested.get("id").unwrap_or(&Value::Null),
                )
                || artist.get("name") == requested.get("name")
        })
        .map(|index| index as isize)
        .unwrap_or(-1)
}

fn find_resolved_target<'a>(
    resolved_song: &'a Value,
    kind: &str,
    requested: &Value,
    original_artist_index: isize,
) -> Option<&'a Value> {
    if kind == "album" {
        return resolved_song.get("album").filter(|album| !album.is_null());
    }
    let requested_name = target_name(requested).trim().to_lowercase();
    let resolved = artists(resolved_song);
    if !requested_name.is_empty() {
        if let Some(found) = resolved.iter().find(|artist| target_name(artist).trim().to_lowercase() == requested_name)
        {
            return Some(found);
        }
    }
    if let Some(found) = resolved.iter().find(|artist| {
        strict_json_same(artist.get("id").unwrap_or(&Value::Null), requested.get("id").unwrap_or(&Value::Null))
    }) {
        return Some(found);
    }
    (original_artist_index >= 0).then(|| resolved.get(original_artist_index as usize)).flatten()
}

fn catalog_ref_of(
    song: &Value,
    resolved_song: Option<&Value>,
    kind: &str,
    requested: &Value,
    original_artist_index: isize,
) -> Option<(Value, Value)> {
    let provider_id = source_provider_id(song)?;
    if let Some(resolved_song) = resolved_song {
        let resolved_target = find_resolved_target(resolved_song, kind, requested, original_artist_index)?;
        return is_matching_ref(resolved_target.get("catalogRef"), provider_id, kind)
            .then(|| (resolved_target.get("catalogRef").unwrap().clone(), resolved_target.clone()));
    }
    if is_matching_ref(requested.get("catalogRef"), provider_id, kind) {
        return Some((requested.get("catalogRef").unwrap().clone(), requested.clone()));
    }
    if id_is_empty_string(requested) {
        return None;
    }
    Some((
        json!({"providerId":provider_id,"kind":kind,"id":requested.get("id").cloned().unwrap_or(Value::Null)}),
        requested.clone(),
    ))
}

fn provider_catalog_registration(provider: &ProviderRegistration) -> (bool, bool) {
    (provider.can_resolve_song_catalog_refs.is_some(), provider.resolve_song_catalog_refs.is_some())
}

pub fn can_resolve_song_catalog_ref(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    kind: &str,
    requested: Option<&Value>,
) -> bool {
    let Some(requested) = requested.filter(|requested| !requested.is_null()) else { return false };
    let Some(provider_id) = source_provider_id(song) else { return false };
    if is_matching_ref(requested.get("catalogRef"), provider_id, kind) {
        return true;
    }
    let Some(provider) = registry.get(provider_id) else {
        return !id_is_empty_string(requested);
    };
    if let Some(can_resolve) = &provider.can_resolve_song_catalog_refs {
        let answer = can_resolve(song);
        return js_truthy(&answer);
    }
    if provider.resolve_song_catalog_refs.is_some() {
        return true;
    }
    !id_is_empty_string(requested)
}

pub async fn resolve_song_catalog_ref(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    kind: &str,
    requested: Option<&Value>,
) -> Result<Value, Value> {
    let Some(requested) = requested.filter(|requested| !requested.is_null()) else { return Ok(Value::Null) };
    let Some(provider_id) = source_provider_id(song) else { return Ok(Value::Null) };
    let resolver = registry.get(provider_id).and_then(|provider| provider.resolve_song_catalog_refs.clone());
    let original_index = original_artist_index_of(song, kind, requested);
    let resolved_song = if let Some(resolver) = resolver { Some(resolver(song.clone()).await?) } else { None };
    Ok(catalog_ref_of(song, resolved_song.as_ref().filter(|song| !song.is_null()), kind, requested, original_index)
        .map(|(reference, _)| reference)
        .unwrap_or(Value::Null))
}

fn named_ref(found: Option<(Value, Value)>, requested: &Value) -> Value {
    let Some((reference, target)) = found else { return Value::Null };
    let found_name = target_name(&target).trim();
    let requested_name = target_name(requested).trim();
    let name = if found_name.is_empty() { requested_name } else { found_name };
    json!({
        "providerId": reference.get("providerId").cloned().unwrap_or(Value::Null),
        "kind": reference.get("kind").cloned().unwrap_or(Value::Null),
        "id": reference.get("id").cloned().unwrap_or(Value::Null),
        "name": name,
    })
}

pub async fn resolve_song_catalog_ref_set(
    registry: &OnlineMusicProviderRegistry,
    song: &Value,
    album_kind: bool,
    artists_kind: bool,
) -> Result<Value, Value> {
    let none = json!({"album":null,"artists":[]});
    let Some(provider_id) = source_provider_id(song) else { return Ok(none) };
    let album = song.get("album").filter(|album| {
        album_kind && !album.is_null() && can_resolve_song_catalog_ref(registry, song, "album", Some(album))
    });
    let wanted_artists: Vec<&Value> = if artists_kind {
        artists(song)
            .iter()
            .filter(|artist| can_resolve_song_catalog_ref(registry, song, "artist", Some(artist)))
            .collect()
    } else {
        Vec::new()
    };
    if album.is_none() && wanted_artists.is_empty() {
        return Ok(none);
    }
    let resolver = registry.get(provider_id).and_then(|provider| provider.resolve_song_catalog_refs.clone());
    let artist_indexes: Vec<isize> =
        wanted_artists.iter().map(|artist| original_artist_index_of(song, "artist", artist)).collect();
    let resolved_song = if let Some(resolver) = resolver { Some(resolver(song.clone()).await?) } else { None };
    let resolved_ref = resolved_song.as_ref().filter(|song| !song.is_null());

    let mut artist_refs = Vec::new();
    let mut seen = Vec::<String>::new();
    for (index, artist) in wanted_artists.iter().enumerate() {
        let reference = named_ref(catalog_ref_of(song, resolved_ref, "artist", artist, artist_indexes[index]), artist);
        if reference.is_null() {
            continue;
        }
        let key = js_string(reference.get("id").unwrap());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        artist_refs.push(reference);
    }
    if artists_kind && !wanted_artists.is_empty() {
        if let Some(resolved) = resolved_ref {
            for artist in artists(resolved) {
                let reference = artist.get("catalogRef");
                if !is_matching_ref(reference, provider_id, "artist") || target_name(artist).trim().is_empty() {
                    continue;
                }
                let key = js_string(reference.and_then(|reference| reference.get("id")).unwrap());
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let mut value = reference.unwrap().clone();
                value["name"] = json!(target_name(artist).trim());
                artist_refs.push(value);
            }
        }
    }
    Ok(json!({
        "album": album.map(|album| named_ref(catalog_ref_of(song, resolved_ref, "album", album, -1), album)).unwrap_or(Value::Null),
        "artists": artist_refs,
    }))
}

pub fn resolve_collection_artist_catalog_id(
    registry: &OnlineMusicProviderRegistry,
    provider_id: &str,
    artist: &Value,
) -> Option<Value> {
    if is_matching_ref(artist.get("catalogRef"), provider_id, "artist") {
        return artist.get("catalogRef").and_then(|reference| reference.get("id")).cloned();
    }
    let fallback = || match artist.get("id") {
        None => None,
        Some(id) if id.as_str() == Some("") || id.as_f64() == Some(0.0) || id.as_str() == Some("0") => None,
        Some(id) => Some(id.clone()),
    };
    let Some(provider) = registry.get(provider_id) else {
        return fallback();
    };
    let (can, resolve) = provider_catalog_registration(provider);
    if can || resolve {
        return None;
    }
    fallback()
}
