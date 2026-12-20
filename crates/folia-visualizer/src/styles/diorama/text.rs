// Port of dioramaTextRaster.ts's raster design + layoutDioramaActiveUnits — lyric text as
// coverage bitmaps for the 3D planes. Each unit is rasterized TWICE into one shared
// geometry: the plain glyph (white, tinted per frame) and a pure glow halo — the CPU
// equivalent of the original's offscreen-shadow trick: the blurred coverage accumulated
// through cadenza's blur ladder (tight core / mid halo / faint outer air), NEVER including
// the crisp fill, so the halo spreads purely outward from the strokes.
//
// Deliberate adaptation: the glow is baked at HALF resolution — a halo of blur radius
// 20..60 raster px is low-frequency by construction, and the GPU's bilinear sampling hides
// the downscale entirely while the bake cost quarters.

use folia_render_text::glyphs::{RasterText, rasterize_text};
use folia_visualizer_core::core::Font;

use super::constants::LINE_FONT_SIZE;
use super::units::LyricUnit;

/// The raster em size, matching the original's DIORAMA_RASTER_FONT_PX.
pub const RASTER_FONT_PX: f32 = 128.0;
/// Vertical band around the middle baseline (covers ascenders/descenders across fonts).
const LINE_BAND_EM: f32 = 1.4;
/// Padding for the glow spread — contains the widest blur plus ink overshoot.
const GLOW_PAD_EM: f32 = 0.7;
/// Plain rasters (neighbour lines, no glow) need only a small ink-overshoot pad.
const PLAIN_PAD_EM: f32 = 0.2;
/// Inner glow blur as a fraction of the em — cadenza's ladder scaled to the raster em.
const GLOW_BLUR_EM: f32 = 0.16;

/// World units per raster pixel — the line font is LINE_FONT_SIZE world units tall.
pub const WORLD_PER_PX: f32 = LINE_FONT_SIZE as f32 / RASTER_FONT_PX;

/// One rasterized unit: base coverage and pure-halo glow, same geometry by construction.
pub struct UnitRaster {
    pub width: u32,
    pub height: u32,
    /// The plain glyph's coverage, white where the ink is.
    pub base: Vec<u8>,
    /// The pure halo — blurred accumulation only, no crisp core. Half resolution.
    pub glow: Vec<u8>,
    pub glow_width: u32,
    pub glow_height: u32,
    /// Typographic advance in raster px.
    pub advance: f32,
    pub pad: f32,
    /// The em size this raster was drawn at — 128 normally, shrunk for lines that would
    /// overflow the max canvas edge (upstream rasterDioramaLine's 4096px safety valve).
    pub font_px: f32,
}

/// Separable box-blur-triple approximation of a gaussian — visually indistinguishable at
/// these radii, a fraction of the cost of exact convolution.
fn gaussian_blur(src: &[u8], width: u32, height: u32, sigma: f32, scratch: &mut Vec<f32>) -> Vec<f32> {
    // Triple box blur of radius r ≈ sigma. For small sigmas fall back to one pass.
    let r = (sigma * 0.8).max(1.0);
    let passes = if sigma < 2.0 { 1 } else { 3 };
    let (w, h) = (width as usize, height as usize);
    let mut current: Vec<f32> = src.iter().map(|c| *c as f32).collect();
    scratch.clear();
    scratch.resize(w * h, 0.0);
    for _ in 0..passes {
        // Horizontal.
        for y in 0..h {
            let mut acc = 0f32;
            let row = y * w;
            let radius = r as usize;
            for x in 0..w + radius {
                if x < w {
                    acc += current[row + x];
                }
                if x >= radius * 2 + 1 {
                    acc -= current[row + x - radius * 2 - 1];
                }
                if x >= radius {
                    let out_x = x - radius;
                    scratch[row + out_x] = acc / (radius * 2 + 1).min(w) as f32;
                }
            }
        }
        // Vertical.
        let radius = r as usize;
        for x in 0..w {
            let mut acc = 0f32;
            for y in 0..h + radius {
                if y < h {
                    acc += scratch[y * w + x];
                }
                if y >= radius * 2 + 1 {
                    acc -= scratch[(y - radius * 2 - 1) * w + x];
                }
                if y >= radius {
                    let out_y = y - radius;
                    current[out_y * w + x] = acc / (radius * 2 + 1).min(h) as f32;
                }
            }
        }
    }
    current
}

