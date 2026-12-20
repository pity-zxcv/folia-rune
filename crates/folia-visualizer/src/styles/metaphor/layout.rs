//! Typesetting (`metaphorLayout.ts`): a lyric line cut into word tokens, then placed into the
//! world by composition — block, stair, hero, column, scatter, justify. Units are em: one base
//! glyph height is 1. Glyph timing comes from the line's grapheme timeline, word segmentation
//! from the shared segmenter; the caller supplies the width measurement.
use super::Rng;
use folia_core::Line;
use folia_lyrics::{grapheme_timeline, graphemes, word_spans};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Composition {
    Block,
    Stair,
    Hero,
    Column,
    Scatter,
    Justify,
}
#[derive(Clone, Copy, Debug)]
pub struct TokenChar {
    pub t0: f64,
    pub t1: f64,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub text: String,
    pub chars: Vec<TokenChar>,
    pub word_like: bool,
    /// Whitespace only: takes width, draws nothing.
    pub space: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}
#[derive(Clone, Debug)]
pub struct Glyph {
    /// The grapheme text — the atlas key.
    pub cluster: String,
    pub x: f64,
    pub y: f64,
    /// Glyph height in em.
    pub size: f64,
    pub rot: f64,
    pub t0: f64,
    pub t1: f64,
    /// Index into `words`.
    pub word: usize,
    pub accent: bool,
    /// The keyword color index into the song's tint table, if any.
    pub tint: Option<usize>,
    /// 0..1, this glyph's own randomness.
    pub seed: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Word {
    pub rect: Rect,
    pub t0: f64,
    pub t1: f64,
}
#[derive(Clone, Debug)]
pub struct Layout {
    pub composition: Composition,
    pub glyphs: Vec<Glyph>,
    pub words: Vec<Word>,
    pub bounds: Rect,
}
/// One glyph's advance width in em.
pub type Measure<'a> = &'a dyn Fn(&str) -> f64;
const LINE_HEIGHT: f64 = 1.14;
/// A line → tokens, each carrying its characters' singing times. Mirrors `buildMetaphorTokens`,
/// including the fallback that sweeps leftover timeline glyphs into the last token.
pub fn build_tokens(line: &Line) -> Vec<Token> {
    let timeline = grapheme_timeline(line);
    let line_graphemes = graphemes(&line.text);
    let spans = word_spans(&line.text);
    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    for span in &spans {
        let count = span.end - span.start;
        let chars: Vec<TokenChar> =
            timeline.iter().skip(cursor).take(count).map(|item| TokenChar { t0: item.start, t1: item.end }).collect();
        cursor += count;
        if chars.is_empty() {
            continue;
        }
        let text: String = line_graphemes[span.start..span.end.min(line_graphemes.len())]
            .iter()
            .map(|range| &line.text[range.clone()])
            .collect();
        tokens.push(Token { text: text.clone(), chars, word_like: !span.blank, space: text.trim().is_empty() });
    }
    if cursor < timeline.len() {
        let rest: Vec<TokenChar> =
            timeline.iter().skip(cursor).map(|item| TokenChar { t0: item.start, t1: item.end }).collect();
        match tokens.last_mut() {
            Some(last) => last.chars.extend(rest),
            None => tokens.push(Token { text: String::new(), chars: rest, word_like: true, space: false }),
        }
    }
    tokens
}
/// Untimed text (the title card) → tokens, all sung at `time`.
pub fn build_text_tokens(text: &str, time: f64) -> Vec<Token> {
    let text_graphemes = graphemes(text);
    word_spans(text)
        .iter()
        .filter_map(|span| {
            let count = span.end - span.start;
            if count == 0 {
                return None;
            }
            let chars = vec![TokenChar { t0: time, t1: time }; count];
            let segment: String = text_graphemes[span.start..span.end.min(text_graphemes.len())]
                .iter()
                .map(|range| &text[range.clone()])
                .collect();
            Some(Token { text: segment.clone(), chars, word_like: !span.blank, space: segment.trim().is_empty() })
        })
        .collect()
}
fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}
fn token_advance(token: &Token, measure: Measure, grapheme_texts: &[String]) -> f64 {
    // The measure runs per grapheme. `grapheme_texts` aligns with token.chars.
    let _ = token;
    grapheme_texts.iter().map(|char| measure(char)).sum()
}
/// Break tokens into rows at `max_width`; whitespace at row edges does not count.
fn wrap_rows(tokens: &[Token], widths: &[f64], max_width: f64) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut width = 0.0;
    for (index, token) in tokens.iter().enumerate() {
        if row.is_empty() && token.space {
            continue;
        }
        if !row.is_empty() && !token.space && width + widths[index] > max_width {
            rows.push(std::mem::take(&mut row));
            width = 0.0;
        }
        row.push(index);
        width += widths[index];
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows.into_iter()
        .map(|indices| {
            let mut trimmed = indices;
            while trimmed.last().is_some_and(|index| tokens[*index].space) {
                trimmed.pop();
            }
            trimmed
        })
        .filter(|indices| !indices.is_empty())
        .collect()
}
fn row_width(row: &[usize], widths: &[f64], sizes: &[f64]) -> f64 {
    row.iter().map(|index| widths[*index] * sizes[*index]).sum()
}
#[derive(Clone, Copy)]
struct Placed {
    index: usize,
    /// Left edge, row middle line.
    x: f64,
    y: f64,
    size: f64,
    rot: f64,
    width: f64,
}
fn place_rows(
    rows: &[Vec<usize>],
    widths: &[f64],
    sizes: &[f64],
    row_left: impl Fn(f64, usize) -> f64,
    token_rot: impl Fn(usize) -> f64,
) -> Vec<Placed> {
    let mut placed = Vec::new();
    let mut top = 0.0;
    for (row_index, row) in rows.iter().enumerate() {
        let height = row.iter().map(|index| sizes[*index]).fold(0.0_f64, f64::max) * LINE_HEIGHT;
        let mut x = row_left(row_width(row, widths, sizes), row_index);
        for &index in row {
            let width = widths[index] * sizes[index];
            placed.push(Placed { index, x, y: top - height / 2.0, size: sizes[index], rot: token_rot(index), width });
            x += width;
        }
        top -= height;
    }
    placed
}
fn place_block(widths: &[f64], total: f64, tokens: &[Token]) -> Vec<Placed> {
    let sizes = vec![1.0; widths.len()];
    let rows = wrap_rows(tokens, widths, clamp((total * 2.2).sqrt(), 3.5, 11.0));
    place_rows(&rows, widths, &sizes, |width, _| -width / 2.0, |_| 0.0)
}
fn place_stair(widths: &[f64], total: f64, tokens: &[Token], rng: &mut Rng) -> Vec<Placed> {
    let sizes = vec![1.0; widths.len()];
    let rows = wrap_rows(tokens, widths, clamp((total * 1.4).sqrt(), 3.0, 8.0));
    let step = 0.7 + rng.next() * 0.6;
    place_rows(&rows, widths, &sizes, |_, row_index| row_index as f64 * step, |_| 0.0)
}
#[allow(clippy::too_many_arguments)]
fn place_hero(widths: &[f64], total: f64, tokens: &[Token], rng: &mut Rng) -> Vec<Placed> {
    let mut hero: Option<usize> = None;
    for (index, token) in tokens.iter().enumerate() {
        if token.word_like && hero.is_none_or(|h| widths[index] >= widths[h]) {
            hero = Some(index);
        }
    }
    let Some(hero) = hero else {
        return place_block(widths, total, tokens);
    };
    let hero_size = clamp(7.0 / widths[hero].max(0.5), 1.6, 3.0);
    let hero_width = widths[hero] * hero_size;
    let sizes: Vec<f64> =
        widths.iter().enumerate().map(|(index, _)| if index == hero { hero_size } else { 1.0 }).collect();
    let side_width = hero_width.max(4.5);
    let before = wrap_rows(&tokens[..hero], &widths[..hero], side_width);
    let after: Vec<Vec<usize>> = wrap_rows(&tokens[hero + 1..], &widths[hero + 1..], side_width)
        .into_iter()
        .map(|row| row.into_iter().map(|index| index + hero + 1).collect())
        .collect();
    let before_len = before.len();
    let mut rows = before;
    rows.push(vec![hero]);
    rows.extend(after);
    let _ = rng;
    place_rows(
        &rows,
        widths,
        &sizes,
        move |width, row_index| {
            if row_index < before_len + 1 { 0.0 } else { hero_width - width }
        },
        |_| 0.0,
    )
}
fn place_scatter(widths: &[f64], total: f64, tokens: &[Token], rng: &mut Rng) -> Vec<Placed> {
    let sizes: Vec<f64> =
        tokens.iter().map(|token| if token.word_like { 0.8 + rng.next() * 0.8 } else { 1.0 }).collect();
    let scaled: Vec<f64> = widths.iter().enumerate().map(|(index, width)| width * sizes[index]).collect();
    let rows = wrap_rows(tokens, &scaled, clamp((total * 2.0).sqrt(), 3.5, 9.0));
    let rots: Vec<f64> = tokens.iter().map(|token| if token.space { 0.0 } else { (rng.next() - 0.5) * 0.18 }).collect();
    let shifts: Vec<f64> = rows.iter().map(|_| (rng.next() - 0.5) * 2.2).collect();
    place_rows(&rows, widths, &sizes, |width, row_index| -width / 2.0 + shifts[row_index], |index| rots[index])
}
const JUSTIFY_MAX: f64 = 2.6;
/// Justify: every row scales up to the widest row, so short rows grow into a poster block.
fn place_justify(widths: &[f64], total: f64, tokens: &[Token]) -> Vec<Placed> {
    let rows = wrap_rows(tokens, widths, clamp((total * 1.5).sqrt(), 3.0, 8.0));
    let unit = vec![1.0; widths.len()];
    let row_widths: Vec<f64> = rows.iter().map(|row| row_width(row, widths, &unit)).collect();
    let target = row_widths.iter().copied().fold(0.0_f64, f64::max);
    let mut sizes = unit;
    for (row_index, row) in rows.iter().enumerate() {
        let size = clamp(target / row_widths[row_index].max(0.5), 1.0, JUSTIFY_MAX);
        for &index in row {
            sizes[index] = size;
        }
    }
    // Rows clamped below full width alternate left/right alignment.
    place_rows(
        &rows,
        widths,
        &sizes,
        move |width, row_index| {
            if row_index % 2 == 0 { -target / 2.0 } else { target / 2.0 - width }
        },
        |_| 0.0,
    )
}
const COLUMN_MAX: usize = 6;
const COLUMN_PITCH: f64 = 1.08;
const COLUMN_GAP: f64 = 1.3;
pub struct LayoutInput<'a> {
    pub tokens: &'a [Token],
    pub composition: Composition,
    /// Per-token grapheme texts for measuring: chars do not carry their text in Rust, so the
    /// caller passes the token's graphemes alongside.
    pub grapheme_texts: &'a [Vec<String>],
    pub measure: Measure<'a>,
    pub rng: Rng,
    pub accents: &'a [bool],
    pub tints: &'a [Option<usize>],
}
/// Lay out one line: glyph positions, word boxes and the whole line's bounds, centered on the origin.
pub fn build_layout(input: &mut LayoutInput) -> Layout {
    let tokens = input.tokens;
    let widths: Vec<f64> = tokens
        .iter()
        .enumerate()
        .map(|(index, token)| token_advance(token, input.measure, &input.grapheme_texts[index]))
        .collect();
    let total: f64 = widths.iter().sum();
    let mut glyphs: Vec<Glyph> = Vec::new();
    let mut words: Vec<Word> = Vec::new();
    let rng = &mut input.rng;
    struct Slot {
        cluster: String,
        x: f64,
        y: f64,
        size: f64,
        rot: f64,
        half: f64,
        t0: f64,
        t1: f64,
    }
    fn push_word(
        slots: &[Slot],
        accent: bool,
        tint: Option<usize>,
        glyphs: &mut Vec<Glyph>,
        words: &mut Vec<Word>,
        rng: &mut Rng,
    ) {
        if slots.is_empty() {
            return;
        }
        let word = words.len();
        let mut rect = Rect { x0: f64::INFINITY, y0: f64::INFINITY, x1: f64::NEG_INFINITY, y1: f64::NEG_INFINITY };
        let (mut t0, mut t1) = (f64::INFINITY, f64::NEG_INFINITY);
        for slot in slots {
            rect.x0 = rect.x0.min(slot.x - slot.half);
            rect.x1 = rect.x1.max(slot.x + slot.half);
            rect.y0 = rect.y0.min(slot.y - slot.size * 0.55);
            rect.y1 = rect.y1.max(slot.y + slot.size * 0.55);
            t0 = t0.min(slot.t0);
            t1 = t1.max(slot.t1);
            glyphs.push(Glyph {
                cluster: slot.cluster.clone(),
                x: slot.x,
                y: slot.y,
                size: slot.size,
                rot: slot.rot,
                t0: slot.t0,
                t1: slot.t1,
                word,
                accent,
                tint,
                seed: rng.next(),
            });
        }
        words.push(Word { rect, t0, t1 });
    }
    if input.composition == Composition::Column {
        // Column: at most six glyphs per column, right to left, each glyph placed individually.
        let cells: Vec<(usize, usize)> = tokens
            .iter()
            .enumerate()
            .flat_map(|(index, token)| {
                if token.space {
                    Vec::new()
                } else {
                    (0..token.chars.len()).map(|char_index| (index, char_index)).collect()
                }
            })
            .collect();
        let columns = cells.len().div_ceil(COLUMN_MAX).max(1);
        let per_column = cells.len().div_ceil(columns);
        let mut by_token: std::collections::BTreeMap<usize, Vec<Slot>> = std::collections::BTreeMap::new();
        for (order, (index, char_index)) in cells.iter().enumerate() {
            let column = order / per_column;
            let item = tokens[*index].chars[*char_index];
            by_token.entry(*index).or_default().push(Slot {
                cluster: input.grapheme_texts[*index][*char_index].clone(),
                x: -(column as f64) * COLUMN_GAP,
                y: -((order % per_column) as f64) * COLUMN_PITCH - column as f64 * 0.5,
                size: 1.0,
                rot: 0.0,
                half: 0.5,
                t0: item.t0,
                t1: item.t1,
            });
        }
        for (index, slots) in &by_token {
            push_word(slots, input.accents[*index], input.tints[*index], &mut glyphs, &mut words, rng);
        }
    } else {
        let placed = match input.composition {
            Composition::Block => place_block(&widths, total, tokens),
            Composition::Stair => place_stair(&widths, total, tokens, rng),
            Composition::Hero => place_hero(&widths, total, tokens, rng),
            Composition::Scatter => place_scatter(&widths, total, tokens, rng),
            Composition::Justify => place_justify(&widths, total, tokens),
            Composition::Column => unreachable!(),
        };
        for placed in placed {
            let token = &tokens[placed.index];
            if token.space {
                continue;
            }
            let center_x = placed.x + placed.width / 2.0;
            let (cos, sin) = (placed.rot.cos(), placed.rot.sin());
            let mut pen = placed.x;
            let mut slots = Vec::new();
            for (char_index, item) in token.chars.iter().enumerate() {
                let grapheme = &input.grapheme_texts[placed.index][char_index];
                let advance = (input.measure)(grapheme) * placed.size;
                let dx = pen + advance / 2.0 - center_x;
                pen += advance;
                slots.push(Slot {
                    cluster: grapheme.clone(),
                    x: center_x + dx * cos,
                    y: placed.y + dx * sin,
                    size: placed.size,
                    rot: placed.rot,
                    half: advance / 2.0,
                    t0: item.t0,
                    t1: item.t1,
                });
            }
            push_word(&slots, input.accents[placed.index], input.tints[placed.index], &mut glyphs, &mut words, rng);
        }
    }
    if words.is_empty() {
        return Layout {
            composition: input.composition,
            glyphs,
            words,
            bounds: Rect { x0: -1.0, y0: -0.5, x1: 1.0, y1: 0.5 },
        };
    }
    let mut bounds = words.iter().fold(
        Rect { x0: f64::INFINITY, y0: f64::INFINITY, x1: f64::NEG_INFINITY, y1: f64::NEG_INFINITY },
        |box_, word| Rect {
            x0: box_.x0.min(word.rect.x0),
            y0: box_.y0.min(word.rect.y0),
            x1: box_.x1.max(word.rect.x1),
            y1: box_.y1.max(word.rect.y1),
        },
    );
    let cx = (bounds.x0 + bounds.x1) / 2.0;
    let cy = (bounds.y0 + bounds.y1) / 2.0;
    for glyph in glyphs.iter_mut() {
        glyph.x -= cx;
        glyph.y -= cy;
    }
    for word in words.iter_mut() {
        word.rect.x0 -= cx;
        word.rect.x1 -= cx;
        word.rect.y0 -= cy;
        word.rect.y1 -= cy;
    }
    bounds = Rect { x0: bounds.x0 - cx, y0: bounds.y0 - cy, x1: bounds.x1 - cx, y1: bounds.y1 - cy };
    Layout { composition: input.composition, glyphs, words, bounds }
}
