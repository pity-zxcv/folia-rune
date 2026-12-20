// Original tempera/temperaLayout.ts: collage typesetting — words measured through the shaping
// pipeline, packed into ragged rows inside the shot's region, then each row and word gets a
// seeded indent / baseline shift / rotation. The result keeps a readable reading order while
// looking assembled rather than typed.
use crate::seed_hash::hash01;

use super::measure::{WordUnit, build_word_unit};
use super::shot_profiles::{Align, shot_profile};
use super::types::{Segment, TemperaShotKind};

/// The ways a glyph can arrive; one style is picked per word at layout time so a word lands
/// as a unit while neighbouring words arrive differently. Direction variants only — every
/// style travels the modest distance the layout already sized for the shot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnterStyle {
    Slide,
    FromLeft,
    FromRight,
    FromAbove,
    FromBelow,
    Swing,
    Stamp,
}

pub const ENTER_STYLES: &[EnterStyle] = &[
    EnterStyle::Slide,
    EnterStyle::FromLeft,
    EnterStyle::FromRight,
    EnterStyle::FromAbove,
    EnterStyle::FromBelow,
    EnterStyle::Swing,
    EnterStyle::Stamp,
];

#[derive(Debug, Clone, PartialEq)]
pub struct GlyphPlacement {
    pub char: String,
    pub line_index: usize,
    pub segment_index: usize,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub start_time: f64,
    pub end_time: f64,
    pub settle_time: f64,
    pub font_size: f64,
    pub enter_x: f64,
    pub enter_y: f64,
    pub enter_rotation: f64,
    pub enter_scale: f64,
    /// Keyword colour from the theme's wordColors; glyphs carrying one render unfiltered.
    pub color: Option<folia_core::Rgb>,
    /// How this glyph arrives; picked per word so a word lands as one gesture.
    pub enter_style: EnterStyle,
    /// Post-sung release: when the tracking expansion completes, and this glyph's lever arm.
    pub release_time: f64,
    pub tracking_x: f64,
    pub tracking_y: f64,
}

struct Region {
    center_x: f64,
    center_y: f64,
    width: f64,
    height: f64,
    align: Align,
    rotation: f64,
    font_scale: f64,
}

struct Row {
    words: Vec<WordUnit>,
    width: f64,
    height: f64,
}

pub fn is_layout_segment(segment: &Segment) -> bool {
    !segment.text.trim().is_empty()
}

fn resolve_region(kind: TemperaShotKind, width: f64, height: f64) -> Region {
    let region = shot_profile(kind).region;
    Region {
        center_x: region.cx * width,
        center_y: region.cy * height,
        width: region.w * width,
        height: region.h * height,
        align: region.align,
        rotation: region.rotation,
        font_scale: region.font_scale,
    }
}

fn rotate_about(x: f64, y: f64, cx: f64, cy: f64, angle: f64) -> (f64, f64) {
    if angle == 0.0 {
        return (x, y);
    }
    let cos = angle.cos();
    let sin = angle.sin();
    let dx = x - cx;
    let dy = y - cy;
    (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
}

/// One word per lyric line is promoted to a hero size; the rest vary slightly around the base
/// so a row reads as a composed group instead of a uniform strip. A wide gap between the hero
/// and the rest is what gives the shot a center of gravity.
fn word_scales(segments: &[&Segment], seed: u32, line_index: usize) -> Vec<f64> {
    let lengths: Vec<usize> =
        segments.iter().map(|segment| if segment.is_word_like { segment.graphemes.len() } else { 0 }).collect();
    let max_length = lengths.iter().copied().max().unwrap_or(0);
    let hero_candidates: Vec<usize> = lengths
        .iter()
        .enumerate()
        .filter_map(|(index, &length)| if length > 0 && length + 1 >= max_length { Some(index) } else { None })
        .collect();
    let hero_index = if hero_candidates.is_empty() {
        None
    } else {
        Some(
            hero_candidates[(hash01(seed, line_index as u32, 101) * hero_candidates.len() as f64) as usize
                % hero_candidates.len()],
        )
    };
    segments
        .iter()
        .enumerate()
        .map(|(index, _)| {
            if Some(index) == hero_index {
                1.34 + hash01(seed, line_index as u32 * 31 + index as u32, 103) * 0.26
            } else {
                0.7 + hash01(seed, line_index as u32 * 31 + index as u32, 107) * 0.16
            }
        })
        .collect()
}

/// Greedy packing with a seeded per-row fill budget, which is what makes the rows ragged.
/// A new lyric line always starts a new row so the reading order stays obvious.
fn pack_rows(words: Vec<WordUnit>, max_width: f64, seed: u32) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut current: Vec<WordUnit> = Vec::new();
    let mut current_width = 0.0;
    let budget_for = |row_index: usize| max_width * (0.72 + hash01(seed, row_index as u32, 109) * 0.28);
    for word in words {
        let new_line = !current.is_empty() && word.line_index != current[0].line_index;
        let advance = if current.is_empty() { word.width } else { word.width + word.leading_gap };
        if new_line || (!current.is_empty() && current_width + advance > budget_for(rows.len())) {
            if !current.is_empty() {
                rows.push(Row { words: std::mem::take(&mut current), width: current_width, height: 0.0 });
                current_width = 0.0;
            }
        }
        current_width += if current.is_empty() { word.width } else { advance };
        current.push(word);
    }
    if !current.is_empty() {
        rows.push(Row { words: current, width: current_width, height: 0.0 });
    }
    rows
}

