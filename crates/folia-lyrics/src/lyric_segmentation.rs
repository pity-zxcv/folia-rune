//! Lyric word segmentation and saved segmentation records from upstream
//! `wordSegmentation.ts`, `lyricSegmentationRecord.ts`, and the pure realignment
//! helper in `shared/lyricSegmentationPrompt.mjs`.

use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SEGMENTATION_DELIMITER: &str = "/";
pub const LYRIC_SEGMENTATION_RECORD_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricWordSegment {
    pub segment: String,
    /// Offset inside the source text in UTF-16 code units, matching JavaScript.
    pub index: usize,
    pub is_word_like: bool,
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn punctuation_only(text: &str) -> bool {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\s\p{P}\p{S}]+$").unwrap());
    PATTERN.is_match(text)
}
fn is_word_like_text(text: &str) -> bool {
    !punctuation_only(text)
}

pub fn segments_from_boundaries(boundaries: &[String]) -> Vec<LyricWordSegment> {
    let mut cursor = 0;
    boundaries
        .iter()
        .map(|segment| {
            let part =
                LyricWordSegment { segment: segment.clone(), index: cursor, is_word_like: is_word_like_text(segment) };
            cursor += utf16_len(segment);
            part
        })
        .collect()
}

fn word_segmenter() -> &'static icu_segmenter::WordSegmenterBorrowed<'static> {
    static SEGMENTER: LazyLock<icu_segmenter::WordSegmenterBorrowed<'static>> =
        LazyLock::new(|| WordSegmenter::new_auto(WordBreakInvariantOptions::default()));
    &SEGMENTER
}

fn utf16_index_at_byte(text: &str, byte: usize) -> usize {
    text[..byte].encode_utf16().count()
}

/// JavaScript `Intl.Segmenter(undefined, { granularity: 'word' })` split.
/// Rust positions are converted from UTF-8 bytes to JavaScript UTF-16 offsets.
pub fn segment_text_words(text: &str) -> Vec<LyricWordSegment> {
    if text.is_empty() {
        return Vec::new();
    }
    // icu4x's bundled CJK dictionary is a different data generation from the ICU data used by
    // Node's Intl.Segmenter. icu-folia's CJ segmentation matches the upstream observable splits
    // more closely, while non-CJ text continues through the ordinary word segmenter below.
    if text.chars().any(|ch| matches!(ch, '\u{4e00}'..='\u{9fa5}'))
        && !text.chars().any(|ch| matches!(ch, '\u{3040}'..='\u{30ff}'))
    {
        let mut pieces = Vec::new();
        let source_pieces = crate::icu_folia::icu_word_pieces(text);
        let mut index = 0usize;
        let is_cj = |piece: &str| piece.chars().any(|ch| matches!(ch, '\u{4e00}'..='\u{9fa5}' | '\u{3040}'..='\u{30ff}'));
        let has_kana = |piece: &str| piece.chars().any(|ch| matches!(ch, '\u{3040}'..='\u{30ff}'));
        while index < source_pieces.len() {
            if !is_cj(&source_pieces[index]) {
                pieces.push(source_pieces[index].clone());
                index += 1;
                continue;
            }
            let mut run = String::new();
            while index < source_pieces.len() && is_cj(&source_pieces[index]) {
                run.push_str(&source_pieces[index]);
                index += 1;
            }
            if has_kana(&run) {
                pieces.extend(crate::icu_folia::budoux_parse(&run));
            } else {
                pieces.extend(crate::icu_folia::cut_chinese_without_hmm(&run));
            }
        }
        let mut cursor = 0usize;
        return pieces
            .into_iter()
            .map(|segment| {
                let part = LyricWordSegment { index: cursor, is_word_like: is_word_like_text(&segment), segment };
                cursor += utf16_len(&part.segment);
                part
            })
            .collect();
    }
    let mut spans: Vec<(usize, usize, bool)> = Vec::new();
    let mut last = 0usize;
    for (end, word_type) in word_segmenter().segment_str(text).iter_with_word_type() {
        if end == 0 {
            continue;
        }
        spans.push((last, end, word_type.is_word_like()));
        last = end;
    }
    if last < text.len() {
        spans.push((last, text.len(), is_word_like_text(&text[last..])));
    }
    spans
        .into_iter()
        .map(|(start, end, upstream_like)| {
            let segment = text[start..end].to_owned();
            LyricWordSegment {
                index: utf16_index_at_byte(text, start),
                is_word_like: upstream_like || is_word_like_text(&segment),
                segment,
            }
        })
        .collect()
}

