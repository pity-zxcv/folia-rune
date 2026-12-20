//! Alternate lyric text and base direction helpers from upstream
//! `alternateText.ts`, `textDirection.ts`, and `subtitleTrackStyle.ts`.

use serde_json::Value;

pub const SECONDARY_TRACK_SIZE_FACTOR: f64 = 0.88;
pub const SECONDARY_TRACK_OPACITY: f64 = 0.82;
pub const SECONDARY_TRACK_FONT_WEIGHT_FALLBACK: u16 = 400;
pub const SECONDARY_TRACK_GAP_EM: f64 = 0.25;

fn mode_text(mode: &Value) -> &str { mode.as_str().unwrap_or("") }

pub fn resolve_single_track_subtitle_mode(mode: &str) -> &str {
    if mode == "both" { "translation" } else { mode }
}

fn direct_trimmed<'a>(source: &'a Value, key: &str) -> Option<&'a str> {
    source.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty())
}

fn find_alternate_text<'a>(source: &'a Value, role: &str) -> Option<&'a str> {
    source.get("alternateTexts")?.as_array()?.iter().find_map(|entry| {
        (entry.get("role").and_then(Value::as_str) == Some(role))
            .then(|| entry.get("text").and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()))
            .flatten()
    })
}

fn resolve_track_text<'a>(source: &'a Value, role: &str) -> Option<&'a str> {
    direct_trimmed(source, if role == "translation" { "translation" } else { "romanization" })
        .or_else(|| find_alternate_text(source, role))
}

pub fn resolve_lyric_alternate_text<'a>(source: Option<&'a Value>, mode: &str) -> Option<&'a str> {
    let mode = resolve_single_track_subtitle_mode(mode);
    if mode == "none" { return None; }
    resolve_track_text(source?, mode)
}

pub fn resolve_lyric_subtitle_tracks(source: Option<&Value>, mode: &str, is_readable: impl Fn(&str) -> bool) -> Vec<Value> {
    let Some(source) = source else { return Vec::new() };
    if mode == "none" { return Vec::new(); }
    let roles: Vec<&str> = if mode == "both" { vec!["romanization", "translation"] } else { vec![mode] };
    let mut tracks = Vec::new();
    for role in roles {
        let Some(text) = resolve_track_text(source, role) else { continue };
        if !is_readable(text) || tracks.iter().any(|track: &Value| track.get("text").and_then(Value::as_str) == Some(text)) { continue; }
        tracks.push(if role.is_empty() { serde_json::json!({"text":text}) } else { serde_json::json!({"role":role,"text":text}) });
    }
    tracks
}

pub fn resolve_subtitle_content_mode<'a>(mode: Option<&'a str>, legacy_show_translation: bool) -> &'a str {
    mode.unwrap_or(if legacy_show_translation { "translation" } else { "none" })
}

pub fn cycle_subtitle_content_mode(mode: &str) -> &'static str {
    match mode {
        "translation" => "romanization",
        "romanization" => "both",
        _ => "translation",
    }
}

fn is_rtl_letter(c: char) -> bool {
    static RTL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"^[\p{Script=Arabic}\p{Script=Hebrew}\p{Script=Syriac}\p{Script=Thaana}\p{Script=Nko}\p{Script=Samaritan}\p{Script=Mandaic}\p{Script=Adlam}\p{Script=Hanifi_Rohingya}\p{Script=Yezidi}]$").unwrap());
    RTL.is_match(c.encode_utf8(&mut [0; 4]))
}

/// First-strong-letter base direction, matching upstream's whole-line rule.
pub fn resolve_lyric_text_direction(text: &str) -> &'static str {
    for c in text.chars() {
        if !c.is_alphabetic() { continue; }
        return if is_rtl_letter(c) { "rtl" } else { "ltr" };
    }
    "ltr"
}