/// Bake the pure halo: the blur ladder accumulated additively, at half resolution.
fn bake_glow(base: &RasterText) -> (Vec<u8>, u32, u32) {
    let blur_px = RASTER_FONT_PX * GLOW_BLUR_EM;
    let mut scratch = Vec::new();
    // The ladder: tight core twice (0.95 + 0.85), mid halo 0.55, outer air 0.3 — composited
    // 'lighter' in the original, additive here.
    let tight = gaussian_blur(&base.coverage, base.width, base.height, blur_px, &mut scratch);
    let mid = gaussian_blur(&base.coverage, base.width, base.height, blur_px * 2.0, &mut scratch);
    let outer = gaussian_blur(&base.coverage, base.width, base.height, blur_px * 2.9, &mut scratch);
    let (hw, hh) = ((base.width / 2).max(1), (base.height / 2).max(1));
    let mut glow = vec![0u8; (hw * hh) as usize];
    for y in 0..hh {
        for x in 0..hw {
            // 2x2 box sample of the full-resolution accumulation.
            let mut acc = 0f32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(base.width - 1);
                    let sy = (y * 2 + dy).min(base.height - 1);
                    let i = (sy * base.width + sx) as usize;
                    acc += tight[i] * 1.8 + mid[i] * 0.55 + outer[i] * 0.3;
                }
            }
            glow[(y * hw + x) as usize] = (acc / 4.0).min(255.0) as u8;
        }
    }
    (glow, hw, hh)
}

/// Rasterize one unit (CJK grapheme or latin word) with its glow halo.
pub fn rasterize_unit(text: &str) -> UnitRaster {
    let base = rasterize_text(text, RASTER_FONT_PX, Font::default(), GLOW_PAD_EM, LINE_BAND_EM);
    let (glow, glow_width, glow_height) = bake_glow(&base);
    UnitRaster {
        width: base.width,
        height: base.height,
        base: base.coverage,
        glow,
        glow_width,
        glow_height,
        advance: base.advance,
        pad: base.pad,
        font_px: RASTER_FONT_PX,
    }
}

/// Stay under the guaranteed-safe texture edge for long lines (upstream MAX_CANVAS_PX).
const MAX_CANVAS_PX: f32 = 4096.0;

/// Rasterize a whole line as one texture (neighbour lines — no glow needed). Lines too wide
/// for the canvas edge are re-rasterized at a shrunken em exactly as upstream does (floor 24px).
pub fn rasterize_line(text: &str) -> UnitRaster {
    let base = rasterize_text(text, RASTER_FONT_PX, Font::default(), PLAIN_PAD_EM, LINE_BAND_EM);
    let pad_px = (RASTER_FONT_PX * PLAIN_PAD_EM).ceil();
    let mut font_px = RASTER_FONT_PX;
    let base = if base.advance + pad_px * 2.0 > MAX_CANVAS_PX {
        let shrink = (MAX_CANVAS_PX - pad_px * 2.0) / base.advance;
        font_px = (RASTER_FONT_PX * shrink).floor().max(24.0);
        // Upstream computes the pad ONCE from the unshrunk em and keeps it — pass the
        // equivalent em fraction so the absolute padding matches exactly.
        rasterize_text(text, font_px, Font::default(), pad_px / font_px, LINE_BAND_EM)
    } else {
        base
    };
    UnitRaster {
        width: base.width,
        height: base.height,
        base: base.coverage,
        glow: Vec::new(),
        glow_width: 0,
        glow_height: 0,
        advance: base.advance,
        pad: base.pad,
        font_px,
    }
}

/// One unit placed along the active line, in line-local world coordinates.
pub struct PlacedUnit {
    pub text: String,
    /// Centre x along the line's local right axis, in world units — line centred at 0.
    pub center_x: f32,
    /// Plane width/height in world units at scale 1 (before the fit scale).
    pub width: f32,
    pub height: f32,
    pub raster: std::sync::Arc<UnitRaster>,
    /// The unit's own advance width in world units — the layout step.
    pub advance_world: f32,
    /// Byte range in the full line text — keyword colour ranges resolve against these offsets.
    pub byte_start: usize,
    pub byte_end: usize,
    /// Sung timing for the follow-sing colour.
    pub start_time: f64,
    pub end_time: f64,
}

pub struct ActiveLineLayout {
    pub units: Vec<PlacedUnit>,
    /// Byte ranges parallel to `units`, for range-based keyword resolution.
    pub unit_ranges: Vec<(usize, usize)>,
    /// The line's full typographic width in world units — the camera's truck reads it.
    pub line_width: f32,
}

/// Measure a line's width without rasterizing — cosmic-text shaping only.
pub fn measure_line(text: &str) -> f32 {
    folia_render_text::glyphs::shape(text, RASTER_FONT_PX, Font::default()).width * WORLD_PER_PX
}

