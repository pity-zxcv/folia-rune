//! Small lyric-match primitives from `duration.ts`, `metadataIdentity.ts`, and `validity.ts`.

use serde_json::Value;

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

pub fn metadata_identity_of(source: &str, song: &Value) -> Value {
    if source == "qq" && truthy(song.get("qqMid")) {
        return song["qqMid"].clone();
    }
    if source == "kugou" && truthy(song.get("kgHash")) {
        return song["kgHash"].clone();
    }
    song.get("id").cloned().unwrap_or(Value::Null)
}

pub fn has_renderable_lyrics(lyrics: &Value) -> bool {
    let Some(lines) = lyrics.get("lines").and_then(Value::as_array) else { return false };
    !lines.is_empty() && lines.iter().any(|line| {
        line.get("fullText").and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty())
            || line.get("translation").and_then(Value::as_str).is_some_and(|text| !text.trim().is_empty())
    })
}