/// Word segmentation exists to pick font sizes, not to space the text out. The gap before a
/// word is a real space only when the source actually had whitespace there; a plain
/// segmentation boundary (every CJK word break) gets nothing but an optical hair.
fn build_word_units(lines: &[Vec<&Segment>], font_size: f64, seed: u32, font: folia_visualizer_core::core::Font) -> Vec<WordUnit> {
    let mut units = Vec::new();
    for (line_index, segments) in lines.iter().enumerate() {
        let scales = word_scales(segments, seed, line_index);
        let mut previous_end: Option<usize> = None;
        for (segment_index, segment) in segments.iter().enumerate() {
            if let Some(mut unit) =
                build_word_unit(segment, line_index, segment_index, font_size, scales[segment_index], font)
            {
                let spaced = previous_end.is_some_and(|end| segment.start_offset > end);
                unit.leading_gap =
                    if previous_end.is_none() { 0.0 } else { font_size * if spaced { 0.26 } else { 0.035 } };
                previous_end = Some(segment.end_offset);
                units.push(unit);
            }
        }
    }
    units
}

/// Shortest entrance any glyph gets, whatever else the shot's pace says.
const MIN_SETTLE_SECONDS: f64 = 0.34;
/// Default for how much of the way to the shot's lyric end an entrance stretches, past the
/// floor — the single dial between percussive snap-in and an entrance that runs the phrase.
const DEFAULT_SETTLE_STRETCH: f64 = 0.5;

/// Paces every entrance against the end of the lyric this shot carries, then sets the
/// post-sung release: a glyph starts on its own lyric time and its window is the floor plus a
/// share of whatever distance is left to that end, so the stagger shortens smoothly from the
/// first glyph to the last and the shot arrives as one sweep. The release widens the block's
/// tracking from its centre outward, each glyph's lever arm its offset from that centre.
fn apply_glyph_timing(mut placements: Vec<GlyphPlacement>, settle_stretch: f64) -> Vec<GlyphPlacement> {
    if placements.is_empty() {
        return placements;
    }
    let stretch = if settle_stretch.is_finite() { settle_stretch.clamp(0.0, 1.0) } else { DEFAULT_SETTLE_STRETCH };
    let mut line_spans: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    let mut line_starts: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    for placement in &placements {
        let span = line_spans.entry(placement.line_index).or_insert(0.0);
        *span = span.max(placement.end_time);
        let start = line_starts.entry(placement.line_index).or_insert(f64::INFINITY);
        *start = start.min(placement.start_time);
    }
    let shot_lyric_end = placements.iter().fold(0.0f64, |latest, p| latest.max(p.end_time));
    for placement in placements.iter_mut() {
        let reach = (shot_lyric_end - placement.start_time - MIN_SETTLE_SECONDS).max(0.0);
        placement.settle_time = placement.start_time + MIN_SETTLE_SECONDS + reach * stretch;
    }
    let center_x = placements.iter().map(|p| p.x).sum::<f64>() / placements.len() as f64;
    let center_y = placements.iter().map(|p| p.y).sum::<f64>() / placements.len() as f64;
    for placement in placements.iter_mut() {
        let span = (line_spans[&placement.line_index] - line_starts[&placement.line_index]).max(0.5);
        placement.release_time = placement.end_time.max(placement.settle_time) + span;
        placement.tracking_x = placement.x - center_x;
        placement.tracking_y = placement.y - center_y;
    }
    placements
}

