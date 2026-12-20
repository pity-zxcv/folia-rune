//! JSON-shaped chorus decoration helpers from upstream `chorusEffects.ts` and `chorusResolver.ts`.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use crate::is_js_space;

const CHORUS_EFFECTS: [&str; 3] = ["bars", "circles", "beams"];

fn effect_index(random: f64) -> usize {
    ((random * CHORUS_EFFECTS.len() as f64).floor() as isize).rem_euclid(CHORUS_EFFECTS.len() as isize) as usize
}
fn line_text(line: &Value) -> &str {
    line.get("fullText").and_then(Value::as_str).unwrap_or("")
}
fn ordered_detected_lines(source: &str) -> Vec<String> {
    // Same predicate as detectChorusLines, but preserving the insertion order of upstream's Map/Set:
    // random effect assignment iterates in first-seen text order.
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut order = Vec::new();
    for raw in source.split('\n') {
        let mut stripped = String::new();
        let mut rest = raw;
        while let Some(at) = rest.find('[') {
            stripped.push_str(&rest[..at]);
            let bytes = rest.as_bytes();
            let close = bytes[at..].iter().position(|byte| *byte == b']').map(|pos| at + pos);
            let candidate_end = close.map(|end| end + 1);
            let is_time = candidate_end.is_some_and(|end| {
                let inside = &rest[at + 1..end - 1];
                let mut parts = inside.split([':', '.']);
                parts.next().is_some_and(|minutes| {
                    (2..=3).contains(&minutes.len()) && minutes.bytes().all(|b| b.is_ascii_digit())
                }) && parts
                    .next()
                    .is_some_and(|seconds| seconds.len() == 2 && seconds.bytes().all(|b| b.is_ascii_digit()))
                    && parts.next().is_some_and(|fraction| {
                        (2..=3).contains(&fraction.len()) && fraction.bytes().all(|b| b.is_ascii_digit())
                    })
                    && parts.next().is_none()
            });
            if is_time {
                rest = &rest[candidate_end.unwrap()..];
            } else {
                stripped.push('[');
                rest = &rest[at + 1..];
            }
        }
        stripped.push_str(rest);
        let text = stripped.trim_matches(is_js_space);
        if text.is_empty() || text == "......" || text.encode_utf16().count() < 2 {
            continue;
        }
        if !counts.contains_key(text) {
            order.push(text.to_owned());
        }
        *counts.entry(text.to_owned()).or_default() += 1;
    }
    let most = counts.values().copied().max().unwrap_or(0);
    if most <= 1 {
        return Vec::new();
    }
    order.into_iter().filter(|text| counts[text] == most).collect()
}

/// `applyDetectedChorusEffects` with injectable randomness and JSON-shaped lyrics.
pub fn apply_detected_chorus_effects_json(lyrics: &Value, main_lrc: &str, mut random: impl FnMut() -> f64) -> Value {
    let chorus_list = ordered_detected_lines(main_lrc);
    if chorus_list.is_empty() {
        return lyrics.clone();
    }
    let chorus_lines: HashSet<&str> = chorus_list.iter().map(String::as_str).collect();
    let mut effects = HashMap::new();
    for text in &chorus_list {
        effects.insert(text.clone(), CHORUS_EFFECTS[effect_index(random())]);
    }
    let mut out = lyrics.clone();
    if let Some(lines) = lyrics.get("lines").and_then(Value::as_array) {
        out["lines"] = json!(
            lines
                .iter()
                .map(|line| {
                    let text = line_text(line).trim_matches(is_js_space);
                    if !chorus_lines.contains(text) {
                        return line.clone();
                    }
                    let mut decorated = line.clone();
                    decorated["isChorus"] = json!(true);
                    decorated["chorusEffect"] = json!(effects[text]);
                    decorated["chorusOrigin"] = json!("text");
                    decorated
                })
                .collect::<Vec<_>>()
        );
    }
    out
}

/// `applyChorusRangesByTime` with injectable randomness and JSON-shaped lyrics/ranges.
pub fn apply_chorus_ranges_by_time_json(
    lyrics: &Value,
    chorus_ranges: &[Value],
    mut random: impl FnMut() -> f64,
    origin: &str,
) -> Value {
    if chorus_ranges.is_empty() {
        return lyrics.clone();
    }
    let range_effects: Vec<&str> = chorus_ranges.iter().map(|_| CHORUS_EFFECTS[effect_index(random())]).collect();
    let mut marked = false;
    let lines: Vec<Value> = lyrics
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| {
            let Some(line_start) = line.get("startTime").and_then(Value::as_f64) else { return line.clone() };
            let Some(line_end) = line.get("endTime").and_then(Value::as_f64) else { return line.clone() };
            let mut matched = None;
            for (index, range) in chorus_ranges.iter().enumerate() {
                let range_start = range.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                let range_end = range.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                if line_start < range_end && line_end > range_start {
                    matched = Some(index);
                    break;
                }
            }
            let Some(index) = matched else { return line.clone() };
            marked = true;
            let mut decorated = line.clone();
            decorated["isChorus"] = json!(true);
            decorated["chorusEffect"] = json!(range_effects[index]);
            decorated["chorusOrigin"] = json!(origin);
            decorated
        })
        .collect();
    let mut out = lyrics.clone();
    out["lines"] = json!(lines);
    if marked && origin == "source" {
        out["sourceChorusRanges"] = json!(chorus_ranges
            .iter()
            .map(|range| json!({"startTime":range.get("startTime").cloned().unwrap_or(Value::Null),"endTime":range.get("endTime").cloned().unwrap_or(Value::Null)}))
            .collect::<Vec<_>>());
    }
    out
}

/// `applyLineTextChorus`: repeated-line detection over one synthetic LRC line per lyric line.
pub fn apply_line_text_chorus_json(lyrics: &Value, random: impl FnMut() -> f64) -> Value {
    let source = lyrics
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| format!("[00:00.00]{}", line_text(line)))
        .collect::<Vec<_>>()
        .join("\n");
    apply_detected_chorus_effects_json(lyrics, &source, random)
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|value| value.is_finite())
}

/// `findSourceChorusStart`: first source-origin chorus line, tightened to the overlapping source range start.
pub fn find_source_chorus_start_json(lyrics: Option<&Value>) -> Value {
    let Some(lyrics) = lyrics.filter(|lyrics| !lyrics.is_null()) else { return Value::Null };
    let Some(line) = lyrics.get("lines").and_then(Value::as_array).into_iter().flatten().find(|line| {
        line.get("isChorus") == Some(&Value::Bool(true))
            && line.get("chorusOrigin").and_then(Value::as_str) == Some("source")
    }) else {
        return Value::Null;
    };
    let Some(line_start) = finite(line.get("startTime")) else { return Value::Null };
    let line_end = line.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let range = lyrics.get("sourceChorusRanges").and_then(Value::as_array).into_iter().flatten().find(|range| {
        let start = range.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
        let end = range.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
        line_start < end && line_end > start
    });
    let value = range
        .and_then(|range| finite(range.get("startTime")))
        .map(|range_start| line_start.max(range_start))
        .unwrap_or(line_start);
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0 { json!(value as i64) } else { json!(value) }
}

pub fn apply_line_text_chorus(lyrics: &Value) -> Value {
    let mut values = [0.0].into_iter().cycle();
    apply_line_text_chorus_json(lyrics, move || values.next().unwrap_or(0.0))
}

pub fn chorus_effect_keys() -> [&'static str; 3] {
    CHORUS_EFFECTS
}
