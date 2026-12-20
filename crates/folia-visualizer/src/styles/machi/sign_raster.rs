// Port of machi/engine/signRaster.ts — the shared sign rasterisation logic, as semantic IR.
// The original paints into Canvas 2D; the port captures what the canvas would contain as data:
// the lyric board's per-glyph two-state colouring (the canvas's top half is unsung text, the
// bottom half sung — the shader cuts between them at the lit position), the LED strip's strip
// layout, and the neon stroke parameters. The rasteriser milestone consumes these; nothing here
// touches a canvas. Width measurement is injected, matching board_layout's measure pattern.

use super::board_layout::BoardLayout;

/// A theme font: the family stack and the weight sign painting uses for both measuring and
/// drawing (they must be the same font).
#[derive(Debug, Clone, PartialEq)]
pub struct MachiFont {
    pub stack: String,
    pub weight: u32,
}

/// Width measurement happens at this reference size and scales linearly.
pub const MACHI_REFERENCE_PX: f64 = 100.0;

/// One keyword colour range, in byte offsets into the line text (the original uses UTF-16
/// indices; the port's grapheme offsets are byte offsets — both are 'offset into the line text'
/// in their own string model, and the range lookup is the same either way).
#[derive(Debug, Clone, PartialEq)]
pub struct WordColorRange {
    pub start_offset: usize,
    pub end_offset: usize,
    pub color: String,
}

/// One glyph's resolved two-state colouring — what the original's two canvas halves hold.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardGlyphPaint {
    pub text: String,
    /// Position in board-layout space (scale to texture space by scale_x/scale_y).
    pub x: f64,
    pub center_y: f64,
    pub font_px: f64,
    /// The top-half colour: what an unsung glyph looks like.
    pub unlit_color: String,
    /// The bottom-half colour: what the glyph looks like once sung (keyword colour wins).
    pub sung_color: String,
}

/// The board's resolved paint state: glyphs in layout space plus the texture-space scales.
/// Deliberately no halo on the lit text — the screen's pixels are clean type, because a halo
/// both smears the type and gets amplified another stop by bloom (original comment preserved).
#[derive(Debug, Clone, PartialEq)]
pub struct BoardPaintFrame {
    pub glyphs: Vec<BoardGlyphPaint>,
    /// layout-width → texture-width scale; glyph x and font px scale by this horizontally.
    pub scale_x: f64,
    /// layout-height → half-texture-height scale (each canvas half holds one state).
    pub scale_y: f64,
}

/// Resolve a board layout into per-glyph two-state colours, exactly the original's fill passes:
/// top half unsung (everything unlit, except a card's first row which is lit), bottom half sung
/// (keyword colour if the glyph's offset falls inside a keyword range, else lit; a card's second
/// row drops back to unlit).
pub fn resolve_board_paint(
    layout: &BoardLayout,
    texture_width: f64,
    texture_height: f64,
    unlit: &str,
    lit: &str,
    keyword_ranges: &[WordColorRange],
    card: bool,
) -> BoardPaintFrame {
    let half = texture_height / 2.0;
    let scale_y = half / layout.height;
    let scale_x = texture_width / layout.width;
    let mut glyphs = Vec::new();
    for (row_index, row) in layout.rows.iter().enumerate() {
        for glyph in &row.glyphs {
            let keyword = keyword_ranges
                .iter()
                .find(|range| glyph.offset >= range.start_offset && glyph.offset < range.end_offset);
            let unlit_color = if card && row_index == 0 { lit } else { unlit };
            let sung_color = if card {
                if row_index == 0 { lit } else { unlit }
            } else {
                keyword.map(|k| k.color.as_str()).unwrap_or(lit)
            };
            glyphs.push(BoardGlyphPaint {
                text: glyph.text.clone(),
                x: glyph.x0,
                center_y: row.center_y,
                font_px: row.font_px,
                unlit_color: unlit_color.to_string(),
                sung_color: sung_color.to_string(),
            });
        }
    }
    BoardPaintFrame { glyphs, scale_x, scale_y }
}

