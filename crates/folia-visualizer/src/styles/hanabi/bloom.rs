// Original hanabi/hanabiScreenBloom.ts: full-screen bloom as pure data. The runtime hangs one
// bloom over the whole scene layer (all paragraph scenes, excluding the night-sky base and the
// credits card) with strength = base bloom (tuning.bloom, constant across the song) + chorus
// bloom (tuning.chorusBloom) x chorus weight. The weight comes from the lyric lines' chorus
// flags, adjacent chorus lines merged into spans, ramping up before and settling after, so
// the bloom stays lit across the chorus instead of flickering between lines.

use folia_core::Line;
use folia_lyrics::RenderHints;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChorusSpan {
    pub start_time: f64,
    pub end_time: f64,
}

/// Gaps between two chorus spans shorter than this merge into one span.
const CHORUS_MERGE_GAP: f64 = 1.5;
/// How long before the chorus the bloom starts lighting and how long after its start it
/// peaks; how long before the end it starts settling and how long after it finishes.
const RAMP_IN_BEFORE: f64 = 0.5;
const RAMP_IN_AFTER: f64 = 0.3;
const RAMP_OUT_BEFORE: f64 = 0.2;
const RAMP_OUT_AFTER: f64 = 0.9;

/// Chorus lines to chorus spans: a line spans its start to the next line's start (the last
/// one to its visual end), adjacent ones merged.
pub fn chorus_spans(lines: &[Line]) -> Vec<ChorusSpan> {
    let mut spans: Vec<ChorusSpan> = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.is_chorus {
            continue;
        }
        let end_time = match lines.get(index + 1) {
            Some(next) => line.start.max(next.start),
            None => RenderHints::of(line).render_end,
        };
        if let Some(last) = spans.last_mut() {
            if line.start - last.end_time < CHORUS_MERGE_GAP {
                last.end_time = last.end_time.max(end_time);
                continue;
            }
        }
        spans.push(ChorusSpan { start_time: line.start, end_time });
    }
    spans
}

fn smooth(value: f64) -> f64 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The chorus weight 0..1 at time (spans sorted by time).
pub fn chorus_weight(spans: &[ChorusSpan], time: f64) -> f64 {
    let mut weight = 0.0f64;
    for span in spans {
        if time < span.start_time - RAMP_IN_BEFORE {
            break;
        }
        if time > span.end_time + RAMP_OUT_AFTER {
            continue;
        }
        let ramp_in = smooth((time - (span.start_time - RAMP_IN_BEFORE)) / (RAMP_IN_BEFORE + RAMP_IN_AFTER));
        let ramp_out = 1.0 - smooth((time - (span.end_time - RAMP_OUT_BEFORE)) / (RAMP_OUT_BEFORE + RAMP_OUT_AFTER));
        weight = weight.max(ramp_in.min(ramp_out));
    }
    weight
}

/// Bloom strength when base bloom 1 and chorus bloom 1 stack.
pub const SCREEN_BLOOM_BASE: f64 = 0.45;
pub const SCREEN_BLOOM_CHORUS: f64 = 0.9;

/// This frame's full-screen bloom strength; at 0 the runtime removes the filter entirely —
// even an unused filter costs a full-screen offscreen render.
pub fn screen_bloom_strength(bloom: f64, chorus_bloom: f64, weight: f64) -> f64 {
    bloom.max(0.0) * SCREEN_BLOOM_BASE + chorus_bloom.max(0.0) * SCREEN_BLOOM_CHORUS * weight
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::Word;

    fn line(text: &str, start: f64, end: f64, chorus: bool) -> Line {
        Line {
            words: vec![Word { text: text.to_owned(), start, end, syllables: None }],
            start,
            end,
            text: text.to_owned(),
            is_chorus: chorus,
            ..Default::default()
        }
    }

    #[test]
    fn adjacent_chorus_lines_merge() {
        let lines = vec![
            line("verse", 0.0, 3.0, false),
            line("chorus one", 4.0, 7.0, true),
            line("chorus two", 8.0, 11.0, true),
            line("verse again", 20.0, 23.0, false),
        ];
        let spans = chorus_spans(&lines);
        assert_eq!(spans.len(), 1, "one merged span");
        assert!((spans[0].start_time - 4.0).abs() < 1e-9);
        assert!((spans[0].end_time - 20.0).abs() < 1e-9, "to the next line's start");
    }

    #[test]
    fn weight_rises_and_settles_smoothly() {
        let spans = vec![ChorusSpan { start_time: 4.0, end_time: 10.0 }];
        assert_eq!(chorus_weight(&spans, 0.0), 0.0);
        assert!((chorus_weight(&spans, 5.0) - 1.0).abs() < 1e-9, "lit inside");
        assert!(chorus_weight(&spans, 3.8) > 0.0, "ramping in");
        assert!(chorus_weight(&spans, 10.5) < 1.0 && chorus_weight(&spans, 10.5) > 0.0, "settling out");
        assert_eq!(chorus_weight(&spans, 12.0), 0.0);
    }
}
