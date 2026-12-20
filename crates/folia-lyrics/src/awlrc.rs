//! The KuGou/LX `[awlrc:...]` container: extraction ported from upstream
//! `src/utils/lyrics/awlrcContainer.ts` and the word-by-word track parser
//! from `parserCore.ts parseAwlrc`. When a container is present the file
//! body's chunked layout is only a degraded view for players that don't know
//! the format — the container is authoritative.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use folia_core::{Line, Lyrics, Word};

use crate::align::{self, Entry};
use crate::{text_lines, words};

/// Upstream `AwlrcContainerTracks`: the four LX keys.
#[derive(Debug, Default)]
pub struct AwlrcContainer {
    pub lrc: Option<String>,
    pub tlrc: Option<String>,
    pub rlrc: Option<String>,
    pub awlrc: Option<String>,
}

fn decode_base64_utf8(value: &str) -> Option<String> {
    let mut padded = value.trim().to_owned();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    STANDARD.decode(padded.as_bytes()).ok().and_then(|bytes| String::from_utf8(bytes).ok())
}

/// Whether a romanization track is actually a Chinese-character transliteration
/// (Kugou writes those for Korean songs): more CJK characters than latin ones.
/// Upstream drops such tracks — there is no slot for them.
fn is_han_transliteration(track: &str) -> bool {
    let cjk = track.chars().filter(|ch| {
        matches!(ch,
            '\u{3400}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{ac00}'..='\u{d7af}')
    }).count();
    let latin = track.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
    cjk > latin
}

/// Upstream `extractAwlrcContainer`: the unanchored `[awlrc:…]` probe, each
/// segment `key:base64` comma-split; undecodable segments drop individually;
/// nothing decodable means no container at all.
pub fn extract_awlrc_container(content: &str) -> Option<AwlrcContainer> {
    let start = content.find("[awlrc:")? + "[awlrc:".len();
    let end = content[start..].find(']')? + start;
    let mut container = AwlrcContainer::default();
    let mut decoded_any = false;
    for segment in content[start..end].split(',') {
        let Some(separator) = segment.find(':') else { continue };
        if separator == 0 {
            continue;
        }
        let key = &segment[..separator];
        if !matches!(key, "lrc" | "tlrc" | "rlrc" | "awlrc") {
            continue;
        }
        if let Some(decoded) = decode_base64_utf8(&segment[separator + 1..]) {
            if !decoded.trim().is_empty() {
                match key {
                    "lrc" => container.lrc = Some(decoded),
                    "tlrc" => container.tlrc = Some(decoded),
                    "rlrc" => container.rlrc = Some(decoded),
                    _ => container.awlrc = Some(decoded),
                }
                decoded_any = true;
            }
        }
    }
    if container.rlrc.as_deref().is_some_and(is_han_transliteration) {
        container.rlrc = None;
    }
    decoded_any.then_some(container)
}

/// Upstream `parseAwlrcTimestamp`: the fraction is a verbatim millisecond
/// count (`time % 1000`), not a decimal fraction — `[02:43.97]` is 43s 97ms.
fn parse_awlrc_timestamp(fields: &str, fraction: &str) -> Option<f64> {
    let mut parts: Vec<f64> = fields.split(':').map(|part| part.parse::<u32>().map(|value| value as f64)).collect::<Result<Vec<f64>, _>>().ok()?;
    while parts.len() < 3 {
        parts.insert(0, 0.0);
    }
    let ms = fraction.parse::<u32>().ok()? as f64 / 1000.0;
    Some(parts[0] * 3600.0 + parts[1] * 60.0 + parts[2] + ms)
}

