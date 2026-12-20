use serde_json::{Map, Value};

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn strict_true(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
}

fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value == f64::INFINITY {
        return "Infinity".to_owned();
    }
    if value == f64::NEG_INFINITY {
        return "-Infinity".to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    let negative = value.is_sign_negative();
    let scientific = format!("{:e}", value.abs());
    let Some((mantissa, exponent)) = scientific.split_once('e') else { return scientific };
    let digits: String = mantissa.chars().filter(|character| *character != '.').collect();
    let digit_count = digits.len() as i32;
    let Ok(exponent) = exponent.parse::<i32>() else { return scientific };
    let decimal_point = exponent + 1;
    let mut output = String::new();
    if negative {
        output.push('-');
    }
    if digit_count <= decimal_point && decimal_point <= 21 {
        output.push_str(&digits);
        output.push_str(&"0".repeat((decimal_point - digit_count) as usize));
    } else if 0 < decimal_point && decimal_point <= 21 {
        output.push_str(&digits[..decimal_point as usize]);
        output.push('.');
        output.push_str(&digits[decimal_point as usize..]);
    } else if -6 < decimal_point && decimal_point <= 0 {
        output.push_str("0.");
        output.push_str(&"0".repeat((-decimal_point) as usize));
        output.push_str(&digits);
    } else {
        output.push_str(&digits[..1]);
        if digits.len() > 1 {
            output.push('.');
            output.push_str(&digits[1..]);
        }
        output.push('e');
        let exponent_out = decimal_point - 1;
        if exponent_out >= 0 {
            output.push('+');
        }
        output.push_str(&exponent_out.to_string());
    }
    output
}

