use serde_json::Value;

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object().and_then(|object| object.get(key))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn js_number_string(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        (value as i64).to_string()
    } else {
        value.to_string()
    }
}

fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.as_f64().map_or_else(|| value.to_string(), js_number_string),
        Value::String(value) => value.clone(),
        Value::Array(values) => values
            .iter()
            .map(|value| match value {
                Value::Null => String::new(),
                Value::Object(_) => "[object Object]".to_owned(),
                _ => js_string(value),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn normalize_text(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map_or_else(String::new, |text| text.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" "))
}

pub(crate) fn source_ref(song: &Value) -> Value {
    if let Some(source_ref) = get(song, "sourceRef").filter(|value| truthy(value)) {
        return (*source_ref).clone();
    }
    let is_stage = get(song, "sourceRef").and_then(|value| get(value, "kind")).and_then(Value::as_str) == Some("stage")
        || get(song, "isStage") == Some(&Value::Bool(true));
    if is_stage {
        return serde_json::json!({ "kind": "stage", "mediaId": js_string(get(song, "id").unwrap_or(&Value::Null)) });
    }
    let is_navidrome = get(song, "isNavidrome") == Some(&Value::Bool(true));
    let is_local = !is_navidrome
        && (get(song, "isLocal") == Some(&Value::Bool(true))
            || get(song, "localRef").and_then(|value| get(value, "songId")).is_some_and(truthy));
    if is_local {
        return serde_json::json!({
            "kind": "local",
            "mediaId": get(song, "localRef").and_then(|value| get(value, "songId")).cloned().unwrap_or(Value::Null),
        });
    }
    if is_navidrome {
        let carrier =
            if get(song, "navidromeData").and_then(|value| get(value, "isNavidrome")) == Some(&Value::Bool(true)) {
                get(song, "navidromeData").cloned().unwrap_or(Value::Null)
            } else if get(song, "navidromeData").is_some_and(truthy) {
                song.clone()
            } else {
                Value::Null
            };
        let media_id = get(&carrier, "navidromeData")
            .and_then(|value| get(value, "id"))
            .filter(|value| truthy(value))
            .cloned()
            .or_else(|| get(song, "id").cloned())
            .unwrap_or(Value::Null);
        return serde_json::json!({ "kind": "navidrome", "mediaId": js_string(&media_id) });
    }
    let is_legacy_cloud = get(song, "sourceType").and_then(Value::as_str) == Some("cloud")
        || get(song, "t").and_then(Value::as_f64).is_some_and(|value| value == 1.0 || value == 2.0);
    let mut source = serde_json::Map::new();
    source.insert("kind".to_owned(), Value::String("online".to_owned()));
    source.insert(
        "providerId".to_owned(),
        get(song, "providerId").cloned().unwrap_or_else(|| Value::String("netease".to_owned())),
    );
    source.insert("mediaId".to_owned(), Value::String(js_string(get(song, "id").unwrap_or(&Value::Null))));
    if is_legacy_cloud {
        source.insert("variant".to_owned(), Value::String("cloud".to_owned()));
    }
    Value::Object(source)
}

fn source_kind(song: &Value) -> String {
    let source = source_ref(song);
    if get(&source, "kind").and_then(Value::as_str) == Some("online") {
        get(&source, "providerId").map(js_string).unwrap_or_else(|| "undefined".to_owned())
    } else {
        get(&source, "kind").map(js_string).unwrap_or_else(|| "undefined".to_owned())
    }
}

fn normalize_artists(song: &Value) -> String {
    let artist_text = get(song, "artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .map(|artist| get(artist, "name").cloned().unwrap_or(Value::Null))
                .filter(|name| truthy(name))
                .map(|name| js_string(&name))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let navidrome_artist = get(song, "navidromeData")
        .and_then(|data| {
            get(data, "artist")
                .filter(|value| value.is_string())
                .or_else(|| get(data, "artistName").filter(|value| value.is_string()))
        })
        .and_then(Value::as_str)
        .unwrap_or_default();
    normalize_text(Some(&Value::String(if artist_text.is_empty() { navidrome_artist.to_owned() } else { artist_text })))
}

fn song_title(song: &Value) -> String {
    let raw = get(song, "name")
        .filter(|value| truthy(value))
        .or_else(|| get(song, "navidromeData").and_then(|data| get(data, "title")));
    normalize_text(raw)
}

fn duration_ms(song: &Value) -> f64 {
    let metadata_duration =
        get(song, "durationMs").and_then(Value::as_f64).filter(|value| value.is_finite()).unwrap_or(0.0);
    let candidate = if metadata_duration != 0.0 {
        metadata_duration
    } else {
        get(song, "navidromeData").and_then(|data| get(data, "durationMs")).and_then(Value::as_f64).unwrap_or(0.0)
    };
    if candidate.is_finite() { if candidate < 1000.0 { candidate * 1000.0 } else { candidate } } else { 0.0 }
}

/// `createNeteaseSongIdFingerprint`.
pub fn create_netease_song_id_fingerprint(song_id: &Value) -> Option<String> {
    if let Some(number) = song_id.as_f64().filter(|number| number.is_finite()) {
        return Some(format!("netease:id:{}", js_number_string(number)));
    }
    song_id.as_str().map(str::trim).filter(|text| !text.is_empty()).map(|text| format!("netease:id:{text}"))
}

fn create_song_metadata_fingerprint(song: &Value, source_kind: &str) -> Option<String> {
    let title = song_title(song);
    let artists = normalize_artists(song);
    if title.is_empty() && artists.is_empty() {
        return None;
    }
    let rounded_duration_sec = (duration_ms(song) / 1000.0 / 5.0).round() * 5.0;
    let duration = if rounded_duration_sec == 0.0 { 0.0 } else { rounded_duration_sec };
    Some(format!(
        "{}|{}|{}|{}",
        source_kind,
        if title.is_empty() { "unknown-title" } else { &title },
        if artists.is_empty() { "unknown-artist" } else { &artists },
        js_number_string(duration)
    ))
}

/// `createSongSyncFingerprint` over the dynamic upstream song shape.
pub fn create_song_sync_fingerprint(song: Option<&Value>) -> Option<String> {
    let song = song?;
    let source = source_ref(song);
    if get(&source, "kind").and_then(Value::as_str) == Some("online") {
        let provider = get(&source, "providerId").map(js_string).unwrap_or_else(|| "undefined".to_owned());
        let media_id = get(&source, "mediaId").map(js_string).unwrap_or_else(|| "undefined".to_owned());
        return Some(format!("{provider}:id:{media_id}"));
    }
    create_song_metadata_fingerprint(song, &source_kind(song))
}

/// `createSongSyncFingerprintCandidates`, including Netease's legacy numeric-id fallback.
pub fn create_song_sync_fingerprint_candidates(song: Option<&Value>) -> Vec<String> {
    let Some(song) = song else { return Vec::new() };
    let kind = source_kind(song);
    let mut candidates = vec![create_song_sync_fingerprint(Some(song)), create_song_metadata_fingerprint(song, &kind)];
    let source = source_ref(song);
    if get(&source, "kind").and_then(Value::as_str) == Some("online")
        && get(&source, "providerId").and_then(Value::as_str) == Some("netease")
    {
        candidates.push(create_netease_song_id_fingerprint(get(song, "id").unwrap_or(&Value::Null)));
    }
    let mut out = Vec::new();
    for candidate in candidates.into_iter().flatten() {
        if !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}
