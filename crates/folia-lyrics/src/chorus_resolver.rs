//! Provider chorus-resolution state machine from upstream `chorusResolver.ts`.
//!
//! The host resolves the optional asynchronous range request before calling this pure core: `Some(Ok)`
//! is a successful fetch, `Some(Err)` a failed one, and `None` means no fetch callback exists.

use serde_json::{Map, Value, json};

use crate::chorus_effects::{
    apply_chorus_ranges_by_time_json, apply_detected_chorus_effects_json, apply_line_text_chorus_json,
};

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}
fn lines(lyrics: &Value) -> Vec<Value> {
    lyrics.get("lines").and_then(Value::as_array).cloned().unwrap_or_default()
}
fn chorus_ranges(value: &Value) -> Vec<Value> {
    value.get("chorusRanges").and_then(Value::as_array).cloned().unwrap_or_default()
}
fn has_marks(lyrics: &Value) -> bool {
    lines(lyrics).iter().any(|line| truthy(line.get("isChorus")))
}
fn keep_existing(provider_result: &Value, lyrics: &Value) -> Value {
    let unrecorded = lines(lyrics).iter().any(|line| {
        truthy(line.get("isChorus")) && !line.as_object().is_some_and(|object| object.contains_key("chorusOrigin"))
    });
    let result = if unrecorded {
        let mut result = provider_result.clone();
        let mut next_lyrics = lyrics.clone();
        next_lyrics["lines"] = json!(
            lines(lyrics)
                .iter()
                .map(|line| {
                    if truthy(line.get("isChorus"))
                        && !line.as_object().is_some_and(|object| object.contains_key("chorusOrigin"))
                    {
                        let mut next = line.clone();
                        next["chorusOrigin"] = json!("text");
                        next
                    } else {
                        line.clone()
                    }
                })
                .collect::<Vec<_>>()
        );
        result["lyrics"] = next_lyrics;
        result
    } else {
        provider_result.clone()
    };
    json!({"result":result,"mode":"existing"})
}
fn remove_line_chorus_marks(lyrics: &Value) -> Value {
    let mut object = lyrics.as_object().cloned().unwrap_or_else(Map::new);
    object.remove("sourceChorusRanges");
    let next_lines = object
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| {
            if !truthy(line.get("isChorus")) {
                return line.clone();
            }
            let mut next = line.as_object().cloned().unwrap_or_else(Map::new);
            next.remove("isChorus");
            next.remove("chorusEffect");
            next.remove("chorusOrigin");
            Value::Object(next)
        })
        .collect::<Vec<_>>();
    object.insert("lines".to_owned(), json!(next_lines));
    Value::Object(object)
}
fn empty_or_missing_array_length(value: Option<&Value>) -> usize {
    value.and_then(Value::as_array).map(Vec::len).unwrap_or(0)
}

/// `resolveProviderLyricsChorus` after the host's optional asynchronous range fetch has settled.
pub fn resolve_provider_lyrics_chorus_json(
    provider_result: &Value,
    fetch_result: Option<Result<Vec<Value>, ()>>,
    mut random: impl FnMut() -> f64,
) -> Value {
    let lyrics_value = provider_result.get("lyrics").cloned().unwrap_or(Value::Null);
    if !truthy(Some(&lyrics_value)) {
        return json!({"result":provider_result,"mode":"none"});
    }
    let lyrics = lyrics_value;
    let marked = has_marks(&lyrics);
    let vouched = lines(&lyrics)
        .iter()
        .any(|line| truthy(line.get("isChorus")) && line.get("chorusOrigin").and_then(Value::as_str) == Some("source"));
    let native_available =
        empty_or_missing_array_length(provider_result.get("chorusRanges")) > 0 || fetch_result.is_some();
    if marked && (vouched || !native_available) {
        return keep_existing(provider_result, &lyrics);
    }

    let mut ranges = chorus_ranges(provider_result);
    if ranges.is_empty() {
        if let Some(fetch_result) = fetch_result {
            if let Ok(fetched) = fetch_result {
                ranges = fetched;
            }
        }
    }

    if !ranges.is_empty() {
        let unmarked = if marked { remove_line_chorus_marks(&lyrics) } else { lyrics.clone() };
        let applied = apply_chorus_ranges_by_time_json(&unmarked, &ranges, &mut random, "source");
        if marked && applied.get("sourceChorusRanges").is_none() {
            return keep_existing(provider_result, &lyrics);
        }
        let mut result = provider_result.clone();
        result["lyrics"] = applied;
        result["chorusRanges"] = json!(ranges);
        return json!({"result":result,"mode":"native"});
    }

    if marked {
        return keep_existing(provider_result, &lyrics);
    }

    let main_text = provider_result.get("mainText").and_then(Value::as_str).unwrap_or("").trim();
    let word_text = provider_result.get("wordByWordText").and_then(Value::as_str).unwrap_or("").trim();
    let source_text = if main_text.is_empty() { word_text } else { main_text };
    let next_lyrics = if source_text.is_empty() {
        apply_line_text_chorus_json(&lyrics, random)
    } else {
        apply_detected_chorus_effects_json(&lyrics, source_text, random)
    };
    let mut result = provider_result.clone();
    result["lyrics"] = next_lyrics;
    result["chorusRanges"] = json!([]);
    json!({"result":result,"mode":"text"})
}
