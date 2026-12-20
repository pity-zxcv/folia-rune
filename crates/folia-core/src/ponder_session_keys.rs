//! Keyboard policy while a ponder tutorial session owns the window (`usePonderSessionKeys`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PonderSessionKeyEffect {
    Ignored,
    ClosePonder,
    SeekPrevKeyframe,
    SeekNextKeyframe,
    StepScene(i32),
    TogglePaused,
    SwallowOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PonderSessionKeyDecision {
    pub effect: PonderSessionKeyEffect,
    pub notify_any_key: bool,
    pub prevent_default: bool,
    pub stop_immediate_propagation: bool,
}

pub fn effective_key_code(code: &str, key: &str) -> String {
    if !code.is_empty() {
        return code.to_owned();
    }
    let mut chars = key.chars();
    if chars.next().is_some() && chars.next().is_none() {
        let ch = key.chars().next().unwrap();
        if ch.is_ascii_alphabetic() {
            return format!("Key{}", ch.to_ascii_uppercase());
        }
        return match ch {
            ' ' => "Space".to_owned(),
            '[' => "BracketLeft".to_owned(),
            ']' => "BracketRight".to_owned(),
            _ => String::new(),
        };
    }
    key.to_owned()
}

/// One capture-phase keydown decision. Modifier chords and Tab are let through before the
/// any-key callback; every other unmodified key is reported then swallowed, whether or not the
/// tutorial itself uses it.
pub fn ponder_session_key_decision(
    code: &str,
    ctrl_key: bool,
    alt_key: bool,
    meta_key: bool,
    controls_available: bool,
) -> PonderSessionKeyDecision {
    if ctrl_key || alt_key || meta_key || code == "Tab" {
        return PonderSessionKeyDecision {
            effect: PonderSessionKeyEffect::Ignored,
            notify_any_key: false,
            prevent_default: false,
            stop_immediate_propagation: false,
        };
    }
    let effect = match code {
        "Escape" => PonderSessionKeyEffect::ClosePonder,
        "ArrowLeft" if controls_available => PonderSessionKeyEffect::SeekPrevKeyframe,
        "ArrowRight" if controls_available => PonderSessionKeyEffect::SeekNextKeyframe,
        "ArrowLeft" | "ArrowRight" => PonderSessionKeyEffect::SwallowOnly,
        "BracketLeft" => PonderSessionKeyEffect::StepScene(-1),
        "BracketRight" => PonderSessionKeyEffect::StepScene(1),
        "Space" if controls_available => PonderSessionKeyEffect::TogglePaused,
        "Space" => PonderSessionKeyEffect::SwallowOnly,
        _ => {
            return PonderSessionKeyDecision {
                effect: PonderSessionKeyEffect::SwallowOnly,
                notify_any_key: true,
                prevent_default: false,
                stop_immediate_propagation: true,
            };
        }
    };
    PonderSessionKeyDecision { effect, notify_any_key: true, prevent_default: true, stop_immediate_propagation: true }
}

pub fn ponder_step_scene_index(current: usize, direction: i32, scene_count: usize) -> Option<usize> {
    if scene_count == 0 {
        return None;
    }
    Some((current as isize + direction.signum() as isize).rem_euclid(scene_count as isize) as usize)
}
