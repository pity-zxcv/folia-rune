//! The scene's drag-to-look machine, exact port of `sceneSignals.ts`'s
//! `trackLook` — the input every scene shares upstream.
//!
//! Constants and semantics verified against the upstream source:
//! - DRAG_START_PX 5: a press must travel 5px before it becomes a drag
//!   (sceneSignals.ts l125)
//! - LOOK_PER_PX = 0.18° in radians per CSS pixel — "across half a wide window
//!   is about half a turn" (l127-128)
//! - right looks right and up looks up: yaw and pitch are left/up positive, so
//!   both decrement by the drag delta (l172-174)
//! - `look()` is a delta read: the accumulated turn resets when consumed
//!   (l200-204), so the cinema's per-frame input is the turn since the last frame
//! - a press that never reaches 5px stays a click and turns nothing; the click
//!   after a drag is swallowed upstream (click routing is the host's concern)

/// sceneSignals.ts l125.
pub const DRAG_START_PX: f64 = 5.0;
/// sceneSignals.ts l127-128: 0.18 degrees per pixel, in radians.
pub const LOOK_PER_PX: f64 = (0.18 * std::f64::consts::PI) / 180.0;

#[derive(Debug, Default)]
pub struct LookTracker {
    /// Total press-relative travel last consumed, while a drag is active.
    last: Option<(f64, f64)>,
    dragging: bool,
    /// Unconsumed turn, read out per frame by `take`.
    yaw: f64,
    pitch: f64,
}

impl LookTracker {
    /// The drag begins (rune's press phase). `dx`/`dy` are the press-relative
    /// travel the rune drag event carries — zero at the press itself.
    pub fn press(&mut self) {
        self.last = Some((0.0, 0.0));
        self.dragging = false;
    }

    /// Pointer move with the press-relative travel, as rune's Drag dx/dy carry it.
    /// Returns whether this move is part of an active look drag — the host uses it
    /// to swallow the click when the press ends (upstream's swallowClick).
    pub fn drag(&mut self, dx: f64, dy: f64) -> bool {
        let Some((mut lx, mut ly)) = self.last else { return false };
        if !self.dragging {
            if (dx * dx + dy * dy).sqrt() < DRAG_START_PX {
                return false;
            }
            self.dragging = true;
            // The whole travel so far turns at once — upstream's first move past
            // the threshold applies its full dx/dy from the press point, since its
            // press.x/y were the down coordinates. lx/ly start at 0 for exactly this.
        }
        let ddx = dx - lx;
        let ddy = dy - ly;
        // Right looks right and up looks up (yaw/pitch left/up positive).
        self.yaw -= ddx * LOOK_PER_PX;
        self.pitch -= ddy * LOOK_PER_PX;
        lx = dx;
        ly = dy;
        self.last = Some((lx, ly));
        true
    }

    /// The press ends. Returns whether it was a drag — the host swallows the click.
    pub fn end(&mut self) -> bool {
        let was = self.dragging;
        self.last = None;
        self.dragging = false;
        was
    }

    /// Whether a drag is active — upstream's cursor/capture state.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// `look()`: the turn since the last read, resetting the accumulator.
    pub fn take(&mut self) -> (f64, f64) {
        let out = (self.yaw, self.pitch);
        self.yaw = 0.0;
        self.pitch = 0.0;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_threshold_travel_turns_nothing() {
        let mut t = LookTracker::default();
        t.press();
        assert!(!t.drag(3.0, 3.0)); // hypot 4.24 < 5
        assert_eq!(t.take(), (0.0, 0.0));
        assert!(!t.end());
    }

    #[test]
    fn crossing_the_threshold_applies_the_full_travel() {
        let mut t = LookTracker::default();
        t.press();
        assert!(t.drag(6.0, 0.0));
        let (yaw, pitch) = t.take();
        // Rightward drag (positive dx) turns left-positive yaw negative.
        assert!((yaw - (-6.0 * LOOK_PER_PX)).abs() < 1e-12);
        assert_eq!(pitch, 0.0);
        assert!(t.end());
    }

    #[test]
    fn increments_accumulate_per_move_not_per_press() {
        let mut t = LookTracker::default();
        t.press();
        t.drag(6.0, 0.0);
        t.drag(10.0, 4.0);
        let (yaw, pitch) = t.take();
        assert!((yaw - (-10.0 * LOOK_PER_PX)).abs() < 1e-12);
        assert!((pitch - (-4.0 * LOOK_PER_PX)).abs() < 1e-12);
    }

    #[test]
    fn take_is_a_delta_read() {
        let mut t = LookTracker::default();
        t.press();
        t.drag(6.0, 0.0);
        t.take();
        assert_eq!(t.take(), (0.0, 0.0));
    }

    #[test]
    fn drag_across_presses_does_not_leak() {
        let mut t = LookTracker::default();
        t.press();
        t.drag(6.0, 0.0);
        t.end();
        t.press();
        // A fresh press starts from zero travel — no continuation of the last drag.
        assert!(!t.drag(2.0, 0.0));
        assert!(t.drag(6.0, 0.0));
    }
}
