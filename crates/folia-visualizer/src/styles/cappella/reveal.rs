// Per-character reveal timing, ported from `cappellaReveal.ts` onto folia-lyrics' grapheme timeline.
// The rust `grapheme_timeline` already unifies the original's line-timeline path and its
// word-range fallback (graphemes before a word take its start, uncovered ones the last time).

use folia_core::Line;
use folia_lyrics::graphemes;

use super::{MIN_CHAR_FADE_MS, WIDTH_LOOKAHEAD_SECONDS};

/// `PreparedBubbleMetrics` minus the measured sizes (those belong to the layout layer):
/// the timing half, which is pure logic.
#[derive(Debug, Clone, PartialEq)]
pub struct BubbleMetricsPlan {
    /// Display characters of the line, as grapheme clusters.
    pub characters: Vec<String>,
    /// When each character starts appearing, monotonic non-decreasing.
    pub reveal_times: Vec<f64>,
    /// Fade-in duration of each character, in seconds.
    pub fade_durations: Vec<f64>,
    /// `reveal_times` shifted earlier by the width lookahead; drives the bubble's width.
    pub bubble_target_times: Vec<f64>,
    /// When the last character has finished fading in; the timestamp appears then.
    pub timestamp_ready_time: f64,
}

/// The original's per-line plan: characters, reveal times, fade durations, timestamp readiness.
pub fn reveal_plan(line: &Line) -> BubbleMetricsPlan {
    let ranges = graphemes(&line.text);
    let characters: Vec<String> = ranges.iter().map(|range| line.text[range.clone()].to_string()).collect();
    let timeline = folia_lyrics::grapheme_timeline(line);

    let reveal_times: Vec<f64> = timeline.iter().map(|timing| timing.start).collect();
    // The original's line-timeline path: always `max((end - start) * 1000, MIN_CHAR_FADE_MS)`.
    let fade_durations: Vec<f64> =
        timeline.iter().map(|timing| ((timing.end - timing.start) * 1000.0).max(MIN_CHAR_FADE_MS) / 1000.0).collect();
    let bubble_target_times = reveal_times.iter().map(|time| time - WIDTH_LOOKAHEAD_SECONDS).collect();

    let timestamp_ready_time = reveal_times
        .iter()
        .zip(&fade_durations)
        .fold(line.start, |latest, (time, fade)| if time.is_finite() { latest.max(time + fade) } else { latest });
    let timestamp_ready_time = if reveal_times.is_empty() { line.end } else { timestamp_ready_time };

    BubbleMetricsPlan { characters, reveal_times, fade_durations, bubble_target_times, timestamp_ready_time }
}

/// `getCharacterCountAtTime`: binary search over the monotonic reveal times.
pub fn character_count_at(reveal_times: &[f64], time: f64) -> usize {
    reveal_times.partition_point(|reveal| *reveal <= time)
}
