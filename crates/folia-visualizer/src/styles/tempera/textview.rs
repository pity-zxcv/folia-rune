// Original tempera/temperaTextView.ts: one text node per grapheme plus an offset ghost copy
// for print misregistration. In the Rust port there are no pixi containers; instead this
// module resolves the pure data the renderer needs — glyph views with motion inputs, shadow
// offsets, echo counts, depth values and layer assignments.
//
// The layer assignments carry the original's load-bearing semantics:
// - The ghost lives *inside* the inverted layer, not below it. Below it, the ghost becomes
//   part of the backdrop the filter samples: each glyph then flips colour against its own
//   shadow and breaks into hard patches along its strokes.
// - Echoes render above the inverted layer so a trail never becomes backdrop the filter has
//   to resolve against mid-entrance.
// - Keyword glyphs render unfiltered so the theme's `wordColors` hue survives; inverting
//   them would throw the colour away.
use folia_core::Rgb;

use super::layout::GlyphPlacement;
use super::types::{DecorFragment, DecorWatermark};

/// Which render layer a glyph belongs to — the inversion filter applies only to `Text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphLayer {
    /// Inside the inverted layer; the difference filter colours glyph and ghost alike.
    Text,
    /// Above the inverted layer, unfiltered: the theme keyword hue survives.
    Keyword,
}

/// Everything the renderer and the per-frame motion solver need for one grapheme; the runtime
/// never reads layout again.
#[derive(Debug, Clone)]
pub struct GlyphView {
    pub char: String,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub font_size: f64,
    /// Ink unless the glyph carries a keyword colour.
    pub fill: Rgb,
    pub layer: GlyphLayer,
    /// The motion input copied straight from the placement.
    pub start_time: f64,
    pub settle_time: f64,
    pub end_time: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub enter_rotation: f64,
    pub enter_scale: f64,
    pub enter_style: super::layout::EnterStyle,
    pub release_time: f64,
    pub tracking_x: f64,
    pub tracking_y: f64,
    /// Ghost offset in pixels: fontSize-scaled, drawn inside the inverted layer.
    pub shadow_dx: f64,
    pub shadow_dy: f64,
    /// 字号即远近: 1 for the shot's biggest glyphs (nearest), down to 0 for ones well under
    /// half their size (furthest). The frame lightens far glyphs and moves them with the
    /// camera less.
    pub depth: f64,
}

pub const SHADOW_OFFSET_X: f64 = 0.06;
pub const SHADOW_OFFSET_Y: f64 = 0.08;
/// The ghost is tinted by the filter, so only its opacity is its own.
pub const SHADOW_ALPHA: f64 = 0.34;
/// Glyph size, as a share of the shot's biggest, that sits furthest back; 1 sits in front.
const DEPTH_FAR_SIZE: f64 = 0.4;
/// Echo fill when the glyph carries no keyword colour.
pub const ECHO_ALPHA_FADE: f64 = 0.6;

/// Builds the glyph views for one shot: whitespace dropped, sizes folded into depths once
/// the biggest glyph is known.
pub fn build_text_views(placements: &[GlyphPlacement], ink: Rgb) -> Vec<GlyphView> {
    let mut views: Vec<GlyphView> = placements
        .iter()
        .filter(|placement| !placement.char.trim().is_empty())
        .map(|placement| GlyphView {
            char: placement.char.clone(),
            x: placement.x,
            y: placement.y,
            rotation: placement.rotation,
            font_size: placement.font_size,
            fill: placement.color.unwrap_or(ink),
            layer: if placement.color.is_some() { GlyphLayer::Keyword } else { GlyphLayer::Text },
            start_time: placement.start_time,
            settle_time: placement.settle_time,
            end_time: placement.end_time,
            enter_x: placement.enter_x,
            enter_y: placement.enter_y,
            enter_rotation: placement.enter_rotation,
            enter_scale: placement.enter_scale,
            enter_style: placement.enter_style,
            release_time: placement.release_time,
            tracking_x: placement.tracking_x,
            tracking_y: placement.tracking_y,
            shadow_dx: placement.font_size * SHADOW_OFFSET_X,
            shadow_dy: placement.font_size * SHADOW_OFFSET_Y,
            depth: placement.font_size,
        })
        .collect();

    // Sizes become depths once the shot's biggest glyph is known.
    let biggest = views.iter().map(|view| view.depth).fold(0.0f64, f64::max);
    for view in &mut views {
        view.depth = if biggest > 0.0 {
            ((view.depth / biggest - DEPTH_FAR_SIZE) / (1.0 - DEPTH_FAR_SIZE)).clamp(0.0, 1.0)
        } else {
            1.0
        };
    }
    views
}

/// One stray glyph parked in the margins of a sparse composition. Fragments carry no
/// timeline: the shot's own enter/exit alpha covers them, so playback never touches them.
#[derive(Debug, Clone)]
pub struct FragmentView {
    pub char: String,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub font_size: f64,
    pub alpha: f64,
}

pub fn build_fragment_views(
    fragments: &[DecorFragment],
    base_font_size: f64,
    width: f64,
    height: f64,
) -> Vec<FragmentView> {
    fragments
        .iter()
        .map(|fragment| FragmentView {
            char: fragment.char.clone(),
            x: fragment.x * width,
            y: fragment.y * height,
            rotation: fragment.rotation,
            font_size: (base_font_size * fragment.scale).max(12.0),
            alpha: 0.42,
        })
        .collect()
}

