// Port of machi/scenes/kowloon/hologram.ts — the alley hologram: a projector on the ground
// throwing a faint beam upward, a translucent panel floating at its top writing the next
// line (or this line's translation when there is no next, or the title card's song and
// artist). Additive, no depth write: scan lines, a bright band sweeping upward, a thin frame
// with corner notches, occasional flicker, and a horizontal tear when the text changes.
// Daylight washes it out. The shaders are GPU-milestone work; the text resolution, the
// switch state machine and the paint layout are pure and ported here.

use folia_core::Line;

/// What the panel writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HologramText {
    pub label: String,
    pub text: String,
}

/// The board target the hologram mirrors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HologramTarget {
    Line(usize),
    Card,
}

/// What the panel writes: the next line; when there is none, this line's translation; on
/// the title card, the song and artist.
pub fn resolve_hologram_text(target: HologramTarget, lines: &[Line], title: &str, artist: &str) -> HologramText {
    let title = if title.is_empty() { "KOWLOON" } else { title };
    if let HologramTarget::Line(index) = target {
        if let Some(next) = lines.iter().skip(index + 1).find(|line| !line.text.trim().is_empty()) {
            return HologramText { label: "NEXT".to_string(), text: next.text.trim().to_string() };
        }
        if let Some(translation) =
            lines.get(index).and_then(|line| line.translation.as_deref()).map(str::trim).filter(|t| !t.is_empty())
        {
            return HologramText { label: "TRANSLATION".to_string(), text: translation.to_string() };
        }
    }
    HologramText {
        label: "NOW PLAYING".to_string(),
        text: if artist.is_empty() { title.to_string() } else { format!("{title} — {artist}") },
    }
}

/// The texture resolution and the tear duration.
pub const TEXTURE_WIDTH: u32 = 1024;
pub const TEXTURE_HEIGHT: u32 = 376;
pub const SWITCH_SECONDS: f64 = 0.35;

/// The text-switch state machine: the tear glitch envelope and when the pending paint lands.
/// Glitch is a half-sine; the new text paints once t crosses 0.4. Static mode finishes the
/// switch in one frame.
#[derive(Debug, Clone)]
pub struct HologramSwitch {
    elapsed: f64,
    pending: bool,
}

impl HologramSwitch {
    pub fn new() -> Self {
        HologramSwitch { elapsed: SWITCH_SECONDS, pending: false }
    }

    /// Start a text change. Immediate paints at once with no tear.
    pub fn begin(&mut self, immediate: bool) {
        self.pending = !immediate;
        self.elapsed = if immediate { SWITCH_SECONDS } else { 0.0 };
    }

    /// Advance one frame. Returns (glitch, should_paint_pending): paint the pending text the
    /// first frame the envelope crosses 0.4.
    pub fn tick(&mut self, delta: f64, static_mode: bool) -> (f64, bool) {
        if self.elapsed >= SWITCH_SECONDS {
            return (0.0, false);
        }
        self.elapsed += if static_mode { SWITCH_SECONDS } else { delta.max(1.0 / 120.0) };
        let t = (self.elapsed / SWITCH_SECONDS).min(1.0);
        let paint = self.pending && t >= 0.4;
        if paint {
            self.pending = false;
        }
        let glitch = if t >= 1.0 { 0.0 } else { (std::f64::consts::PI * t).sin() };
        (glitch, paint)
    }

    /// Whether a switch is still animating — paused scenes keep producing frames.
    pub fn busy(&self) -> bool {
        self.elapsed < SWITCH_SECONDS
    }
}

impl Default for HologramSwitch {
    fn default() -> Self {
        Self::new()
    }
}

/// The paint layout for one text: the monospace label top-left at 10% height, then one or
/// two rows centred at 58% height, spacing 1.18em. Two rows shrink the type a notch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HologramPaint {
    pub label_px: f64,
    pub label_x: f64,
    pub label_y: f64,
    pub text_px: f64,
    pub rows_center_y: f64,
    pub row_step: f64,
}

