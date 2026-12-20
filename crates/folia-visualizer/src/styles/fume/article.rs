//! `fumeArticleLayout.ts`: the whole lyric sheet typeset as one article. Fully deterministic in
//! its inputs (lines, viewport, font, scales, seed key), so the same song always composes the
//! same paper. The original runs attempts in slices over many frames; the measurements here are
//! cheap enough that the whole search runs synchronously.
use super::math::{clamp, seeded};
use super::measure::{LineMeasures, choose_single_line_font_px, count_lines, variant_font};
use super::typeset::{Typeset, typeset};
use folia_core::Line;
use folia_visualizer_core::core::Font;
use std::collections::HashMap;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Body,
    Hero,
}
impl Variant {
    pub fn hero(self) -> bool {
        self == Variant::Hero
    }
}
/// A visual line inside a block, in grapheme units (`RenderLineSlice`): the camera and the
/// reveal both track positions along these.
#[derive(Debug, Clone, Default)]
pub struct RenderLine {
    /// Grapheme range within the block text.
    pub start: usize,
    pub end: usize,
    /// Byte range within the block text.
    pub byte_start: usize,
    pub byte_end: usize,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    /// x of every grapheme boundary within the line, relative to the line's left edge:
    /// len is the line's grapheme count + 1, the last entry the line width.
    pub boundary_x: Vec<f32>,
}
/// One lyric line's block on the paper (`FumeBlock`, minus the pretext internals).
#[derive(Debug, Clone)]
pub struct Block {
    pub source_line_index: usize,
    pub line: Line,
    pub variant: Variant,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub inner_width: f32,
    pub font_px: f32,
    pub line_height: f32,
    /// The wrapped text with per-glyph positions — the render detail.
    pub typeset: Typeset,
    /// Visual lines in grapheme units, derived from `typeset`.
    pub render_lines: Vec<RenderLine>,
    /// Timed word ranges over the block's graphemes (reveal).
    pub word_ranges: Vec<super::reveal::WordRange>,
    /// Grapheme count of the block text.
    pub grapheme_count: usize,
}
/// `FumeArticleLayout` minus the pretext internals; blocks keep source order in `chronological`.
#[derive(Debug, Clone)]
pub struct Article {
    pub width: f32,
    pub height: f32,
    pub viewport_height: f32,
    pub columns: usize,
    pub gap: f32,
    pub paper_bounds: (f32, f32, f32, f32),
    /// In placement order (the deterministic shuffle).
    pub blocks: Vec<Block>,
    /// Indices into `blocks`, sorted back to lyric order.
    pub chronological: Vec<usize>,
}
fn count_renderable_graphemes(text: &str) -> usize {
    folia_lyrics::graphemes(text).iter().filter(|range| !text[range.start..range.end].trim().is_empty()).count()
}
/// `chooseNaturalBlockVariant`: choruses and occasional centered short lines go big.
fn natural_variant(line: &Line, index: usize, total: usize) -> Variant {
    let count = count_renderable_graphemes(&line.text);
    if count == 0 {
        return Variant::Body;
    }
    if line.is_chorus && count <= 22 {
        return Variant::Hero;
    }
    let short_enough = (4..=28).contains(&count);
    let centered = (index as f64 - total as f64 / 2.0).abs() / total.max(1) as f64;
    let random = seeded(&format!("{}:{}", line.text, index));
    if short_enough && centered < 0.72 && ((index + 1) % 6 == 0 || random > 0.965) {
        Variant::Hero
    } else {
        Variant::Body
    }
}
/// `chooseFallbackHeroBlockIndex`: when nothing went big naturally, the best candidate does.
fn fallback_hero(entries: &[(usize, &Line)]) -> Option<usize> {
    let total = entries.len();
    if total == 0 {
        return None;
    }
    let has_natural =
        entries.iter().enumerate().any(|(block_index, (_, line))| natural_variant(line, block_index, total).hero());
    if has_natural {
        return None;
    }
    let mut best: Option<(usize, f64)> = None;
    for (block_index, (_, line)) in entries.iter().enumerate() {
        let count = count_renderable_graphemes(&line.text);
        if count == 0 {
            continue;
        }
        let comfortable = (4..=28).contains(&count);
        let acceptable = count <= 36;
        if !comfortable && !acceptable {
            continue;
        }
        let centered = (block_index as f64 - total as f64 / 2.0).abs() / total.max(1) as f64;
        let center_score = 1.0 - centered;
        let length_score = if (6..=22).contains(&count) {
            1.0
        } else if count <= 28 {
            0.72
        } else {
            0.36
        };
        let chorus_score = if line.is_chorus { 0.28 } else { 0.0 };
        let jitter = seeded(&format!("{}:{}:fallback-hero", line.text, block_index)) * 0.04;
        let score = center_score * 0.62 + length_score * 0.34 + chorus_score + jitter;
        if best.map_or(true, |(_, best_score)| score > best_score) {
            best = Some((block_index, score));
        }
    }
    if let Some((index, _)) = best {
        return Some(index);
    }
    // Last resort: the shortest printable line.
    entries
        .iter()
        .enumerate()
        .filter(|(_, (_, line))| count_renderable_graphemes(&line.text) > 0)
        .min_by_key(|(_, (_, line))| count_renderable_graphemes(&line.text))
        .map(|(index, _)| index)
}
/// Geometry inputs of one attempt (`FumeLayoutAttemptOptions`).
#[derive(Debug, Clone, Copy)]
pub struct Attempt {
    pub paper_width: f32,
    pub viewport_height: f32,
    pub columns: usize,
    pub gap: f32,
    pub density_scale: f64,
    pub render: bool,
}
/// `buildArticleLayoutAttempt`: one placement pass. In measure mode typesetting is skipped and
/// only heights are computed — exactly like the original's two modes.
#[allow(clippy::too_many_arguments)]
fn layout_attempt(
    lines: &[Line],
    viewport: (f32, f32),
    font: Font,
    lyrics_font_scale: f64,
    hero_scale: f64,
    attempt: Attempt,
    seed_key: &str,
    measures: &mut HashMap<String, LineMeasures>,
) -> Option<(Article, f32)> {
    if viewport.0 <= 0.0 || viewport.1 <= 0.0 || lines.is_empty() {
        return None;
    }
    let horizontal_margin = (viewport.0 * 0.86).max(280.0);
    let vertical_margin = (viewport.1 * 0.82).max(220.0);
    let column_width = (attempt.paper_width - attempt.gap * (attempt.columns - 1) as f32) / attempt.columns as f32;
    // The deterministic placement shuffle: same seed key, same paper.
    let mut filtered: Vec<(usize, &Line)> =
        lines.iter().enumerate().filter(|(_, line)| !line.text.trim().is_empty()).collect();
    filtered.sort_by(|(left_index, left), (right_index, right)| {
        let left_seed = seeded(&format!("{}:{}:{}", seed_key, left_index, left.text));
        let right_seed = seeded(&format!("{}:{}:{}", seed_key, right_index, right.text));
        left_seed.total_cmp(&right_seed)
    });
    let total = filtered.len();
    let forced_hero = fallback_hero(&filtered);
    let mut blocks: Vec<Block> = Vec::with_capacity(total);
    let mut column_heights = vec![vertical_margin; attempt.columns];
    let mut body_tie_cursor = 0usize;
    let mut hero_tie_cursor = 0usize;
    for (block_index, (source_index, line)) in filtered.iter().enumerate() {
        let variant =
            if Some(block_index) == forced_hero { Variant::Hero } else { natural_variant(line, block_index, total) };
        let hero = variant.hero();
        let hero_span_columns = if hero { attempt.columns.min(if attempt.columns <= 1 { 1 } else { 2 }) } else { 1 };
        let hero_span_width = if hero_span_columns > 1 {
            column_width * hero_span_columns as f32 + attempt.gap * (hero_span_columns - 1) as f32
        } else {
            attempt.paper_width
        };
        let block_width = if hero {
            if hero_span_columns == 1 {
                attempt.paper_width
            } else if attempt.columns == 2 {
                column_width * 1.5 + attempt.gap * 0.5
            } else {
                hero_span_width
            }
        } else {
            column_width
        };
        let inner_width = block_width.max(120.0);
        let measure_key = format!("{}:{}", if hero { "hero" } else { "body" }, line.text);
        let entry =
            measures.entry(measure_key).or_insert_with(|| LineMeasures::new(&line.text, variant_font(font, hero)));
        let (font_px, _) =
            choose_single_line_font_px(entry, hero, inner_width, lyrics_font_scale, attempt.density_scale, hero_scale);
        let line_height = (font_px * if hero { 1.02 } else { 1.06 }).round();
        let block_gap = if hero { (line_height * 0.2).round().max(6.0) } else { (line_height * 0.08).round().max(2.0) };
        let variant_font_resolved = variant_font(font, hero);
        let line_count = count_lines(&line.text, variant_font_resolved, font_px, line_height, inner_width);
        let block_height = line_count as f32 * line_height;
        let x: f32;
        let y: f32;
        if hero {
            if hero_span_columns == 1 {
                y = column_heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                x = horizontal_margin;
                column_heights[0] = y + block_height + block_gap;
            } else {
                let mut best_height = f32::INFINITY;
                let mut candidates: Vec<usize> = Vec::new();
                for start_column in 0..=(attempt.columns - hero_span_columns) {
                    let covered = (start_column..start_column + hero_span_columns)
                        .map(|column| column_heights[column])
                        .fold(f32::NEG_INFINITY, f32::max);
                    if covered < best_height {
                        best_height = covered;
                        candidates.clear();
                        candidates.push(start_column);
                    } else if covered == best_height {
                        candidates.push(start_column);
                    }
                }
                let target_start =
                    if candidates.is_empty() { 0 } else { candidates[hero_tie_cursor % candidates.len()] };
                hero_tie_cursor += 1;
                y = best_height;
                x = horizontal_margin
                    + target_start as f32 * (column_width + attempt.gap)
                    + ((hero_span_width - block_width) * 0.5).max(0.0);
                for column in target_start..target_start + hero_span_columns {
                    column_heights[column] = y + block_height + block_gap;
                }
            }
        } else {
            let mut min_height = column_heights[0];
            let mut candidates: Vec<usize> = vec![0];
            for column in 1..attempt.columns {
                let height = column_heights[column];
                if height < min_height {
                    min_height = height;
                    candidates.clear();
                    candidates.push(column);
                } else if height == min_height {
                    candidates.push(column);
                }
            }
            let target = candidates[body_tie_cursor % candidates.len()];
            body_tie_cursor += 1;
            x = horizontal_margin + target as f32 * (column_width + attempt.gap);
            y = column_heights[target];
            column_heights[target] = y + block_height + block_gap;
        }
        let typeset_detail = if attempt.render {
            typeset(&line.text, variant_font_resolved, font_px, line_height, Some(inner_width))
        } else {
            Typeset::default()
        };
        let render_lines = if attempt.render {
            build_render_lines(&line.text, &typeset_detail, hero, block_width, line_height)
        } else {
            Vec::new()
        };
        let word_ranges = super::reveal::build_word_ranges(line);
        let grapheme_count = folia_lyrics::graphemes(&line.text).len();
        blocks.push(Block {
            source_line_index: *source_index,
            line: (*line).clone(),
            variant,
            x,
            y,
            width: block_width,
            height: block_height,
            inner_width,
            font_px,
            line_height,
            typeset: typeset_detail,
            render_lines,
            word_ranges,
            grapheme_count,
        });
    }
    let article_height = column_heights.iter().copied().fold(0.0_f32, f32::max) + vertical_margin;
    let mut chronological: Vec<usize> = (0..blocks.len()).collect();
    chronological.sort_by_key(|index| blocks[*index].source_line_index);
    Some((
        Article {
            width: attempt.paper_width + horizontal_margin * 2.0,
            height: article_height,
            viewport_height: attempt.viewport_height,
            columns: attempt.columns,
            gap: attempt.gap,
            paper_bounds: (
                horizontal_margin,
                vertical_margin,
                horizontal_margin + attempt.paper_width,
                (article_height - vertical_margin).max(vertical_margin),
            ),
            blocks,
            chronological,
        },
        article_height,
    ))
}
/// `buildArticleLayout`: search column counts and density scales for the paper that lands
/// closest to `viewportHeight × 2.45`, then typeset the winner.
pub fn build_article(
    lines: &[Line],
    viewport: (f32, f32),
    font: Font,
    lyrics_font_scale: f64,
    hero_scale: f64,
    seed_key: &str,
) -> Option<Article> {
    if viewport.0 <= 0.0 || viewport.1 <= 0.0 || lines.is_empty() {
        return None;
    }
    let paper_width = clamp((viewport.0 * 1.95).max(viewport.0 + 520.0) as f64, 920.0, 2400.0) as f32;
    let viewport_height = viewport.1.max(240.0);
    let max_columns = if paper_width >= 1120.0 {
        4
    } else if paper_width >= 760.0 {
        3
    } else if paper_width >= 500.0 {
        2
    } else {
        1
    };
    let target_height = viewport_height * 2.45;
    let mut best: Option<(Attempt, f64)> = None;
    let mut measures: HashMap<String, LineMeasures> = HashMap::new();
    for columns in (1..=max_columns).rev() {
        let gap = clamp(
            (paper_width
                * if columns >= 4 {
                    0.0065
                } else if columns == 3 {
                    0.0085
                } else {
                    0.0115
                })
            .round() as f64,
            6.0,
            14.0,
        ) as f32;
        let (mut low, mut high) = (0.82_f64, 1.42_f64);
        for _ in 0..8 {
            let density_scale = (low + high) / 2.0;
            let attempt = Attempt { paper_width, viewport_height, columns, gap, density_scale, render: false };
            let attempt_seed = format!("{}:{}:{}", seed_key, columns, paper_width);
            let Some((_, height)) = layout_attempt(
                lines,
                viewport,
                font,
                lyrics_font_scale,
                hero_scale,
                attempt,
                &attempt_seed,
                &mut measures,
            ) else {
                continue;
            };
            let coverage_penalty = (height - target_height).abs() as f64;
            let overflow_penalty = if height < target_height { 0.0 } else { (height - target_height) as f64 * 0.14 };
            let score = coverage_penalty + overflow_penalty;
            if best.as_ref().map_or(true, |(_, best_score)| score < *best_score) {
                best = Some((attempt, score));
            }
            if height < target_height {
                low = density_scale;
            } else {
                high = density_scale;
            }
        }
    }
    let (winner, _) = best?;
    let attempt = Attempt { render: true, ..winner };
    // The render pass must use the same composed seed key the winning measure attempt scored
    // with — the placement shuffle depends on it, so a bare key would score one arrangement
    // and render another.
    let winner_seed = format!("{}:{}:{}", seed_key, winner.columns, paper_width);
    layout_attempt(lines, viewport, font, lyrics_font_scale, hero_scale, attempt, &winner_seed, &mut measures)
        .map(|(article, _)| article)
}
/// Render lines from a typeset block: byte ranges mapped back to grapheme units, boundary x
/// positions sampled at grapheme starts. Hero lines take the original's slight centering indent.
fn build_render_lines(text: &str, detail: &Typeset, hero: bool, block_width: f32, line_height: f32) -> Vec<RenderLine> {
    let grapheme_ranges = folia_lyrics::graphemes(text);
    // Byte offset -> grapheme index (the first grapheme starting at or after the byte).
    let grapheme_at = |byte: usize| -> usize { grapheme_ranges.partition_point(|range| range.start < byte) };
    let mut out = Vec::with_capacity(detail.lines.len());
    for (line_index, line) in detail.lines.iter().enumerate() {
        if line.glyphs.is_empty() {
            continue;
        }
        let start = grapheme_at(line.start);
        // End is exclusive: the grapheme index past the last covered one.
        let end = grapheme_at(line.end.max(line.start));
        let end = if end == start { (start + 1).min(grapheme_ranges.len()) } else { end.max(start) };
        // Boundary x positions: sample every grapheme start inside the range, then the line width.
        let mut boundary_x = Vec::with_capacity(end - start + 1);
        for grapheme in start..end {
            let byte = grapheme_ranges.get(grapheme).map(|range| range.start).unwrap_or(line.end);
            boundary_x.push(super::typeset::x_at(line, byte));
        }
        boundary_x.push(line.width);
        let left = if hero { ((block_width - line.width) * 0.08).max(0.0) } else { 0.0 };
        out.push(RenderLine {
            start,
            end,
            byte_start: line.start,
            byte_end: line.end,
            left,
            top: line_index as f32 * line_height,
            width: line.width,
            boundary_x,
        });
    }
    out
}
