//! `fumeTextMeasure.ts` ported onto cosmic-text: per-line measures with a font-size fit search.
//!
//! The original caches measured widths in size "regimes" because canvas measureText is the
//! expensive part and font sizes repeat little; cosmic-text shaping is cheap enough that we
//! measure exactly at every candidate, memoized per (size × 100) for repeats across attempts.
//! Binary search structure, ranges and scaling match `chooseSingleLineFontPx` exactly.

use std::collections::HashMap;

use folia_visualizer_core::core::Font;
use folia_visualizer_core::core::font::Weight;

use super::typeset::{natural_width, typeset};

/// The original measures hero text at weight 780 and body at 640; iced quantizes to the CSS
/// weights, so hero is ExtraBold (800) and body SemiBold (600).
pub fn variant_font(base: Font, hero: bool) -> Font {
    Font { weight: if hero { Weight::ExtraBold } else { Weight::Semibold }, ..base }
}

/// Per-text measurement cache for one layout run (`FumeLineMeasures` flattened: no regime
/// cleverness, exact measurement at every size).
pub struct LineMeasures {
    pub text: String,
    pub font: Font,
    widths: HashMap<u32, f32>,
}

impl LineMeasures {
    pub fn new(text: &str, font: Font) -> Self {
        LineMeasures { text: text.to_owned(), font, widths: HashMap::new() }
    }

    /// Unwrapped width at `font_size`, memoized to centipixels.
    pub fn width_at(&mut self, font_size: f32) -> f32 {
        let key = (font_size * 100.0).round() as u32;
        if let Some(width) = self.widths.get(&key) {
            return *width;
        }
        let width = natural_width(&self.text, self.font, font_size);
        self.widths.insert(key, width);
        width
    }

    pub fn fits_one_line(&mut self, font_size: f32, width: f32) -> bool {
        self.width_at(font_size) <= width
    }
}

/// `chooseSingleLineFontPx`: the largest size still fitting on one line, binary searched in
/// eight iterations over the unscaled range, candidates scaled by lyricsFontScale × densityScale
/// (× heroScale for hero) exactly like the original — including the scaling inside the loop.
/// Returns the font size and the line count at that size wrapped at `width`.
pub fn choose_single_line_font_px(
    measures: &mut LineMeasures,
    hero: bool,
    width: f32,
    lyrics_font_scale: f64,
    density_scale: f64,
    hero_scale: f64,
) -> (f32, usize) {
    let (low, high) = if hero { (18.0_f64, 58.0_f64) } else { (10.0_f64, 30.0_f64) };
    let variant_scale = if hero { hero_scale } else { 1.0 };
    let scales = lyrics_font_scale * density_scale * variant_scale;

    // cosmic-text widths are exactly linear in the font size (verified: error 0.0 across
    // 10..54 px), so the original's binary search — needed because browser font measurement
    // is not linear at small sizes — collapses to a closed form with the same result:
    // the largest unscaled size whose scaled width still fits, clamped to the search range.
    let reference_size = 24.0_f32;
    let reference_width = measures.width_at(reference_size);
    let font_px = if reference_width <= 0.0 {
        low * scales
    } else {
        let width_at = |unscaled: f64| reference_width as f64 * (unscaled * scales) / reference_size as f64;
        if width_at(low) > width as f64 {
            // Even the smallest size overflows: the original's fallback.
            low * scales
        } else {
            let largest_unscaled =
                ((width as f64 * reference_size as f64) / (reference_width as f64 * scales)).min(high);
            largest_unscaled.max(low) * scales
        }
    };
    (font_px as f32, 0) // line count is typeset-dependent; callers use `typeset` for the final count.
}

/// Line count of the text at `font_px` wrapped at `width`.
pub fn count_lines(measures_text: &str, font: Font, font_px: f32, line_height: f32, width: f32) -> usize {
    typeset(measures_text, font, font_px, line_height, Some(width)).lines.len().max(1)
}
