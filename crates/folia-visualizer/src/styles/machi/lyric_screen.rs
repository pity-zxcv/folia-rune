// Port of machi/engine/lyricScreen.ts — the karaoke LED screen's driving logic: a small pool
// of pre-painted board textures (current line, next line preheated, the outgoing one during a
// switch), each half unsung/half sung, the shader cutting between them at the reveal point.
// This module carries the pool, the signal-switch state machine and the per-frame uniform
// math; the raster hooks and the GPU material land in their own layers.

use super::board_layout::{BoardBox, BoardLayout, MachiMeasure, layout_board_line, resolve_board_reveal};
use super::director::BoardTarget;
use folia_core::Line;

/// Texture width of each half of the board paint; height follows the face's aspect.
pub const TEXTURE_WIDTH: f64 = 1280.0;
/// The signal switch on a line change, in seconds.
pub const SWITCH_SECONDS: f64 = 0.3;
/// Horizontal pixel cells (vertical follows the aspect, cells are square).
pub const CELLS_X: f64 = 150.0;
/// The brightest channel clamps here: dark-board glyphs barely kiss the bloom threshold, a
/// light board's ground stays out of bloom entirely.
pub const PEAK_DARK: f64 = 0.95;
pub const PEAK_LIGHT: f64 = 0.8;
pub const POOL_SIZE: usize = 3;

/// One pre-painted board in the pool.
pub struct Slot {
    pub key: String,
    pub layout: Option<BoardLayout>,
    /// Monotonic use counter standing in for performance.now — only ordering matters.
    pub used_at: u64,
}

/// What a frame needs to know: everything the shader uniforms carry, derived here.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenUniforms {
    pub reveal: [f64; 3],
    pub row_bottom: [f64; 3],
    pub lit_gain: f64,
    pub unlit_gain: f64,
    pub bright: f64,
    pub peak: f64,
    pub glitch: f64,
    /// Which pool slot is current — the raster layer maps it to a texture.
    pub slot_index: Option<usize>,
}

/// The screen's runtime state: pool, current and pending slots, the switch animation.
pub struct LyricScreen {
    pub pool: Vec<Slot>,
    slot: Option<usize>,
    pending: Option<usize>,
    switch_elapsed: f64,
    target: Option<BoardTarget>,
    chorus_glow: f64,
    clock: u64,
}

fn slot_key(target: BoardTarget, show_text: bool) -> String {
    match target {
        BoardTarget::Line(index) if show_text => format!("line:{index}"),
        _ => "card".to_string(),
    }
}

impl LyricScreen {
    pub fn new() -> Self {
        LyricScreen {
            pool: (0..POOL_SIZE).map(|_| Slot { key: String::new(), layout: None, used_at: 0 }).collect(),
            slot: None,
            pending: None,
            switch_elapsed: SWITCH_SECONDS,
            target: None,
            chorus_glow: 0.0,
            clock: 0,
        }
    }

    /// Theme or song change: every painted slot is stale.
    pub fn invalidate(&mut self) {
        for slot in &mut self.pool {
            slot.key.clear();
            slot.layout = None;
        }
    }

    pub fn slot_index_for(&self, target: BoardTarget, show_text: bool) -> Option<usize> {
        let key = slot_key(target, show_text);
        self.pool.iter().position(|slot| slot.key == key)
    }

    /// Find or claim a slot for `target`. Returns (slot index, needs_repaint). The caller
    /// performs the actual raster when a repaint is needed and stores the layout.
    pub fn prepare(&mut self, target: BoardTarget, show_text: bool) -> Option<(usize, bool)> {
        let key = slot_key(target, show_text);
        self.clock += 1;
        if let Some(hit) = self.pool.iter().position(|slot| slot.key == key) {
            self.pool[hit].used_at = self.clock;
            return Some((hit, false));
        }
        // The least-recently-used slot that isn't current or pending.
        let mut best: Option<usize> = None;
        for (index, slot) in self.pool.iter().enumerate() {
            if Some(index) == self.slot || Some(index) == self.pending {
                continue;
            }
            if best.map(|b| slot.used_at < self.pool[b].used_at).unwrap_or(true) {
                best = Some(index);
            }
        }
        let index = best?;
        self.pool[index].key = key;
        self.pool[index].layout = None;
        self.pool[index].used_at = self.clock;
        Some((index, true))
    }

    /// Store a freshly painted layout into a prepared slot.
    pub fn commit_layout(&mut self, slot: usize, layout: BoardLayout) {
        self.pool[slot].layout = Some(layout);
    }