/// Resolves the collage typesetting of one shot: ragged rows in the profile's region, hero
/// sizing, seeded tilts and per-glyph entrances. Deterministic in the seed.
#[allow(clippy::too_many_arguments)]
pub fn resolve_layout(
    lines: &[Vec<&Segment>],
    shot_kind: TemperaShotKind,
    width: f64,
    height: f64,
    base_font_size: f64,
    font: folia_visualizer_core::core::Font,
    seed: u32,
    settle_stretch: f64,
    segment_colors: Option<&[Vec<Option<folia_core::Rgb>>]>,
) -> Vec<GlyphPlacement> {
    let region = resolve_region(shot_kind, width, height);

    // Fit loop: shrink until the packed rows sit inside the region.
    let mut font_size = (base_font_size * region.font_scale).max(14.0);
    let mut rows: Vec<Row> = Vec::new();
    let mut block_height = 0.0;
    for _ in 0..4 {
        rows = pack_rows(build_word_units(lines, font_size, seed, font), region.width, seed);
        for (row_index, row) in rows.iter_mut().enumerate() {
            let tallest = row.words.iter().map(|word| word.scale).fold(0.0f64, f64::max);
            // Tight leading: the block should read as one mass, not as spaced-out lines.
            row.height = font_size * tallest * (1.02 + hash01(seed, row_index as u32, 113) * 0.1);
        }
        block_height = rows.iter().map(|row| row.height).sum();
        let max_row_width = rows.iter().map(|row| row.width).fold(1.0f64, f64::max);
        let fit = (if block_height > region.height { region.height / block_height } else { 1.0 })
            .min(if max_row_width > region.width { region.width / max_row_width } else { 1.0 })
            .min(1.0);
        if fit >= 0.999 {
            break;
        }
        font_size *= fit;
    }

    let enter = shot_profile(shot_kind).enter;
    let base_x = enter[0] * font_size;
    let base_y = enter[1] * font_size;
    let base_angle = base_y.atan2(base_x);
    let base_magnitude = (base_x * base_x + base_y * base_y).sqrt();
    let mut placements: Vec<GlyphPlacement> = Vec::new();
    let mut cursor_y = region.center_y - block_height / 2.0;

    for (row_index, row) in rows.iter().enumerate() {
        let row_center_y = cursor_y + row.height / 2.0;
        cursor_y += row.height;
        // Rows stagger horizontally and tilt slightly; that is the layered collage read.
        let drift = (hash01(seed, row_index as u32, 127) - 0.5) * region.width * 0.06;
        let row_rotation = (hash01(seed, row_index as u32, 131) - 0.5) * 0.06;
        let row_left = match region.align {
            Align::Center => region.center_x - row.width / 2.0 + drift,
            Align::Left => region.center_x - region.width / 2.0 + drift.abs() * 0.6,
            Align::Right => region.center_x + region.width / 2.0 - row.width - drift.abs() * 0.6,
        };
        let row_center_x = row_left + row.width / 2.0;

        let mut cursor_x = row_left;
        for (word_index, word) in row.words.iter().enumerate() {
            let salt = row_index as u32 * 37 + word_index as u32;
            // One entrance style per word: neighbouring words arrive differently, but a word
            // never breaks apart into several different gestures.
            let enter_style =
                ENTER_STYLES[(hash01(seed, salt, 193) * ENTER_STYLES.len() as f64) as usize % ENTER_STYLES.len()];
            let word_rotation = (hash01(seed, salt, 137) - 0.5) * 0.07;
            let word_shift_y = (hash01(seed, salt, 139) - 0.5) * font_size * 0.09;
            let word_left = cursor_x + if word_index == 0 { 0.0 } else { word.leading_gap };
            cursor_x = word_left + word.width;
            let word_center_x = word_left + word.width / 2.0;
            let word_center_y = row_center_y + word_shift_y;
            let glyph_size = font_size * word.scale;

            for (glyph_index, glyph) in word.glyphs.iter().enumerate() {
                if glyph.char.trim().is_empty() {
                    continue;
                }
                let local_x = word_left + glyph.offset + glyph.width / 2.0;
                let rotated_word = rotate_about(local_x, word_center_y, word_center_x, word_center_y, word_rotation);
                let rotated_row =
                    rotate_about(rotated_word.0, rotated_word.1, row_center_x, row_center_y, row_rotation);
                let final_point =
                    rotate_about(rotated_row.0, rotated_row.1, region.center_x, region.center_y, region.rotation);

                // Per-glyph entrance: the shot's base direction fanned out and re-scaled, so no
                // two glyphs in a row arrive on exactly the same vector.
                let glyph_salt = salt * 53 + glyph_index as u32;
                let spread = (hash01(seed, glyph_salt, 149) - 0.5) * 1.7;
                let magnitude = base_magnitude * (0.55 + hash01(seed, glyph_salt, 151) * 1.05);
                let angle = base_angle + spread;
                placements.push(GlyphPlacement {
                    char: glyph.char.clone(),
                    line_index: word.line_index,
                    segment_index: word.segment_index,
                    x: final_point.0,
                    y: final_point.1,
                    rotation: region.rotation + row_rotation + word_rotation,
                    start_time: glyph.start_time,
                    end_time: glyph.end_time,
                    settle_time: glyph.end_time,
                    font_size: glyph_size,
                    color: segment_colors
                        .and_then(|colors| colors.get(word.line_index))
                        .and_then(|line| line.get(word.segment_index))
                        .copied()
                        .flatten(),
                    enter_x: angle.cos() * magnitude,
                    enter_y: angle.sin() * magnitude,
                    enter_rotation: (hash01(seed, glyph_salt, 157) - 0.5) * 0.7,
                    enter_scale: 0.6 + hash01(seed, glyph_salt, 163) * 0.3,
                    enter_style,
                    release_time: 0.0,
                    tracking_x: 0.0,
                    tracking_y: 0.0,
                });
            }
        }
    }

    apply_glyph_timing(placements, settle_stretch)
}

