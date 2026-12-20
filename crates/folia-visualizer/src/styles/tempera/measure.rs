// Original tempera/temperaMeasure.ts: word measurement for the collage typesetter. The
// original measures through pretext with an LRU cache; the port measures through the shared
// cosmic-text shaping pipeline — one layout pass per word, resolved once per shot at scene
// build, so the cache matters less and is dropped.
use folia_render_text::glyphs::shape;

use super::types::Segment;

/// One grapheme inside its word: the advance from the word's left edge and the shaped width.
#[derive(Debug, Clone, PartialEq)]
pub struct WordGlyph {
    pub char: String,
    pub start_time: f64,
    pub end_time: f64,
    /// Advance from the word's left edge to this glyph's left edge.
    pub offset: f64,
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordUnit {
    pub line_index: usize,
    pub segment_index: usize,
    pub text: String,
    /// Source offsets, used to tell a real space from a mere segmentation boundary.
    pub start_offset: usize,
    pub end_offset: usize,
    /// Horizontal space to insert before this word, in pixels.
    pub leading_gap: f64,
    /// Multiplier on the shot's base font size; the hierarchy accent lives here.
    pub scale: f64,
    pub width: f64,
    pub glyphs: Vec<WordGlyph>,
    pub start_time: f64,
    pub end_time: f64,
}

fn measure_text(text: &str, size: f64, font: folia_visualizer_core::core::Font) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let measured = f64::from(shape(text, size as f32, font).width);
    measured.max(size * 0.08)
}

fn measure_grapheme(char: &str, size: f64, font: folia_visualizer_core::core::Font) -> f64 {
    if char.trim().is_empty() { size * 0.3 } else { measure_text(char, size, font) }
}

/// Measures one word and lays its graphemes out inside the shaped width, so the sum of the
/// per-glyph advances always equals what the shaper reports for the whole word — the shaping
/// difference distributes proportionally instead of nudging a single glyph.
pub fn build_word_unit(
    segment: &Segment,
    line_index: usize,
    segment_index: usize,
    font_size: f64,
    scale: f64,
    font: folia_visualizer_core::core::Font,
) -> Option<WordUnit> {
    let glyphs: Vec<&(String, f64, f64)> = segment.graphemes.iter().filter(|grapheme| !grapheme.0.is_empty()).collect();
    if glyphs.is_empty() {
        return None;
    }
    let scaled_size = font_size * scale;
    let raw: Vec<f64> = glyphs.iter().map(|grapheme| measure_grapheme(&grapheme.0, scaled_size, font)).collect();
    let raw_total: f64 = raw.iter().sum();
    let shaped = measure_text(segment.text.trim_end(), scaled_size, font);
    let correction = if raw_total > 0.0 { shaped / raw_total } else { 1.0 };
    let mut offset = 0.0;
    let placed: Vec<WordGlyph> = glyphs
        .iter()
        .enumerate()
        .map(|(index, grapheme)| {
            let width = raw[index] * correction;
            let glyph =
                WordGlyph { char: grapheme.0.clone(), start_time: grapheme.1, end_time: grapheme.2, offset, width };
            offset += width;
            glyph
        })
        .collect();
    Some(WordUnit {
        line_index,
        segment_index,
        text: segment.text.clone(),
        start_offset: segment.start_offset,
        end_offset: segment.end_offset,
        leading_gap: 0.0,
        scale,
        width: offset,
        start_time: placed.first().map_or(segment.start_time, |glyph| glyph.start_time),
        end_time: placed.last().map_or(segment.end_time, |glyph| glyph.end_time),
        glyphs: placed,
    })
}
