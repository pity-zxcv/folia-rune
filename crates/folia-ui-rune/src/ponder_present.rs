//! Ponder presentation-layer pure rules, ported from Electron
//! `components/ponder/PonderHintCapsule.tsx`, `PonderStage.tsx` and
//! `PonderNextChapterCue.tsx`. The compiled-plan/keyframe/anchor cores live in
//! folia-ponder (C's crate); these are the presentation decisions that crate
//! does not hold: where the hint capsule sits, and the chapter-completion
//! auto-advance state machine.

/// 胶囊相对光标的偏移，px。
pub const PONDER_HINT_CURSOR_OFFSET_PX: f64 = 12.0;
/// 贴边时留的余量，px。
pub const PONDER_HINT_VIEWPORT_MARGIN_PX: f64 = 8.0;
/// 读条时长：一章播完，不点「下一章」也会自己过去 (types/ponder.ts).
pub const PONDER_AUTO_ADVANCE_MS: u64 = 2000;
/// The highlight layer's top opacity (types/ponder.ts).
pub const PONDER_HIGHLIGHT_MAX_OPACITY: f64 = 0.3;

/// The capsule's x: the pointer plus the offset, clamped into the viewport
/// with the margin on both sides. `width` is the capsule's measured width
/// INCLUDING the hold-label growth (the cell widens while pressed).
pub fn ponder_hint_x(pointer_x: f64, viewport_width: f64, capsule_width: f64) -> f64 {
    let max = viewport_width - capsule_width - PONDER_HINT_VIEWPORT_MARGIN_PX;
    (pointer_x + PONDER_HINT_CURSOR_OFFSET_PX).min(max).max(PONDER_HINT_VIEWPORT_MARGIN_PX)
}

/// The capsule's y, verbatim: below the pointer by the offset, but when that
/// does not fit (pointing at a bottom-anchored control) it flips ABOVE the
/// pointer instead of clamping against the window's bottom edge — a clamped
/// capsule would lie on the very control the hint is about.
pub fn ponder_hint_y(pointer_y: f64, viewport_height: f64, capsule_height: f64) -> f64 {
    let max = viewport_height - capsule_height - PONDER_HINT_VIEWPORT_MARGIN_PX;
    let below = pointer_y + PONDER_HINT_CURSOR_OFFSET_PX;
    if below > max {
        (pointer_y - PONDER_HINT_CURSOR_OFFSET_PX - capsule_height).max(PONDER_HINT_VIEWPORT_MARGIN_PX)
    } else {
        below.max(PONDER_HINT_VIEWPORT_MARGIN_PX)
    }
}

/// The width the clamp must account for: the capsule's own width plus how much
/// the hold state widens the label cell, so a right-edge capsule does not grow
/// out of the viewport mid-press. `rest`/`hold` are the two label widths.
pub fn ponder_hint_measured_width(capsule_width: f64, rest_label_width: f64, hold_label_width: f64) -> f64 {
    capsule_width + (hold_label_width - rest_label_width).max(0.0)
}

// ---- Chapter completion / auto-advance state machine (PonderStage.tsx) ----

/// The per-chapter completion state. `finished` is the discrete fact the
/// timeline reported complete; `cancelled` is a ONE-WAY latch — once the auto
/// advance is cancelled inside a chapter it never restarts there. Both reset
/// on a scene/target change, and both reset when the timeline rewinds (replay,
/// keyframe seek, window rebuild): the chapter is no longer "played through".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PonderChapterCompletion {
    pub finished: bool,
    pub cancelled: bool,
}

impl PonderChapterCompletion {
    pub fn complete(&mut self) {
        self.finished = true;
    }

    /// Any key, a pause, or the pointer reaching the next-chapter button.
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    /// Scene or target changed, or the timeline rewound.
    pub fn reset(&mut self) {
        self.finished = false;
        self.cancelled = false;
    }

    /// `isAutoAdvancing` verbatim: the countdown runs only when the chapter
    /// finished, a next scene exists, the lesson is not paused, the latch is
    /// not set, and the stage is not leaving.
    pub fn is_auto_advancing(&self, has_next_scene: bool, is_paused: bool, is_leaving: bool) -> bool {
        self.finished && has_next_scene && !is_paused && !self.cancelled && !is_leaving
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_x_clamps_into_viewport() {
        // Centered pointer: follows with the offset.
        assert_eq!(ponder_hint_x(500.0, 1280.0, 160.0), 512.0);
        // Right edge: clamped to viewport - width - margin.
        assert_eq!(ponder_hint_x(1200.0, 1280.0, 160.0), 1112.0);
        // Left edge: never below the margin.
        assert_eq!(ponder_hint_x(-20.0, 1280.0, 160.0), 8.0);
    }

    #[test]
    fn hint_y_flips_above_near_bottom() {
        // Room below: follows.
        assert_eq!(ponder_hint_y(300.0, 800.0, 32.0), 312.0);
        // Pointer at 780 with a 32px capsule in an 800px viewport: below would
        // be 792 > max 760, so it flips above: 780 - 12 - 32 = 736.
        assert_eq!(ponder_hint_y(780.0, 800.0, 32.0), 736.0);
        // Even the flip is clamped at the top margin.
        assert_eq!(ponder_hint_y(30.0, 800.0, 32.0), 42.0, "fits below, no flip");
    }

    #[test]
    fn measured_width_includes_hold_growth() {
        assert_eq!(ponder_hint_measured_width(160.0, 40.0, 72.0), 192.0);
        assert_eq!(ponder_hint_measured_width(160.0, 72.0, 40.0), 160.0, "never shrinks");
    }

    #[test]
    fn chapter_completion_machine() {
        let mut completion = PonderChapterCompletion::default();
        assert!(!completion.is_auto_advancing(true, false, false), "not finished");

        completion.complete();
        assert!(completion.is_auto_advancing(true, false, false));
        assert!(!completion.is_auto_advancing(false, false, false), "no next scene");
        assert!(!completion.is_auto_advancing(true, true, false), "paused");
        assert!(!completion.is_auto_advancing(true, false, true), "leaving");

        completion.cancel();
        assert!(!completion.is_auto_advancing(true, false, false), "latch is one-way");
        // Completing again does not clear the latch.
        completion.complete();
        assert!(!completion.is_auto_advancing(true, false, false));

        // Rewind or scene change resets both.
        completion.reset();
        assert!(!completion.finished && !completion.cancelled);
        completion.complete();
        assert!(completion.is_auto_advancing(true, false, false));
    }

    #[test]
    fn constants_match_upstream() {
        assert_eq!(PONDER_AUTO_ADVANCE_MS, 2000);
        assert!((PONDER_HIGHLIGHT_MAX_OPACITY - 0.3).abs() < 1e-9);
        assert_eq!(PONDER_HINT_CURSOR_OFFSET_PX, 12.0);
        assert_eq!(PONDER_HINT_VIEWPORT_MARGIN_PX, 8.0);
    }
}
