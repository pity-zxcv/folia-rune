//! Upstream micro-motion vocabulary for interactive elements, exact values from
//! DESIGN-TOKENS.md section 4.1/4.3 and the settings kit (`kit/motion.ts`,
//! `kit/Button.tsx` et al): colour changes run on the standard easing
//! `cubic-bezier(0.4,0,0.2,1)` in the fast band (`st-t-fast` = 120ms), and pressable
//! controls compress to `scale(0.97)` while held (`enabled:active:scale-[0.97]`,
//! same 120ms transition). Rune expresses both as timed tweens on the declarative
//! hover/press tracks.

use rune::{Curve, Easing, El};

/// Upstream `standard` easing — colour changes (DESIGN-TOKENS 4.1).
pub const STANDARD: Easing = Easing::cubic(0.4, 0.0, 0.2, 1.0);
/// Upstream `out` easing — arrives/travels, the dominant curve.
pub const OUT: Easing = Easing::cubic(0.22, 1.0, 0.36, 1.0);

/// `st-t-fast` duration: 120ms — the hover/press micro-interaction band.
pub const FAST_S: f32 = 0.12;

/// Hover enter/exit curve pair: upstream symmetric 120ms standard-easing colour
/// transitions (`transition-colors` with `st-t-fast`).
pub fn hover_fast() -> (Curve, Curve) {
    (Curve::tween(FAST_S, STANDARD), Curve::tween(FAST_S, STANDARD))
}

/// Press down/up curve pair: same 120ms standard easing — upstream applies one
/// CSS transition to the active state, symmetric both ways.
pub fn press_fast() -> (Curve, Curve) {
    (Curve::tween(FAST_S, STANDARD), Curve::tween(FAST_S, STANDARD))
}

/// Upstream `active:scale-[0.97]` — the press compression every settings-kit
/// button, chip and picture choice uses.
pub const PRESS_SCALE: f32 = 0.97;

/// The full upstream micro-motion kit for a pressable control: press compression
/// at 0.97 with exact curves, and the fast hover curve pair. Apply per interactive
/// element (buttons, picker rows, chips). Hover fills on the same element pick the
/// curves up through `hover_motion_within` on the nearest root — this helper also
/// sets them locally so standalone use is complete.
pub fn pressable(e: El) -> El {
    let (hd, hu) = press_fast();
    let (he, hx) = hover_fast();
    e.press_scale(PRESS_SCALE)
        .press_motion(hd, hu)
        .hover_motion(he, hx)
}
