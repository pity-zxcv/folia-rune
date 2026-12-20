//! The one curve a song hand-off is drawn on — ported verbatim from upstream
//! automix/handoffProgress.ts. Consumers see the MAPPED progress, never the
//! raw time fraction: the mapping keeps 50% on the audio crossover and runs
//! the visual handoff on a smoothstep so both window chrome and visualizer
//! agree.

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// How far `value` has come from `start` towards 1, 0..1.
pub fn progress_since(value: f64, start: f64) -> f64 {
    if start >= 1.0 { 1.0 } else { clamp01((value - start) / (1.0 - start)) }
}

/// Maps cue time through a peaked-speed curve while keeping 50% on the audio crossover.
pub fn map_track_handoff_progress(time_progress: f64, crossover: f64) -> f64 {
    let safe_progress = clamp01(time_progress);
    let safe_crossover = clamp01(crossover);
    let aligned = if safe_crossover <= 0.0 || safe_crossover >= 1.0 {
        safe_progress
    } else if safe_progress <= safe_crossover {
        0.5 * safe_progress / safe_crossover
    } else {
        0.5 + 0.5 * (safe_progress - safe_crossover) / (1.0 - safe_crossover)
    };
    aligned * aligned * (3.0 - 2.0 * aligned)
}
