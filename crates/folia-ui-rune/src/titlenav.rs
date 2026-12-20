//! The track title navigator's display state machine, ported from Electron
//! `useTrackTitlePreview.ts`. Pure logic: time is milliseconds passed in.
//!
//! Three behaviors, exact:
//!
//! 1. **Preview**: pointer in the side zones shows the neighbor title at reduced
//!    opacity (PREVIEW_OPACITY 0.55 in the view, not here).
//! 2. **Confirm window** (`SWITCH_CONFIRM_MS` 1100): after a track switch the new
//!    title shows alone — no preview — until the window ends; rapid re-clicks
//!    restart it, so fast skipping reads each title in turn.
//! 3. **Optimistic takeover**: clicking an arrow immediately adopts the previewed
//!    title as the display title; when the real title arrives matching the
//!    prediction, no enter animation plays (`enter_seq` does not increment) —
//!    the text was already on screen. Only a missed prediction slides in.

/// `SWITCH_CONFIRM_MS` upstream.
pub const SWITCH_CONFIRM_MS: u64 = 1100;
/// `SLIDE_PX` upstream — the directional enter displacement.
pub const SLIDE_PX: f32 = 14.0;
/// `PREVIEW_OPACITY` upstream.
pub const PREVIEW_OPACITY: f32 = 0.55;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NavSide {
    Prev,
    #[default]
    Next,
}

#[derive(Clone, Debug, Default)]
pub struct TrackTitlePreview {
    hover_side: Option<NavSide>,
    /// Confirm window deadline; rapid clicks re-arm it.
    confirm_until: Option<u64>,
    enter_seq: u64,
    pending_title: Option<String>,
    /// The last preview text, kept while it fades out (upstream shownPreview).
    shown_preview: String,
    last_side: NavSide,
    last_track_key: String,
}

impl TrackTitlePreview {
    pub fn new(track_key: &str) -> Self {
        Self {
            last_track_key: track_key.to_string(),
            last_side: NavSide::Next,
            ..Self::default()
        }
    }

    /// Pointer entered a side zone.
    pub fn enter_zone(&mut self, side: NavSide) {
        self.hover_side = Some(side);
    }

    pub fn leave_zone(&mut self) {
        self.hover_side = None;
    }

    /// Arrow clicked: adopt the target title optimistically and open the window.
    pub fn begin_switch(&mut self, side: NavSide, prev_title: Option<&str>, next_title: Option<&str>, now_ms: u64) {
        self.last_side = side;
        self.pending_title = match side {
            NavSide::Prev => prev_title,
            NavSide::Next => next_title,
        }
        .map(str::to_string);
        self.confirm_until = Some(now_ms + SWITCH_CONFIRM_MS);
    }

    /// The real track identity changed (or first frame). Returns nothing; the
    /// enter sequence increments only when the prediction missed.
    pub fn track_changed(&mut self, track_key: &str, title: &str, now_ms: u64) {
        if self.last_track_key == track_key {
            return;
        }
        self.last_track_key = track_key.to_string();
        if self.pending_title.as_deref() != Some(title) {
            self.enter_seq += 1;
        }
        self.pending_title = None;
        self.confirm_until = Some(now_ms + SWITCH_CONFIRM_MS);
    }

    /// Time progresses: close an expired confirm window. Returns true on change.
    pub fn step(&mut self, now_ms: u64) -> bool {
        if let Some(until) = self.confirm_until {
            if now_ms >= until {
                self.confirm_until = None;
                return true;
            }
        }
        false
    }

    /// The next wake the machine needs, if any.
    pub fn next_deadline(&self) -> Option<u64> {
        self.confirm_until
    }

    fn is_confirming(&self, now_ms: u64) -> bool {
        self.confirm_until.is_some_and(|until| now_ms < until)
    }

    /// What the title row displays — the optimistic title while pending, else
    /// the real one.
    pub fn display_title<'a>(&'a self, real_title: &'a str) -> &'a str {
        self.pending_title.as_deref().unwrap_or(real_title)
    }

