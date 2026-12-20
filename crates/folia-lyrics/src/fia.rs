//! The `.fia` lyric document — Folia's own export format, ported from
//! `src/utils/lyrics/foliaLyricDocument.ts`: a versioned JSON envelope
//! carrying the parsed lyric pipeline output verbatim, so import skips every
//! other parser. Upstream `.fia` outranks all orderable sidecar formats.

use folia_core::{BackgroundVocal, Line, LyricAlternateText, LyricSyllable, Lyrics, Word};

/// Upstream `FOLIA_LYRIC_DOCUMENT_FORMAT`.
pub const FORMAT: &str = "folia-lyricdata";
/// Upstream `FOLIA_LYRIC_DOCUMENT_VERSION`.
pub const VERSION: u64 = 1;

/// Upstream `looksLikeFoliaLyricDocument`: the trimmed text opens a JSON
/// object carrying the format marker — cheap enough to run before a real
/// parse, exact enough that plain LRC/TTML never reach one.
pub fn looks_like_folia_document(text: &str) -> bool {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with('{') && trimmed.contains(&format!("\"{FORMAT}\""))
}

fn finite_number(value: &serde_json::Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

fn is_valid_word(value: &serde_json::Value) -> bool {
    value.get("text").is_some_and(serde_json::Value::is_string)
        && value.get("startTime").and_then(finite_number).is_some()
        && value.get("endTime").and_then(finite_number).is_some()
}

fn parse_word(value: &serde_json::Value) -> Option<Word> {
    if !is_valid_word(value) {
        return None;
    }
    // Upstream sanitizeLine: syllables that are not arrays of valid words
    // drop the whole syllables field, keeping the bare word.
    let syllables = match value.get("syllables") {
        Some(serde_json::Value::Array(items)) if items.iter().all(is_valid_word) => Some(
            items
                .iter()
                .map(|item| LyricSyllable {
                    text: item["text"].as_str().unwrap_or_default().to_owned(),
                    start: finite_number(&item["startTime"]).unwrap_or(0.0),
                    end: finite_number(&item["endTime"]).unwrap_or(0.0),
                    ends_with_space: None,
                    ruby: None,
                    obscene: None,
                    empty_beat: None,
                })
                .collect(),
        ),
        _ => None,
    };
    Some(Word {
        text: value["text"].as_str().unwrap_or_default().to_owned(),
        start: finite_number(&value["startTime"])?,
        end: finite_number(&value["endTime"])?,
        syllables,
    })
}

fn parse_vocal(value: &serde_json::Value) -> Option<BackgroundVocal> {
    let words = value.get("words")?.as_array()?;
    if !words.iter().all(is_valid_word) {
        return None;
    }
    Some(BackgroundVocal {
        text: value.get("text")?.as_str()?.to_owned(),
        start: finite_number(value.get("startTime")?)?,
        end: finite_number(value.get("endTime")?)?,
        words: words.iter().filter_map(parse_word).collect(),
        translation: value.get("translation").and_then(|v| v.as_str()).map(str::to_owned),
        romanization: value.get("romanization").and_then(|v| v.as_str()).map(str::to_owned),
        alternate_texts: parse_alternate_texts(value),
        agent_id: value.get("agent").and_then(|v| v.as_str()).map(str::to_owned),
    })
}

fn parse_alternate_texts(value: &serde_json::Value) -> Option<Vec<LyricAlternateText>> {
    let items = value.get("alternateTexts")?.as_array()?;
    let kept: Vec<LyricAlternateText> = items
        .iter()
        .filter_map(|item| {
            let text = item.get("text")?.as_str()?;
            let role = item.get("role")?.as_str()?;
            Some(LyricAlternateText { role: role.to_owned(), language: None, text: text.to_owned(), syllables: None })
        })
        .collect();
    (!kept.is_empty()).then_some(kept)
}

/// Upstream `isValidWordSegmentation`: a non-empty string array whose
/// concatenation is exactly the line's full text.
fn valid_word_segmentation(text: &str, value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let items = value?.as_array()?;
    if items.is_empty() || !items.iter().all(serde_json::Value::is_string) {
        return None;
    }
    let segments: Vec<String> = items.iter().map(|item| item.as_str().unwrap_or_default().to_owned()).collect();
    (segments.concat() == text).then_some(segments)
}

fn sanitize_line(value: &serde_json::Value) -> Option<Line> {
    // Required fields upstream: missing any, the whole file is rejected —
    // checked by the caller before this runs.
    let words = value.get("words")?.as_array()?;
    let text = value.get("fullText")?.as_str()?.to_owned();
    let start = finite_number(value.get("startTime")?)?;
    let end = finite_number(value.get("endTime")?)?.max(start);
    let mut line = Line {
        words: words.iter().filter_map(parse_word).collect(),
        start,
        end,
        translation: value.get("translation").and_then(|v| v.as_str()).map(str::to_owned),
        romanization: value.get("romanization").and_then(|v| v.as_str()).map(str::to_owned),
        alternate_texts: parse_alternate_texts(value),
        word_segments: valid_word_segmentation(&text, value.get("wordSegments")),
        song_part: value.get("songPart").and_then(|v| v.as_str()).map(str::to_owned),
        agent_id: value.get("agent").and_then(|v| v.as_str()).map(str::to_owned),
        ..Line::default()
    };
    line.text = text;
    // Upstream keeps a singular valid backgroundVocal and every valid entry
    // of backgroundVocals; the rust model carries only the array, so the
    // singular one prepends it.
    let mut vocals: Vec<BackgroundVocal> = Vec::new();
    if let Some(singular) = value.get("backgroundVocal").and_then(parse_vocal) {
        vocals.push(singular);
    }
    if let Some(serde_json::Value::Array(items)) = value.get("backgroundVocals") {
        vocals.extend(items.iter().filter_map(parse_vocal));
    }
    line.background_vocals = vocals;
    Some(line)
}

/// Parses a `.fia` document — upstream `parseFoliaLyricDocument`. Anything
/// that is not this format, an unknown version, or a malformed payload is
/// `None` so the caller can fall back to plain parsing. Lines come back
/// sorted by start time; render hints are derived data upstream recomputes
/// at import, which the rust model does on read instead.
pub fn parse_fia(text: &str) -> Option<Lyrics> {
    if !looks_like_folia_document(text) {
        return None;
    }
    let parsed: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let document = parsed.as_object()?;
    if document.get("format")?.as_str()? != FORMAT {
        return None;
    }
    if document.get("version")?.as_u64()? != VERSION {
        tracing::warn!("unsupported .fia version");
        return None;
    }
    let lyrics = document.get("lyrics")?;
    let lines_value = lyrics.get("lines")?.as_array()?;
    // Upstream rejects the file when any line misses a required field.
    let valid = lines_value.iter().all(|line| {
        line.get("fullText").is_some_and(serde_json::Value::is_string)
            && line.get("startTime").and_then(finite_number).is_some()
            && line.get("endTime").and_then(finite_number).is_some()
            && line
                .get("words")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|words| words.iter().all(is_valid_word))
    });
    if !valid {
        tracing::warn!("malformed .fia lyric payload");
        return None;
    }
    let mut lines: Vec<Line> = lines_value.iter().filter_map(sanitize_line).collect();
    lines.sort_by(|left, right| left.start.partial_cmp(&right.start).unwrap_or(std::cmp::Ordering::Equal));
    Some(Lyrics {
        lines,
        title: lyrics.get("title").and_then(|v| v.as_str()).map(str::to_owned),
        artist: lyrics.get("artist").and_then(|v| v.as_str()).map(str::to_owned),
        word_timed: lyrics.get("isWordByWord").and_then(serde_json::Value::as_bool).unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_fia_and_bad_versions() {
        assert!(parse_fia("[00:01.00]plain lrc").is_none());
        assert!(parse_fia("{\"format\":\"folia-lyricdata\",\"version\":2}").is_none());
        assert!(parse_fia("{\"format\":\"other\",\"version\":1}").is_none());
        assert!(looks_like_folia_document("{\"format\":\"folia-lyricdata\""));
        assert!(!looks_like_folia_document("[00:01.00]la"));
    }
}