pub fn is_valid_word_segmentation(text: &str, boundaries: Option<&[String]>) -> bool {
    boundaries.is_some_and(|boundaries| !boundaries.is_empty() && boundaries.concat() == text)
}

fn split_edge_whitespace(boundaries: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for boundary in boundaries {
        let lead_len = boundary.chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
        let trail_len = boundary.chars().rev().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum::<usize>();
        let core_end = boundary.len().saturating_sub(trail_len);
        let core = if core_end >= lead_len { &boundary[lead_len..core_end] } else { "" };
        if core.is_empty() {
            if !boundary.is_empty() {
                out.push(boundary.clone());
            }
        } else {
            if lead_len > 0 {
                out.push(boundary[..lead_len].to_owned());
            }
            out.push(core.to_owned());
            if trail_len > 0 {
                out.push(boundary[core_end..].to_owned());
            }
        }
    }
    out
}

fn value_strings(value: Option<&Value>) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    if !items.iter().all(Value::is_string) {
        return None;
    }
    Some(items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect())
}

pub fn segment_lyric_words_json(line: &Value) -> Vec<LyricWordSegment> {
    let text = line.get("fullText").and_then(Value::as_str).unwrap_or("");
    let word_segments = value_strings(line.get("wordSegments"));
    if is_valid_word_segmentation(text, word_segments.as_deref()) {
        return segments_from_boundaries(&split_edge_whitespace(&word_segments.unwrap()));
    }
    let auto = value_strings(line.get("autoWordSegments"));
    if is_valid_word_segmentation(text, auto.as_deref()) {
        return segments_from_boundaries(&auto.unwrap());
    }
    segment_text_words(text)
}

pub fn word_segmentation_key_json(line: &Value) -> String {
    if let Some(segments) = value_strings(line.get("wordSegments")) {
        return segments.iter().map(|segment| utf16_len(segment).to_string()).collect::<Vec<_>>().join(",");
    }
    value_strings(line.get("autoWordSegments")).map_or_else(String::new, |segments| {
        format!("a{}", segments.iter().map(|segment| utf16_len(segment).to_string()).collect::<Vec<_>>().join(","))
    })
}

pub fn has_word_segmentation_override_json(line: &Value) -> bool {
    is_valid_word_segmentation(
        line.get("fullText").and_then(Value::as_str).unwrap_or(""),
        value_strings(line.get("wordSegments")).as_deref(),
    )
}

pub fn get_lyric_line_segmentation_key_json(line: &Value) -> String {
    let start_ms = (line.get("startTime").and_then(Value::as_f64).unwrap_or(0.0) * 1000.0).round() as i64;
    format!("{}|{}", start_ms, line.get("fullText").and_then(Value::as_str).unwrap_or(""))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricSegmentationRecord {
    pub version: i64,
    pub song_key: String,
    pub updated_at: f64,
    pub source: String,
    pub lines: serde_json::Map<String, Value>,
}

pub fn create_lyric_segmentation_record(
    song_key: &str,
    source: &str,
    lines: serde_json::Map<String, Value>,
) -> LyricSegmentationRecord {
    let updated_at =
        SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_millis() as f64).unwrap_or(0.0);
    LyricSegmentationRecord {
        version: LYRIC_SEGMENTATION_RECORD_VERSION,
        song_key: song_key.to_owned(),
        updated_at,
        source: source.to_owned(),
        lines,
    }
}

pub fn is_lyric_segmentation_record(value: &Value) -> bool {
    value.get("version").and_then(Value::as_i64) == Some(LYRIC_SEGMENTATION_RECORD_VERSION)
        && value.get("songKey").is_some_and(Value::is_string)
        && value.get("updatedAt").is_some_and(Value::is_number)
        && value.get("source").and_then(Value::as_str).is_some_and(|source| source == "ai" || source == "manual")
        && value.get("lines").is_some_and(Value::is_object)
}

