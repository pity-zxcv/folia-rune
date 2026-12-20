//! Pure NetEase lyric-payload extraction from upstream `neteaseProcessing.ts`.

use crate::is_pure_music_lyric_text;
use serde_json::{Value, json};

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}
fn lyric_at<'a>(source: Option<&'a Value>, path: &[&str]) -> Option<&'a str> {
    let mut value = source?;
    for key in path { value = value.get(*key)?; }
    value.as_str().filter(|text| !text.is_empty())
}
fn pick_lyric<'a>(source: Option<&'a Value>, outer: &str, nested: &str) -> Option<&'a str> {
    lyric_at(source, &[outer, "lyric"]).or_else(|| lyric_at(source, &["lrc", nested, "lyric"]))
}
fn nullable(text: Option<&str>) -> Value { text.map_or(Value::Null, |text| json!(text)) }

pub fn has_netease_pure_music_flag(source: &Value) -> bool {
    if source.is_null() { return false; }
    truthy(source.get("pureMusic"))
        || truthy(source.get("lrc").and_then(|value| value.get("pureMusic")))
        || truthy(source.get("yrc").and_then(|value| value.get("pureMusic")))
        || truthy(source.get("ytlrc").and_then(|value| value.get("pureMusic")))
        || truthy(source.get("tlyric").and_then(|value| value.get("pureMusic")))
}

pub fn extract_netease_lyric_payload(source: Option<&Value>) -> Value {
    let main = pick_lyric(source, "lrc", "unused");
    let yrc = lyric_at(source, &["yrc", "lyric"]).or_else(|| lyric_at(source, &["lrc", "yrc", "lyric"]));
    let ytlrc = lyric_at(source, &["ytlrc", "lyric"]).or_else(|| lyric_at(source, &["lrc", "ytlrc", "lyric"]));
    let yroma = lyric_at(source, &["yromalrc", "lyric"]).or_else(|| lyric_at(source, &["lrc", "yromalrc", "lyric"]));
    let tlyric = lyric_at(source, &["tlyric", "lyric"]);
    let roma = lyric_at(source, &["romalrc", "lyric"]).or_else(|| lyric_at(source, &["lrc", "romalrc", "lyric"]));
    let trans = if yrc.is_some() && ytlrc.is_some() { ytlrc } else { tlyric };
    let romanization = if yrc.is_some() && yroma.is_some() { yroma } else { roma };
    let pure = source.is_some_and(has_netease_pure_music_flag) || main.is_some_and(is_pure_music_lyric_text);
    json!({
        "mainLrc": nullable(main),
        "yrcLrc": nullable(yrc),
        "transLrc": nullable(trans),
        "romanizationLrc": nullable(romanization),
        "isPureMusic": pure,
    })
}

fn js_numeric_division_value(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Null) => 0.0,
        Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => text.trim().parse::<f64>().unwrap_or(f64::NAN),
        Some(Value::Bool(value)) => usize::from(*value) as f64,
        Some(Value::Array(_)) | Some(Value::Object(_)) => f64::NAN,
    }
}
fn json_seconds(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0 { json!(number as i64) } else { json!(number) }
}

pub fn parse_netease_chorus_ranges(chorus_res: &Value) -> Vec<Value> {
    if chorus_res.get("code").and_then(Value::as_f64) != Some(200.0) { return Vec::new(); }
    let ranges = chorus_res.get("chorus").filter(|value| truthy(Some(value))).or_else(|| chorus_res.get("data")).cloned().unwrap_or(json!([]));
    let Some(ranges) = ranges.as_array() else { return Vec::new() };
    ranges.iter().filter_map(|range| {
        let start = js_numeric_division_value(range.get("startTime")) / 1000.0;
        let end = js_numeric_division_value(range.get("endTime")) / 1000.0;
        (start.is_finite() && end.is_finite() && end > start).then(|| json!({"startTime":json_seconds(start),"endTime":json_seconds(end)}))
    }).collect()
}