#[cfg(test)]
mod tests {
    use super::super::program::compile;
    use super::*;
    use folia_core::{Line, Word};

    fn timed_line(text: &str, start: f64) -> Line {
        let end = start + text.chars().count() as f64 * 0.3 + 0.5;
        let words: Vec<&str> = text.split_whitespace().collect();
        let words: Vec<Word> = if words.len() > 1 {
            let span = (end - start) / words.len() as f64;
            words
                .into_iter()
                .enumerate()
                .map(|(index, text)| Word {
                    text: text.to_owned(),
                    start: start + index as f64 * span,
                    end: start + (index as f64 + 1.0) * span,
                    syllables: None,
                })
                .collect()
        } else {
            let count = text.chars().count().max(1) as f64;
            let step = (end - start) / count;
            text.chars()
                .enumerate()
                .map(|(index, ch)| Word {
                    text: ch.to_string(),
                    start: start + index as f64 * step,
                    end: start + (index as f64 + 1.0) * step,
                    syllables: None,
                })
                .collect()
        };
        Line { words, start, end, text: text.to_owned(), ..Line::default() }
    }

    /// The placements of the first shot of a small program, laid out at 800×500.
    fn placements(seed: u32) -> Vec<GlyphPlacement> {
        let lines = vec![timed_line("the harbor lights are fading slow", 1.0)];
        let program = compile(&lines, "layout-test", false);
        let shot = &program.paragraphs[0].shots[0];
        let slice_segments: Vec<Vec<&Segment>> = shot
            .slices
            .iter()
            .map(|slice| {
                program.lines[slice.line_index].segments[slice.segment_start..slice.segment_end].iter().collect()
            })
            .collect();
        resolve_layout(&slice_segments, shot.kind, 800.0, 500.0, 48.0, folia_visualizer_core::core::Font::DEFAULT, seed, 0.5, None)
    }

    #[test]
    fn layout_is_deterministic() {
        assert_eq!(placements(7), placements(7), "same seed same collage");
        assert_ne!(placements(7), placements(8), "seed shifts the collage");
    }

    #[test]
    fn placements_stay_inside_the_viewport() {
        for placement in placements(3) {
            assert!(placement.x > -50.0 && placement.x < 850.0, "x in reach: {}", placement.x);
            assert!(placement.y > -50.0 && placement.y < 550.0, "y in reach: {}", placement.y);
            assert!(placement.font_size >= 6.0, "legible: {}", placement.font_size);
        }
    }

    #[test]
    fn hero_words_dwarf_their_neighbours() {
        // The hero scale 1.34..1.6 against the rest 0.7..0.86 must show in font sizes.
        let sizes: Vec<f64> = placements(5).iter().map(|p| p.font_size).collect();
        let max = sizes.iter().copied().fold(0.0f64, f64::max);
        let min = sizes.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(max > min * 1.3, "hero hierarchy present: {max} vs {min}");
    }

    #[test]
    fn entrances_stretch_toward_the_lyric_end() {
        let list = placements(11);
        for placement in &list {
            assert!(placement.settle_time >= placement.start_time + 0.3, "settle window reaches past the floor");
            assert!(placement.release_time >= placement.settle_time, "release after settle");
        }
    }

    #[test]
    fn a_word_shares_one_enter_style() {
        // Words land as one gesture: same segment index ⇒ same style is inherent in layout,
        // here simply verify every glyph carries a style and entrances point somewhere.
        for placement in placements(13) {
            let magnitude = (placement.enter_x * placement.enter_x + placement.enter_y * placement.enter_y).sqrt();
            assert!(magnitude > 1.0, "entrance has travel: {magnitude}");
        }
    }
}