pub fn apply_lyric_word_segmentation_json(lyrics: &Value, record: Option<&Value>) -> Value {
    let Some(record) = record.filter(|record| !record.is_null()) else { return lyrics.clone() };
    let Some(lines) = lyrics.get("lines").and_then(Value::as_array) else { return lyrics.clone() };
    let record_lines = record.get("lines").and_then(Value::as_object);
    let mut changed = false;
    let next: Vec<Value> = lines
        .iter()
        .map(|line| {
            let key = get_lyric_line_segmentation_key_json(line);
            let boundaries = record_lines
                .and_then(|rows| rows.get(&key))
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect::<Vec<_>>());
            if is_valid_word_segmentation(
                line.get("fullText").and_then(Value::as_str).unwrap_or(""),
                boundaries.as_deref(),
            ) {
                changed = true;
                let mut next = line.clone();
                next["wordSegments"] = json!(boundaries.unwrap());
                next
            } else {
                line.clone()
            }
        })
        .collect();
    if changed {
        let mut out = lyrics.clone();
        out["lines"] = json!(next);
        out
    } else {
        lyrics.clone()
    }
}

pub fn count_applied_segmentation_lines_json(lyrics: &Value, record: Option<&Value>) -> usize {
    let Some(record) = record.filter(|record| !record.is_null()) else { return 0 };
    let Some(lines) = lyrics.get("lines").and_then(Value::as_array) else { return 0 };
    let Some(record_lines) = record.get("lines").and_then(Value::as_object) else { return 0 };
    lines
        .iter()
        .filter(|line| {
            let key = get_lyric_line_segmentation_key_json(line);
            let boundaries = record_lines
                .get(&key)
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect::<Vec<_>>());
            is_valid_word_segmentation(
                line.get("fullText").and_then(Value::as_str).unwrap_or(""),
                boundaries.as_deref(),
            )
        })
        .count()
}

pub fn build_segmentation_boundaries_json(lyrics: &Value) -> Vec<Vec<String>> {
    lyrics
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|line| segment_lyric_words_json(line).into_iter().map(|part| part.segment).collect())
        .collect()
}

pub fn build_segmentation_export_text_json(lyrics: &Value) -> String {
    build_segmentation_boundaries_json(lyrics)
        .iter()
        .map(|row| row.join(SEGMENTATION_DELIMITER))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_ws_unit(unit: u16) -> bool {
    char::decode_utf16([unit]).next().and_then(Result::ok).is_some_and(char::is_whitespace)
}
fn utf16_units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn utf16_string(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Upstream `realignSegmentsToText`: trust split points, not returned whitespace.
pub fn realign_segments_to_text(boundaries: &[String], text: &str) -> Option<Vec<String>> {
    if boundaries.concat() == text {
        return Some(boundaries.to_vec());
    }
    let text_units = utf16_units(text);
    let mut slices: Vec<Vec<u16>> = Vec::new();
    let mut cursor = 0usize;
    for boundary in boundaries {
        let wanted: Vec<u16> = boundary.encode_utf16().filter(|unit| !is_ws_unit(*unit)).collect();
        if wanted.is_empty() {
            continue;
        }
        let start = cursor;
        let mut matched = 0usize;
        while cursor < text_units.len() && matched < wanted.len() {
            let unit = text_units[cursor];
            if is_ws_unit(unit) {
                cursor += 1;
                continue;
            }
            if unit != wanted[matched] {
                return None;
            }
            matched += 1;
            cursor += 1;
        }
        if matched < wanted.len() {
            return None;
        }
        slices.push(text_units[start..cursor].to_vec());
    }
    if slices.is_empty() {
        return None;
    }
    let tail = &text_units[cursor..];
    if tail.iter().any(|unit| !is_ws_unit(*unit)) {
        return None;
    }
    slices.last_mut().unwrap().extend_from_slice(tail);
    Some(slices.iter().map(|slice| utf16_string(slice)).collect())
}

#[derive(Debug, Clone, PartialEq)]
pub struct SegmentationImportError {
    pub message: String,
    pub row: Option<usize>,
}

fn import_error(message: &str, row: Option<usize>) -> SegmentationImportError {
    SegmentationImportError { message: message.to_owned(), row }
}

fn parse_delimited_rows(text: &str) -> Vec<Vec<String>> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|row| row.split(SEGMENTATION_DELIMITER).filter(|segment| !segment.is_empty()).map(str::to_owned).collect())
        .collect()
}