pub fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => js_number_string(value.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| match value {
                Value::Null => String::new(),
                value => js_string(Some(value)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

fn property<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.as_object()?.get(key)
}

pub fn property_value<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    value.and_then(|value| property(value, key))
}

pub fn is_navidrome_playback_song(song: &Value) -> bool {
    strict_true(property(song, "isNavidrome"))
}

pub fn resolve_navidrome_playback_carrier(song: &Value) -> Option<&Value> {
    let navidrome_data = property(song, "navidromeData");
    if truthy(navidrome_data) && strict_true(property_value(navidrome_data, "isNavidrome")) {
        return navidrome_data;
    }
    if strict_true(property(song, "isNavidrome")) && truthy(navidrome_data) {
        return Some(song);
    }
    None
}

pub fn is_local_playback_song(song: &Value) -> bool {
    !is_navidrome_playback_song(song)
        && (strict_true(property(song, "isLocal")) || truthy(property_value(property(song, "localRef"), "songId")))
}

pub fn is_stage_playback_song(song: &Value) -> bool {
    property_value(property(song, "sourceRef"), "kind").and_then(Value::as_str) == Some("stage")
        || strict_true(property(song, "isStage"))
}

pub fn get_playback_source_ref(song: &Value) -> Value {
    if let Some(source_ref) = property(song, "sourceRef").filter(|value| truthy(Some(value))) {
        return source_ref.clone();
    }
    let mut object = Map::new();
    if is_stage_playback_song(song) {
        object.insert("kind".to_owned(), Value::String("stage".to_owned()));
        object.insert("mediaId".to_owned(), Value::String(js_string(property(song, "id"))));
        return Value::Object(object);
    }
    if is_local_playback_song(song) {
        object.insert("kind".to_owned(), Value::String("local".to_owned()));
        object.insert(
            "mediaId".to_owned(),
            property_value(property(song, "localRef"), "songId").cloned().unwrap_or(Value::Null),
        );
        return Value::Object(object);
    }
    if is_navidrome_playback_song(song) {
        object.insert("kind".to_owned(), Value::String("navidrome".to_owned()));
        let carrier = resolve_navidrome_playback_carrier(song);
        let carrier_id = carrier.and_then(|carrier| property_value(property(carrier, "navidromeData"), "id"));
        object.insert(
            "mediaId".to_owned(),
            Value::String(js_string(if truthy(carrier_id) { carrier_id } else { property(song, "id") })),
        );
        return Value::Object(object);
    }

    let legacy_cloud = property(song, "sourceType").and_then(Value::as_str) == Some("cloud")
        || property(song, "t").and_then(Value::as_f64) == Some(1.0)
        || property(song, "t").and_then(Value::as_f64) == Some(2.0);
    let provider = property(song, "providerId")
        .filter(|value| truthy(Some(value)))
        .cloned()
        .unwrap_or(Value::String("netease".to_owned()));
    object.insert("kind".to_owned(), Value::String("online".to_owned()));
    object.insert("providerId".to_owned(), provider);
    object.insert("mediaId".to_owned(), Value::String(js_string(property(song, "id"))));
    if legacy_cloud {
        object.insert("variant".to_owned(), Value::String("cloud".to_owned()));
    }
    Value::Object(object)
}

pub fn normalize_playback_song_source(song: &Value) -> Value {
    if truthy(property(song, "sourceRef")) {
        return song.clone();
    }
    let mut normalized = song.as_object().cloned().unwrap_or_default();
    normalized.insert("sourceRef".to_owned(), get_playback_source_ref(song));
    Value::Object(normalized)
}

pub fn get_online_provider_id_for_song(song: &Value) -> Option<String> {
    let source_ref = get_playback_source_ref(song);
    if property(&source_ref, "kind").and_then(Value::as_str) == Some("online") {
        property(&source_ref, "providerId").and_then(Value::as_str).map(str::to_owned)
    } else {
        None
    }
}

pub fn is_online_playback_song(song: &Value) -> bool {
    property(&get_playback_source_ref(song), "kind").and_then(Value::as_str) == Some("online")
}

pub fn get_playback_song_key(song: &Value) -> String {
    let source_ref = get_playback_source_ref(song);
    let kind = js_string(property(&source_ref, "kind"));
    let media_id = js_string(property(&source_ref, "mediaId"));
    if kind == "online" {
        format!("online:{}:{media_id}", js_string(property(&source_ref, "providerId")))
    } else {
        format!("{kind}:{media_id}")
    }
}

pub fn get_playback_song_source(song: &Value) -> Option<String> {
    let source_ref = get_playback_source_ref(song);
    if property(&source_ref, "kind").and_then(Value::as_str) == Some("online") {
        property(&source_ref, "providerId").and_then(Value::as_str).map(str::to_owned)
    } else {
        property(&source_ref, "kind").and_then(Value::as_str).map(str::to_owned)
    }
}

pub fn is_same_playback_song(first: Option<&Value>, second: Option<&Value>) -> bool {
    match (first, second) {
        (Some(first), Some(second)) => get_playback_song_key(first) == get_playback_song_key(second),
        _ => false,
    }
}

pub fn replace_playback_song_in_queue(queue: &[Value], replacement: &Value) -> Vec<Value> {
    let replacement_key = get_playback_song_key(replacement);
    let mut replaced = false;
    let mut next = queue
        .iter()
        .map(|song| {
            if get_playback_song_key(song) == replacement_key {
                replaced = true;
                replacement.clone()
            } else {
                song.clone()
            }
        })
        .collect::<Vec<_>>();
    if !replaced {
        next.insert(0, replacement.clone());
    }
    next
}

pub fn replace_playback_song_where_queued(queue: &[Value], replacement: &Value) -> Option<Vec<Value>> {
    let replacement_key = get_playback_song_key(replacement);
    let mut replaced = false;
    let next = queue
        .iter()
        .map(|song| {
            if get_playback_song_key(song) == replacement_key {
                replaced = true;
                replacement.clone()
            } else {
                song.clone()
            }
        })
        .collect::<Vec<_>>();
    replaced.then_some(next)
}

pub fn same_playback_key_sequence(first: &[Value], second: &[Value]) -> bool {
    first.len() == second.len()
        && first.iter().zip(second).all(|(left, right)| get_playback_song_key(left) == get_playback_song_key(right))
}

pub fn has_mixed_playback_sources(queue: &[Value]) -> bool {
    queue.iter().map(get_playback_song_source).collect::<std::collections::HashSet<_>>().len() > 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SongResourceKind {
    Audio,
    Lyric,
    Cover,
    ReplayGain,
}

impl SongResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Lyric => "lyric",
            Self::Cover => "cover",
            Self::ReplayGain => "replayGain",
        }
    }
}

pub fn get_song_resource_cache_key(kind: SongResourceKind, song: &Value) -> String {
    let source_ref = get_playback_source_ref(song);
    let versioned_kind = if kind == SongResourceKind::Cover
        && property(&source_ref, "kind").and_then(Value::as_str) == Some("online")
        && property(&source_ref, "providerId").and_then(Value::as_str) == Some("kugou")
    {
        "cover_v2"
    } else {
        kind.as_str()
    };
    format!("{versioned_kind}_{}", get_playback_song_key(song))
}

pub fn get_legacy_song_resource_cache_keys(kind: SongResourceKind, song: &Value) -> Vec<String> {
    let source_ref = get_playback_source_ref(song);
    if property(&source_ref, "kind").and_then(Value::as_str) != Some("online")
        || property(&source_ref, "providerId").and_then(Value::as_str) != Some("netease")
    {
        return Vec::new();
    }
    let media_id = js_string(property(&source_ref, "mediaId"));
    let mut keys = Vec::new();
    if property(&source_ref, "variant").and_then(Value::as_str) == Some("cloud") {
        keys.push(format!("{}_cloud_{media_id}", kind.as_str()));
    }
    keys.push(format!("{}_{media_id}", kind.as_str()));
    keys
}
