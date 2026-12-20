//! The measured-height unfold motion of the player panel, as a host-agnostic driver.
//! Upstream pairs framer-motion's `kitTransition('unfold'|'move')` (settings/kit/motion.ts)
//! with the measured content height of `useMeasuredSize` (panelTab/shell/PanelShell.tsx):
//! enter/exit run opacity+scale from `away = {opacity: 0, scale: 0.92}` toward the resting
//! state, and the body height follows each new measurement with the unfold easing. Time and
//! measurements are injected; the bezier is the framer solver already in collection.rs.

use crate::collection::framer_cubic_bezier;
use crate::settings_pure::{KIT_EASE_OUT, KIT_MOVE, KIT_UNFOLD};

/// Where the surface comes from and goes back to (PanelShell.tsx).
pub const PANEL_AWAY_SCALE: f64 = 0.92;

/// framer-style retargeting tween: a new target restarts the ease from the current
/// value, so a chain of measurements does not jump. Reduced motion zeroes the duration,
/// which lands every frame exactly on the target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    pub from: f64,
    pub to: f64,
    pub started_s: f64,
    pub duration_s: f64,
}

impl Tween {
    pub fn new(from: f64, to: f64, started_s: f64, duration_s: f64, reduced: bool) -> Self {
        Tween { from, to, started_s, duration_s: if reduced { 0.0 } else { duration_s } }
    }

    /// `t` eased with the kit's out-bezier; a zero-duration tween is complete immediately.
    pub fn progress(&self, now_s: f64) -> f64 {
        if self.duration_s <= 0.0 {
            return 1.0;
        }
        (now_s - self.started_s).max(0.0).min(self.duration_s) / self.duration_s
    }

    pub fn value(&self, now_s: f64) -> f64 {
        let x = self.progress(now_s);
        if x >= 1.0 {
            return self.to;
        }
        let eased = framer_cubic_bezier(KIT_EASE_OUT[0], KIT_EASE_OUT[1], KIT_EASE_OUT[2], KIT_EASE_OUT[3], x);
        self.from + (self.to - self.from) * eased
    }

    pub fn is_complete(&self, now_s: f64) -> bool {
        self.progress(now_s) >= 1.0
    }

    /// framer retarget: continue from wherever the tween currently is.
    pub fn retarget(&self, to: f64, now_s: f64, duration_s: f64, reduced: bool) -> Self {
        Tween::new(self.value(now_s), to, now_s, duration_s, reduced)
    }
}

/// The panel surface's measured-height motion: one tween for the body height, plus the
/// enter/exit envelope (opacity+scale). Heights come from the host's layout measurement
/// of the tab content; `None` measurements upstream read as 0 until the first paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnfoldMotion {
    pub height: Tween,
    pub envelope: Tween,
    pub phase: UnfoldPhase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnfoldPhase {
    Entering,
    Open,
    Exiting,
    Closed,
}

impl UnfoldMotion {
    /// The surface enters from `away` toward open, height starting at its first target.
    pub fn enter(target_height: f64, now_s: f64, reduced: bool) -> Self {
        UnfoldMotion {
            height: Tween::new(target_height, target_height, now_s, 0.0, true),
            envelope: Tween::new(0.0, 1.0, now_s, KIT_UNFOLD, reduced),
            phase: UnfoldPhase::Entering,
        }
    }

    /// A new measured height: the body follows with the unfold duration.
    pub fn measure(&mut self, height: f64, now_s: f64, reduced: bool) {
        if (self.height.to - height).abs() < f64::EPSILON {
            return;
        }
        self.height = self.height.retarget(height, now_s, KIT_UNFOLD, reduced);
    }

    /// The exit runs the envelope back to `away` with the (shorter) move duration.
    pub fn exit(&mut self, now_s: f64, reduced: bool) {
        self.envelope = self.envelope.retarget(0.0, now_s, KIT_MOVE, reduced);
        self.phase = UnfoldPhase::Exiting;
    }

    /// Advance the phase machine: Entering completes into Open, Exiting into Closed.
    pub fn tick(&mut self, now_s: f64) {
        if self.envelope.is_complete(now_s) {
            self.phase = match self.phase {
                UnfoldPhase::Entering => UnfoldPhase::Open,
                UnfoldPhase::Exiting => UnfoldPhase::Closed,
                phase => phase,
            };
        }
    }

    /// What the host draws: opacity/scale of the surface envelope and the body height.
    /// Entering at envelope t=0 is `away` exactly; the scale eases from 0.92 to 1.
    pub fn frame(&self, now_s: f64) -> UnfoldFrame {
        let t = self.envelope.value(now_s);
        UnfoldFrame {
            opacity: t,
            scale: PANEL_AWAY_SCALE + (1.0 - PANEL_AWAY_SCALE) * t,
            body_height: self.height.value(now_s),
            gone: self.phase == UnfoldPhase::Closed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnfoldFrame {
    pub opacity: f64,
    pub scale: f64,
    pub body_height: f64,
    /// The exit has completed: the host unmounts the surface.
    pub gone: bool,
}
