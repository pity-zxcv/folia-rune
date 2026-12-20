//! The build-up: the DJ gesture that runs INTO a handover instead of merely arriving at one.
//! Ported verbatim from upstream automix/expansionGesture.ts — sample arrays in, sample arrays
//! out, no audio nodes and no clock.

use crate::automix::stem_gesture::curve_of;

/// Shortest build worth scheduling. Under this it is a dropout, not a gesture.
const MIN_SPAN_SEC: f64 = 0.35;
/// Fade at both ends of every repeat. Two milliseconds - inaudible, and no click at a wrap.
const EDGE_SEC: f64 = 0.002;
/// Rate the reverse tail accelerates to. A hand pulling a record back, not a rewind.
const SPINBACK_TOP_RATE: f64 = 2.6;
/// Share of the reverse tail spent falling to silence, so the drop lands in a hole.
const SPINBACK_DECAY: f64 = 0.35;
/// Shallowest division a build may use, as a fraction of a beat: a half beat.
const SHALLOWEST_DIVISION: f64 = 2.0;

struct Step {
    at: f64,
    beats: f64,
    levels: usize,
    top_rate: f64,
    spinback_beats: f64,
}

const STEPS: [Step; 4] = [
    Step { at: 0.25, beats: 2.0, levels: 1, top_rate: 1.02, spinback_beats: 0.0 },
    Step { at: 0.5, beats: 4.0, levels: 2, top_rate: 1.06, spinback_beats: 0.0 },
    Step { at: 0.75, beats: 8.0, levels: 3, top_rate: 1.12, spinback_beats: 0.5 },
    Step { at: 1.0, beats: 12.0, levels: 3, top_rate: 1.2, spinback_beats: 1.0 },
];

/// Stem indices the build takes over — drums always, other joining at 75%. Never bass, never
/// vocals. Indexes stem_voice's [vocals, drums, bass, other] ordering.
pub fn expansion_stems(intensity: f64) -> Vec<usize> {
    if intensity >= 0.75 { vec![1, 3] } else { vec![1] }
}

#[derive(Debug, Clone, Copy)]
pub struct ExpansionRepeat {
    /// Seconds from the start of the build where this repeat begins.
    pub at: f64,
    /// How long it sounds for.
    pub length: f64,
    /// Seconds into the WINDOW where the slice it loops starts.
    pub source_at: f64,
    /// How long that slice is. Read faster than it is long, it wraps.
    pub source_length: f64,
    /// Read rate. Above one is faster AND higher: real resampling, not a time-stretch.
    pub rate: f64,
}

#[derive(Debug, Clone)]
pub struct ExpansionPlan {
    /// One of the four steps. Never zero - the mode is a switch, so it always does the thing.
    pub intensity: f64,
    /// Seconds into the window where the build starts.
    pub from: f64,
    /// Seconds into the window where it ends. The drop is the handover's swap, not a new event.
    pub to: f64,
    pub stems: Vec<usize>,
    pub repeats: Vec<ExpansionRepeat>,
    /// Seconds of reverse tail at the end, inside [from, to). Zero below 75%.
    pub spinback_sec: f64,
    /// How the strength was chosen and what had to give to fit it.
    pub reason: String,
}

fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.min(high).max(low)
}

/// What share of the build level `level` of `levels` occupies. Halving: 4/7, 2/7, 1/7.
fn level_share(level: usize, levels: usize) -> f64 {
    (1.0 / 2f64.powi(level as i32)) / (2.0 - 1.0 / 2f64.powi(levels as i32 - 1))
}

fn nearest_step(intensity: f64) -> &'static Step {
    STEPS.iter().reduce(|best, candidate| {
        if (candidate.at - intensity).abs() < (best.at - intensity).abs() { candidate } else { best }
    }).unwrap_or(&STEPS[0])
}

/// How hard to go, from what the two tracks measure. Never zero: the measurement picks how hard,
/// the listener already answered whether.
pub fn choose_expansion_intensity(tail_db: Option<f64>, head_db: Option<f64>, starts_hot: Option<bool>) -> f64 {
    let measured = |value: Option<f64>| value.filter(|value| value.is_finite());
    let lift = match (measured(tail_db), measured(head_db)) {
        (Some(tail), Some(head)) => Some(head - tail),
        _ => None,
    };
    let mut score = 0.5;
    if starts_hot == Some(true) {
        score += 0.25;
    }
    if let Some(lift) = lift {
        if lift >= 3.0 {
            score += 0.25;
        } else if lift <= -3.0 {
            score -= 0.5;
        } else if lift <= -1.0 {
            score -= 0.25;
        }
    }
    nearest_step(clamp(score, 0.25, 1.0)).at
}