    /// The layout needed to paint a target: the line case. The card case is laid out by the
    /// caller with the song's title lines via layout_board_card directly.
    pub fn layout_for(
        target: BoardTarget,
        lines: &[Line],
        show_text: bool,
        board: BoardBox,
        measure: MachiMeasure,
    ) -> Option<(BoardLayout, bool)> {
        let line = match target {
            BoardTarget::Line(index) => lines.get(index),
            BoardTarget::Card => None,
        };
        match (line, show_text) {
            (Some(line), true) => Some((layout_board_line(line, board, measure), false)),
            _ => None,
        }
    }

    /// Switch the board: immediate in static mode or when nothing was showing; otherwise the
    /// signal glitch runs and the texture swaps at its peak.
    pub fn show(&mut self, target: BoardTarget, show_text: bool, immediate: bool) -> Option<usize> {
        let same_key =
            self.target.map(|previous| slot_key(previous, show_text) == slot_key(target, show_text)).unwrap_or(false);
        self.target = Some(target);
        let (index, _) = self.prepare(target, show_text)?;
        if same_key && self.slot == Some(index) {
            return Some(index);
        }
        if immediate || self.slot.is_none() {
            self.slot = Some(index);
            self.switch_elapsed = SWITCH_SECONDS;
            self.pending = None;
        } else {
            self.pending = Some(index);
            self.switch_elapsed = 0.0;
        }
        Some(index)
    }

    /// Idle-time preheat: paint the next line's slot ahead of the switch.
    pub fn preheat(&mut self, target: BoardTarget, show_text: bool) -> Option<(usize, bool)> {
        let key = slot_key(target, show_text);
        if self.pool.iter().any(|slot| slot.key == key) {
            return None;
        }
        self.prepare(target, show_text)
    }

    /// Row bottoms for the shader: interior row boundaries as a fraction of layout height,
    /// the last row always 1.
    pub fn row_bottoms(layout: Option<&BoardLayout>) -> [f64; 3] {
        let mut bottoms = [1.0; 3];
        if let Some(layout) = layout {
            for (index, row) in layout.rows.iter().enumerate().take(3) {
                bottoms[index] = if index == layout.rows.len() - 1 { 1.0 } else { row.bottom / layout.height };
            }
        }
        bottoms
    }

    /// Per-frame uniforms. `board_is_light` picks the gain and peak regime; the glitch runs
    /// the signal switch; chorus glow smooths at rate 3.
    pub fn update(
        &mut self,
        song_time: f64,
        delta: f64,
        static_mode: bool,
        chorus: f64,
        audio: f64,
        board_is_light: bool,
    ) -> ScreenUniforms {
        let mut glitch = 0.0;
        if self.switch_elapsed < SWITCH_SECONDS {
            self.switch_elapsed += if static_mode { SWITCH_SECONDS } else { delta.max(1.0 / 120.0) };
            let t = (self.switch_elapsed / SWITCH_SECONDS).min(1.0);
            if t >= 0.45 {
                if let Some(pending) = self.pending.take() {
                    self.slot = Some(pending);
                }
            }
            glitch = if t >= 1.0 { 0.0 } else { (std::f64::consts::PI * t).sin().powf(0.7) };
        }
        self.chorus_glow += (chorus - self.chorus_glow) * (1.0 - (-delta * 3.0).exp());
        let layout = self.slot.and_then(|index| self.pool[index].layout.as_ref());
        let reveal = layout.map(|l| resolve_board_reveal(l, song_time)).unwrap_or_default();
        let width = layout.map(|l| l.width).unwrap_or(1.0).max(1.0);
        ScreenUniforms {
            reveal: [
                reveal.first().copied().unwrap_or(0.0) / width,
                reveal.get(1).copied().unwrap_or(0.0) / width,
                reveal.get(2).copied().unwrap_or(0.0) / width,
            ],
            row_bottom: Self::row_bottoms(layout),
            lit_gain: if board_is_light { 1.0 } else { 1.25 + 0.2 * self.chorus_glow },
            unlit_gain: if board_is_light { 1.0 } else { 0.9 },
            bright: 1.0 + 0.05 * audio + 0.06 * self.chorus_glow,
            peak: if board_is_light { PEAK_LIGHT } else { PEAK_DARK },
            glitch,
            slot_index: self.slot,
        }
    }

    /// The smoothed chorus weight (signs follow it — no flicker).
    pub fn chorus(&self) -> f64 {
        self.chorus_glow
    }

