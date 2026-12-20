use folia_core::Lyrics;
use folia_lyrics::{Format, mark_chorus_text, parse, parse_awlrc, parse_fia};
use serde_json::{Map, Value, json};

pub const FOLIUM_LYRIC_TEXT_LIMIT: usize = 1024 * 1024;
pub const FOLIUM_CHORUS_RANGE_LIMIT: usize = 64;
pub const FOLIUM_LYRIC_FORMATS: [&str; 8] = ["lrc", "enhanced-lrc", "yrc", "qrc", "krc", "ttml", "vtt", "awlrc"];
pub const FOLIUM_SOURCE_LYRIC_FORMATS: [&str; 9] = ["lrc", "enhanced-lrc", "yrc", "qrc", "krc", "ttml", "vtt", "awlrc", "folia"];

fn obj(value: &Value) -> Option<&Map<String, Value>> { value.as_object() }
fn text_len(text: &str) -> usize { text.encode_utf16().count() }

fn optional_text(raw: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match raw.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.is_empty() => Ok(None),
        Some(Value::String(text)) if text_len(text) <= FOLIUM_LYRIC_TEXT_LIMIT => Ok(Some(text.clone())),
        Some(Value::String(_)) => Err(format!("{key} is longer than {FOLIUM_LYRIC_TEXT_LIMIT} characters")),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

fn copy_track(raw: &Map<String, Value>, source: bool) -> Result<Value, String> {
    let formats: &[&str] = if source { &FOLIUM_SOURCE_LYRIC_FORMATS } else { &FOLIUM_LYRIC_FORMATS };
    let format = raw.get("format").and_then(Value::as_str).filter(|format| formats.contains(format));
    let Some(format) = format else { return Err(format!("format must be one of {}", formats.join(", "))) };
    let text = raw.get("text").and_then(Value::as_str);
    if text.is_none_or(|text| text.trim().is_empty()) {
        return Err("text must be a non-empty string".to_owned());
    }
    let text = text.unwrap_or_default();
    if text_len(text) > FOLIUM_LYRIC_TEXT_LIMIT {
        return Err(format!("text is longer than {FOLIUM_LYRIC_TEXT_LIMIT} characters"));
    }
    let translation = optional_text(raw, "translationText")?;
    let romanization = optional_text(raw, "romanizationText")?;
    let mut out = Map::new();
    out.insert("format".to_owned(), json!(format));
    out.insert("text".to_owned(), json!(text));
    if let Some(value) = translation {
        out.insert("translationText".to_owned(), json!(value));
        if source && raw.get("translationFormat") == Some(&json!("krc")) {
            out.insert("translationFormat".to_owned(), json!("krc"));
        }
    }
    if let Some(value) = romanization {
        out.insert("romanizationText".to_owned(), json!(value));
        if source && raw.get("romanizationFormat") == Some(&json!("krc")) {
            out.insert("romanizationFormat".to_owned(), json!("krc"));
        }
    }
    if source {
        for key in ["translationFormat", "romanizationFormat"] {
            if raw.get(key).is_some_and(|value| value != &json!("lrc") && value != &json!("krc")) {
                return Err(format!("{key} must be lrc or krc"));
            }
        }
    }
    Ok(Value::Object(out))
}

pub fn normalize_folium_lyrics_track(value: &Value) -> Result<Value, String> {
    obj(value).ok_or_else(|| "not an object".to_owned()).and_then(|raw| copy_track(raw, false))
}
pub fn normalize_folium_source_lyrics_track(value: &Value) -> Result<Value, String> {
    obj(value).ok_or_else(|| "not an object".to_owned()).and_then(|raw| copy_track(raw, true))
}

pub fn is_folium_legacy_lyrics_result(raw: &Value) -> bool {
    raw.is_object() && raw.get("main").is_none() && raw.get("wordByWord").is_none() && raw.get("lrc").is_some_and(Value::is_string)
}

fn get_text(track: &Value, key: &str) -> String {
    track.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn parse_track(track: &Value) -> Option<Lyrics> {
    let format = track.get("format").and_then(Value::as_str)?;
    let text = get_text(track, "text");
    let translation = if track.get("translationFormat") == Some(&json!("krc")) { "".to_owned() } else { get_text(track, "translationText") };
    let romanization = if track.get("romanizationFormat") == Some(&json!("krc")) { "".to_owned() } else { get_text(track, "romanizationText") };
    let mut lyrics = match format {
        "folia" => parse_fia(&text)?,
        "awlrc" => parse_awlrc(&text, &translation, &romanization),
        "enhanced-lrc" => parse(Format::EnhancedLrc, &text, &translation, &romanization),
        "yrc" => parse(Format::Yrc, &text, &translation, &romanization),
        "qrc" => parse(Format::Qrc, &text, &translation, &romanization),
        "krc" => parse(Format::Krc, &text, &translation, &romanization),
        "ttml" => parse(Format::Ttml, &text, &translation, &romanization),
        "vtt" => parse(Format::Vtt, &text, &translation, &romanization),
        _ => parse(Format::Lrc, &text, &translation, &romanization),
    };
    if track.get("translationFormat") == Some(&json!("krc")) {
        overlay_side_track(&mut lyrics, &get_text(track, "translationText"), "translation");
    }
    if track.get("romanizationFormat") == Some(&json!("krc")) {
        overlay_side_track(&mut lyrics, &get_text(track, "romanizationText"), "romanization");
    }
    Some(lyrics)
}

fn overlay_side_track(lyrics: &mut Lyrics, text: &str, field: &str) {
    let parsed = parse(Format::Krc, text, "", "");
    for line in &mut lyrics.lines {
        if let Some(found) = parsed.lines.iter().find(|side| side.start == line.start) {
            if field == "translation" { line.translation = Some(found.text.clone()); } else { line.romanization = Some(found.text.clone()); }
        }
    }
}

fn has_lines(lyrics: &Option<Lyrics>) -> bool {
    lyrics.as_ref().is_some_and(|lyrics| !lyrics.lines.is_empty())
}

fn merge_borrowed(track: &Value, main: Option<&Value>, source: bool) -> Value {
    let mut merged = track.as_object().cloned().unwrap_or_default();
    if let Some(main) = main {
        if track.get("translationText").is_none() && main.get("translationText").is_some() {
            merged.insert("translationText".to_owned(), main.get("translationText").cloned().unwrap_or(Value::Null));
            if source {
                if let Some(format) = main.get("translationFormat") { merged.insert("translationFormat".to_owned(), format.clone()); }
            }
        }
        if track.get("romanizationText").is_none() && main.get("romanizationText").is_some() {
            merged.insert("romanizationText".to_owned(), main.get("romanizationText").cloned().unwrap_or(Value::Null));
            if source {
                if let Some(format) = main.get("romanizationFormat") { merged.insert("romanizationFormat".to_owned(), format.clone()); }
            }
        }
    }
    Value::Object(merged)
}

fn no_lyrics() -> Value {
    json!({"lyrics":null,"mainText":null,"wordByWordText":null,"translationText":null,"romanizationText":null,"isPureMusic":false,"chorusRanges":null})
}

fn chorus_ranges(raw: &Value) -> Vec<(f64, f64)> {
    let mut ranges = Vec::new();
    for item in raw.get("chorusRanges").and_then(Value::as_array).cloned().unwrap_or_default() {
        if ranges.len() >= FOLIUM_CHORUS_RANGE_LIMIT { break; }
        if let (Some(start), Some(end)) = (item.get("startTime").and_then(Value::as_f64), item.get("endTime").and_then(Value::as_f64)) {
            if start.is_finite() && end.is_finite() && start >= 0.0 && start < end { ranges.push((start, end)); }
        }
    }
    ranges
}

fn lyrics_json(lyrics: &Lyrics) -> Value {
    json!({
        "lines": lyrics.lines.iter().map(|line| json!({
            "startTime":line.start,"endTime":line.end,"fullText":line.text,"translation":line.translation,"romanization":line.romanization,"isChorus":if line.is_chorus { Value::Bool(true) } else { Value::Null },
        })).collect::<Vec<_>>(),
        "isWordByWord":lyrics.word_timed,
    })
}

fn provider_result(lyrics: Option<Lyrics>, main_text: Value, word_text: Value, translation: Value, romanization: Value, pure: bool, ranges: &[(f64, f64)]) -> Value {
    let mut out = Map::new();
    out.insert("lyrics".to_owned(), lyrics.as_ref().map(lyrics_json).unwrap_or(Value::Null));
    out.insert("mainText".to_owned(), main_text);
    out.insert("wordByWordText".to_owned(), word_text);
    out.insert("translationText".to_owned(), translation);
    out.insert("romanizationText".to_owned(), romanization);
    out.insert("isPureMusic".to_owned(), json!(pure));
    out.insert("chorusRanges".to_owned(), if ranges.is_empty() { Value::Null } else { json!(ranges.iter().map(|(start, end)| json!({"startTime":start,"endTime":end})).collect::<Vec<_>>()) });
    Value::Object(out)
}

fn resolve_tracks(raw: &Value, source: bool) -> Value {
    if !raw.is_object() { return no_lyrics(); }
    if !source && is_folium_legacy_lyrics_result(raw) {
        let lrc = raw.get("lrc").and_then(Value::as_str).unwrap_or_default();
        if lrc.trim().is_empty() { return no_lyrics(); }
        let translation = raw.get("translationLrc").and_then(Value::as_str);
        let lyrics = parse(Format::Lrc, lrc, translation.unwrap_or(""), "");
        return provider_result(Some(lyrics), json!(lrc), Value::Null, translation.map_or(Value::Null, |value| json!(value)) , Value::Null, false, &[]);
    }
    let pure = raw.get("isPureMusic") == Some(&Value::Bool(true));
    if !source && pure { return json!({"lyrics":null,"mainText":null,"wordByWordText":null,"translationText":null,"romanizationText":null,"isPureMusic":true,"chorusRanges":null}); }
    let validate = if source { normalize_folium_source_lyrics_track } else { normalize_folium_lyrics_track };
    let main = raw.get("main").filter(|value| !value.is_null()).and_then(|value| validate(value).ok());
    let word = raw.get("wordByWord").filter(|value| !value.is_null()).and_then(|value| validate(value).ok());
    let mut chosen: Option<Value> = None;
    let mut lyrics: Option<Lyrics> = None;
    if let Some(word_track) = word.as_ref() {
        let merged = merge_borrowed(word_track, main.as_ref(), source);
        let parsed = parse_track(&merged);
        if has_lines(&parsed) {
            let mut parsed = parsed.unwrap_or_default();
            if source { parsed.word_timed = true; }
            chosen = Some(merged);
            lyrics = Some(parsed);
        }
    }
    if lyrics.is_none() {
        if let Some(main_track) = main.as_ref() {
            let parsed = parse_track(main_track);
            if has_lines(&parsed) {
                chosen = Some(main_track.clone());
                lyrics = parsed;
            }
        }
    }
    let ranges = chorus_ranges(raw);
    if source {
        if let Some(mut parsed) = lyrics {
            let read_first = main.as_ref().or(word.as_ref());
            let lrc_text = read_first.and_then(|track| track.get("format")).and_then(Value::as_str).is_some_and(|format| format == "lrc" || format == "enhanced-lrc");
            if ranges.is_empty() && !lrc_text && !parsed.lines.iter().any(|line| line.is_chorus) {
                let text = parsed.lines.iter().map(|line| format!("[00:00.00]{}", line.text)).collect::<Vec<_>>().join("\n");
                mark_chorus_text(&mut parsed, &text);
            }
            let translation = chosen.as_ref().and_then(|track| track.get("translationText")).cloned().unwrap_or(Value::Null);
            let romanization = chosen.as_ref().and_then(|track| track.get("romanizationText")).cloned().unwrap_or(Value::Null);
            return provider_result(Some(parsed), main.as_ref().and_then(|track| track.get("text")).cloned().unwrap_or(Value::Null), word.as_ref().and_then(|track| track.get("text")).cloned().unwrap_or(Value::Null), translation, romanization, pure, &ranges);
        }
        return provider_result(None, main.as_ref().and_then(|track| track.get("text")).cloned().unwrap_or(Value::Null), word.as_ref().and_then(|track| track.get("text")).cloned().unwrap_or(Value::Null), Value::Null, Value::Null, pure, &ranges);
    }
    let Some(chosen) = chosen else { return no_lyrics() };
    let chosen_is_main = main.as_ref().is_some_and(|main| *main == chosen);
    let main_text = if chosen_is_main && chosen.get("format") == Some(&json!("lrc")) { chosen.get("text").cloned().unwrap_or(Value::Null) } else { Value::Null };
    provider_result(lyrics, main_text, Value::Null, chosen.get("translationText").cloned().unwrap_or(Value::Null), chosen.get("romanizationText").cloned().unwrap_or(Value::Null), false, &ranges)
}

pub fn resolve_folium_lyrics_result(raw: &Value) -> Value { resolve_tracks(raw, false) }
pub fn resolve_folium_source_lyrics_result(raw: &Value) -> Value { resolve_tracks(raw, true) }