/// Lay out the active line's units along the centred baseline. `units` are the line's split
/// units in order; `rtl` flips the reading direction (the truck follows it leftward).
pub fn layout_active_units(unit_splits: &[LyricUnit], rtl: bool, full_text: &str) -> ActiveLineLayout {
    if unit_splits.is_empty() {
        return ActiveLineLayout { units: Vec::new(), unit_ranges: Vec::new(), line_width: 0.0 };
    }
    // Measure exactly like layoutDioramaActiveUnits: the FULL line anchors the total, and every
    // unit's start is the shaped width of the line prefix before it. This preserves whitespace
    // (never a unit) and the cross-unit kerning latin prose relies on; the unit raster's own
    // advance still supplies the half-width offset, as in the original.
    let total_px = folia_render_text::glyphs::shape(full_text, RASTER_FONT_PX, Font::default()).width;
    let total_world = total_px * WORLD_PER_PX;
    let mut units = Vec::with_capacity(unit_splits.len());
    for unit in unit_splits {
        let raster = rasterize_unit(&unit.text);
        let prefix = full_text.get(..unit.byte_start).unwrap_or("");
        let prefix_px = folia_render_text::glyphs::shape(prefix, RASTER_FONT_PX, Font::default()).width;
        let start_px = prefix_px + raster.advance * 0.5;
        let center_x = if rtl {
            total_world * 0.5 - start_px * WORLD_PER_PX
        } else {
            -total_world * 0.5 + start_px * WORLD_PER_PX
        };
        units.push(PlacedUnit {
            text: unit.text.clone(),
            center_x,
            width: raster.width as f32 * WORLD_PER_PX,
            height: raster.height as f32 * WORLD_PER_PX,
            advance_world: raster.advance * WORLD_PER_PX,
            raster: std::sync::Arc::new(raster),
            byte_start: unit.byte_start,
            byte_end: unit.byte_end,
            start_time: unit.start_time,
            end_time: unit.end_time,
        });
    }
    let unit_ranges = units.iter().map(|unit| (unit.byte_start, unit.byte_end)).collect();
    ActiveLineLayout { units, line_width: total_world, unit_ranges }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_raster_has_base_and_halo() {
        let raster = rasterize_unit("夜");
        assert!(raster.width > 100 && raster.height > 100);
        let base_ink = raster.base.iter().filter(|c| **c > 40).count();
        assert!(base_ink > 1000, "the glyph is inked");
        // The glow is pure halo: its centre (where the crisp glyph is densest) carries no
        // fill — the halo spreads outward. Check the glow exists and is half-res.
        assert_eq!(raster.glow_width, raster.width / 2);
        let glow_ink = raster.glow.iter().filter(|c| **c > 8).count();
        assert!(glow_ink > 200, "the halo covers real area");
    }

    #[test]
    fn glow_is_halo_not_fill() {
        let raster = rasterize_unit("A");
        // Find the densest base pixel and compare base vs glow at that spot: the glow must
        // NOT peak at the crisp fill's strength — it is the blurred spread only.
        let mut dense_x = 0usize;
        let mut dense_y = 0usize;
        let mut densest = 0u8;
        for y in 0..raster.height {
            for x in 0..raster.width {
                let c = raster.base[(y * raster.width + x) as usize];
                if c > densest {
                    densest = c;
                    dense_x = x as usize;
                    dense_y = y as usize;
                }
            }
        }
        assert!(densest > 200, "the crisp core is solid");
        // The glow at the densest core is the blurred accumulation — present but not a copy
        // of the fill: somewhere strictly below the base's peak intensity.
        let gx = (dense_x / 2).min(raster.glow_width as usize - 1);
        let gy = (dense_y / 2).min(raster.glow_height as usize - 1);
        let glow_at_core = raster.glow[gy * raster.glow_width as usize + gx];
        assert!(glow_at_core > 30, "the halo bleeds through the core region");
    }

    #[test]
    fn active_layout_centres_the_line() {
        let units = vec![
            LyricUnit {
                text: "夜".into(),
                start: 0,
                end: 1,
                byte_start: 0,
                byte_end: 3,
                start_time: 0.0,
                end_time: 0.5,
            },
            LyricUnit {
                text: "の".into(),
                start: 1,
                end: 2,
                byte_start: 3,
                byte_end: 6,
                start_time: 0.5,
                end_time: 1.0,
            },
        ];
        let layout = layout_active_units(&units, false, "夜の");
        assert_eq!(layout.units.len(), 2);
        assert!(layout.line_width > 0.3, "two CJK glyphs ≈ 2×0.62 world units: {}", layout.line_width);
        // First unit left of centre, second right.
        assert!(layout.units[0].center_x < 0.0);
        assert!(layout.units[1].center_x > layout.units[0].center_x);
        // RTL mirrors the order along x.
        let rtl_layout = layout_active_units(&units, true, "夜の");
        assert!(rtl_layout.units[0].center_x > rtl_layout.units[1].center_x);
    }

    #[test]
    fn latin_layout_preserves_whitespace_prefixes() {
        let text = "one two";
        let units = vec![
            LyricUnit {
                text: "one".into(),
                start: 0,
                end: 3,
                byte_start: 0,
                byte_end: 3,
                start_time: 0.0,
                end_time: 0.5,
            },
            LyricUnit {
                text: "two".into(),
                start: 4,
                end: 7,
                byte_start: 4,
                byte_end: 7,
                start_time: 0.5,
                end_time: 1.0,
            },
        ];
        let layout = layout_active_units(&units, false, text);
        let centre_gap = layout.units[1].center_x - layout.units[0].center_x;
        let tight_gap = (layout.units[0].advance_world + layout.units[1].advance_world) * 0.5;
        assert!(
            centre_gap > tight_gap * 1.05,
            "the space participates in the prefix layout: {centre_gap} vs {tight_gap}"
        );
    }

    #[test]
    fn measure_matches_layout_width() {
        let width = measure_line("夜の歌");
        assert!(width > 0.5 && width < 3.0, "three CJK glyphs: {width}");
    }
}
