// Embedded lyric ingestion, ported from upstream EmbeddedLyricAdapter and
// embeddedLrcNormalization.ts: multi-USLT selection, unconditional
// combined-timeline splitting, translation-source priority, then the awlrc
// container probe and content-detected parsing — in that order.

use folia_core::Lyrics;
use serde_json::Value;

use crate::{Format, awlrc, split_combined_timeline};

/// One USLT-style tag: language code, content descriptor and text, as the tag
/// reader surfaces them.
pub struct UsltTag<'a> {
    pub language: Option<&'a str>,
    pub descriptor: Option<&'a str>,
    pub text: &'a str,
}

/// Upstream isTranslationUsltTag: language chi/zho or a descriptor naming a translation.
fn is_translation_tag(tag: &UsltTag) -> bool {
    let language = tag.language.map(str::to_lowercase);
    let descriptor = tag.descriptor.map(str::to_lowercase).unwrap_or_default();
    matches!(language.as_deref(), Some("chi") | Some("zho"))
        || descriptor.contains("translation")
        || descriptor.contains("trans")
}

pub struct EmbeddedNormalization {
    pub main: String,
    pub translation: String,
    pub romanization: String,
}

/// Whether a translation text carries its own timestamps — LRC, enhanced LRC
/// and awlrc shapes all count, exactly upstream's regex
/// `(?:\[\d+(?::\d+){0,2}[.:]\d+\]|<\d{2}:\d{2}[.:]\d{2,3}>)`.
fn has_translation_timestamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'[' if bracket_timestamp(&text[i..]).is_some() => return true,
            b'<' if angle_timestamp(&text[i..]) => return true,
            _ => i += 1,
        }
    }
    false
}

/// `\[\d+(?::\d+){0,2}[.:]\d+\]` starting at the opener.
fn bracket_timestamp(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('[')?;
    let close = inner.find(']')?;
    let body = &inner[..close];
    let (head, fraction) = body.rsplit_once(['.', ':'])?;
    if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let segments: Vec<&str> = head.split(':').collect();
    if segments.is_empty()
        || segments.len() > 3
        || !segments.iter().all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(close + 2)
}

/// `<\d{2}:\d{2}[.:]\d{2,3}>` starting at the opener — exactly two-digit minutes.
fn angle_timestamp(text: &str) -> bool {
    let Some(inner) = text.strip_prefix('<') else { return false };
    let bytes = inner.as_bytes();
    if bytes.len() < 9 {
        return false;
    }
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    if !(digit(0)
        && digit(1)
        && bytes[2] == b':'
        && digit(3)
        && digit(4)
        && matches!(bytes[5], b'.' | b':')
        && digit(6)
        && digit(7))
    {
        return false;
    }
    if digit(8) { bytes.get(9) == Some(&b'>') } else { bytes.get(8) == Some(&b'>') }
}

/// Upstream normalizeEmbeddedLrcText: the body is ALWAYS split as a combined
/// timeline — translation lines embedded in it must not render as sung lines
/// whether or not the tags carry a separate translation. A translation tag
/// with its own timestamps wins whole-track; the split translation is next;
/// a plain-text translation tag is the last fallback.
pub fn normalize_embedded_lrc_text(text: &str, translation_content: &str) -> EmbeddedNormalization {
    let split = split_combined_timeline(text);
    let translation = if !translation_content.is_empty() && has_translation_timestamp(translation_content) {
        translation_content.to_owned()
    } else if !split.trans.is_empty() {
        split.trans
    } else {
        translation_content.to_owned()
    };
    EmbeddedNormalization { main: split.main, translation, romanization: split.romanization }
}

