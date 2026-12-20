//! JSON-facing export/cache verdict helpers from upstream `pureMusic.ts`,
//! `cachedLyrics.ts` and `exportableLyrics.ts`. Text recognition itself lives in `staff.rs`.

use serde_json::Value;

use crate::staff::is_pure_music_lyric_text;

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Some(Value::String(value)) => !value.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

pub fn has_netease_pure_music_flag_json(source: Option<&Value>) -> bool {
    let Some(object) = source.and_then(Value::as_object) else { return false };
    truthy(object.get("pureMusic"))
        || ["lrc", "yrc", "ytlrc", "tlyric"]
            .iter()
            .any(|key| truthy(object.get(*key).and_then(|nested| nested.get("pureMusic"))))
}

pub fn is_pure_music_lyric_lines_json(lines: Option<&[Value]>) -> bool {
    let Some(lines) = lines else { return false };
    if lines.is_empty() {
        return false;
    }
    let text = lines
        .iter()
        .map(|line| line.get("fullText").and_then(Value::as_str).unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    is_pure_music_lyric_text(&text)
}

pub fn saved_before_chorus_origin_json(lyrics: &Value) -> bool {
    let chorus_lines: Vec<&Value> = lyrics
        .get("lines")
        .and_then(Value::as_array)
        .map(|lines| lines.iter().filter(|line| truthy(line.get("isChorus"))).collect())
        .unwrap_or_default();
    !chorus_lines.is_empty()
        && chorus_lines.iter().all(|line| line.as_object().is_some_and(|object| !object.contains_key("chorusOrigin")))
}

pub fn has_exportable_lyrics_json(lyrics: Option<&Value>) -> bool {
    lyrics.and_then(|lyrics| lyrics.get("lines")).and_then(Value::as_array).is_some_and(|lines| {
        lines.iter().any(|line| {
            line.get("fullText").and_then(Value::as_str).is_some_and(|text| text != "......" && !text.trim().is_empty())
        })
    })
}

pub fn judge_lyrics_for_export_json(lyrics: Option<&Value>, is_pure_music: impl FnOnce(&str) -> bool) -> &'static str {
    if !has_exportable_lyrics_json(lyrics) {
        return "noLyrics";
    }
    let text = lyrics
        .and_then(|lyrics| lyrics.get("lines"))
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .map(|line| line.get("fullText").and_then(Value::as_str).unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if is_pure_music(&text) { "pureMusic" } else { "export" }
}
