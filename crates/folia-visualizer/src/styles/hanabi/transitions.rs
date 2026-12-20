// Original hanabi/hanabiTransitions.ts: paragraph transitions — ascend, flash, bloom.
// In lumisynth the kernel applied this frame to the unit container; folia has no kernel, so
// the runtime applies the same rule: inside the transitionOut window the old paragraph's
// container gets resolveFrame('exit', progress), and for enterDuration seconds after the
// boundary the new one gets resolveFrame('enter', progress), crossfading with the old one
// still exiting (its exit progress runs past 1: ascend keeps sliding and spinning off at
// boundary speed, flash/bloom hold their end frame). Ascend is the signature move: the camera
// keeps rising, the old scene slides down and blurs away, the new one drops in from above —
// continuous with the rise between shots inside a paragraph. All three carry a rotation about
// the frame centre, connecting with the large-angle spins between shots.

use super::motion::{ease_septic, launch};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransitionKind {
    Ascend,
    Flash,
    Bloom,
}

pub const TRANSITION_KINDS: [TransitionKind; 3] =
    [TransitionKind::Ascend, TransitionKind::Flash, TransitionKind::Bloom];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionFrame {
    pub alpha: f64,
    pub scale: f64,
    /// Blur strength in logical pixels.
    pub blur: f64,
    /// Vertical displacement as a fraction of frame height, positive downward.
    pub y: f64,
    /// Rotation about the frame centre in radians; the runtime multiplies tuning.spin in.
    pub rotation: f64,
}

pub const IDLE_FRAME: TransitionFrame = TransitionFrame { alpha: 1.0, scale: 1.0, blur: 0.0, y: 0.0, rotation: 0.0 };

fn frame(partial: impl Fn(&mut TransitionFrame)) -> TransitionFrame {
    let mut frame = IDLE_FRAME;
    partial(&mut frame);
    frame
}

/// exit progress may run past 1 (the old paragraph still fading after the boundary): ascend
/// keeps travelling, flash/bloom hold the end frame.
pub fn resolve_frame(kind: TransitionKind, enter: bool, progress: f64) -> TransitionFrame {
    let p = if enter { progress.clamp(0.0, 1.0) } else { progress.max(0.0) };
    match kind {
        TransitionKind::Ascend => {
            if enter {
                // Mirrored launch: falls in carrying speed, decelerates to a stop.
                let k = launch(1.0 - p);
                frame(|f| {
                    f.y = -0.26 * k;
                    f.blur = 10.0 * k;
                    f.alpha = 1.0 - 0.7 * k;
                    f.rotation = -0.5 * k;
                })
            } else {
                let e = launch(p);
                frame(|f| {
                    f.y = 0.32 * e;
                    f.blur = 10.0 * e.min(1.0);
                    f.alpha = 1.0 - 0.7 * ease_septic((p - 0.5) / 0.5);
                    f.rotation = 0.55 * e;
                })
            }
        }
        TransitionKind::Flash => {
            let near = if enter { 1.0 - ease_septic(p) } else { ease_septic(p) };
            frame(|f| {
                f.scale = 1.0 + 0.05 * near;
                f.blur = 9.0 * near * near;
                f.alpha = 1.0 - 0.55 * near * near;
                f.rotation = if enter { -0.12 } else { 0.12 } * near;
            })
        }
        TransitionKind::Bloom => {
            if enter {
                let k = 1.0 - ease_septic(p);
                frame(|f| {
                    f.scale = 1.0 - 0.08 * k;
                    f.blur = 4.0 * k;
                    f.alpha = 1.0 - k;
                    f.rotation = -0.25 * k;
                })
            } else {
                let e = ease_septic(p);
                frame(|f| {
                    f.scale = 1.0 + 0.18 * e;
                    f.blur = 5.0 * e;
                    f.alpha = 1.0 - e;
                    f.rotation = 0.3 * e;
                })
            }
        }
    }
}