pub fn paint_layout(row_count: usize) -> HologramPaint {
    let width = TEXTURE_WIDTH as f64;
    let height = TEXTURE_HEIGHT as f64;
    let px = if row_count > 1 { height * 0.28 } else { height * 0.3 };
    HologramPaint {
        label_px: height * 0.1,
        label_x: width * 0.05,
        label_y: height * 0.14,
        text_px: px,
        rows_center_y: height * 0.58,
        row_step: px * 1.18,
    }
}

/// The y position of row `index` out of `count`.
pub fn row_y(layout: &HologramPaint, index: usize, count: usize) -> f64 {
    layout.rows_center_y + (index as f64 - (count as f64 - 1.0) / 2.0) * layout.row_step
}

/// The beam trapezoid: from the lens up to the panel's lower edge, two crossed planes so it
/// reads from every angle. Returns the four corners (lens left/right, top right/left) in
/// beam-local coordinates.
pub fn beam_geometry(lens_half: f64, panel_half_width: f64, rise: f64) -> [[f64; 3]; 4] {
    [[-lens_half, 0.0, 0.0], [lens_half, 0.0, 0.0], [panel_half_width, rise, 0.0], [-panel_half_width, rise, 0.0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, translation: Option<&str>) -> Line {
        Line { text: text.to_string(), translation: translation.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn next_line_wins() {
        let lines = vec![line("今の歌詞", None), line("次の歌詞", None)];
        let text = resolve_hologram_text(HologramTarget::Line(0), &lines, "曲", "歌手");
        assert_eq!(text.label, "NEXT");
        assert_eq!(text.text, "次の歌詞");
    }

    #[test]
    fn translation_fills_the_last_line() {
        let lines = vec![line("最後の歌詞", Some("the last words"))];
        let text = resolve_hologram_text(HologramTarget::Line(0), &lines, "曲", "歌手");
        assert_eq!(text.label, "TRANSLATION");
        assert_eq!(text.text, "the last words");
    }

    #[test]
    fn card_shows_now_playing() {
        let text = resolve_hologram_text(HologramTarget::Card, &[], "夜の歌", "歌手名");
        assert_eq!(text.label, "NOW PLAYING");
        assert_eq!(text.text, "夜の歌 — 歌手名");
    }

    #[test]
    fn blank_lines_are_skipped() {
        let lines = vec![line("今", None), line("  ", None), line("本当の次", None)];
        let text = resolve_hologram_text(HologramTarget::Line(0), &lines, "曲", "歌手");
        assert_eq!(text.text, "本当の次");
    }

    #[test]
    fn glitch_is_a_half_sine() {
        let mut switch = HologramSwitch::new();
        switch.begin(false);
        let mut peak = 0.0f64;
        let mut painted = false;
        for _ in 0..40 {
            let (glitch, paint) = switch.tick(1.0 / 60.0, false);
            peak = peak.max(glitch);
            painted |= paint;
        }
        assert!(painted, "the pending text eventually paints");
        assert!(peak > 0.9, "the envelope peaks near 1: {peak}");
        assert!(!switch.busy(), "and finishes");
    }

    #[test]
    fn paint_waits_until_t_04() {
        let mut switch = HologramSwitch::new();
        switch.begin(false);
        let (g1, paint1) = switch.tick(0.05, false);
        assert!(!paint1, "too early: t={}", 0.05 / SWITCH_SECONDS);
        assert!(g1 > 0.0, "but the tear has started");
    }

    #[test]
    fn immediate_skips_the_tear() {
        let mut switch = HologramSwitch::new();
        switch.begin(true);
        let (glitch, paint) = switch.tick(1.0 / 60.0, false);
        assert_eq!(glitch, 0.0);
        assert!(!paint, "nothing pending");
    }

    #[test]
    fn beam_spans_lens_to_panel() {
        let beam = beam_geometry(0.08, 1.5, 2.7);
        assert_eq!(beam[0][0], -0.08, "narrow at the lens");
        assert_eq!(beam[2][0], 1.5, "wide at the panel");
        assert_eq!(beam[2][1], 2.7, "rising the full height");
    }

    #[test]
    fn rows_centre_on_the_panel() {
        let layout = paint_layout(2);
        let top = row_y(&layout, 0, 2);
        let bottom = row_y(&layout, 1, 2);
        assert!((top + bottom) / 2.0 - layout.rows_center_y < 1e-9, "rows straddle the centre");
    }
}
