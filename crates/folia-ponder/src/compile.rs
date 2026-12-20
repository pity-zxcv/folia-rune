//! `compilePonderTimeline.ts`: flattening a scene script into an absolute-time timeline.
//! Pure arithmetic, deliberately free of any animation library, exactly as upstream keeps it
//! node-testable. withPrevious semantics verbatim: it does not advance the cursor — a caption can
//! run alongside its action without pushing later steps back — but it still counts into the total.

use crate::types::{PONDER_DEFAULT_DWELL_MS, PonderKeyframe, PonderSceneScript, PonderStep, PonderTimelineEntry, PonderTimelinePlan};

/// One step's length: a pause dwells, everything else lasts its durationMs.
fn step_duration_ms(step: &PonderStep) -> f64 {
    match step {
        PonderStep::Pause { dwell_ms, .. } => dwell_ms.unwrap_or(PONDER_DEFAULT_DWELL_MS),
        PonderStep::Caption { duration_ms, .. }
        | PonderStep::Cursor { duration_ms, .. }
        | PonderStep::Drag { duration_ms, .. }
        | PonderStep::Keypress { duration_ms, .. }
        | PonderStep::Highlight { duration_ms, .. }
        | PonderStep::Reveal { duration_ms, .. }
        | PonderStep::SurfaceState { duration_ms, .. } => *duration_ms,
    }
}

/// Lays out every step in order, computing each step's start, the scene's total length, and the
/// keyframe positions. A withPrevious on the first step degenerates to starting at 0.
pub fn compile_ponder_scene(scene: &PonderSceneScript) -> PonderTimelinePlan {
    let mut entries = Vec::new();
    let mut keyframes = Vec::new();

    let mut cursor_ms = 0.0;
    let mut previous_at_ms = 0.0;
    let mut end_ms = 0.0f64;

    for step in &scene.steps {
        let duration_ms = step_duration_ms(step);
        let at_ms = if step.with_previous() { previous_at_ms } else { cursor_ms };

        entries.push(PonderTimelineEntry { step: step.clone(), at_ms, duration_ms });

        if !step.with_previous() {
            previous_at_ms = at_ms;
            cursor_ms = at_ms + duration_ms;
        }
        end_ms = end_ms.max(at_ms + duration_ms);

        // A pause is a keyframe by definition — the two concepts are the same thing in this UX.
        if step.keyframe() || step.is_pause() {
            keyframes.push(PonderKeyframe { step_id: step.id().to_owned(), at_ms });
        }
    }

    // Several steps can mark the same moment as a keyframe (action + parallel caption); the progress
    // rail shows one tick. Upstream sorts then drops exact duplicates, keeping the first.
    let mut deduped: Vec<PonderKeyframe> = Vec::new();
    let mut sorted = keyframes;
    sorted.sort_by(|a, b| a.at_ms.partial_cmp(&b.at_ms).unwrap_or(std::cmp::Ordering::Equal));
    for keyframe in sorted {
        if deduped.last().is_none_or(|last: &PonderKeyframe| last.at_ms != keyframe.at_ms) {
            deduped.push(keyframe);
        }
    }

    PonderTimelinePlan { total_ms: end_ms, entries, keyframes: deduped }
}