/// Upstream normalizeEmbeddedUsltTags: one tag is plain text normalization;
/// several look for a translation tag first, otherwise the second tag is the translation.
pub fn normalize_embedded_uslt_tags(tags: &[UsltTag]) -> EmbeddedNormalization {
    match tags.len() {
        0 => EmbeddedNormalization { main: String::new(), translation: String::new(), romanization: String::new() },
        1 => normalize_embedded_lrc_text(tags[0].text, ""),
        _ => {
            if let Some(translation_index) = tags.iter().position(is_translation_tag) {
                let main = tags.iter().enumerate().find(|(index, _)| *index != translation_index);
                return normalize_embedded_lrc_text(
                    main.map(|(_, tag)| tag.text).unwrap_or(""),
                    tags[translation_index].text,
                );
            }
            normalize_embedded_lrc_text(tags[0].text, tags[1].text)
        }
    }
}

fn truthy_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Upstream normalizeEmbeddedStructuredLyrics: group timed structured lines
/// by start time, first value main and second translation, each re-tagged as LRC.
pub fn normalize_embedded_structured_lyrics(structured_lyrics: Option<&Value>) -> EmbeddedNormalization {
    let Some(rows) = structured_lyrics.and_then(Value::as_array).filter(|rows| !rows.is_empty()) else {
        return EmbeddedNormalization { main: String::new(), translation: String::new(), romanization: String::new() };
    };
    let mut groups: Vec<(f64, Vec<String>)> = Vec::new();
    for line in rows {
        let value = line.get("value").and_then(Value::as_str).unwrap_or("").trim();
        if value.is_empty() {
            continue;
        }
        let start = truthy_number(line.get("start"));
        if let Some((_, values)) = groups.iter_mut().find(|(group_start, _)| *group_start == start) {
            values.push(value.to_owned());
        } else {
            groups.push((start, vec![value.to_owned()]));
        }
    }
    groups.sort_by(|left, right| left.0.total_cmp(&right.0));
    let mut main_lines = Vec::new();
    let mut translation_lines = Vec::new();
    for (start, values) in groups {
        let prefix = crate::export::format_lrc_timestamp(start);
        if let Some(main) = values.first() {
            main_lines.push(format!("{prefix}{main}"));
        }
        if let Some(translation) = values.get(1) {
            translation_lines.push(format!("{prefix}{translation}"));
        }
    }
    EmbeddedNormalization {
        main: main_lines.join("\n"),
        translation: translation_lines.join("\n"),
        romanization: String::new(),
    }
}

/// Parses embedded lyrics exactly as upstream EmbeddedLyricAdapter.parse:
/// normalize, awlrc container probe (authoritative when present), then
/// content-detected parsing. No further combined-timeline splitting happens
/// past this point upstream — it already ran inside normalization.
pub fn parse_embedded_uslt(tags: &[UsltTag]) -> Lyrics {
    let normalized = normalize_embedded_uslt_tags(tags);
    if normalized.main.is_empty() {
        return Lyrics::default();
    }
    if let Some(container) = awlrc::extract_awlrc_container(&normalized.main) {
        if container.awlrc.is_some() || container.lrc.is_some() {
            let translation = if normalized.translation.is_empty() {
                container.tlrc.clone().unwrap_or_default()
            } else {
                normalized.translation.clone()
            };
            // Upstream: `container.rlrc || romanizationLrc` — the container wins when present.
            let romanization = container.rlrc.clone().unwrap_or_else(|| normalized.romanization.clone());
            if let Some(track) = container.awlrc.as_deref() {
                return awlrc::parse_awlrc(track, &translation, &romanization);
            }
            return crate::parse(
                Format::Lrc,
                container.lrc.as_deref().unwrap_or_default(),
                &translation,
                &romanization,
            );
        }
    }
    let format = Format::detect(&normalized.main);
    crate::parse(format, &normalized.main, &normalized.translation, &normalized.romanization)
}

/// Single-text convenience wrapper — the main text plus an optional separate
/// translation text, without tag metadata.
pub fn parse_embedded(content: &str, translation: &str) -> Lyrics {
    if translation.is_empty() {
        parse_embedded_uslt(&[UsltTag { language: None, descriptor: None, text: content }])
    } else {
        parse_embedded_uslt(&[
            UsltTag { language: None, descriptor: None, text: content },
            UsltTag { language: None, descriptor: Some("translation"), text: translation },
        ])
    }
}
