//! `ponderKeyframes.ts`: tick positions on the progress rail and where ←/→ jumps land.
//! The dead zone is the reason these exist: after jumping onto a keyframe, pressing the key again
//! must keep moving — "now equals that frame" must not stick.

use crate::types::PonderTimelinePlan;

const SEEK_TOLERANCE_MS: f64 = 250.0;

/// Each tick's proportional position on the rail, 0..1.
pub fn keyframe_ticks(plan: &PonderTimelinePlan) -> Vec<f64> {
    if plan.total_ms <= 0.0 {
        return Vec::new();
    }
    plan.keyframes.iter().map(|keyframe| keyframe.at_ms / plan.total_ms).collect()
}

/// Which keyframe interval `now` falls in; -1 before the first.
pub fn keyframe_index_at(plan: &PonderTimelinePlan, now_ms: f64) -> i64 {
    let mut index = -1i64;
    for (i, keyframe) in plan.keyframes.iter().enumerate() {
        if keyframe.at_ms <= now_ms + 1.0 {
            index = i as i64;
        }
    }
    index
}

/// The next keyframe's time; past the last it wraps to the start.
pub fn next_keyframe_at(plan: &PonderTimelinePlan, now_ms: f64) -> f64 {
    plan.keyframes
        .iter()
        .find(|keyframe| keyframe.at_ms > now_ms + SEEK_TOLERANCE_MS)
        .map_or(0.0, |keyframe| keyframe.at_ms)
}

/// The previous keyframe's time; before the first it returns to the start.
pub fn prev_keyframe_at(plan: &PonderTimelinePlan, now_ms: f64) -> f64 {
    plan.keyframes
        .iter()
        .filter(|keyframe| keyframe.at_ms < now_ms - SEEK_TOLERANCE_MS)
        .last()
        .map_or(0.0, |keyframe| keyframe.at_ms)
}

/// Where the timeline holds after jumping to `at_ms`.
///
/// An action-kind keyframe lands on the action's start: halting right there shows the before-state —
/// the previous caption gone, the new one not yet out — a blank frame. So the beat plays out first
/// (action and result layer finish, the caption fades in), then holds; the ceiling is the next
/// action's start, never past it. A pause keyframe is usually where the beat has finished, so it
/// holds in place — but a parallel result layer can outlast the sequential step before it, so one
/// still in flight at the landing is waited out too.
///
/// `caption_settle_ms` is how long a caption takes from opening to settled (fade-in, focus frame
/// arrived); the caller owns it because the duration is the presentation layer's.
pub fn keyframe_settle_at(plan: &PonderTimelinePlan, at_ms: f64, caption_settle_ms: f64) -> f64 {
    let starts_action = |keyframe_at_ms: f64| {
        plan.entries.iter().any(|entry| entry.at_ms == keyframe_at_ms && !entry.step.is_pause())
    };
    let limit_ms = plan
        .keyframes
        .iter()
        .find(|keyframe| keyframe.at_ms > at_ms && starts_action(keyframe.at_ms))
        .map_or(plan.total_ms, |keyframe| keyframe.at_ms);

    let mut settle_ms = at_ms;
    for entry in &plan.entries {
        if entry.at_ms >= limit_ms || entry.step.is_pause() {
            continue;
        }
        // A caption is waited out only for its fade-in, not its read: reading it is the point of stopping.
        let end_ms = entry.at_ms + if entry.step.is_caption() { caption_settle_ms } else { entry.duration_ms };
        // One finished before the landing needs no wait; one starting after, or still in flight, does.
        if end_ms > at_ms {
            settle_ms = settle_ms.max(end_ms);
        }
    }
    settle_ms.min(limit_ms)
}