    /// While the switch animates the screen keeps drawing even when paused.
    pub fn busy(&self) -> bool {
        self.switch_elapsed < SWITCH_SECONDS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines() -> Vec<Line> {
        vec![
            Line { text: "one".into(), start: 1.0, end: 3.0, ..Default::default() },
            Line { text: "two".into(), start: 4.0, end: 6.0, ..Default::default() },
            Line { text: "three".into(), start: 7.0, end: 9.0, ..Default::default() },
        ]
    }

    fn measure(text: &str) -> f64 {
        text.chars().count() as f64 * 50.0
    }

    fn paint_into(screen: &mut LyricScreen, slot: usize, target: BoardTarget, lines: &[Line]) {
        let board = BoardBox { width: TEXTURE_WIDTH, height: 640.0, padding_x: 0.05, reference_px: 100.0 };
        if let Some((layout, _)) = LyricScreen::layout_for(target, lines, true, board, &measure) {
            screen.commit_layout(slot, layout);
        }
    }

    #[test]
    fn pool_reuses_painted_slots() {
        let mut screen = LyricScreen::new();
        let (first, repaint) = screen.prepare(BoardTarget::Line(0), true).unwrap();
        assert!(repaint, "first paint");
        let (again, repaint2) = screen.prepare(BoardTarget::Line(0), true).unwrap();
        assert_eq!(first, again, "same key hits");
        assert!(!repaint2, "no repaint on hit");
    }

    #[test]
    fn line_and_card_never_share_a_slot() {
        let mut screen = LyricScreen::new();
        let line_slot = screen.prepare(BoardTarget::Line(0), true).unwrap().0;
        let card_slot = screen.prepare(BoardTarget::Card, true).unwrap().0;
        assert_ne!(line_slot, card_slot);
    }

    #[test]
    fn switch_swaps_the_texture_at_the_peak() {
        let mut screen = LyricScreen::new();
        let lines = lines();
        let first = screen.show(BoardTarget::Line(0), true, true).unwrap();
        paint_into(&mut screen, first, BoardTarget::Line(0), &lines);
        let second = screen.show(BoardTarget::Line(1), true, false).unwrap();
        paint_into(&mut screen, second, BoardTarget::Line(1), &lines);
        // During the early switch the old slot is still current.
        let early = screen.update(4.5, 0.05, false, 0.0, 0.0, false);
        assert_eq!(early.slot_index, Some(first), "old texture early in the switch");
        assert!(early.glitch > 0.0, "the glitch runs");
        // Past the peak the new texture is in.
        let mut late = early;
        for _ in 0..10 {
            late = screen.update(4.5, 0.05, false, 0.0, 0.0, false);
        }
        assert_eq!(late.slot_index, Some(second), "new texture after the peak");
        assert_eq!(late.glitch, 0.0, "glitch settles");
    }

    #[test]
    fn immediate_switch_skips_the_animation() {
        let mut screen = LyricScreen::new();
        let lines = lines();
        screen.show(BoardTarget::Line(0), true, true);
        screen.show(BoardTarget::Line(1), true, true);
        let uniforms = screen.update(4.5, 0.016, false, 0.0, 0.0, false);
        assert_eq!(uniforms.glitch, 0.0, "no animation");
        assert!(!screen.busy());
    }

    #[test]
    fn chorus_glow_smooths_not_snaps() {
        let mut screen = LyricScreen::new();
        let first = screen.update(0.0, 0.016, false, 1.0, 0.0, false);
        assert!(first.bright < 1.06, "the first frame barely lifts");
        for _ in 0..200 {
            screen.update(0.0, 0.016, false, 1.0, 0.0, false);
        }
        assert!(screen.chorus() > 0.9, "settles near the target");
    }

    #[test]
    fn light_and_dark_boards_peak_differently() {
        let mut screen = LyricScreen::new();
        let dark = screen.update(0.0, 0.016, false, 0.0, 0.0, false);
        assert_eq!(dark.peak, PEAK_DARK);
        let light = screen.update(0.0, 0.016, false, 0.0, 0.0, true);
        assert_eq!(light.peak, PEAK_LIGHT);
        assert!(dark.lit_gain > light.lit_gain, "dark boards lift the lit glyphs");
    }

    #[test]
    fn reveal_normalizes_to_layout_width() {
        let mut screen = LyricScreen::new();
        let lines = lines();
        let slot = screen.show(BoardTarget::Line(0), true, true).unwrap();
        paint_into(&mut screen, slot, BoardTarget::Line(0), &lines);
        let uniforms = screen.update(2.0, 0.016, false, 0.0, 0.0, false);
        assert!(uniforms.reveal[0] > 0.0, "the sung sweep advances");
        assert!(uniforms.reveal[0] <= 1.0, "normalized");
    }
}
