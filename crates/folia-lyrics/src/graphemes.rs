// Grapheme-level lyric data: grapheme ranges, per-grapheme timing and word spans counted in graphemes.

use std::ops::Range;

use folia_core::{Line, Word};
use icu_segmenter::GraphemeClusterSegmenter;

use crate::layout::segmenter;

/// Byte ranges of the user-perceived characters of `text` (`splitLyricGraphemes`).
pub fn graphemes(text: &str) -> Vec<Range<usize>> {
    let boundaries: Vec<usize> = GraphemeClusterSegmenter::new().segment_str(text).collect();
    boundaries.windows(2).map(|pair| pair[0]..pair[1]).filter(|range| !range.is_empty()).collect()
}

/// When one grapheme is sung, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphemeTiming {
    pub start: f64,
    pub end: f64,
}

/// Per-grapheme timing of `line.text` (`buildLineGraphemeTimeline`): each timed word is found in the line and split
/// evenly over its graphemes; graphemes before a word take its start, ones no word covers take the last time reached.
pub fn grapheme_timeline(line: &Line) -> Vec<GraphemeTiming> {
    let ranges = graphemes(&line.text);
    if ranges.is_empty() {
        return Vec::new();
    }
    if line.words.is_empty() {
        return even(ranges.len(), line.start, line.end);
    }
    let texts: Vec<&str> = ranges.iter().map(|range| &line.text[range.clone()]).collect();
    let mut timeline: Vec<Option<GraphemeTiming>> = vec![None; texts.len()];
    let mut cursor = 0;
    let mut last = line.start;
    for word in &line.words {
        let word_ranges = graphemes(&word.text);
        if word_ranges.is_empty() {
            continue;
        }
        let pieces: Vec<&str> = word_ranges.iter().map(|range| &word.text[range.clone()]).collect();
        let start = find(&texts, &pieces, cursor).unwrap_or(cursor);
        let end = (start + pieces.len()).min(texts.len());
        for slot in timeline.iter_mut().take(start).skip(cursor) {
            *slot = Some(GraphemeTiming { start: word.start, end: word.start });
        }
        let timings = word_grapheme_timings(word);
        for offset in 0..end.saturating_sub(start) {
            let timing = timings.get(offset).copied().unwrap_or(GraphemeTiming { start: word.start, end: word.end });
            timeline[start + offset] = Some(timing);
            last = last.max(timing.end);
        }
        cursor = cursor.max(end);
    }
    timeline.into_iter().map(|timing| timing.unwrap_or(GraphemeTiming { start: last, end: last })).collect()
}

/// Per-grapheme timing inside one timed word (`buildWordGraphemeTimings`): TTML syllable subspans when present,
/// otherwise an even division of the whole word.
pub fn word_grapheme_timings(word: &Word) -> Vec<GraphemeTiming> {
    if let Some(syllables) = word.syllables.as_ref().filter(|syllables| !syllables.is_empty()) {
        return syllables
            .iter()
            .flat_map(|syllable| even(graphemes(&syllable.text).len(), syllable.start, syllable.end))
            .collect();
    }
    even(graphemes(&word.text).len(), word.start, word.end)
}

fn even(count: usize, start: f64, end: f64) -> Vec<GraphemeTiming> {
    let unit = (end - start).max(0.0) / count as f64;
    (0..count)
        .map(|index| GraphemeTiming {
            start: start + unit * index as f64,
            end: if index + 1 == count { end } else { start + unit * (index + 1) as f64 },
        })
        .collect()
}

fn find(source: &[&str], target: &[&str], from: usize) -> Option<usize> {
    if target.len() > source.len() {
        return None;
    }
    (from..=source.len() - target.len()).find(|&index| source[index..index + target.len()] == *target)
}

/// One segmenter word of a line, as a grapheme range. `blank` is whitespace, punctuation or symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordSpan {
    pub start: usize,
    pub end: usize,
    pub blank: bool,
}

/// The line cut into words counted in graphemes (`segmentWords` over `Intl.Segmenter`'s word granularity).
pub fn word_spans(text: &str) -> Vec<WordSpan> {
    let mut spans = Vec::new();
    let mut previous = 0;
    let mut cursor = 0;
    for (boundary, kind) in segmenter().segment_str(text).iter_with_word_type() {
        let segment = &text[previous..boundary];
        previous = boundary;
        let length = graphemes(segment).len();
        if length == 0 {
            continue;
        }
        spans.push(WordSpan { start: cursor, end: cursor + length, blank: !kind.is_word_like() });
        cursor += length;
    }
    spans
}

fn valid_segmentation(text: &str, boundaries: &[String]) -> bool {
    !boundaries.is_empty() && boundaries.iter().all(|segment| !segment.is_empty()) && boundaries.concat() == text
}