/// Lays the build out on the outgoing track's own grid, ending exactly at the swap. Null only
/// when there is genuinely no room in front of the swap, which the caller must LOG.
pub fn plan_expansion(
    intensity: f64,
    swap_at: f64,
    bar_sec: Option<f64>,
    window_sec: f64,
    beats_per_bar: f64,
) -> Option<ExpansionPlan> {
    let step = nearest_step(intensity);
    let bar = match bar_sec {
        Some(bar) if bar > 0.0 => bar,
        _ => window_sec / 4.0,
    };
    let beat = bar / beats_per_bar.max(1.0);

    let asked = step.beats * beat;
    let span = asked.min(swap_at);
    if !span.is_finite() || span < MIN_SPAN_SEC {
        return None;
    }

    let from = swap_at - span;
    let division_at = |level: usize| beat / (SHALLOWEST_DIVISION * 2f64.powi(level as i32));
    // Levels are dropped rather than squeezed when the span was cut: a level narrower than two of
    // its own repeats is a division that never audibly divides.
    let mut levels = step.levels;
    while levels > 1 && span * level_share(levels - 1, levels) < division_at(levels - 1) * 2.0 {
        levels -= 1;
    }

    let mut repeats = Vec::new();
    let mut level_start = 0.0;
    for level in 0..levels {
        let level_span = span * level_share(level, levels);
        let division = division_at(level);
        let count = ((level_span / division).round() as usize).max(1);
        let length = level_span / count as f64;
        // Where this level's slice is taken from, counted back from the swap so it lands on the
        // beat grid the swap itself sits on.
        let wanted = from + level_start;
        let snapped = swap_at - ((swap_at - wanted) / beat).round() * beat;
        let source_at = snapped.min(swap_at - length).max(0.0);
        for i in 0..count {
            repeats.push(ExpansionRepeat {
                at: level_start + i as f64 * length,
                length,
                source_at,
                source_length: length,
                rate: 1.0,
            });
        }
        level_start += level_span;
    }
    // Spread over the whole build rather than restarted per level, so the rise keeps climbing
    // through a level boundary.
    let last = repeats.len().saturating_sub(1).max(1);
    for (i, repeat) in repeats.iter_mut().enumerate() {
        repeat.rate = 1.0 + (step.top_rate - 1.0) * (i as f64 / last as f64);
    }

    // Never more than a third of the build: a spinback stays a flourish on the end of a gesture.
    let spinback_sec = (step.spinback_beats * beat).min(span / 3.0);
    let shortened = span < asked - 1e-6;
    let repeat_count = repeats.len();

    Some(ExpansionPlan {
        intensity: step.at,
        from,
        to: swap_at,
        stems: expansion_stems(step.at),
        repeats,
        spinback_sec,
        reason: format!(
            "{}% build, {:.2}s ({} level{}, {} repeats{}){}",
            (step.at * 100.0).round() as i64,
            span,
            levels,
            if levels == 1 { "" } else { "s" },
            repeat_count,
            if spinback_sec > 0.0 { format!(", {spinback_sec:.2}s spinback") } else { String::new() },
            if shortened { format!(", shortened from {asked:.2}s to clear the swap") } else { String::new() },
        ),
    })
}

/// Renders the build to samples, reading the outgoing stem it is replacing. The result has the
/// same channel count and covers exactly [plan.from, plan.to). Reads wrap inside their slice
/// rather than running off the end.
pub fn render_expansion(channels: &[&[f32]], plan: &ExpansionPlan, sample_rate: u32) -> Vec<Vec<f32>> {
    let rate = f64::from(sample_rate);
    let total = ((plan.to - plan.from) * rate).round().max(1.0) as usize;
    let mut out: Vec<Vec<f32>> = channels.iter().map(|_| vec![0.0; total]).collect();
    let edge = (EDGE_SEC * rate).round().max(1.0) as usize;
    let spin_from = if plan.spinback_sec > 0.0 {
        total.saturating_sub((plan.spinback_sec * rate).round() as usize)
    } else {
        total
    };

    for repeat in &plan.repeats {
        let start = (repeat.at * rate).round() as usize;
        // A repeat the spinback has already claimed is not rendered underneath it.
        let stop = total.min(spin_from).min(start + (repeat.length * rate).round() as usize);
        if stop <= start {
            continue;
        }
        let slice_at = (repeat.source_at * rate).round() as usize;
        let slice_length = ((repeat.source_length * rate).round() as usize).max(1);
        let run = stop - start;
        let fade = edge.min(run / 2).max(1);
        for (channel, source) in channels.iter().enumerate() {
            let target = &mut out[channel];
            for i in 0..run {
                let phase = (i as f64 * repeat.rate) % slice_length as f64;
                let read = slice_at as i64 + phase.floor() as i64;
                let sample = if read >= 0 && (read as usize) < source.len() { f64::from(source[read as usize]) } else { 0.0 };
                // Faded around the WRAP, not merely at the two ends of the slot.
                let to_wrap = phase.min(slice_length as f64 - phase) / repeat.rate;
                let shape = (to_wrap / fade as f64).min(1.0).min((run - 1 - i) as f64 / fade as f64).min(1.0);
                target[start + i] = (sample * shape.max(0.0)) as f32;
            }
        }
    }

    if spin_from < total {
        let run = total - spin_from;
        // Starts where the record was and is dragged backwards at a growing rate: the shape of a
        // hand on a platter.
        let origin = (plan.to * rate).round() as i64;
        let decay = ((run as f64 * SPINBACK_DECAY).round() as usize).max(1);
        for (channel, source) in channels.iter().enumerate() {
            let target = &mut out[channel];
            let mut read = origin as f64;
            for i in 0..run {
                read -= 1.0 + (SPINBACK_TOP_RATE - 1.0) * (i as f64 / run as f64);
                let at = read.floor() as i64;
                let sample = if at >= 0 && (at as usize) < source.len() { f64::from(source[at as usize]) } else { 0.0 };
                // `run - 1 - i`, so the last sample is exactly zero.
                let left = run - 1 - i;
                target[spin_from + i] = (sample * if left < decay { left as f64 / decay as f64 } else { 1.0 }) as f32;
            }
        }
    }
    out
}

/// What the outgoing stems this build has taken over get multiplied by across the window: zero
/// for the length of the build and one everywhere else, because the rendered buffer is playing
/// that material instead.
pub fn expansion_mask(window_sec: f64, plan: &ExpansionPlan) -> Vec<f32> {
    curve_of(window_sec, |at| if at >= plan.from && at < plan.to { 0.0 } else { 1.0 })
}