/// The neon tube stroke recipe: an outer same-colour halo pass, then a near-white core pass
/// (strokeNeonText). Pure data — the rasteriser applies the widths/blurs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NeonStroke {
    pub halo_width: f64,
    pub halo_blur: f64,
    pub core_width: f64,
    pub core_blur: f64,
    pub core_color: &'static str,
}

pub fn neon_stroke(glow: f64) -> NeonStroke {
    NeonStroke {
        halo_width: glow * 0.45,
        halo_blur: glow,
        core_width: glow * 0.14,
        core_blur: glow * 0.4,
        core_color: "#ffffff",
    }
}

/// Shrink-to-fit font sizing (fitFont): start at max_px, and if the measured width exceeds
/// max_width scale the size down proportionally, floored at min_px.
pub fn fit_font(text_width_at_max: f64, max_width: f64, max_px: f64, min_px: f64) -> f64 {
    let mut px = max_px;
    if text_width_at_max > max_width && text_width_at_max > 0.0 {
        px = (px * max_width / text_width_at_max).max(min_px);
    }
    px
}

/// The LED ticker strip's layout (paintMachiLedStrip): black ground, white text starting one and
/// a half heights in, vertically centred slightly low (0.54). The strip loops on its own width:
/// `used` is the text width plus three heights of trailing blank, capped at the strip width, and
/// the shader samples it as a scrolling dot-matrix. All measurement injected.
pub struct LedStripLayout {
    pub font_px: f64,
    pub text_x: f64,
    pub text_y: f64,
    pub used_width: f64,
}

pub fn layout_led_strip(
    strip_width: f64,
    strip_height: f64,
    text_width_at_reference: f64,
    reference_px: f64,
) -> LedStripLayout {
    // fitFont's input width is measured AT max_px; scale the reference measurement up.
    let max_px = strip_height * 0.78;
    let width_at_max = text_width_at_reference * (max_px / reference_px);
    let font_px = fit_font(width_at_max, strip_width * 0.94, max_px, strip_height * 0.4);
    let actual_width = text_width_at_reference * (font_px / reference_px);
    LedStripLayout {
        font_px,
        text_x: strip_height * 1.5,
        text_y: strip_height * 0.54,
        used_width: strip_width.min(actual_width + strip_height * 3.0),
    }
}

/// Icon drawing recipe (drawIcon): stroke the first resolvable lucide icon among the candidates
/// inside the (x, y, size) square — the 24-unit coordinate space scaled by size/24, round caps
/// and joins, default line width 2.2; when nothing resolves, a fallback circle of radius 8
/// centred in the square. Icon path resolution is a rasteriser concern; the fallback choice is
/// logic and lives here.
pub const ICON_REFERENCE_SPACE: f64 = 24.0;
pub const ICON_DEFAULT_LINE_WIDTH: f64 = 2.2;
pub const ICON_FALLBACK_CIRCLE_RADIUS: f64 = 8.0;

