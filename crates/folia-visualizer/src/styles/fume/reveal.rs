//! `fumeReveal.ts`: word ranges over the grapheme stream and how many glyphs are printed.
//!
//! The original derives per-word timings with `buildWordGraphemeTimings` (even division, or
//! per-syllable when the payload carries them). Rust's `grapheme_timeline` already flattens the
//! same even division across the whole line, so a range's timings are the line timeline sliced
//! at the range offsets — identical values wherever the original had syllables or not.

use folia_core::Line;
use folia_lyrics::{GraphemeTiming, RenderHints, grapheme_timeline, word_grapheme_timings};

use super::math::clamp;

/// `WordRange`: a word's span in the line's grapheme stream, with whitespace absorbed forward.
#[derive(Debug, Clone)]
pub struct WordRange {
    pub word_index: usize,
    pub start: usize,
    pub end: usize,
    #[allow(dead_code)]
    pub timings: Vec<GraphemeTiming>,
}

fn grapheme_count(text: &str) -> usize {
    folia_lyrics::graphemes(text).len()
}

/// `buildWordRangesFromWords`: whitespace immediately after a word joins that word's range so
/// the visual stream stays contiguous when TTML payloads omit inter-word spaces.
pub fn build_word_ranges(line: &Line) -> Vec<WordRange> {
    let graphemes = folia_lyrics::graphemes(&line.text);
    if line.words.is_empty() || graphemes.is_empty() {
        return Vec::new();
    }
    let timeline = grapheme_timeline(line);
    // Text of the grapheme stream, to detect whitespace at offsets.
    let stream: Vec<&str> = graphemes.iter().map(|range| &line.text[range.start..range.end]).collect();

    let ranged: Vec<(usize, &folia_core::Word)> =
        line.words.iter().enumerate().filter(|(_, word)| grapheme_count(&word.text) > 0).collect();
    if ranged.is_empty() {
        return Vec::new();
    }

    let mut ranges = Vec::with_capacity(ranged.len());
    let mut cursor = 0usize;
    for (word_index, word) in ranged {
        let count = grapheme_count(&word.text);
        let start = cursor.min(stream.len());
        let mut end = (start + count).clamp(start, stream.len());
        while end < stream.len() && stream[end].chars().all(char::is_whitespace) {
            end += 1;
        }
        let timings = timeline[start.min(timeline.len())..end.min(timeline.len())].to_vec();
        ranges.push(WordRange { word_index, start, end, timings });
        cursor = end;
    }
    ranges
}

/// `resolveWordRevealProgress`.
fn word_reveal_progress(line: &Line, range: &WordRange, time: f64) -> f64 {
    let word = &line.words[range.word_index];
    if word.end <= word.start {
        return if time >= word.end { 1.0 } else { 0.0 };
    }
    let duration = (word.end - word.start).max(0.08);
    clamp((time - word.start) / duration, 0.0, 1.0)
}

/// `resolvePrintedGlyphsInRange`: timed when the word carries real timing, proportional otherwise.
fn printed_in_range(line: &Line, range: &WordRange, time: f64) -> usize {
    let word = &line.words[range.word_index];
    let length = range.end.saturating_sub(range.start);
    if length == 0 || time < word.start {
        return 0;
    }
    if word.syllables.as_ref().is_some_and(|syllables| !syllables.is_empty()) {
        if time >= word.end {
            return length;
        }
        let timings = word_grapheme_timings(word);
        let timed = timings.len().min(length);
        let mut printed = 0;
        for index in 0..timed {
            if time >= timings[index].start {
                printed = index + 1;
            }
        }
        return printed.clamp(0, length);
    }
    // Estimated/LRC words must use the proportional branch; only TTML syllables are timed subspans.
    let progress = word_reveal_progress(line, range, time);
    if progress >= 1.0 {
        return length;
    }
    let floor = if progress > 0.0 { 1 } else { 0 };
    ((progress * length as f64 + 0.2).floor() as usize).clamp(floor, length)
}

/// `resolveLinePassCutoffTime`: the render end, clamped by the next line's start.
pub fn line_pass_cutoff(line: &Line, next_start: Option<f64>) -> f64 {
    let render_end = RenderHints::of(line).render_end;
    match next_start {
        Some(next) if next.is_finite() => render_end.min(next),
        _ => render_end,
    }
}

/// `resolveVisualProgressWithCutoff`.
pub fn visual_progress_with_cutoff(started: f64, duration: f64, time: f64, cutoff: f64) -> f64 {
    let nominal_end = started + duration.max(0.001);
    let effective_end = (started + 0.001).max(nominal_end.min(cutoff));
    clamp((time - started) / (effective_end - started).max(0.001), 0.0, 1.0)
}

/// `resolvePrintedGraphemeCount`: whole-line integer printed count.
pub fn printed_grapheme_count(line: &Line, ranges: &[WordRange], grapheme_total: usize, time: f64) -> usize {
    if grapheme_total == 0 || time < line.start {
        return 0;
    }
    if time >= line.end {
        return grapheme_total;
    }
    if ranges.is_empty() {
        let duration = (line.end - line.start).max(0.12);
        let progress = clamp((time - line.start) / duration, 0.0, 1.0);
        return ((progress * grapheme_total as f64 + if progress > 0.0 { 1.0 } else { 0.0 }).floor() as usize)
            .min(grapheme_total);
    }
    let mut printed = 0;
    for range in ranges {
        let partial = printed_in_range(line, range, time);
        printed = range.start + partial;
        if partial < range.end - range.start {
            return printed.min(grapheme_total);
        }
    }
    printed.min(grapheme_total)
}

/// `resolvePrintedGraphemeProgress`: the fractional variant used for width/glow interpolation.
pub fn printed_grapheme_progress(line: &Line, ranges: &[WordRange], grapheme_total: usize, time: f64) -> f64 {
    if grapheme_total == 0 || time < line.start {
        return 0.0;
    }
    if time >= line.end {
        return grapheme_total as f64;
    }
    if ranges.is_empty() {
        let duration = (line.end - line.start).max(0.12);
        let progress = clamp((time - line.start) / duration, 0.0, 1.0);
        return (progress * grapheme_total as f64).min(grapheme_total as f64);
    }
    let mut printed: f64 = 0.0;
    for range in ranges {
        let word = &line.words[range.word_index];
        if time < word.start {
            return printed.min(grapheme_total as f64);
        }
        let progress = word_reveal_progress(line, range, time);
        let length = range.end.saturating_sub(range.start) as f64;
        printed = range.start as f64 + progress * length;
        if progress < 1.0 {
            return printed.min(grapheme_total as f64);
        }
    }
    printed.min(grapheme_total as f64)
}