fn parse_json_rows(text: &str) -> Result<Vec<Vec<String>>, SegmentationImportError> {
    let parsed: Value = serde_json::from_str(text).map_err(|_| import_error("invalid-json", None))?;
    let rows = if parsed.is_array() {
        parsed.as_array().cloned()
    } else {
        parsed.get("lines").and_then(Value::as_array).cloned()
    };
    let Some(rows) = rows else {
        return Err(import_error("invalid-json-shape", None));
    };
    let mut out = Vec::new();
    for row in rows {
        let Some(items) = row.as_array() else {
            return Err(import_error("invalid-json-shape", None));
        };
        let mut strings = Vec::new();
        for item in items {
            let Some(segment) = item.as_str() else {
                return Err(import_error("invalid-json-shape", None));
            };
            strings.push(segment.to_owned());
        }
        out.push(strings);
    }
    Ok(out)
}

pub struct SegmentationImportResult {
    pub lines: serde_json::Map<String, Value>,
    pub applied_count: usize,
}

pub fn parse_segmentation_import_json(
    text: &str,
    lyrics: &Value,
) -> Result<SegmentationImportResult, SegmentationImportError> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Err(import_error("empty", None));
    }
    let content = if trimmed.starts_with("```") && trimmed.ends_with("```") {
        let inner = &trimmed[3..trimmed.len() - 3];
        inner.split_once('\n').map_or("", |(_, rest)| rest.strip_suffix('\n').unwrap_or(rest)).to_owned()
    } else {
        normalized.clone()
    };
    let is_json = content.trim_start().starts_with('[') || content.trim_start().starts_with('{');
    let mut rows = if is_json { parse_json_rows(content.trim())? } else { parse_delimited_rows(&content) };
    let lines = lyrics.get("lines").and_then(Value::as_array).cloned().unwrap_or_default();
    let segmentable: Vec<Value> = lines
        .iter()
        .filter(|line| line.get("fullText").and_then(Value::as_str).is_some_and(|text| !text.is_empty()))
        .cloned()
        .collect();
    let covers = |rows: &[Vec<String>]| rows.len() == lines.len() || rows.len() == segmentable.len();
    if !is_json && !covers(&rows) {
        let nonblank: Vec<Vec<String>> = rows.iter().filter(|row| !row.concat().trim().is_empty()).cloned().collect();
        if nonblank.len() == segmentable.len() {
            rows = nonblank;
        }
    }
    if !covers(&rows) {
        return Err(import_error("line-count-mismatch", None));
    }
    let target = if rows.len() == lines.len() { lines } else { segmentable };
    let mut record_lines = serde_json::Map::new();
    let mut applied_count = 0usize;
    for (index, boundaries) in rows.iter().enumerate() {
        let line = &target[index];
        let full_text = line.get("fullText").and_then(Value::as_str).unwrap_or("");
        if full_text.is_empty() {
            if !boundaries.concat().is_empty() {
                return Err(import_error("line-text-mismatch", Some(index + 1)));
            }
            continue;
        }
        let Some(realigned) = realign_segments_to_text(boundaries, full_text) else {
            return Err(import_error("line-text-mismatch", Some(index + 1)));
        };
        if !is_valid_word_segmentation(full_text, Some(&realigned)) {
            return Err(import_error("line-text-mismatch", Some(index + 1)));
        }
        record_lines.insert(get_lyric_line_segmentation_key_json(line), json!(realigned));
        applied_count += 1;
    }
    if applied_count == 0 {
        return Err(import_error("empty", None));
    }
    Ok(SegmentationImportResult { lines: record_lines, applied_count })
}