pub fn resolve_icon_choice<'a>(
    name: Option<&'a str>,
    fallbacks: &[&'a str],
    available: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    if let Some(n) = name {
        if available(n) {
            return Some(n);
        }
    }
    fallbacks.iter().copied().find(|f| available(f))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::board_layout::{BoardGlyph, BoardLayout, BoardRow};

    fn sample_layout() -> BoardLayout {
        BoardLayout {
            font_px: 40.0,
            width: 400.0,
            height: 100.0,
            rows: vec![BoardRow {
                glyphs: vec![
                    BoardGlyph { text: "夜".into(), offset: 0, x0: 10.0, x1: 50.0, start_time: 0.0, end_time: 0.5 },
                    BoardGlyph { text: "の".into(), offset: 3, x0: 50.0, x1: 90.0, start_time: 0.5, end_time: 1.0 },
                ],
                font_px: 40.0,
                center_y: 50.0,
                top: 20.0,
                bottom: 80.0,
            }],
        }
    }

    #[test]
    fn board_paint_two_state_colours() {
        let frame = resolve_board_paint(&sample_layout(), 800.0, 200.0, "#445", "#fff", &[], false);
        assert_eq!(frame.glyphs.len(), 2);
        assert_eq!(frame.glyphs[0].unlit_color, "#445", "unsung half is the dim colour");
        assert_eq!(frame.glyphs[0].sung_color, "#fff", "sung half is the lit colour");
        assert_eq!(frame.scale_x, 2.0, "texture twice the layout width");
        assert_eq!(frame.scale_y, 1.0, "half of 200 over layout height 100");
    }

    #[test]
    fn keyword_colour_wins_in_sung_half_only() {
        let ranges = [WordColorRange { start_offset: 0, end_offset: 3, color: "#f0f".into() }];
        let frame = resolve_board_paint(&sample_layout(), 800.0, 200.0, "#445", "#fff", &ranges, false);
        assert_eq!(frame.glyphs[0].sung_color, "#f0f", "glyph at offset 0 is inside the keyword range");
        assert_eq!(frame.glyphs[1].sung_color, "#fff", "offset 3 is outside [0, 3)");
        assert_eq!(frame.glyphs[0].unlit_color, "#445", "the unsung half never gets keyword colours");
    }

    #[test]
    fn card_mode_lights_first_row_only() {
        let frame = resolve_board_paint(&sample_layout(), 800.0, 200.0, "#445", "#fff", &[], true);
        assert_eq!(frame.glyphs[0].unlit_color, "#fff", "a card's first row is lit in BOTH halves");
        assert_eq!(frame.glyphs[0].sung_color, "#fff");
    }

    #[test]
    fn neon_stroke_recipe_matches_original() {
        let n = neon_stroke(10.0);
        assert!((n.halo_width - 4.5).abs() < 1e-9);
        assert!((n.halo_blur - 10.0).abs() < 1e-9);
        assert!((n.core_width - 1.4).abs() < 1e-9);
        assert!((n.core_blur - 4.0).abs() < 1e-9);
        assert_eq!(n.core_color, "#ffffff");
    }

    #[test]
    fn fit_font_shrinks_proportionally_with_floor() {
        assert_eq!(fit_font(80.0, 100.0, 40.0, 8.0), 40.0, "fits — unchanged");
        assert_eq!(fit_font(200.0, 100.0, 40.0, 8.0), 20.0, "half-width text at half size");
        assert_eq!(fit_font(10000.0, 100.0, 40.0, 8.0), 8.0, "the floor catches extremes");
    }

    #[test]
    fn led_strip_layout_matches_original_math() {
        // 100px reference measurement of 300 units wide, strip 512×64.
        let layout = layout_led_strip(512.0, 64.0, 300.0, 100.0);
        let max_px = 64.0 * 0.78;
        assert!((layout.font_px - max_px).abs() < 1e-9, "fits — stays at max px");
        assert!((layout.text_x - 96.0).abs() < 1e-9, "one and a half heights in");
        assert!((layout.text_y - 64.0 * 0.54).abs() < 1e-9);
        let expected_used = 512.0_f64.min(300.0 * (layout.font_px / 100.0) + 64.0 * 3.0);
        assert!((layout.used_width - expected_used).abs() < 1e-9, "own width plus three heights of blank, capped");
        // A very long text shrinks below max and caps the used width at the strip width.
        let long = layout_led_strip(512.0, 64.0, 3000.0, 100.0);
        assert!(long.font_px < max_px, "long text shrinks");
        assert!(long.font_px >= 64.0 * 0.4 - 1e-9, "never under the floor");
    }

    #[test]
    fn icon_choice_falls_back_in_order() {
        let available = |name: &str| name == "flame";
        assert_eq!(resolve_icon_choice(Some("missing"), &["also-missing", "flame"], available), Some("flame"));
        assert_eq!(resolve_icon_choice(Some("flame"), &[], available), Some("flame"));
        assert_eq!(
            resolve_icon_choice(Some("missing"), &["gone"], available),
            None,
            "nothing resolves — the fallback circle is drawn"
        );
        assert_eq!(resolve_icon_choice(None, &["flame"], available), Some("flame"));
    }
}