/// Duration at the paragraph boundary; gap is the empty space between this paragraph's last
/// sung end and the next paragraph's start.
pub fn duration(kind: TransitionKind, gap: f64) -> f64 {
    if kind == TransitionKind::Flash {
        (if gap > 0.0 { gap * 0.4 } else { 0.35 }).clamp(0.28, 0.5)
    } else {
        (if gap > 0.0 { gap * 0.6 } else { 0.8 }).clamp(0.5, 1.1)
    }
}

/// Enter duration clamps the outgoing window length into the kind's range.
pub fn enter_duration(kind: TransitionKind, start_time: f64, end_time: f64) -> f64 {
    let (min, max) = if kind == TransitionKind::Flash { (0.2, 0.45) } else { (0.4, 0.9) };
    (end_time - start_time).clamp(min, max)
}

/// Picking: ascend half the time (continuous rising is the style's main line), flash or bloom
/// otherwise; never the same as the previous one, hashed deterministically from
/// (seed, paragraph index). The original hashes with a simple x31 string hash — kept exactly,
// including the signed 32-bit overflow semantics via wrapping arithmetic.
pub fn choose_transition(seed: &str, paragraph_index: usize, previous: Option<TransitionKind>) -> TransitionKind {
    let text = format!("{seed}:{paragraph_index}:hanabi-transition");
    let mut hash: i32 = 0;
    for unit in text.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    let roll = hash.unsigned_abs() as u64;
    if previous != Some(TransitionKind::Ascend) && roll % 2 == 0 {
        return TransitionKind::Ascend;
    }
    let choices: Vec<TransitionKind> = TRANSITION_KINDS
        .into_iter()
        .filter(|kind| Some(*kind) != previous && *kind != TransitionKind::Ascend)
        .collect();
    choices[((roll >> 1) % choices.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascend_exit_keeps_moving_past_the_boundary() {
        let at_end = resolve_frame(TransitionKind::Ascend, false, 1.0);
        let past = resolve_frame(TransitionKind::Ascend, false, 1.3);
        assert!(past.y > at_end.y, "still sliding: {} vs {}", past.y, at_end.y);
        assert!(past.rotation > at_end.rotation, "still spinning");
        assert!(past.blur <= 10.0, "blur clamped at the cap");
    }

    #[test]
    fn bloom_exit_holds_the_end_frame() {
        let at_end = resolve_frame(TransitionKind::Bloom, false, 1.0);
        let past = resolve_frame(TransitionKind::Bloom, false, 1.4);
        assert_eq!(at_end.alpha, past.alpha);
        assert_eq!(at_end.scale, past.scale);
    }

    #[test]
    fn enter_starts_displaced_and_lands_clean() {
        let start = resolve_frame(TransitionKind::Ascend, true, 0.0);
        assert!(start.y < 0.0 && start.alpha < 1.0, "above and faint");
        let end = resolve_frame(TransitionKind::Ascend, true, 1.0);
        assert_eq!(end, IDLE_FRAME, "lands exactly clean");
    }

    #[test]
    fn chooser_is_deterministic_and_avoids_repeats() {
        let first = choose_transition("seed", 0, None);
        assert_eq!(first, choose_transition("seed", 0, None));
        let second = choose_transition("seed", 1, Some(first));
        assert_ne!(first, second, "never repeats back to back");
        let mut ascends = 0;
        for index in 0..40 {
            if choose_transition("seed", index, None) == TransitionKind::Ascend {
                ascends += 1;
            }
        }
        assert!(ascends >= 12, "ascend dominates: {ascends}/40");
    }

    #[test]
    fn durations_clamp() {
        assert!((duration(TransitionKind::Flash, 0.0) - 0.35).abs() < 1e-9);
        assert!(duration(TransitionKind::Ascend, 100.0) <= 1.1);
        assert!(duration(TransitionKind::Ascend, 0.0) >= 0.5);
    }
}
