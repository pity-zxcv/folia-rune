// Compile Ponder scene scripts into absolute timelines.

use serde::{Deserialize, Serialize};

pub const PONDER_DEFAULT_DWELL_MS: f64 = 1400.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderCompileStep {
    pub kind: String,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dwell_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with_previous: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyframe: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderCompileEntry {
    pub step: PonderCompileStep,
    pub at_ms: f64,
    pub duration_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderCompileKeyframe {
    pub step_id: String,
    pub at_ms: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PonderCompilePlan {
    pub total_ms: f64,
    pub entries: Vec<PonderCompileEntry>,
    pub keyframes: Vec<PonderCompileKeyframe>,
}

fn step_duration_ms(step: &PonderCompileStep) -> f64 {
    if step.kind == "pause" {
        step.dwell_ms.unwrap_or(PONDER_DEFAULT_DWELL_MS)
    } else {
        step.duration_ms.unwrap_or(0.0)
    }
}

/// Lay steps out in order. `withPrevious` starts with the preceding sequential step and does not advance the cursor.
pub fn compile_ponder_scene(steps: &[PonderCompileStep]) -> PonderCompilePlan {
    let mut entries = Vec::new();
    let mut keyframes = Vec::new();
    let mut cursor_ms: f64 = 0.0;
    let mut previous_at_ms: f64 = 0.0;
    let mut end_ms: f64 = 0.0;
    for step in steps {
        let duration_ms = step_duration_ms(step);
        let at_ms = if step.with_previous == Some(true) { previous_at_ms } else { cursor_ms };
        entries.push(PonderCompileEntry { step: step.clone(), at_ms, duration_ms });
        if step.with_previous != Some(true) {
            previous_at_ms = at_ms;
            cursor_ms = at_ms + duration_ms;
        }
        end_ms = end_ms.max(at_ms + duration_ms);
        if step.keyframe == Some(true) || step.kind == "pause" {
            keyframes.push(PonderCompileKeyframe { step_id: step.id.clone(), at_ms });
        }
    }
    keyframes.sort_by(|a, b| a.at_ms.partial_cmp(&b.at_ms).unwrap_or(std::cmp::Ordering::Equal));
    let mut deduped: Vec<PonderCompileKeyframe> = Vec::new();
    for keyframe in keyframes {
        if deduped.last().is_none_or(|last| last.at_ms != keyframe.at_ms) {
            deduped.push(keyframe);
        }
    }
    PonderCompilePlan { total_ms: end_ms, entries, keyframes: deduped }
}