    /// The preview title, suppressed during the confirm window and when disabled.
    pub fn preview_title<'a>(
        &mut self,
        prev_title: Option<&'a str>,
        next_title: Option<&'a str>,
        disabled: bool,
        now_ms: u64,
    ) -> Option<&'a str> {
        let neighbor = match self.hover_side {
            Some(NavSide::Prev) => prev_title,
            Some(NavSide::Next) => next_title,
            None => None,
        };
        let preview = if disabled || self.is_confirming(now_ms) { None } else { neighbor };
        if let Some(p) = preview {
            self.shown_preview = p.to_string();
        }
        preview
    }

    /// The last preview text for the fade-out layer.
    pub fn shown_preview(&self) -> &str {
        &self.shown_preview
    }

    /// The enter animation key — increments only on unpredicted title changes.
    pub fn enter_seq(&self) -> u64 {
        self.enter_seq
    }

    /// Directional enter displacement: positive slides in from the right.
    pub fn slide(&self) -> f32 {
        match self.last_side {
            NavSide::Next => SLIDE_PX,
            NavSide::Prev => -SLIDE_PX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_suppressed_during_confirm_window() {
        let mut m = TrackTitlePreview::new("a");
        m.enter_zone(NavSide::Next);
        assert_eq!(m.preview_title(Some("p"), Some("n"), false, 0), Some("n"));
        m.begin_switch(NavSide::Next, Some("p"), Some("n"), 100);
        // Inside the window: no preview.
        assert_eq!(m.preview_title(Some("p"), Some("n"), false, 200), None);
        // Window ends at 1200: preview resumes while the pointer still hovers.
        assert!(m.step(1200));
        assert_eq!(m.preview_title(Some("p"), Some("n"), false, 1200), Some("n"));
    }

    #[test]
    fn rapid_clicks_restart_the_window() {
        let mut m = TrackTitlePreview::new("a");
        m.begin_switch(NavSide::Next, None, Some("n"), 0);
        m.begin_switch(NavSide::Next, None, Some("n2"), 1000);
        // Would have expired at 1100 without the restart; the restart ends at 2100.
        assert!(m.is_confirming(1500));
        assert!(!m.step(1500));
        assert!(m.step(2100));
    }

    #[test]
    fn optimistic_takeover_skips_enter_animation_when_prediction_hits() {
        let mut m = TrackTitlePreview::new("a");
        assert_eq!(m.enter_seq(), 0);
        m.begin_switch(NavSide::Next, Some("p"), Some("n"), 0);
        // The display title immediately is the prediction.
        assert_eq!(m.display_title("old"), "n");
        // The real title arrives matching: no enter animation.
        m.track_changed("b", "n", 10);
        assert_eq!(m.enter_seq(), 0);
        assert_eq!(m.display_title("n"), "n");
    }

    #[test]
    fn missed_prediction_slides_in() {
        let mut m = TrackTitlePreview::new("a");
        m.begin_switch(NavSide::Next, Some("p"), Some("n"), 0);
        // FM pulled a different track: prediction missed.
        m.track_changed("b", "surprise", 10);
        assert_eq!(m.enter_seq(), 1);
    }

    #[test]
    fn shown_preview_survives_fadeout() {
        let mut m = TrackTitlePreview::new("a");
        m.enter_zone(NavSide::Prev);
        assert_eq!(m.preview_title(Some("p"), Some("n"), false, 0), Some("p"));
        m.leave_zone();
        assert_eq!(m.preview_title(Some("p"), Some("n"), false, 0), None);
        assert_eq!(m.shown_preview(), "p");
    }

    #[test]
    fn slide_direction_follows_last_side() {
        let mut m = TrackTitlePreview::new("a");
        m.begin_switch(NavSide::Next, None, None, 0);
        assert_eq!(m.slide(), SLIDE_PX);
        m.begin_switch(NavSide::Prev, None, None, 0);
        assert_eq!(m.slide(), -SLIDE_PX);
    }
}
