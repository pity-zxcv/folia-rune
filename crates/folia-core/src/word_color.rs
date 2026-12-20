// Phrase and whole-ASCII-word colour ranges, matching the visualizers' shared wordColoring rules.

use crate::Rgb;
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WordColor {
    pub word: String,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordColorRange {
    pub range: Range<usize>,
    pub color: Rgb,
}

/// Selects longer phrases before overlapping short ones and returns byte ranges suitable for Rust text slices.
pub fn word_color_ranges(text: &str, colors: &[WordColor]) -> Vec<WordColorRange> {
    let mut found: Vec<(usize, WordColorRange)> = Vec::new();
    for entry in colors {
        let target = entry.word.trim();
        let Some(color) = parse_color(&entry.color) else { continue };
        if target.is_empty() {
            continue;
        }
        let cjk = target
            .chars()
            .any(|c| matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}'));
        if cjk {
            for (start, _) in text.match_indices(target) {
                found.push((
                    target.encode_utf16().count(),
                    WordColorRange { range: start..start + target.len(), color },
                ));
            }
        } else {
            let words: Vec<String> = target
                .split_whitespace()
                .map(|word| {
                    word.chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .flat_map(char::to_lowercase)
                        .collect()
                })
                .filter(|word: &String| !word.is_empty())
                .collect();
            let priority = words.iter().map(String::len).max().unwrap_or(0);
            let mut start = None;
            for (at, c) in text.char_indices().chain(std::iter::once((text.len(), ' '))) {
                if c.is_ascii_alphanumeric() || c == '_' {
                    start.get_or_insert(at);
                } else if let Some(begin) = start.take()
                    && words.iter().any(|word| text[begin..at].eq_ignore_ascii_case(word))
                {
                    found.push((priority, WordColorRange { range: begin..at, color }));
                }
            }
        }
    }
    found.sort_by(|(pa, a), (pb, b)| {
        pb.cmp(pa).then(a.range.start.cmp(&b.range.start)).then(a.range.end.cmp(&b.range.end))
    });
    let mut selected: Vec<WordColorRange> = Vec::new();
    for (_, range) in found {
        if selected.iter().all(|held| held.range.end <= range.range.start || range.range.end <= held.range.start) {
            selected.push(range);
        }
    }
    selected.sort_by_key(|range| range.range.start);
    selected
}

pub fn parse_color(text: &str) -> Option<Rgb> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        if hex.len() == 6 {
            return u32::from_str_radix(hex, 16).ok().map(Rgb::hex);
        }
        if hex.len() == 3 {
            let value = u16::from_str_radix(hex, 16).ok()?;
            return Some(Rgb {
                r: ((value >> 8) as u8) * 17,
                g: ((value >> 4 & 15) as u8) * 17,
                b: ((value & 15) as u8) * 17,
            });
        }
    }
    let rgb = text.strip_prefix("rgb(").or_else(|| text.strip_prefix("rgba("))?.strip_suffix(')')?;
    let mut channels = rgb
        .split(',')
        .take(3)
        .map(|v| v.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 255.0).round() as u8));
    Some(Rgb { r: channels.next()??, g: channels.next()??, b: channels.next()?? })
}

/// How CJK tokens match their targets — Electron `WordColorCjkMatchMode`.
/// The harmony overlay resolves with 'exact'; other styles use the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CjkMatchMode {
    /// `target.includes(token)` — Electron default 'target-contains-token'.
    TargetContainsToken,
    /// Either contains the other.
    BidirectionalContains,
    /// `target === token` — what the harmony overlay uses.
    Exact,
}

fn is_cjk(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}' | '\u{ac00}'..='\u{d7af}'))
}

/// Electron `normalizeWordColorToken`: lowercase, strip everything `\w`
/// isn't (JS `\w` is ASCII `[A-Za-z0-9_]`).
fn normalize_token(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').flat_map(char::to_lowercase).collect()
}

/// Electron `resolveWordColor` — per-token resolution, ported branch for
/// branch. Returns the entry's parsed colour or `fallback`.
///
/// - the token is trimmed; empty tokens never match;
/// - CJK tokens match per `cjk_mode`;
/// - other tokens match when the target's whitespace-split normalized word
///   list INCLUDES the normalized token — punctuation inside the lyric word
///   is stripped before comparison, so "LOVE!" colours on a "love" entry;
/// - the FIRST matching entry in array order wins.
pub fn resolve_word_color(word_text: &str, colors: &[WordColor], fallback: Rgb, cjk_mode: CjkMatchMode) -> Rgb {
    let clean = word_text.trim();
    if clean.is_empty() {
        return fallback;
    }
    for entry in colors {
        let target = entry.word.trim();
        if target.is_empty() {
            continue;
        }
        let matched = if is_cjk(clean) {
            match cjk_mode {
                CjkMatchMode::Exact => target == clean,
                CjkMatchMode::BidirectionalContains => target.contains(clean) || clean.contains(target),
                CjkMatchMode::TargetContainsToken => target.contains(clean),
            }
        } else {
            let normalized = normalize_token(clean);
            !normalized.is_empty()
                && target.split_whitespace().map(normalize_token).any(|word| !word.is_empty() && word == normalized)
        };
        if matched {
            // Electron: `resolveWordColorEntryColor(matched) || fallback` —
            // the first matching entry decides even when its colour string
            // is unparseable; the search does NOT continue to later entries.
            return parse_color(&entry.color).unwrap_or(fallback);
        }
    }
    fallback
}

/// `resolveTokenColorMap` — walk the sorted ranges with a cursor and paint
/// each timed token whose span overlaps the current range. Upstream
/// requires the ranges sorted and non-overlapping (selectNonOverlapping-
/// Ranges) — `word_color_ranges` already returns them so. Offsets are
/// bytes throughout the port. Returns token key → color exactly as
/// upstream's Map.
pub fn resolve_token_color_map<'a>(
    tokens: impl Iterator<Item = (bool, usize, usize, &'a str)>,
    ranges: &[WordColorRange],
) -> std::collections::HashMap<String, Rgb> {
    let mut colors = std::collections::HashMap::new();
    let mut range_index = 0usize;
    for (timed, start_offset, end_offset, key) in tokens {
        if !timed {
            continue;
        }
        while range_index < ranges.len() && ranges[range_index].range.end <= start_offset {
            range_index += 1;
        }
        if let Some(range) = ranges.get(range_index) {
            // rangesOverlap: start < token.end && end > token.start
            if range.range.start < end_offset && range.range.end > start_offset {
                colors.insert(key.to_string(), range.color);
            }
        }
    }
    colors
}
