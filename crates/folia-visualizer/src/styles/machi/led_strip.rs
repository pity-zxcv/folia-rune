// Port of machi/engine/ledStrip.ts — the LED dot-matrix ticker (the fascia strip, taxi roof
// lights) as pure logic: the strip text is painted once into a long black canvas, a shader
// samples it as dots in LED color and scrolls it sideways. This module carries the scroll,
// window and brightness math; the fragment shader design rides along as documentation for
// the GPU port (dot-matrix mask: circular cells, off-dots read as near-black bumps).

pub const TEXTURE_WIDTH: f64 = 4096.0;
pub const TEXTURE_HEIGHT: f64 = 96.0;

/// The strip's state: content only repaints on change, per frame only the scroll advances.
pub struct LedStripState {
    text: String,
    scroll: f64,
    /// Fraction of the texture the painted text uses.
    used: f64,
    /// Visible window width as a fraction of the loop length.
    window: f64,
}

impl LedStripState {
    pub fn new() -> Self {
        LedStripState { text: String::new(), scroll: 0.0, used: 1.0, window: 0.3 }
    }

    /// The painted width in pixels comes from the raster pass; the shader uniforms derive
    /// here. `dots` is the vertical dot count, `aspect` the strip's width/height in metres.
    pub fn set_text(&mut self, text: &str, painted_width: f64, dots: f64, aspect: f64) -> bool {
        if text == self.text {
            return false;
        }
        self.text = text.to_string();
        self.used = painted_width / TEXTURE_WIDTH;
        // One dot spans height/dots pixels of the strip: the visible window's share of the loop.
        self.window = ((dots * aspect).floor() * (TEXTURE_HEIGHT / dots) / painted_width.max(1.0)).min(4.0);
        true
    }

    /// Content invalidation (theme or font change): the next set_text repaints for sure.
    pub fn invalidate(&mut self) {
        self.text.clear();
    }

    pub fn has_text(&self) -> bool {
        !self.text.is_empty()
    }

    /// Advance the scroll: 70 px/s scaled by the speed knob (faster in the chorus), zero in
    /// static mode; wraps modulo the loop. Returns the shader's scroll uniform.
    pub fn update(&mut self, delta: f64, speed_scale: f64, static_mode: bool) -> f64 {
        let speed = if static_mode { 0.0 } else { 70.0 } * speed_scale;
        let used_px = self.used * TEXTURE_WIDTH;
        self.scroll = (self.scroll + delta * speed / used_px.max(1.0)) % 1.0;
        self.scroll
    }

    /// The brightness uniform: audio lifts the dots a touch.
    pub fn brightness(audio: f64) -> f64 {
        0.9 + 0.2 * audio
    }

    pub fn scroll(&self) -> f64 {
        self.scroll
    }

    pub fn window(&self) -> f64 {
        self.window
    }

    pub fn used(&self) -> f64 {
        self.used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_text_never_repaints() {
        let mut strip = LedStripState::new();
        assert!(strip.set_text("NEXT ▸ hello", 2000.0, 18.0, 3.0), "first paint");
        assert!(!strip.set_text("NEXT ▸ hello", 2000.0, 18.0, 3.0), "same text skips the raster");
        strip.invalidate();
        assert!(strip.set_text("NEXT ▸ hello", 2000.0, 18.0, 3.0), "invalidated repaints");
    }

    #[test]
    fn scroll_advances_and_wraps() {
        let mut strip = LedStripState::new();
        strip.set_text("test", 2000.0, 18.0, 3.0);
        let first = strip.update(0.1, 1.0, false);
        assert!(first > 0.0, "moving");
        // Wraps below 1.
        for _ in 0..100000 {
            strip.update(0.1, 1.0, false);
        }
        assert!((0.0..1.0).contains(&strip.scroll()), "modulo the loop");
    }

    #[test]
    fn static_mode_freezes_the_scroll() {
        let mut strip = LedStripState::new();
        strip.set_text("test", 2000.0, 18.0, 3.0);
        strip.update(0.5, 1.0, false);
        let at = strip.scroll();
        strip.update(0.5, 1.0, true);
        assert_eq!(strip.scroll(), at, "a frozen frame");
    }

    #[test]
    fn brightness_follows_audio() {
        assert_eq!(LedStripState::brightness(0.0), 0.9);
        assert!((LedStripState::brightness(1.0) - 1.1).abs() < 1e-9);
    }

    #[test]
    fn window_depends_on_dot_geometry() {
        let mut strip = LedStripState::new();
        strip.set_text("test", 2000.0, 18.0, 3.0);
        // floor(18*3)=54 dots across; each spans 96/18 px; over 2000 painted px.
        let expected: f64 = (54.0_f64 * (96.0 / 18.0) / 2000.0).min(4.0);
        assert!((strip.window() - expected).abs() < 1e-9);
    }
}