fn split_edge_whitespace(boundaries: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for boundary in boundaries {
        let lead_len = boundary.len() - boundary.trim_start().len();
        let trail_start = boundary.trim_end().len();
        let core = &boundary[lead_len..trail_start.max(lead_len)];
        if core.is_empty() {
            out.push(boundary.clone());
        } else {
            if lead_len > 0 {
                out.push(boundary[..lead_len].to_owned());
            }
            out.push(core.to_owned());
            if trail_start < boundary.len() {
                out.push(boundary[trail_start..].to_owned());
            }
        }
    }
    out
}

fn spans_from_boundaries(boundaries: &[String]) -> Vec<WordSpan> {
    let mut spans = Vec::new();
    let mut cursor = 0;
    for segment in boundaries {
        let length = graphemes(segment).len();
        if length == 0 {
            continue;
        }
        // The original marks a segment blank only when every character is whitespace, punctuation or a symbol;
        // letters and numbers are the useful word-like test in practice.
        let blank = !segment.chars().any(char::is_alphanumeric);
        spans.push(WordSpan { start: cursor, end: cursor + length, blank });
        cursor += length;
    }
    spans
}

/// The saved or automatic segmentation override for a line, in the original priority order.
pub fn preferred_word_spans(line: &Line) -> Option<Vec<WordSpan>> {
    if let Some(boundaries) = line.word_segments.as_ref().filter(|segments| valid_segmentation(&line.text, segments)) {
        return Some(spans_from_boundaries(&split_edge_whitespace(boundaries)));
    }
    if let Some(boundaries) =
        line.auto_word_segments.as_ref().filter(|segments| valid_segmentation(&line.text, segments))
    {
        return Some(spans_from_boundaries(boundaries));
    }
    None
}

/// Word spans for a lyric line (`segmentLyricWords`): valid user-saved boundaries first, then the baked automatic
/// boundaries, then the ICU word segmenter fallback used by `word_spans`.
pub fn lyric_word_spans(line: &Line) -> Vec<WordSpan> {
    preferred_word_spans(line).unwrap_or_else(|| word_spans(&line.text))
}

/// One grapheme with its timing and the index of the `line.words` word it belongs to, if any.
/// The word index feeds word-level colouring and grouping in the PV directors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndexedGrapheme {
    pub timing: GraphemeTiming,
    pub word_index: Option<usize>,
}

/// `grapheme_timeline` with the source word index attached to each grapheme: graphemes a word
/// covers belong to it; uncovered graphemes — the zero-length gap slots before a word AND the
/// trailing ones — belong to none, exactly as Electron assigns no wordIndex to either.
pub fn grapheme_timeline_indexed(line: &Line) -> Vec<IndexedGrapheme> {
    let ranges = graphemes(&line.text);
    if ranges.is_empty() {
        return Vec::new();
    }
    if line.words.is_empty() {
        return even(ranges.len(), line.start, line.end)
            .into_iter()
            .map(|timing| IndexedGrapheme { timing, word_index: None })
            .collect();
    }
    let texts: Vec<&str> = ranges.iter().map(|range| &line.text[range.clone()]).collect();
    let mut timeline: Vec<Option<IndexedGrapheme>> = vec![None; texts.len()];
    let mut cursor = 0;
    let mut last = line.start;
    for (word_index, word) in line.words.iter().enumerate() {
        let word_ranges = graphemes(&word.text);
        if word_ranges.is_empty() {
            continue;
        }
        let pieces: Vec<&str> = word_ranges.iter().map(|range| &word.text[range.clone()]).collect();
        let start = find(&texts, &pieces, cursor).unwrap_or(cursor);
        let end = (start + pieces.len()).min(texts.len());
        for slot in timeline.iter_mut().take(start).skip(cursor) {
            // Electron audit (buildLineGraphemeTimeline): the gap fill is a
            // fresh `{char, startTime, endTime}` literal — NO wordIndex is
            // assigned, so whitespace/punctuation before a word does NOT
            // belong to it for word colouring. (The port previously assigned
            // Some(word_index) here — a divergence, fixed against Electron.)
            *slot = Some(IndexedGrapheme {
                timing: GraphemeTiming { start: word.start, end: word.start },
                word_index: None,
            });
        }
        let timings = word_grapheme_timings(word);
        for offset in 0..end.saturating_sub(start) {
            let timing = timings.get(offset).copied().unwrap_or(GraphemeTiming { start: word.start, end: word.end });
            timeline[start + offset] = Some(IndexedGrapheme { timing, word_index: Some(word_index) });
            last = last.max(timing.end);
        }
        cursor = cursor.max(end);
    }
    timeline
        .into_iter()
        .map(|timing| {
            timing.unwrap_or(IndexedGrapheme { timing: GraphemeTiming { start: last, end: last }, word_index: None })
        })
        .collect()
}
