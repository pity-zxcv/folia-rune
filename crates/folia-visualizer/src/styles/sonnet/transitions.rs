// Fast, seek-stable monochrome scene transitions, ported from sonnetTransitions.ts.
// Pure resolution: the frame the active scene is posed with — transform, alpha, blur and glitch
// amounts. How the amounts reach the pixels is the renderer's business.

use super::motion::{clamp01, ease_in_out};
use super::types::{Paragraph, Shot, TRANSITION_KINDS, TransitionKind};
use crate::seed_hash::hash_seed;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub alpha: f64,
    pub blur: f64,
    pub glitch: f64,
    pub glitch_seed: f64,
}

pub const IDLE_TRANSITION_FRAME: TransitionFrame =
    TransitionFrame { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, alpha: 1.0, blur: 0.0, glitch: 0.0, glitch_seed: 0.0 };

fn boundary_kind(seed: u32, boundary_index: usize) -> TransitionKind {
    let mixed = seed ^ (boundary_index as u32 + 1).wrapping_mul(0x9e3779b1);
    TRANSITION_KINDS[mixed as usize % TRANSITION_KINDS.len()]
}

pub fn effect_frame(kind: TransitionKind, phase: Phase, progress: f64, seed: u32) -> TransitionFrame {
    let linear = clamp01(progress);
    let eased = ease_in_out(linear);
    let amount = match phase {
        Phase::Exit => eased,
        Phase::Enter => 1.0 - eased,
    };
    match kind {
        TransitionKind::FastBlur => TransitionFrame {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            alpha: match phase {
                Phase::Exit => 1.0 - amount,
                Phase::Enter => 1.0 - amount * 0.82,
            },
            blur: amount * 14.0,
            glitch: 0.0,
            glitch_seed: 0.0,
        },
        TransitionKind::MonoGlitch => {
            let step = (linear * 14.0).floor();
            TransitionFrame {
                x: 0.0,
                y: 0.0,
                scale: 1.0,
                rotation: 0.0,
                alpha: if matches!(phase, Phase::Exit) && linear > 0.86 { 1.0 - (linear - 0.86) / 0.14 } else { 1.0 },
                blur: 0.0,
                glitch: amount,
                glitch_seed: seed as f64 * 0.0001 + step * 0.173,
            }
        }
        // Scene filters use a viewport-sized render surface, so transition scaling exposes its bounds.
        TransitionKind::CameraPull => TransitionFrame {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            alpha: match phase {
                Phase::Exit => 1.0 - amount,
                Phase::Enter => 1.0 - amount * 0.72,
            },
            blur: 0.0,
            glitch: 0.0,
            glitch_seed: 0.0,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Enter,
    Exit,
}

pub fn exit_frame(paragraph: &Paragraph, time: f64, enabled: bool, seed: u32) -> TransitionFrame {
    let Some(transition) = &paragraph.transition_out else { return IDLE_TRANSITION_FRAME };
    if !enabled || time < transition.start_time {
        return IDLE_TRANSITION_FRAME;
    }
    let progress = (time - transition.start_time) / (transition.end_time - transition.start_time).max(0.001);
    effect_frame(transition.kind, Phase::Exit, progress, seed)
}

pub fn enter_frame(
    kind: Option<TransitionKind>,
    since_start: f64,
    duration: f64,
    enabled: bool,
    seed: u32,
) -> TransitionFrame {
    let Some(kind) = kind else { return IDLE_TRANSITION_FRAME };
    if !enabled || since_start < 0.0 || since_start > duration {
        return IDLE_TRANSITION_FRAME;
    }
    effect_frame(kind, Phase::Enter, since_start / duration.max(0.001), seed)
}

// Gives every layout boundary a short transition; paragraphs commonly contain several shots.
pub fn shot_transition_frame(shots: &[Shot], active: usize, time: f64, enabled: bool, seed: u32) -> TransitionFrame {
    if !enabled || shots.len() < 2 {
        return IDLE_TRANSITION_FRAME;
    }
    let Some(current) = shots.get(active) else { return IDLE_TRANSITION_FRAME };

    if active > 0 {
        let previous = &shots[active - 1];
        let duration = ((current.start_time - previous.start_time) * 0.18).clamp(0.14, 0.24);
        if time <= current.start_time + duration {
            return enter_frame(
                Some(boundary_kind(seed, active - 1)),
                time - current.start_time,
                duration,
                true,
                seed.wrapping_add(active as u32 * 97),
            );
        }
    }

    let Some(next) = shots.get(active + 1) else { return IDLE_TRANSITION_FRAME };
    let duration = ((next.start_time - current.start_time) * 0.18).clamp(0.14, 0.24);
    let transition_start = next.start_time - duration;
    if time < transition_start {
        return IDLE_TRANSITION_FRAME;
    }
    effect_frame(
        boundary_kind(seed, active),
        Phase::Exit,
        (time - transition_start) / duration,
        seed.wrapping_add((active as u32 + 1) * 97),
    )
}

/// The transition frame the active paragraph scene is posed with: a shot-boundary transition
/// when one is running, otherwise the paragraph's own enter or exit transition.
pub fn scene_transition_frame(
    seed: &str,
    paragraphs: &[Paragraph],
    index: usize,
    shots: &[Shot],
    active_shot: usize,
    time: f64,
    enabled: bool,
) -> TransitionFrame {
    let paragraph = &paragraphs[index];
    let transition_seed = hash_seed(&format!("{seed}:{}:transition-frame", paragraph.id));
    let previous_transition = if index > 0 { paragraphs[index - 1].transition_out.clone() } else { None };
    let enter_duration = previous_transition
        .as_ref()
        .map_or(0.0, |transition| (transition.end_time - transition.start_time).clamp(0.16, 0.3));
    let entering = enabled
        && previous_transition.is_some()
        && time >= paragraph.start_time
        && time <= paragraph.start_time + enter_duration;
    let paragraph_frame = if entering {
        enter_frame(
            previous_transition.map(|transition| transition.kind),
            time - paragraph.start_time,
            enter_duration,
            true,
            transition_seed,
        )
    } else {
        exit_frame(paragraph, time, enabled, transition_seed)
    };

    let shot_frame = shot_transition_frame(shots, active_shot, time, enabled, transition_seed);
    if shot_frame != IDLE_TRANSITION_FRAME { shot_frame } else { paragraph_frame }
}
