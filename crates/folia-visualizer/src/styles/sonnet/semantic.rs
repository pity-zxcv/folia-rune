// Original sonnet/sonnetSemantic.ts: cuts a line into semantic segments — word-like parts with
// their timing, trailing punctuation stuck onto the word before it. The Rust port segments with
// icu_segmenter rather than the original's icu-folia (jieba/BudouX) — a documented approximation
// shared with the other ported styles.
use folia_core::Line;
use folia_lyrics::{IndexedGrapheme, grapheme_timeline_indexed, graphemes, word_spans};

use super::types::SemanticSegment;

/// One segmenter's output piece in byte offsets, with the word-likeness flag.
struct Part {
    start_byte: usize,
    #[allow(dead_code)] // consumed by the karaoke slicing pass (not yet ported)
    end_byte: usize,
    is_word_like: bool,
}

fn parts(text: &str) -> Vec<Part> {
    let ranges = graphemes(text);
    // Grapheme index → byte offset lookup; one past the end appended for the final segment.
    let byte_at: Vec<usize> = ranges.iter().map(|range| range.start).chain(std::iter::once(text.len())).collect();
    word_spans(text)
        .into_iter()
        .map(|span| Part {
            start_byte: byte_at[span.start],
            end_byte: byte_at[span.end.min(span.start.max(byte_at.len() - 1))],
            is_word_like: !span.blank,
        })
        .collect()
}

fn timing_for_range(
    line: &Line,
    start_byte: usize,
    end_byte: usize,
    timeline: &[IndexedGrapheme],
    ranges: &[std::ops::Range<usize>],
) -> (Vec<IndexedGrapheme>, Vec<usize>, f64, f64) {
    let indices: Vec<usize> = ranges
        .iter()
        .enumerate()
        .filter(|(_, range)| range.end > start_byte && range.start < end_byte)
        .map(|(index, _)| index)
        .collect();
    let graphemes: Vec<IndexedGrapheme> = indices.iter().filter_map(|index| timeline.get(*index)).copied().collect();
    let mut word_indices: Vec<usize> = graphemes.iter().filter_map(|item| item.word_index).collect();
    word_indices.sort_unstable();
    word_indices.dedup();
    let start_time = graphemes.first().map_or(line.start, |item| item.timing.start);
    let end_time = graphemes.last().map_or(line.end, |item| item.timing.end);
    (graphemes, word_indices, start_time, end_time)
}

/// The line as semantic segments: word-like pieces carrying their grapheme timing, with trailing
/// punctuation stuck onto the preceding word (whitespace-only pieces stand alone).
pub fn build_semantic_segments(line: &Line) -> Vec<SemanticSegment> {
    if line.text.is_empty() {
        return Vec::new();
    }
    let timeline = grapheme_timeline_indexed(line);
    let ranges = graphemes(&line.text);
    let parts = parts(&line.text);
    let mut segments: Vec<SemanticSegment> = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let end_byte = parts.get(index + 1).map_or(line.text.len(), |next| next.start_byte);
        let start_byte = part.start_byte;
        let (graphemes, word_indices, start_time, end_time) =
            timing_for_range(line, start_byte, end_byte, &timeline, &ranges);
        segments.push(SemanticSegment {
            text: line.text[start_byte..end_byte].to_owned(),
            start_offset: start_byte,
            end_offset: end_byte,
            start_time,
            end_time,
            word_indices,
            graphemes,
            is_word_like: part.is_word_like,
        });
    }
    let mut sticky: Vec<SemanticSegment> = Vec::new();
    for segment in segments {
        let merge = sticky.last().is_some_and(|_| !segment.is_word_like && !segment.text.trim().is_empty());
        if merge {
            let previous = sticky.last_mut().expect("checked above");
            previous.text.push_str(&segment.text);
            previous.end_offset = segment.end_offset;
            previous.end_time = previous.end_time.max(segment.end_time);
            previous.graphemes.extend(segment.graphemes);
            for word in segment.word_indices {
                if !previous.word_indices.contains(&word) {
                    previous.word_indices.push(word);
                }
            }
        } else {
            sticky.push(segment);
        }
    }
    sticky
}
