// Port of machi/scenes/konbini/konbiniDoor.ts — when the automatic door opens, as a pure
// function of song time: paragraph starts open it like someone walking in, and long
// instrumental gaps open it on the song's own rhythm. Follows song time, so seeks line up.

use folia_core::Line;
use folia_lyrics::RenderHints;
use folia_lyrics::{ParagraphParams, draft_paragraphs, gap_threshold, structure_lines};

/// The door's open/hold/close phases and how far ahead of a paragraph start it opens (seconds).
pub const DOOR_OPEN: f64 = 0.75;
pub const DOOR_HOLD: f64 = 2.6;
pub const DOOR_CLOSE: f64 = 1.0;
pub const DOOR_LEAD: f64 = 0.7;
pub const DOOR_CYCLE: f64 = DOOR_OPEN + DOOR_HOLD + DOOR_CLOSE;

/// Door opening times in song seconds: every paragraph start but the first opens a touch
/// early, like someone entering; long gaps between lines (intros, interludes, outros) get a
/// few extra openings on the song's rhythm.
pub fn build_door_events(lines: &[Line], door_interval: f64, door_phase: f64) -> Vec<f64> {
    let sung: Vec<&Line> = lines.iter().filter(|line| !line.is_interlude() && !line.text.trim().is_empty()).collect();
    if sung.is_empty() {
        return Vec::new();
    }
    let owned: Vec<Line> = sung.iter().map(|l| (*l).clone()).collect();
    let structure = structure_lines(&owned);
    let threshold = gap_threshold(&owned, &ParagraphParams::DEFAULT);
    let drafts = draft_paragraphs(&structure, threshold, &ParagraphParams::DEFAULT);
    let mut events: Vec<f64> = Vec::new();
    for (index, draft) in drafts.iter().enumerate() {
        if index == 0 {
            continue;
        }
        let start = draft.lines[0].line.start;
        events.push((start - DOOR_LEAD).max(0.0));
    }
    // Long gaps: intro before the first line, between lines, the outro.
    let mut gaps: Vec<(f64, f64)> = vec![(0.0, sung[0].start)];
    for i in 1..sung.len() {
        gaps.push((RenderHints::of(sung[i - 1]).render_end, sung[i].start));
    }
    for (from, to) in gaps {
        if to - from < door_interval * 0.6 {
            continue;
        }
        let mut t = from + door_interval * (0.35 + door_phase * 0.4);
        while t < to - DOOR_CYCLE {
            events.push(t);
            t += door_interval;
        }
    }
    events.sort_by(f64::total_cmp);
    events.dedup_by(|next, previous| if *next - *previous < DOOR_CYCLE { true } else { false });
    // dedup_by keeps the first of a close run, matching the original's filter.
    let mut filtered: Vec<f64> = Vec::new();
    for time in events {
        if filtered.last().map(|previous| time - previous >= DOOR_CYCLE).unwrap_or(true) {
            filtered.push(time);
        }
    }
    filtered
}

fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f64) -> f64 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// How open the door is (0 closed, 1 fully open). Songs with lyrics follow the event table;
/// instrumental songs open periodically on the seed's rhythm.
pub fn resolve_door_openness(
    events: &[f64],
    time: f64,
    door_interval: f64,
    door_phase: f64,
    instrumental: bool,
) -> f64 {
    let since = if instrumental || events.is_empty() {
        let phase = time / door_interval + door_phase;
        (phase - phase.floor()) * door_interval
    } else {
        let mut found = f64::INFINITY;
        for event in events.iter().rev() {
            if *event <= time {
                found = time - *event;
                break;
            }
        }
        found
    };
    if since < 0.0 || since >= DOOR_CYCLE {
        return 0.0;
    }
    if since < DOOR_OPEN {
        return ease_out_cubic(since / DOOR_OPEN);
    }
    if since < DOOR_OPEN + DOOR_HOLD {
        return 1.0;
    }
    1.0 - ease_in_out_cubic((since - DOOR_OPEN - DOOR_HOLD) / DOOR_CLOSE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(spec: &[(f64, f64)]) -> Vec<Line> {
        spec.iter()
            .enumerate()
            .map(|(i, (start, end))| Line { text: format!("line{i}"), start: *start, end: *end, ..Default::default() })
            .collect()
    }

    #[test]
    fn paragraph_starts_open_the_door() {
        // Two clusters of lines with a long gap between them.
        let song = lines(&[(5.0, 7.0), (8.0, 10.0), (11.0, 13.0), (30.0, 32.0), (33.0, 35.0)]);
        let events = build_door_events(&song, 30.0, 0.5);
        assert!(!events.is_empty(), "openings exist");
        // Events cluster near the second paragraph's start (~30s minus lead).
        assert!(events.iter().any(|t| (*t - 29.3).abs() < 2.0), "someone walks in near the new paragraph: {events:?}");
        // Never before the song's first line minus a moment.
        assert!(events.iter().all(|t| *t >= 0.0));
    }

    #[test]
    fn long_gaps_get_rhythmic_openings() {
        // One line at 20s: the intro gap hosts openings on the seed's rhythm — the first at
        // interval × (0.35 + phase × 0.4), the next would collide with the line itself.
        let song = lines(&[(20.0, 24.0)]);
        let events = build_door_events(&song, 12.0, 0.5);
        assert!(!events.is_empty(), "the quiet intro sees the door: {events:?}");
        assert!((events[0] - 6.6).abs() < 0.01, "rhythmic phase: {}", events[0]);
        // A sparse two-line song opens in the inter-line gap too.
        let sparse = lines(&[(4.0, 6.0), (40.0, 44.0)]);
        let more = build_door_events(&sparse, 12.0, 0.5);
        assert!(more.len() >= 2, "the inter-line gap opens too: {more:?}");
    }

    #[test]
    fn events_never_overlap_a_cycle() {
        let song = lines(&[(5.0, 7.0), (30.0, 32.0), (55.0, 57.0)]);
        let events = build_door_events(&song, 8.0, 0.3);
        for pair in events.windows(2) {
            assert!(pair[1] - pair[0] >= DOOR_CYCLE - 1e-9, "openings never overlap");
        }
    }

    #[test]
    fn openness_sweeps_the_cycle() {
        let events = vec![10.0];
        assert_eq!(resolve_door_openness(&events, 9.0, 30.0, 0.5, false), 0.0, "closed before");
        let mid_open = resolve_door_openness(&events, 10.0 + DOOR_OPEN / 2.0, 30.0, 0.5, false);
        assert!(mid_open > 0.3 && mid_open < 1.0, "opening: {mid_open}");
        assert_eq!(resolve_door_openness(&events, 10.0 + DOOR_OPEN + 1.0, 30.0, 0.5, false), 1.0, "held open");
        let closing = resolve_door_openness(&events, 10.0 + DOOR_OPEN + DOOR_HOLD + DOOR_CLOSE / 2.0, 30.0, 0.5, false);
        assert!(closing < 1.0 && closing > 0.0, "closing");
        assert_eq!(resolve_door_openness(&events, 10.0 + DOOR_CYCLE + 0.1, 30.0, 0.5, false), 0.0, "closed after");
    }

    #[test]
    fn instrumental_songs_open_periodically() {
        // Instrumental: openness is a periodic function with the door interval.
        let a = resolve_door_openness(&[], 5.0, 10.0, 0.0, true);
        let b = resolve_door_openness(&[], 15.0, 10.0, 0.0, true);
        assert!((a - b).abs() < 1e-9, "periodic in the interval");
    }

    #[test]
    fn openness_is_seek_stable() {
        let events = vec![10.0];
        // The openness at a time depends only on that time.
        assert_eq!(
            resolve_door_openness(&events, 11.0, 30.0, 0.5, false),
            resolve_door_openness(&events, 11.0, 30.0, 0.5, false)
        );
    }
}
