//! Pure automatic lyric-segmentation decision from upstream `autoLyricSegmentation.ts`.

use serde_json::Value;

use crate::han_kana_text::has_han_or_kana;
use crate::staff::{is_colon_shaped, is_staff_credit_line};

const MIN_HAN_KANA_LINES: usize = 2;
const MIN_HAN_KANA_SHARE: f64 = 0.2;

fn line_text(line: &Value) -> &str {
    line.get("fullText").and_then(Value::as_str).unwrap_or("")
}

/// Whether the sung lines are Chinese or Japanese, excluding staff credits.
pub fn has_han_kana_lyrics(lines: &[Value]) -> bool {
    let sung: Vec<&Value> = lines
        .iter()
        .filter(|line| !is_staff_credit_line(line_text(line)) && !is_colon_shaped(line_text(line)))
        .collect();
    let han_kana = sung.iter().filter(|line| has_han_or_kana(line_text(line))).count();
    han_kana >= MIN_HAN_KANA_LINES && han_kana as f64 >= sung.len() as f64 * MIN_HAN_KANA_SHARE
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64() != Some(0.0),
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
}

/// The lines an automatic segmentation run should receive, or null when no run is wanted now.
pub fn pick_auto_segmentation_lines(state: &Value) -> Value {
    let enabled = truthy(state.get("enabled"));
    let uses_words = truthy(state.get("usesWords"));
    let song_key = state.get("songKey");
    let record_song_key = state.get("recordSongKey");
    if !enabled || !uses_words || !truthy(song_key) || record_song_key != song_key || truthy(state.get("hasRecord")) {
        return Value::Null;
    }
    if truthy(state.get("isLyricsLoading"))
        || state.get("lyrics").is_none_or(Value::is_null)
        || truthy(state.get("alreadyAttempted"))
    {
        return Value::Null;
    }
    let lines: Vec<Value> = state["lyrics"]["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|line| truthy(line.get("fullText")))
        .cloned()
        .collect();
    if has_han_kana_lyrics(&lines) { Value::Array(lines) } else { Value::Null }
}
