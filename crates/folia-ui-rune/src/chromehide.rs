//! The player chrome auto-hide machine, ported from Electron
//! `usePlayerChromeAutoHide.ts`. Pure logic: time in milliseconds passed in.
//!
//! Semantics exact:
//!
//! - three persisted modes cycle always-hidden → always-visible → auto-hide;
//! - auto-hide: pointer motion shows the chrome and re-arms a 3000ms timer;
//!   the pointer leaving the window or the window blurring hides it after 300ms;
//!   a held pointer suppresses hiding entirely; press down reveals immediately
//!   and cancels the timer, release shows and re-arms.

/// Motion-to-hide delay upstream.
pub const AUTO_HIDE_MS: u64 = 3000;
/// Left-window/blur-to-hide delay upstream.
pub const LEAVE_HIDE_MS: u64 = 300;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ChromeVisibilityMode {
    AlwaysHidden,
    #[default]
    AlwaysVisible,
    AutoHide,
}

impl ChromeVisibilityMode {
    /// `getNextPlayerChromeVisibilityMode` — the cycle order.
    pub fn cycle(self) -> Self {
        match self {
            Self::AlwaysHidden => Self::AlwaysVisible,
            Self::AlwaysVisible => Self::AutoHide,
            Self::AutoHide => Self::AlwaysHidden,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChromeAutoHide {
    pub mode: ChromeVisibilityMode,
    hidden: bool,
    hide_at: Option<u64>,
    pointer_held: bool,
}

impl ChromeAutoHide {
    /// A machine in the given mode — the rest starts at rest.
    pub fn with_mode(mode: ChromeVisibilityMode) -> Self {
        Self { mode, ..Default::default() }
    }

    /// Whether the chrome is hidden right now.
    pub fn hidden(&self) -> bool {
        match self.mode {
            ChromeVisibilityMode::AlwaysHidden => true,
            ChromeVisibilityMode::AlwaysVisible => false,
            ChromeVisibilityMode::AutoHide => self.hidden,
        }
    }

    fn schedule(&mut self, now_ms: u64, delay: u64) {
        if self.pointer_held {
            return;
        }
        self.hide_at = Some(now_ms + delay);
    }

    fn show_and_reset(&mut self, now_ms: u64) {
        self.hidden = false;
        self.schedule(now_ms, AUTO_HIDE_MS);
    }

    /// `handleMouseMove` — upstream throttles to one reset per animation frame,
    /// which only affects timer granularity, never the outcome.
    pub fn pointer_activity(&mut self, now_ms: u64) {
        if self.mode != ChromeVisibilityMode::AutoHide {
            return;
        }
        self.show_and_reset(now_ms);
    }

    /// `handlePointerDown`: reveal and cancel the hide timer while held.
    pub fn pointer_down(&mut self, now_ms: u64) {
        self.pointer_held = true;
        self.hide_at = None;
        if self.mode == ChromeVisibilityMode::AutoHide {
            self.hidden = false;
        }
        let _ = now_ms;
    }

    /// `handlePointerUp`: release re-arms the hide timer.
    pub fn pointer_up(&mut self, now_ms: u64) {
        self.pointer_held = false;
        if self.mode == ChromeVisibilityMode::AutoHide {
            self.show_and_reset(now_ms);
        }
    }

    /// `handleMouseOut`/`handleWindowBlur`: the pointer left the window — hide soon.
    pub fn pointer_left_window(&mut self, now_ms: u64) {
        if self.mode != ChromeVisibilityMode::AutoHide {
            return;
        }
        self.pointer_held = false;
        self.hide_at = Some(now_ms + LEAVE_HIDE_MS);
    }

    /// Time progresses: fire a due hide. Returns true on change.
    pub fn step(&mut self, now_ms: u64) -> bool {
        if self.mode != ChromeVisibilityMode::AutoHide {
            return false;
        }
        if let Some(hide_at) = self.hide_at {
            if now_ms >= hide_at {
                self.hide_at = None;
                if !self.hidden {
                    self.hidden = true;
                    return true;
                }
            }
        }
        false
    }

    pub fn next_deadline(&self) -> Option<u64> {
        if self.mode == ChromeVisibilityMode::AutoHide { self.hide_at } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auto() -> ChromeAutoHide {
        ChromeAutoHide { mode: ChromeVisibilityMode::AutoHide, ..Default::default() }
    }

    #[test]
    fn motion_shows_then_hides_after_three_seconds() {
        let mut m = auto();
        m.pointer_activity(1000);
        assert!(!m.hidden());
        assert!(!m.step(3999));
        assert!(m.step(4000)); // fires at exactly 4000
        assert!(m.hidden());
    }

    #[test]
    fn continuous_motion_never_hides() {
        let mut m = auto();
        m.pointer_activity(0);
        m.pointer_activity(2500);
        assert!(!m.step(3100));
        assert!(!m.hidden());
        assert!(m.step(5500));
        assert!(m.hidden());
    }

    #[test]
    fn held_pointer_suppresses_hiding() {
        let mut m = auto();
        m.pointer_activity(0);
        m.pointer_down(100);
        // Timer cancelled while held: no hide at 3000.
        assert!(!m.step(3100));
        assert!(!m.hidden());
        // Release re-arms from the release time.
        m.pointer_up(2000);
        assert!(!m.step(4999));
        assert!(m.step(5000));
        assert!(m.hidden());
    }

    #[test]
    fn leaving_the_window_hides_fast() {
        let mut m = auto();
        m.pointer_activity(0);
        m.pointer_left_window(100);
        assert!(m.step(400));
        assert!(m.hidden());
    }

    #[test]
    fn modes_short_circuit() {
        let mut m = ChromeAutoHide { mode: ChromeVisibilityMode::AlwaysHidden, ..Default::default() };
        assert!(m.hidden());
        m.pointer_activity(0);
        assert!(m.hidden());
        m.mode = ChromeVisibilityMode::AlwaysVisible;
        assert!(!m.hidden());
        assert_eq!(m.mode.cycle(), ChromeVisibilityMode::AutoHide);
        assert_eq!(ChromeVisibilityMode::AutoHide.cycle(), ChromeVisibilityMode::AlwaysHidden);
        assert_eq!(ChromeVisibilityMode::AlwaysHidden.cycle(), ChromeVisibilityMode::AlwaysVisible);
    }
}

// ---------------------------------------------------------------------------
// Idle cursor hide — useIdleCursorHide.ts. An idle clock of the cursor's own:
// hides after a spell without movement while the chrome stays visible. Same
// event shape as the chrome clock but independent of it: mousemove/wheel
// reveal + re-arm, a held pointer suppresses hiding, pointerup re-arms.

/// CURSOR_IDLE_HIDE_MS.
pub const CURSOR_IDLE_HIDE_MS: u64 = 3000;

pub struct IdleCursorHide {
    hidden: bool,
    deadline: Option<u64>,
    held: bool,
    enabled: bool,
}

impl IdleCursorHide {
    pub fn new(enabled: bool) -> Self {
        Self { hidden: false, deadline: None, held: false, enabled }
    }

    pub fn set_enabled(&mut self, enabled: bool, now: u64) {
        self.enabled = enabled;
        if enabled {
            self.reveal_and_rearm(now);
        } else {
            self.hidden = false;
            self.deadline = None;
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.enabled && self.hidden
    }

    fn reveal_and_rearm(&mut self, now: u64) {
        self.hidden = false;
        if self.held || !self.enabled {
            self.deadline = None;
        } else {
            self.deadline = Some(now + CURSOR_IDLE_HIDE_MS);
        }
    }

    /// mousemove / wheel — upstream rAF-throttles; the caller's frame cadence
    /// is the same throttle here.
    pub fn activity(&mut self, now: u64) {
        if self.enabled {
            self.reveal_and_rearm(now);
        }
    }

    pub fn pointer_down(&mut self) {
        self.held = true;
        self.hidden = false;
        self.deadline = None;
    }

    pub fn pointer_up(&mut self, now: u64) {
        self.held = false;
        if self.enabled {
            self.reveal_and_rearm(now);
        }
    }

    pub fn step(&mut self, now: u64) {
        if !self.enabled {
            return;
        }
        if let Some(deadline) = self.deadline {
            if now >= deadline {
                self.hidden = true;
                self.deadline = None;
            }
        }
    }

    pub fn next_deadline(&self) -> Option<u64> {
        self.deadline
    }
}

#[cfg(test)]
mod idle_tests {
    use super::*;

    #[test]
    fn hides_after_three_seconds_idle() {
        let mut m = IdleCursorHide::new(true);
        m.activity(0);
        m.step(CURSOR_IDLE_HIDE_MS - 1);
        assert!(!m.is_hidden());
        m.step(CURSOR_IDLE_HIDE_MS);
        assert!(m.is_hidden());
    }

    #[test]
    fn motion_reveals_and_rearms() {
        let mut m = IdleCursorHide::new(true);
        m.activity(0);
        m.step(CURSOR_IDLE_HIDE_MS);
        assert!(m.is_hidden());
        m.activity(CURSOR_IDLE_HIDE_MS);
        assert!(!m.is_hidden());
        m.step(CURSOR_IDLE_HIDE_MS * 2 - 1);
        assert!(!m.is_hidden(), "re-armed at the motion time");
    }

    #[test]
    fn held_pointer_suppresses() {
        let mut m = IdleCursorHide::new(true);
        m.activity(0);
        m.pointer_down();
        m.step(CURSOR_IDLE_HIDE_MS + 100);
        assert!(!m.is_hidden());
        m.pointer_up(CURSOR_IDLE_HIDE_MS + 100);
        m.step(CURSOR_IDLE_HIDE_MS * 2 + 100 - 1);
        assert!(!m.is_hidden());
        m.step(CURSOR_IDLE_HIDE_MS * 2 + 100);
        assert!(m.is_hidden());
    }

    #[test]
    fn disabled_never_hides() {
        let mut m = IdleCursorHide::new(false);
        m.activity(0);
        m.step(100_000);
        assert!(!m.is_hidden());
    }
}
