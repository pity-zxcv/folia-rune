// Original tempera/temperaTransitions.ts: seek-stable transition frames for *paragraph*
// boundaries. Shot boundaries need none: the compositions hand off to each other directly in
// the runtime. Every kind here is led by the large graphics or by the camera and runs along
// the shot's flow angle, so the outgoing and incoming paragraphs travel the same way and the
// boundary reads as one continuous move.
use super::motion::{clamp01, ease_in_out};
use super::types::{Paragraph, TransitionKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionFrame {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub alpha: f64,
    pub blur: f64,
    /// 0..2 sweep travel of the wipe block drawn by the runtime overlay; 1 is full cover.
    pub wipe: f64,
    /// Direction the wipe block sweeps in, in radians; matches the shot flow.
    pub wipe_angle: f64,
}

pub const IDLE_TRANSITION_FRAME: TransitionFrame =
    TransitionFrame { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, alpha: 1.0, blur: 0.0, wipe: 0.0, wipe_angle: 0.0 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Enter,
    Exit,
}

/// Resolves one side of a boundary. `exit` moves the outgoing composition further along the
/// flow; `enter` starts the incoming one upstream and lets it arrive on the same vector, so
/// across the swap the on-screen motion never changes direction.
pub fn transition_effect_frame(kind: TransitionKind, phase: Phase, progress: f64, flow_angle: f64) -> TransitionFrame {
    let linear = clamp01(progress);
    let eased = ease_in_out(linear);
    let flow_x = flow_angle.cos();
    let flow_y = flow_angle.sin();

    if kind == TransitionKind::BlockWipe {
        // The scene stays fully opaque and in place; a screen-sized block slides across on
        // the flow vector and the swap happens under full coverage. The sweep is one
        // continuous 0..2 travel: 0..1 brings the block in, 1..2 carries it off the far
        // side, so the block never reverses direction halfway through the boundary.
        return TransitionFrame {
            wipe: if phase == Phase::Exit { eased } else { 1.0 + eased },
            wipe_angle: flow_angle,
            ..IDLE_TRANSITION_FRAME
        };
    }

    if kind == TransitionKind::CameraPan {
        let travel = 0.5;
        // Alpha is held until the composition is nearly off frame, so the swipe never dips
        // to an empty screen in the middle of the move.
        let offset = if phase == Phase::Exit { eased * travel } else { -(1.0 - eased) * travel };
        let alpha = if phase == Phase::Exit { 1.0 - clamp01((linear - 0.72) / 0.28) } else { clamp01(linear / 0.3) };
        return TransitionFrame {
            x: flow_x * offset,
            y: flow_y * offset,
            scale: 1.0 + if phase == Phase::Exit { eased } else { 1.0 - eased } * 0.03,
            alpha,
            wipe_angle: flow_angle,
            ..IDLE_TRANSITION_FRAME
        };
    }

    // shape-carry: the composition keeps drifting on the flow vector while it dilates and
    // softens, as if the next graphic were pulling it out of focus. No hard cut, no glitch.
    let drift = (if phase == Phase::Exit { eased } else { eased - 1.0 }) * 0.09;
    let away = if phase == Phase::Exit { eased } else { 1.0 - eased };
    TransitionFrame {
        x: flow_x * drift,
        y: flow_y * drift,
        scale: 1.0 + away * 0.07,
        alpha: if phase == Phase::Exit { 1.0 - clamp01((linear - 0.55) / 0.45) } else { clamp01(linear / 0.45) },
        blur: away * 6.0,
        wipe_angle: flow_angle,
        ..IDLE_TRANSITION_FRAME
    }
}

pub fn exit_transition_frame(paragraph: &Paragraph, time: f64, enabled: bool) -> TransitionFrame {
    let Some(transition) = paragraph.transition_out else {
        return IDLE_TRANSITION_FRAME;
    };
    if !enabled || time < transition.start_time {
        return IDLE_TRANSITION_FRAME;
    }
    let progress = (time - transition.start_time) / (transition.end_time - transition.start_time).max(0.001);
    let flow_angle = paragraph.shots.last().map_or(0.0, |shot| shot.flow_angle);
    transition_effect_frame(transition.kind, Phase::Exit, progress, flow_angle)
}

pub fn enter_transition_frame(
    kind: Option<TransitionKind>,
    time_since_start: f64,
    duration: f64,
    enabled: bool,
    flow_angle: f64,
) -> TransitionFrame {
    let Some(kind) = kind else {
        return IDLE_TRANSITION_FRAME;
    };
    if !enabled || time_since_start < 0.0 || time_since_start > duration {
        return IDLE_TRANSITION_FRAME;
    }
    transition_effect_frame(kind, Phase::Enter, time_since_start / duration.max(0.001), flow_angle)
}

/// Original temperaSceneFrame.ts: the transition frame a visible paragraph scene is posed
/// with this frame. `is_incoming` marks the next paragraph pre-rolled through the outgoing
/// window; `outgoing_transition` is the active paragraph's `transition_out`.
pub fn scene_transition_frame(
    program: &super::types::Program,
    paragraph_index: usize,
    time: f64,
    is_incoming: bool,
    outgoing_transition: Option<super::types::Transition>,
    transitions_enabled: bool,
) -> TransitionFrame {
    let paragraph = &program.paragraphs[paragraph_index];
    let previous_transition =
        if paragraph_index > 0 { program.paragraphs[paragraph_index - 1].transition_out } else { None };
    let enter_duration =
        previous_transition.map_or(0.0, |transition| (transition.end_time - transition.start_time).clamp(0.35, 1.0));
    // Only a wipe still enters after the boundary; everything else has already arrived by
    // then, because it was pre-rolled through the outgoing window.
    let entering = transitions_enabled
        && previous_transition.is_some_and(|transition| transition.kind == TransitionKind::BlockWipe)
        && time >= paragraph.start_time
        && time <= paragraph.start_time + enter_duration;
    let first_flow = paragraph.shots.first().map_or(0.0, |shot| shot.flow_angle);
    if is_incoming {
        if let Some(transition) = outgoing_transition {
            // Enter on the incoming paragraph's own flow, so the arrival continues the
            // direction the outgoing composition was already travelling.
            return enter_transition_frame(
                Some(transition.kind),
                time - transition.start_time,
                (transition.end_time - transition.start_time).max(0.001),
                true,
                first_flow,
            );
        }
    }
    if entering {
        if let Some(transition) = previous_transition {
            return enter_transition_frame(
                Some(transition.kind),
                time - paragraph.start_time,
                enter_duration,
                true,
                first_flow,
            );
        }
    }
    exit_transition_frame(paragraph, time, transitions_enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_sweeps_without_reversing() {
        let exit = transition_effect_frame(TransitionKind::BlockWipe, Phase::Exit, 1.0, 0.0);
        assert!((exit.wipe - 1.0).abs() < 1e-9, "exit ends at full cover");
        let enter = transition_effect_frame(TransitionKind::BlockWipe, Phase::Enter, 0.0, 0.0);
        assert!((enter.wipe - 1.0).abs() < 1e-9, "enter starts at full cover");
        let enter_end = transition_effect_frame(TransitionKind::BlockWipe, Phase::Enter, 1.0, 0.0);
        assert!((enter_end.wipe - 2.0).abs() < 1e-9, "and sweeps off the far side");
    }

    #[test]
    fn camera_pan_holds_alpha_mid_swipe() {
        let mid = transition_effect_frame(TransitionKind::CameraPan, Phase::Exit, 0.5, 0.0);
        assert!(mid.alpha > 0.99, "no empty screen mid-move: {}", mid.alpha);
        let end = transition_effect_frame(TransitionKind::CameraPan, Phase::Exit, 1.0, 0.0);
        assert!(end.alpha < 0.01, "gone by the end");
    }

    #[test]
    fn shape_carry_blurs_as_it_dilates() {
        let frame = transition_effect_frame(TransitionKind::ShapeCarry, Phase::Exit, 0.8, 0.0);
        assert!(frame.blur > 0.0 && frame.scale > 1.0, "softening dilation");
    }

    #[test]
    fn idle_before_the_transition_starts() {
        let paragraph = Paragraph {
            id: "p".to_string(),
            kind: super::super::types::ParagraphKind::Verse,
            boundary: super::super::types::ParagraphBoundary::TimeGap,
            start_time: 0.0,
            end_time: 4.0,
            line_indices: vec![0],
            shots: Vec::new(),
            transition_out: Some(super::super::types::Transition {
                kind: TransitionKind::CameraPan,
                start_time: 3.0,
                end_time: 4.0,
            }),
        };
        assert_eq!(exit_transition_frame(&paragraph, 2.0, true), IDLE_TRANSITION_FRAME);
        assert_ne!(exit_transition_frame(&paragraph, 3.5, true), IDLE_TRANSITION_FRAME);
        assert_eq!(exit_transition_frame(&paragraph, 3.5, false), IDLE_TRANSITION_FRAME);
    }
}