/// The oversized decorative word behind the composition. It is deliberately part of the
/// artwork *below* the inverted text layer, so the lyric flips colour where it crosses the
/// watermark's strokes — the decoration becomes part of what the type reacts to.
#[derive(Debug, Clone)]
pub struct WatermarkView {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub font_size: f64,
    pub alpha: f64,
}

pub fn build_watermark(
    watermark: &DecorWatermark,
    base_font_size: f64,
    width: f64,
    height: f64,
) -> Option<WatermarkView> {
    if watermark.text.trim().is_empty() {
        return None;
    }
    Some(WatermarkView {
        text: watermark.text.clone(),
        x: watermark.x * width,
        y: watermark.y * height,
        rotation: watermark.rotation,
        font_size: (base_font_size * watermark.scale).max(48.0),
        alpha: 0.16,
    })
}

/// 关键字着色: the theme's wordColors are matched once per line and mapped onto the layout's
/// per-line segment lists, exactly as the scene builder does — a segment takes the colour of
/// the first range overlapping its [startOffset, endOffset) span.
pub fn segment_colors(
    lines: &[Vec<&super::types::Segment>],
    full_texts: &[String],
    word_colors: &[folia_core::WordColor],
) -> Vec<Vec<Option<Rgb>>> {
    lines
        .iter()
        .enumerate()
        .map(|(line_index, segments)| {
            let ranges = full_texts
                .get(line_index)
                .map_or_else(Vec::new, |text| folia_core::word_color_ranges(text, word_colors));
            segments
                .iter()
                .map(|segment| {
                    ranges
                        .iter()
                        .find(|range| range.range.start < segment.end_offset && segment.start_offset < range.range.end)
                        .map(|range| range.color)
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::tempera::layout::EnterStyle;

    fn placement(char: &str, font_size: f64, color: Option<Rgb>) -> GlyphPlacement {
        GlyphPlacement {
            char: char.to_string(),
            line_index: 0,
            segment_index: 0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            start_time: 0.0,
            end_time: 1.0,
            settle_time: 1.0,
            font_size,
            color,
            enter_x: 0.0,
            enter_y: 0.0,
            enter_rotation: 0.0,
            enter_scale: 1.0,
            enter_style: EnterStyle::FromLeft,
            release_time: 0.0,
            tracking_x: 0.0,
            tracking_y: 0.0,
        }
    }

    const INK: Rgb = Rgb { r: 20, g: 20, b: 20 };
    const RED: Rgb = Rgb { r: 255, g: 0, b: 0 };

    #[test]
    fn whitespace_glyphs_are_dropped() {
        let views = build_text_views(&[placement(" ", 40.0, None), placement("あ", 40.0, None)], INK);
        assert_eq!(views.len(), 1);
    }

    #[test]
    fn keyword_glyphs_leave_the_inverted_layer() {
        let views = build_text_views(&[placement("あ", 40.0, Some(RED)), placement("い", 40.0, None)], INK);
        assert_eq!(views[0].layer, GlyphLayer::Keyword);
        assert_eq!(views[0].fill, RED);
        assert_eq!(views[1].layer, GlyphLayer::Text);
        assert_eq!(views[1].fill, INK);
    }

    #[test]
    fn depth_normalises_against_the_biggest_glyph() {
        let views = build_text_views(
            &[placement("あ", 100.0, None), placement("い", 40.0, None), placement("う", 70.0, None)],
            INK,
        );
        assert!((views[0].depth - 1.0).abs() < 1e-6, "biggest sits nearest");
        assert!((views[1].depth - 0.0).abs() < 1e-6, "0.4x sits furthest");
        assert!((views[2].depth - 0.5).abs() < 1e-6, "midway in between");
    }

    #[test]
    fn shadow_scales_with_font_size() {
        let views = build_text_views(&[placement("あ", 50.0, None)], INK);
        assert!((views[0].shadow_dx - 3.0).abs() < 1e-6);
        assert!((views[0].shadow_dy - 4.0).abs() < 1e-6);
    }

    #[test]
    fn watermark_and_fragment_fonts_have_floors() {
        let watermark = DecorWatermark { text: "光".to_string(), x: 0.5, y: 0.5, rotation: 0.1, scale: 0.5 };
        let view = build_watermark(&watermark, 40.0, 800.0, 500.0).expect("non-empty text");
        assert_eq!(view.font_size, 48.0, "floor kicks in");
        let fragments = [DecorFragment { char: "x".to_string(), x: 0.1, y: 0.2, rotation: 0.0, scale: 0.1 }];
        let views = build_fragment_views(&fragments, 40.0, 800.0, 500.0);
        assert_eq!(views[0].font_size, 12.0);
        assert!((views[0].x - 80.0).abs() < 1e-6, "fractional to pixels");
    }

    #[test]
    fn blank_watermark_builds_nothing() {
        let watermark = DecorWatermark { text: "  ".to_string(), x: 0.5, y: 0.5, rotation: 0.0, scale: 1.0 };
        assert!(build_watermark(&watermark, 40.0, 800.0, 500.0).is_none());
    }
}