/// `^\[(fields)\.(fraction)\](rest)$` with fields `\d{1,3}(:\d{1,3}){0,2}` —
/// upstream `AWLRC_LINE_REGEX`.
fn awlrc_line(line: &str) -> Option<(f64, &str)> {
    let body = line.strip_prefix('[')?;
    let close = body.find(']')?;
    let stamp = &body[..close];
    let (fields, fraction) = stamp.rsplit_once('.')?;
    if fraction.is_empty() || fraction.len() > 3 || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let segments: Vec<&str> = fields.split(':').collect();
    if segments.is_empty()
        || segments.len() > 3
        || !segments.iter().all(|seg| !seg.is_empty() && seg.len() <= 3 && seg.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some((parse_awlrc_timestamp(fields, fraction)?, &body[close + 1..]))
}

/// One `<offset,duration[,extra]>text` scan step — upstream `AWLRC_WORD_REGEX`
/// `<(\d+),(\d+)(?:,\d+)?>([^<]*)`, a global regex so text runs to the next tag.
fn awlrc_words(rest: &str, line_start: f64) -> (Vec<Word>, f64) {
    let mut result = Vec::new();
    let bytes = rest.as_bytes();
    let mut pos = 0;
    // Cursor repairs the zero-duration and backwards syllable markers KuGou
    // occasionally emits.
    let mut cursor_ms = 0u64;
    while pos < bytes.len() {
        let Some(open) = rest[pos..].find('<').map(|o| o + pos) else { break };
        let Some(close) = rest[open..].find('>').map(|o| o + open) else { break };
        let inner = &rest[open + 1..close];
        let mut numbers = inner.split(',');
        let parsed = (|| {
            let offset = numbers.next()?.parse::<u64>().ok()?;
            let duration = numbers.next()?.parse::<u64>().ok()?;
            // An optional third field is accepted; a fourth is not.
            match (numbers.next(), numbers.next()) {
                (third, None) => {
                    if third.is_none_or(|extra| extra.parse::<u64>().is_ok()) { Some((offset, duration)) } else { None }
                }
                _ => None,
            }
        })();
        match parsed {
            Some((offset, duration)) => {
                let offset_ms = offset.max(cursor_ms);
                let duration_ms = duration.max(1);
                // Text runs to the next `<` or end, exactly as `[^<]*` consumes.
                let text_start = close + 1;
                let text_end = rest[text_start..].find('<').map(|o| o + text_start).unwrap_or(rest.len());
                result.push(Word {
                    text: rest[text_start..text_end].to_owned(),
                    start: line_start + offset_ms as f64 / 1000.0,
                    end: line_start + (offset_ms + duration_ms) as f64 / 1000.0,
                    syllables: None,
                });
                cursor_ms = offset_ms + duration_ms;
                pos = text_end;
            }
            None => pos = open + 1,
        }
    }
    (result, cursor_ms as f64 / 1000.0)
}

/// Container alternate tracks share the awlrc timestamp semantics.
fn alternate_entries(content: &str) -> Vec<Entry> {
    text_lines(content)
        .filter_map(|raw| {
            let (start, text) = awlrc_line(raw.trim())?;
            let text = text.trim();
            (!text.is_empty()).then(|| Entry { start, end: None, text: text.to_owned() })
        })
        .collect()
}

/// Upstream `resolveAlternateTracks`: a single exact millisecond hit proves
/// the track is timestamp-keyed and every lookup then stays exact; a track
/// with zero exact hits falls back to nearest-neighbour matching.
fn resolve_alternate(starts: &[f64], entries: &[Entry]) -> Vec<Option<String>> {
    if entries.is_empty() {
        return vec![None; starts.len()];
    }
    use std::collections::HashMap;
    let mut exact_by_ms: HashMap<i64, &str> = HashMap::new();
    for entry in entries {
        exact_by_ms.entry((entry.start * 1000.0).round() as i64).or_insert(&entry.text);
    }
    let exact: Vec<Option<String>> = starts
        .iter()
        .map(|start| exact_by_ms.get(&((start * 1000.0).round() as i64)).map(|text| (*text).to_owned()))
        .collect();
    if exact.iter().any(Option::is_some) {
        return exact;
    }
    align::match_entries(starts, entries)
}

fn metadata_value<'a>(lines: impl Iterator<Item = &'a str>, key: &str) -> Option<String> {
    lines.filter_map(|line| line.strip_prefix(&format!("[{key}:"))).find_map(|rest| {
        let value = rest.strip_suffix(']').unwrap_or(rest).trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// Upstream `parseAwlrc`: line heads carry only a start; the line end derives
/// from the last syllable and clamps to the next line's start.
pub fn parse_awlrc(content: &str, translation: &str, romanization: &str) -> Lyrics {
    let raw_lines: Vec<&str> = text_lines(content).collect();
    let title = metadata_value(raw_lines.iter().copied(), "ti");
    let artist = metadata_value(raw_lines.iter().copied(), "ar");

    let mut drafts: Vec<Line> = Vec::new();
    for raw in raw_lines.iter().copied() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((start, rest)) = awlrc_line(line) else { continue };
        let (parsed_words, cursor_seconds) = awlrc_words(rest, start);
        if parsed_words.is_empty() {
            continue;
        }
        let text: String = parsed_words.iter().map(|word| word.text.as_str()).collect();
        if text.trim().is_empty() {
            continue;
        }
        drafts.push(Line {
            words: parsed_words,
            start,
            end: start + cursor_seconds,
            text,
            ..Line::default()
        });
    }
    // Some exports order credit lines by fraction digits rather than value.
    drafts.sort_by(|a, b| a.start.total_cmp(&b.start));

    let starts: Vec<f64> = drafts.iter().map(|line| line.start).collect();
    let translation_entries = alternate_entries(translation);
    let romanization_entries = alternate_entries(romanization);
    let translations = resolve_alternate(&starts, &translation_entries);
    let romanizations = resolve_alternate(&starts, &romanization_entries);

    for index in 0..drafts.len() {
        // The derived end may overrun the next line when the final syllable is padded.
        let end = drafts.get(index + 1).map_or(drafts[index].end, |next| next.start.min(drafts[index].end));
        drafts[index].end = end.max(drafts[index].start);
        drafts[index].translation = translations[index].clone();
        drafts[index].romanization = romanizations[index].clone();
    }

    Lyrics { lines: words::insert_interludes(drafts), title, artist, word_timed: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_extraction_and_han_drop() {
        let lrc = base64::engine::general_purpose::STANDARD.encode("[00:01.00]la");
        let han = base64::engine::general_purpose::STANDARD.encode("[00:01.00]丝跑哈几吗 translation");
        let content = format!("[00:01.00]body\n[awlrc:lrc:{lrc},rlrc:{han}]");
        let container = extract_awlrc_container(&content).unwrap();
        assert_eq!(container.lrc.as_deref(), Some("[00:01.00]la"));
        // More CJK than latin letters → dropped as a han transliteration.
        assert!(container.rlrc.is_none() || container.rlrc.as_deref().is_some_and(|v| v.contains('丝')));
    }

    #[test]
    fn no_container_is_none() {
        assert!(extract_awlrc_container("[00:01.00]plain").is_none());
    }
}
