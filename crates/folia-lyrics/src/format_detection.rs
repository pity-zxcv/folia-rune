//! Lyric format sniffing and now-playing source mapping from upstream `formatDetection.ts`/`nowPlayingSource.ts`.

use serde_json::{Value, json};

fn normalized_content(content: Option<&str>) -> String {
    content.unwrap_or("").trim_start_matches('\u{feff}').trim().to_string()
}

pub fn detect_timed_lyric_format(content: Option<&str>) -> &'static str {
    let normalized = normalized_content(content);
    let ttml_root = regex::Regex::new(r"(?i)<tt(?:\s|>)").unwrap();
    if ttml_root.is_match(&normalized)
        && (normalized.contains("http://www.w3.org/ns/ttml")
            || normalized.contains("itunes:timing=")
            || normalized.contains("ttm:agent=")
            || normalized.contains("ttm:role="))
    {
        return "ttml";
    }
    let vtt_timing = regex::Regex::new(r"(?m)(?:^|\n)\s*(?:\d{2}:)?\d{2}:\d{2}\.\d{3}\s*-->\s*(?:\d{2}:)?\d{2}:\d{2}\.\d{3}").unwrap();
    if normalized.starts_with("WEBVTT") || vtt_timing.is_match(&normalized) { return "vtt"; }
    let enhanced_angle = regex::Regex::new(r"<\d{2}:\d{2}[.:]\d{2,3}>").unwrap();
    let enhanced_inline = regex::Regex::new(r"(?m)(?:^|\n)\s*\[\d{2}:\d{2}[.:]\d{2,3}\][^\[\]\n]+(?:\[\d{2}:\d{2}[.:]\d{2,3}\][^\[\]\n]*)+").unwrap();
    if enhanced_angle.is_match(&normalized) || enhanced_inline.is_match(&normalized) { return "enhanced-lrc"; }
    "lrc"
}

pub fn detect_non_ttml_timed_lyric_format(content: Option<&str>) -> &'static str {
    match detect_timed_lyric_format(content) { "ttml" => "lrc", other => other }
}

pub fn resolve_explicit_file_timed_lyric_format(file_name: Option<&str>) -> Option<&'static str> {
    let extension = file_name?.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "vtt" => Some("vtt"),
        "ttml" => Some("ttml"),
        "qrc" => Some("qrc"),
        "yrc" => Some("yrc"),
        "krc" => Some("krc"),
        _ => None,
    }
}

fn trimmed(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or("").trim().to_string()
}

pub fn build_now_playing_lyric_source(payload: &Value) -> Value {
    let translated = trimmed(payload.get("translatedLyric"));
    let karaoke = trimmed(payload.get("karaokeLyric"));
    let lrc = trimmed(payload.get("lrc"));
    let source = payload.get("source").and_then(Value::as_str).unwrap_or("");
    let netease = source == "netease" || source == "neteasecloudmusic";
    if payload.get("hasKaraokeLyric").and_then(Value::as_bool).unwrap_or(false) && !karaoke.is_empty() {
        if netease {
            let mut out = json!({"type":"local","lrcContent":karaoke,"formatHint":"yrc"});
            if !translated.is_empty() { out["tLrcContent"] = json!(translated); }
            return out;
        }
        let mut out = json!({"type":"qrc","qrcContent":karaoke});
        if !translated.is_empty() { out["translationContent"] = json!(translated); }
        return out;
    }
    if !payload.get("hasLyric").and_then(Value::as_bool).unwrap_or(false) || lrc.is_empty() { return Value::Null; }
    let mut out = json!({"type":"local","lrcContent":lrc,"formatHint":detect_non_ttml_timed_lyric_format(Some(&lrc))});
    if !translated.is_empty() { out["tLrcContent"] = json!(translated); }
    out
}
