// Ponder timeline keyframe ticks, seeking and settle positions.

pub const SEEK_TOLERANCE_MS: f64 = 250.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PonderKeyframe {
    pub step_id: String,
    pub at_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PonderTimelineEntry {
    pub step_kind: String,
    pub at_ms: f64,
    pub duration_ms: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PonderTimelinePlan {
    pub total_ms: f64,
    pub entries: Vec<PonderTimelineEntry>,
    pub keyframes: Vec<PonderKeyframe>,
}

/// Each keyframe tick's progress-bar position, 0..1.
pub fn keyframe_ticks(plan: &PonderTimelinePlan) -> Vec<f64> {
    if plan.total_ms <= 0.0 {
        return Vec::new();
    }
    plan.keyframes.iter().map(|keyframe| keyframe.at_ms / plan.total_ms).collect()
}

/// Which keyframe interval `now_ms` is in; `-1` before the first.
pub fn keyframe_index_at(plan: &PonderTimelinePlan, now_ms: f64) -> isize {
    let mut index = -1isize;
    for (i, keyframe) in plan.keyframes.iter().enumerate() {
        if keyframe.at_ms <= now_ms + 1.0 {
            index = i as isize;
        }
    }
    index
}

pub fn next_keyframe_at(plan: &PonderTimelinePlan, now_ms: f64) -> f64 {
    plan.keyframes
        .iter()
        .find(|keyframe| keyframe.at_ms > now_ms + SEEK_TOLERANCE_MS)
        .map(|keyframe| keyframe.at_ms)
        .unwrap_or(0.0)
}

pub fn prev_keyframe_at(plan: &PonderTimelinePlan, now_ms: f64) -> f64 {
    plan.keyframes
        .iter()
        .filter(|keyframe| keyframe.at_ms < now_ms - SEEK_TOLERANCE_MS)
        .last()
        .map(|keyframe| keyframe.at_ms)
        .unwrap_or(0.0)
}

/// Where the timeline pauses after jumping to `at_ms`; exact upstream keyframe-settle rules.
pub fn keyframe_settle_at(plan: &PonderTimelinePlan, at_ms: f64, caption_settle_ms: f64) -> f64 {
    let starts_action = |keyframe_at_ms: f64| {
        plan.entries.iter().any(|entry| entry.at_ms == keyframe_at_ms && entry.step_kind != "pause")
    };
    let limit_ms = plan
        .keyframes
        .iter()
        .find(|keyframe| keyframe.at_ms > at_ms && starts_action(keyframe.at_ms))
        .map(|keyframe| keyframe.at_ms)
        .unwrap_or(plan.total_ms);
    let mut settle_ms = at_ms;
    for entry in &plan.entries {
        if entry.at_ms >= limit_ms || entry.step_kind == "pause" {
            continue;
        }
        let end_ms = entry.at_ms + if entry.step_kind == "caption" { caption_settle_ms } else { entry.duration_ms };
        if end_ms > at_ms {
            settle_ms = settle_ms.max(end_ms);
        }
    }
    settle_ms.min(limit_ms)
}
