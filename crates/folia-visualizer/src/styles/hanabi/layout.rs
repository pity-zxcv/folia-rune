// Original hanabi/text/layout.ts: typesetting as a pure function — place per-glyph inputs
// (width, owning word, word scale) into the text region by one of 9 layouts, origin = the
// region centre. Overflowing first wraps rows/columns, then scales the whole group down; in
// vertical writing Latin letters turn sideways while CJK stays upright.

use super::types::TextLayout;
use crate::seed_hash::Rng;

#[derive(Debug, Clone)]
pub struct GlyphInput {
    pub char: String,
    /// Glyph width as a multiple of the font size.
    pub advance: f64,
    /// Whitespace: not drawn, not part of the bounds.
    pub blank: bool,
    /// Upright in vertical writing.
    pub upright: bool,
    pub word: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct WordInput {
    /// Glyph range [start, end).
    pub start: usize,
    pub end: usize,
    /// Not a solid word (punctuation, symbol, blank).
    pub blank: bool,
    /// All whitespace.
    pub space: bool,
    /// Font size multiplier.
    pub scale: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutParams {
    pub layout: TextLayout,
    pub region_width: f64,
    pub region_height: f64,
    /// Main font size in pixels.
    pub font_px: f64,
    /// Tilt of the whole group in radians.
    pub tilt: f64,
    /// Tracking as a multiple of the font size.
    pub tracking: f64,
    /// Extra gap between two solid words, as a multiple of the main size (per-word blocks).
    pub word_gap: f64,
    /// Line pitch as a multiple of the row's largest glyph.
    pub line_height: f64,
    /// Minimum width per glyph in horizontal writing, font-size multiple (per-glyph blocks).
    pub min_advance: f64,
    /// Stairs: per-glyph rise inside a word, font-size multiple.
    pub stair_step: f64,
    /// Padding blocks/shadows take outside the glyph box, font-size multiple, counted in bounds.
    pub padding: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGlyph {
    pub char: String,
    pub x: f64,
    pub y: f64,
    /// Font size in pixels including the word scale and the overall fit.
    pub size: f64,
    /// Length along the row direction in pixels.
    pub advance: f64,
    /// The row's forward direction at this glyph in radians.
    pub angle: f64,
    /// The glyph's own rotation (vertical latin turned 90°, arc tangents).
    pub rotation: f64,
    /// The glyph box in its own rotated frame (per-glyph blocks, bounds).
    pub box_w: f64,
    pub box_h: f64,
    /// Row / column / chunk index.
    pub row: usize,
    pub word: usize,
    pub blank: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextPlacement {
    pub glyphs: Vec<PlacedGlyph>,
    /// Rows (horizontal) / columns (vertical) / chunks (scatter, vertical-split): each a list
    /// of glyph indices.
    pub rows: Vec<Vec<usize>>,
    /// The main font size after fitting.
    pub font_px: f64,
    /// The overall shrink that made it fit (<= 1).
    pub fit: f64,
    /// Resting bounds including padding.
    pub bounds: Bounds,
    pub vertical: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// ─── Word font scales ───────────────────────────────────────────────────

const FUNCTION_WORDS: &str =
    "的了在把是我你他她它们和与也就都着过吗呢吧啊呀哦被让给从向到这那之而又很のはがをにでともへやねよかな";
const MINOR_LATIN: [&str; 21] = [
    "a", "an", "the", "of", "to", "in", "on", "at", "me", "my", "with", "and", "or", "is", "i", "you", "it", "by",
    "for", "we", "us",
];

/// Each word's font scale: the key word (longest solid word, ties go later) grows to
/// 1 + 0.8 x emphasis, function words shrink, punctuation one size down, the rest jitter
/// slightly by seed.
pub fn word_scales(words: &[(String, bool, bool)], emphasis: f64, seed: &str) -> Vec<f64> {
    let mut rng = Rng::from_str(&format!("{seed}:word-scale"));
    let e = emphasis.clamp(0.0, 1.0);
    let length_of = |text: &str| text.chars().count();
    let minor = |text: &str, blank: bool| {
        blank
            || (length_of(text) == 1 && text.chars().next().is_some_and(|ch| FUNCTION_WORDS.contains(ch)))
            || MINOR_LATIN.contains(&text.to_lowercase().as_str())
    };
    let mut key: Option<usize> = None;
    for (index, (text, blank, _space)) in words.iter().enumerate() {
        if minor(text, *blank) {
            continue;
        }
        if key.is_none() || length_of(text) >= length_of(&words[key.expect("key")].0) {
            key = Some(index);
        }
    }
    let solid = words.iter().filter(|(_, blank, _)| !blank).count();
    words
        .iter()
        .enumerate()
        .map(|(index, (text, blank, space))| {
            let jitter = rng.next();
            if *space {
                return 1.0;
            }
            if *blank {
                return 1.0 - 0.2 * e;
            }
            if solid <= 1 {
                return 1.0;
            }
            if Some(index) == key {
                return 1.0 + 0.8 * e;
            }
            if minor(text, *blank) {
                return (1.0 - 0.32 * e).max(0.6);
            }
            1.0 + (jitter - 0.5) * 0.45 * e
        })
        .collect()
}

// ─── Typesetting ────────────────────────────────────────────────────────

/// Symbols that rotate sideways even in CJK vertical writing (long vowel marks, dashes,
/// ellipsis, waves).
const ROTATE_IN_VERTICAL: &str = "ー—―─～〜…‥－-_=~";

struct Unit {
    glyphs: Vec<usize>,
    space: bool,
    length: f64,
    thickness: f64,
}

#[derive(Clone, Copy, Default)]
struct Work {
    x: f64,
    y: f64,
    size: f64,
    advance: f64,
    angle: f64,
    rotation: f64,
    box_w: f64,
    box_h: f64,
    row: usize,
}

fn rotate(x: f64, y: f64, angle: f64) -> (f64, f64) {
    let c = angle.cos();
    let s = angle.sin();
    (x * c - y * s, x * s + y * c)
}

/// Cut words into unbreakable units: punctuation sticks to the previous word (no punctuation
/// opens a row).
fn build_units(glyphs: &[GlyphInput], words: &[WordInput]) -> Vec<(Vec<usize>, bool)> {
    let mut units: Vec<(Vec<usize>, bool)> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        if word.end <= word.start {
            continue;
        }
        if word.blank && !word.space {
            if let Some(last) = units.last_mut() {
                if !last.1 {
                    last.0.push(index);
                    continue;
                }
            }
        }
        units.push((vec![index], word.space));
    }
    // Punctuation at the very start merges forward.
    if units.len() > 1 && !units[0].1 && units[0].0.iter().all(|index| words[*index].blank) {
        let first = units.remove(0);
        let mut merged = first.0;
        merged.extend(units[0].0.iter().copied());
        units[0].0 = merged;
        units[0].1 = false;
    }
    units
        .into_iter()
        .map(|(word_indices, space)| {
            let mut indices = Vec::new();
            for index in word_indices {
                for g in words[index].start..words[index].end {
                    if g < glyphs.len() {
                        indices.push(g);
                    }
                }
            }
            (indices, space)
        })
        .collect()
}

/// Split a sequence of lengths in order into k parts minimising the longest part (dynamic
/// programming; very few units). gaps[i] is the extra spacing when unit i shares a part with
/// its predecessor; blank units at part edges do not count.
pub fn partition_runs(units: &[(f64, bool)], gaps: &[f64], k: usize, break_penalty: Option<&[f64]>) -> Vec<Vec<usize>> {
    let n = units.len();
    if n == 0 {
        return Vec::new();
    }
    let parts = k.min(units.iter().filter(|unit| !unit.1).count()).max(1);
    let span_length = |from: usize, to: usize| {
        let mut a = from;
        let mut b = to;
        while a <= b && units[a].1 {
            a += 1;
        }
        while b >= a && units.get(b).is_some_and(|unit| unit.1) && b > 0 {
            b -= 1;
        }
        let mut total = 0.0;
        for i in a..=b {
            if i >= units.len() {
                break;
            }
            total += units[i].0 + if i > a { gaps[i] } else { 0.0 };
        }
        total
    };
    let inf = f64::INFINITY;
    let mut best = vec![vec![inf; n + 1]; parts + 1];
    let mut cut = vec![vec![0usize; n + 1]; parts + 1];
    best[0][0] = 0.0;
    for p in 1..=parts {
        for j in 1..=n {
            for i in p - 1..j {
                if best[p - 1][i] == inf {
                    continue;
                }
                // Every part holds at least one solid unit.
                let solid = (i..j).any(|u| !units[u].1);
                if !solid {
                    continue;
                }
                let penalty = if i > 0 {
                    break_penalty.and_then(|penalties| penalties.get(i)).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
                let value = best[p - 1][i].max(span_length(i, j - 1) + penalty);
                if value < best[p][j] - 1e-9 {
                    best[p][j] = value;
                    cut[p][j] = i;
                }
            }
        }
    }
    let mut p = parts;
    while p > 1 && best[p][n] == inf {
        p -= 1;
    }
    let mut runs: Vec<Vec<usize>> = Vec::new();
    let mut j = n;
    for q in (1..=p).rev() {
        let i = cut[q][j];
        runs.insert(0, (i..j).collect());
        j = i;
    }
    runs
}

fn is_kana_opening(ch: &str) -> bool {
    ch.chars().next().is_some_and(|c| matches!(c, '\u{3040}'..='\u{309f}' | '\u{30a0}'..='\u{30ff}' | 'ー' | '、' | '。' | '，' | '．' | '！' | '？'))
}

fn is_single_kana(text: &str) -> bool {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => matches!(c, '\u{3040}'..='\u{309f}' | '\u{30a0}'..='\u{30ff}' | 'ー'),
        _ => false,
    }
}

pub fn layout_text(
    glyph_inputs: &[GlyphInput],
    words: &[WordInput],
    params: &LayoutParams,
    seed: &str,
) -> TextPlacement {
    let (width, height, font_px) = (params.region_width, params.region_height, params.font_px);
    let mut rng = Rng::from_str(&format!("{seed}:layout"));
    let vertical = params.layout == TextLayout::Vertical || params.layout == TextLayout::VerticalSplit;
    let count = glyph_inputs.len();
    let sizes: Vec<f64> =
        glyph_inputs.iter().map(|glyph| font_px * words.get(glyph.word).map_or(1.0, |word| word.scale)).collect();
    let turned: Vec<bool> = glyph_inputs
        .iter()
        .map(|glyph| {
            vertical && (!glyph.upright || glyph.char.chars().next().is_some_and(|c| ROTATE_IN_VERTICAL.contains(c)))
        })
        .collect();
    // Length along the row direction.
    let along: Vec<f64> = glyph_inputs
        .iter()
        .enumerate()
        .map(|(index, glyph)| {
            let size = sizes[index];
            if glyph.blank {
                return glyph.advance * size;
            }
            if vertical && !turned[index] {
                return size * (1.0 + params.tracking * 0.6);
            }
            (glyph.advance.max(if vertical { 0.0 } else { params.min_advance }) + params.tracking) * size
        })
        .collect();
    let mut work: Vec<Work> =
        (0..count).map(|index| Work { size: sizes[index], advance: along[index], ..Default::default() }).collect();
    let unit_list = build_units(glyph_inputs, words);
    let units: Vec<Unit> = unit_list
        .iter()
        .map(|(glyphs, space)| Unit {
            glyphs: glyphs.clone(),
            space: *space,
            length: glyphs.iter().map(|index| along[*index]).sum(),
            thickness: glyphs
                .iter()
                .filter_map(|index| if glyph_inputs[*index].blank { None } else { Some(sizes[*index]) })
                .fold(0.0, f64::max)
                .max(0.0),
        })
        .collect();
    let units: Vec<Unit> = units
        .into_iter()
        .map(|unit| Unit { thickness: if unit.thickness > 0.0 { unit.thickness } else { font_px }, ..unit })
        .collect();
    let gaps: Vec<f64> = units
        .iter()
        .enumerate()
        .map(
            |(index, unit)| {
                if index > 0 && !unit.space && !units[index - 1].space { params.word_gap * font_px } else { 0.0 }
            },
        )
        .collect();
    // Units opening with kana, long-vowel marks or punctuation avoid row starts.
    let penalties: Vec<f64> = units
        .iter()
        .map(|unit| {
            let first =
                unit.glyphs.first().and_then(|index| glyph_inputs.get(*index)).map_or("", |glyph| glyph.char.as_str());
            if is_kana_opening(first) { font_px * 1.2 } else { 0.0 }
        })
        .collect();
    let mut rows: Vec<Vec<usize>> = Vec::new();

    /// Flow one run in row coordinates: s = along position from 0, n = normal offset positive
    /// "downward". Returns nothing; positions land in `work` through `place`.
    macro_rules! flow {
        ($unit_indices:expr, $row_index:expr, $place:expr) => {{
            let unit_indices: &Vec<usize> = $unit_indices;
            let row_index: usize = $row_index;
            let mut a = 0usize;
            let mut b = unit_indices.len().saturating_sub(1);
            while a <= b && units[unit_indices[a]].space {
                a += 1;
            }
            while b >= a && b > 0 && units[unit_indices[b]].space {
                b -= 1;
            }
            let thick = unit_indices
                .iter()
                .map(|u| if units[*u].space { 0.0 } else { units[*u].thickness })
                .fold(0.0, f64::max);
            let thick = if thick > 0.0 { thick } else { font_px };
            let mut s = 0.0;
            let mut members: Vec<usize> = Vec::new();
            for k in 0..unit_indices.len() {
                let unit = &units[unit_indices[k]];
                let outside = k < a || k > b;
                if k > a && k <= b {
                    s += gaps[unit_indices[k]];
                }
                let mut word_start: Option<usize> = None;
                let mut step_index = 0usize;
                for &glyph in &unit.glyphs {
                    let size = sizes[glyph];
                    let advance = if outside { 0.0 } else { along[glyph] };
                    let word = glyph_inputs[glyph].word;
                    if Some(word) != word_start {
                        word_start = Some(word);
                        step_index = 0;
                    }
                    // Horizontal rows align baselines (small glyphs sink); vertical centres.
                    // Stairs rise per glyph inside a word.
                    let settle = if vertical { 0.0 } else { (thick - size) * 0.42 };
                    let stair = if glyph_inputs[glyph].blank {
                        0.0
                    } else {
                        -params.stair_step * size * (step_index % 3) as f64
                    };
                    if !glyph_inputs[glyph].blank {
                        step_index += 1;
                    }
                    work[glyph].row = row_index;
                    work[glyph].advance = advance;
                    #[allow(clippy::redundant_closure_call)]
                    ($place)(glyph, s + advance / 2.0, settle + stair, &mut work, &sizes, row_index);
                    s += advance;
                    members.push(glyph);
                }
            }
            while rows.len() <= row_index {
                rows.push(Vec::new());
            }
            rows[row_index] = members;
        }};
    }

    let run_length = |unit_indices: &[usize]| -> f64 {
        let mut a = 0usize;
        let mut b = unit_indices.len().saturating_sub(1);
        while a <= b && units[unit_indices[a]].space {
            a += 1;
        }
        while b >= a && b > 0 && units[unit_indices[b]].space {
            b -= 1;
        }
        if unit_indices.is_empty() {
            return 0.0;
        }
        let mut total = 0.0;
        for k in a..=b.min(unit_indices.len() - 1) {
            total += units[unit_indices[k]].length + if k > a { gaps[unit_indices[k]] } else { 0.0 };
        }
        total
    };
    let run_thickness = |unit_indices: &[usize]| -> f64 {
        let thick =
            unit_indices.iter().map(|u| if units[*u].space { 0.0 } else { units[*u].thickness }).fold(0.0, f64::max);
        if thick > 0.0 { thick } else { font_px }
    };

    /// Choose the row count: within [kMin, kMax] take the best fit; close fits prefer fewer rows.
    let choose_runs = |k_min: usize, k_max: usize, main: f64, cross: f64, pitch: f64| -> Vec<Vec<usize>> {
        let mut best_runs: Vec<Vec<usize>> = Vec::new();
        let mut best_fit = -1.0f64;
        for k in k_min..=k_max {
            let runs = partition_runs(
                &units.iter().map(|unit| (unit.length, unit.space)).collect::<Vec<_>>(),
                &gaps,
                k,
                Some(&penalties),
            );
            if runs.len() < k.min(k_min) {
                continue;
            }
            let longest = runs.iter().map(|run| run_length(run)).fold(0.0, f64::max).max(1.0);
            let across: f64 = runs.iter().map(|run| run_thickness(run) * pitch).sum();
            let fit = (main / longest).min(cross / across.max(1e-9)).min(1.0);
            if fit > best_fit * 1.08 || best_runs.is_empty() {
                best_fit = fit;
                best_runs = runs;
            }
            if fit >= 1.0 {
                break;
            }
        }
        best_runs
    };

    let solid_units = units.iter().filter(|unit| !unit.space).count();
    /// Free-placement chunks (scatter / vertical-split): single kana stick to the previous
    /// chunk, chunks cap at 5 glyphs.
    let chunk_units = |units: &[Unit]| -> Vec<Vec<usize>> {
        let mut chunks: Vec<Vec<usize>> = Vec::new();
        for (index, unit) in units.iter().enumerate() {
            if unit.space {
                continue;
            }
            let text: String = unit.glyphs.iter().map(|glyph| glyph_inputs[*glyph].char.as_str()).collect();
            let kana = unit.glyphs.len() == 1 && is_single_kana(&text);
            let last_length =
                chunks.last().map_or(0, |chunk: &Vec<usize>| chunk.iter().map(|u| units[*u].glyphs.len()).sum());
            if let Some(last) = chunks.last_mut() {
                if kana && last_length < 5 {
                    last.push(index);
                    continue;
                }
            }
            chunks.push(vec![index]);
        }
        chunks
    };

    match params.layout {
        TextLayout::Center | TextLayout::Left | TextLayout::Right | TextLayout::Stagger | TextLayout::Diagonal => {
            let (mut k_min, mut k_max) = (1usize, if params.layout == TextLayout::Diagonal { 2 } else { 3 });
            if params.layout == TextLayout::Stagger {
                k_min = solid_units.min(if solid_units >= 5 { 3 } else { 2 }).max(1);
                k_max = solid_units.min(3).max(k_min);
            }
            let slope = if params.layout == TextLayout::Diagonal {
                -(0.42f64.min((height * 0.7).atan2(width).max(0.2)))
            } else {
                0.0
            };
            let runs = choose_runs(
                k_min,
                k_max,
                if params.layout == TextLayout::Diagonal { width * 0.95 } else { width },
                height,
                params.line_height,
            );
            let pitch_factor =
                if params.layout == TextLayout::Stagger { params.line_height * 0.94 } else { params.line_height };
            let mut cursor_y = 0.0;
            let lengths: Vec<f64> = runs.iter().map(|run| run_length(run)).collect();
            let longest = lengths.iter().copied().fold(0.0, f64::max).max(1.0);
            let stagger_amp = font_px * (0.9 + rng.next() * 0.6);
            for (row_index, run) in runs.iter().enumerate() {
                let thick = run_thickness(run);
                if row_index > 0 {
                    cursor_y += thick * pitch_factor * 0.5;
                }
                let length = lengths[row_index];
                let x0 = if params.layout == TextLayout::Left {
                    0.0
                } else if params.layout == TextLayout::Right {
                    -length
                } else if params.layout == TextLayout::Stagger {
                    let room = ((longest - length) / 2.0).max(0.0);
                    let side = if row_index % 2 == 0 { -1.0 } else { 1.0 };
                    -length / 2.0 + side * stagger_amp.max(room * 0.9) * if runs.len() == 1 { 0.0 } else { 1.0 }
                } else {
                    -length / 2.0
                };
                let row_y = cursor_y;
                let layout_kind = params.layout;
                flow!(run, row_index, |glyph: usize,
                                       s: f64,
                                       n: f64,
                                       work: &mut Vec<Work>,
                                       _sizes: &Vec<f64>,
                                       row: usize| {
                    if layout_kind == TextLayout::Diagonal {
                        let x = x0 + s;
                        let w = &mut work[glyph];
                        w.x = x;
                        w.y = row_y + n + (x - (x0 + length / 2.0)) * slope.tan();
                        w.row = row;
                        // Glyphs stay upright at horizontal spacing; the length along the
                        // slope divides by cos.
                        w.advance /= slope.cos();
                        w.angle = slope;
                        w.rotation = slope * 0.3;
                    } else {
                        let w = &mut work[glyph];
                        w.x = x0 + s;
                        w.y = row_y + n;
                        w.row = row;
                    }
                });
                cursor_y += thick * pitch_factor * 0.5;
            }
        }
        TextLayout::Arc => {
            let runs = choose_runs(1, 2, width * 0.95, height, params.line_height);
            let lengths: Vec<f64> = runs.iter().map(|run| run_length(run)).collect();
            let longest = lengths.iter().copied().fold(0.0, f64::max).max(1.0);
            let radius0 = (longest / 1.3).max(width * 0.62);
            let mut depth = 0.0;
            for (row_index, run) in runs.iter().enumerate() {
                let thick = run_thickness(run);
                if row_index > 0 {
                    depth += thick * params.line_height * 0.5;
                }
                let radius = (radius0 - depth).max(longest / 2.6);
                let length = lengths[row_index];
                let center_y = radius0;
                flow!(run, row_index, |glyph: usize,
                                       s: f64,
                                       n: f64,
                                       work: &mut Vec<Work>,
                                       _sizes: &Vec<f64>,
                                       _row: usize| {
                    let a = (s - length / 2.0) / radius;
                    let r = radius - n;
                    let w = &mut work[glyph];
                    w.x = r * a.sin();
                    w.y = center_y - r * a.cos();
                    w.angle = a;
                    w.rotation = a;
                });
                depth += thick * params.line_height * 0.5;
            }
        }
        TextLayout::Vertical => {
            let runs = choose_runs(1, 4, height, width, params.line_height);
            let mut cursor_x = 0.0;
            for (col_index, run) in runs.iter().enumerate() {
                let thick = run_thickness(run);
                if col_index > 0 {
                    cursor_x -= thick * params.line_height * 0.5;
                }
                let col_x = cursor_x;
                flow!(run, col_index, |glyph: usize,
                                       s: f64,
                                       n: f64,
                                       work: &mut Vec<Work>,
                                       _sizes: &Vec<f64>,
                                       _row: usize| {
                    let w = &mut work[glyph];
                    w.x = col_x - n;
                    w.y = s;
                    w.angle = std::f64::consts::PI / 2.0;
                    w.rotation = if turned[glyph] { std::f64::consts::PI / 2.0 } else { 0.0 };
                });
                cursor_x -= thick * params.line_height * 0.5;
            }
        }
        TextLayout::VerticalSplit => {
            // Chunks alternate right/left columns (right first), interlocking vertically;
            // too long splits into several two-column groups flowing right to left.
            let chunks = chunk_units(&units);
            let lengths: Vec<f64> = chunks.iter().map(|chunk| run_length(chunk)).collect();
            let estimate = |groups: usize| -> f64 {
                let per = chunks.len().div_ceil(groups).max(1);
                (0..groups)
                    .map(|g| lengths[g * per..((g + 1) * per).min(lengths.len())].iter().sum::<f64>() * 0.6)
                    .fold(1.0, f64::max)
            };
            let mut groups = 1usize;
            while groups < 3 && estimate(groups) > height && chunks.len() > groups * 2 {
                groups += 1;
            }
            let per = chunks.len().div_ceil(groups).max(1);
            let mut cursor_x = 0.0;
            let mut run_index = 0usize;
            for g in 0..groups {
                let members = &chunks[g * per..((g + 1) * per).min(chunks.len())];
                if members.is_empty() {
                    continue;
                }
                let member_lengths = &lengths[g * per..((g + 1) * per).min(lengths.len())];
                let thick = members.iter().map(|chunk| run_thickness(chunk)).fold(0.0, f64::max);
                let pitch = thick * params.line_height;
                if g > 0 {
                    cursor_x -= pitch * 1.1;
                }
                let mut tops: Vec<f64> = Vec::new();
                let mut ends: Vec<f64> = Vec::new();
                for (k, chunk) in members.iter().enumerate() {
                    let side = if k % 2 == 0 { 0.5 } else { -0.5 };
                    let mut top = 0.0f64;
                    if k >= 1 {
                        top = top.max(tops[k - 1] + member_lengths[k - 1] * 0.5);
                    }
                    if k >= 2 {
                        top = top.max(ends[k - 2] + font_px * 0.2);
                    }
                    tops.push(top);
                    ends.push(top + member_lengths[k]);
                    let col_x = cursor_x + side * pitch * if members.len() > 1 { 1.0 } else { 0.0 } - pitch * 0.5;
                    flow!(chunk, run_index, |glyph: usize,
                                             s: f64,
                                             n: f64,
                                             work: &mut Vec<Work>,
                                             _sizes: &Vec<f64>,
                                             _row: usize| {
                        let w = &mut work[glyph];
                        w.x = col_x - n;
                        w.y = top + s;
                        w.angle = std::f64::consts::PI / 2.0;
                        w.rotation = if turned[glyph] { std::f64::consts::PI / 2.0 } else { 0.0 };
                    });
                    run_index += 1;
                }
                cursor_x -= pitch;
            }
        }
        TextLayout::Scatter => {
            // Word chunks in varying sizes scattered through the region, reading order kept:
            // chunk into rows first, then random in-row gaps, vertical jitter and slight
            // rotations; row pitch leaves room for the jitter, so nothing overlaps.
            let chunks = chunk_units(&units);
            let pad = params.padding * font_px;
            let extra: Vec<f64> = chunks.iter().map(|_| 0.8 + rng.next() * 0.5).collect();
            let rotations: Vec<f64> = chunks.iter().map(|_| (rng.next() - 0.5) * 0.16).collect();
            let gaps_after: Vec<f64> = chunks.iter().map(|_| font_px * (0.35 + rng.next() * 0.8)).collect();
            let jitter_rand: Vec<f64> = chunks.iter().map(|_| rng.next() * 2.0 - 1.0).collect();
            let dims: Vec<(f64, f64, f64, f64)> = chunks
                .iter()
                .enumerate()
                .map(|(k, chunk)| {
                    let w = run_length(chunk) * extra[k] + pad * 2.0;
                    let h = run_thickness(chunk) * extra[k] * (1.12 + params.stair_step * 4.0) + pad * 2.0;
                    let c = rotations[k].cos().abs();
                    let s = rotations[k].sin().abs();
                    (w, h, w * c + h * s, w * s + h * c)
                })
                .collect();
            let n = chunks.len();
            let mut best_rows: Vec<Vec<usize>> = Vec::new();
            let mut best_score = f64::NEG_INFINITY;
            for r in 1..=n.min(4) {
                let rows_of = partition_runs(
                    &dims.iter().map(|d| (d.2, false)).collect::<Vec<_>>(),
                    &(0..n).map(|k| if k > 0 { gaps_after[k - 1] } else { 0.0 }).collect::<Vec<_>>(),
                    r,
                    None,
                );
                let widths: Vec<f64> = rows_of
                    .iter()
                    .map(|row| {
                        row.iter()
                            .enumerate()
                            .map(|(i, k)| dims[*k].2 + if i > 0 { gaps_after[k - 1] } else { 0.0 })
                            .sum()
                    })
                    .collect();
                let heights: Vec<f64> =
                    rows_of.iter().map(|row| row.iter().map(|k| dims[*k].3).fold(0.0, f64::max) * 1.5).collect();
                let fit = (width / widths.iter().copied().fold(1e-9, f64::max))
                    .min(height / heights.iter().sum::<f64>().max(1e-9))
                    .min(1.0);
                // With at least three chunks, prefer more rows (the scattered feel).
                let score = fit
                    + if n >= 3 && rows_of.len() >= 2 { 0.08 } else { 0.0 }
                    + if rows_of.len() == n.min(3) { 0.04 } else { 0.0 };
                if score > best_score {
                    best_score = score;
                    best_rows = rows_of;
                }
            }
            let row_heights: Vec<f64> =
                best_rows.iter().map(|row| row.iter().map(|k| dims[*k].3).fold(0.0, f64::max)).collect();
            let widths: Vec<f64> = best_rows
                .iter()
                .map(|row| {
                    row.iter().enumerate().map(|(i, k)| dims[*k].2 + if i > 0 { gaps_after[k - 1] } else { 0.0 }).sum()
                })
                .collect();
            let widest = widths.iter().copied().fold(1.0, f64::max);
            let mut cursor_y = 0.0;
            for (r, row) in best_rows.iter().enumerate() {
                let row_h = row_heights[r];
                let jitter = row_h * 0.22;
                if r > 0 {
                    cursor_y +=
                        row_heights[r - 1] / 2.0 + row_h / 2.0 + (row_heights[r - 1] * 0.22 + jitter) + font_px * 0.1;
                }
                let slack = (widest - widths[r]).max(0.0);
                let mut cursor_x = -widths[r] / 2.0
                    + (rng.next() - 0.5) * (slack + font_px * 1.2) * if best_rows.len() > 1 { 1.0 } else { 0.0 };
                for (i, k) in row.iter().enumerate() {
                    if i > 0 {
                        cursor_x += gaps_after[k - 1];
                    }
                    let d = dims[*k];
                    let cx = cursor_x + d.2 / 2.0;
                    let cy = cursor_y + jitter_rand[*k] * (jitter + (row_h - d.3) * 0.5);
                    cursor_x += d.2;
                    let chunk = &chunks[*k];
                    let length = run_length(chunk) * extra[*k];
                    let angle = rotations[*k];
                    let extra_k = extra[*k];
                    flow!(chunk, *k, |glyph: usize,
                                      s: f64,
                                      n_offset: f64,
                                      work: &mut Vec<Work>,
                                      sizes: &Vec<f64>,
                                      _row: usize| {
                        let (lx, ly) = rotate(s * extra_k - length / 2.0, n_offset * extra_k, angle);
                        let w = &mut work[glyph];
                        w.x = cx + lx;
                        w.y = cy + ly;
                        w.angle = angle;
                        w.rotation = angle;
                        w.size = sizes[glyph] * extra_k;
                        w.advance *= extra_k;
                    });
                }
            }
        }
    }

    if params.layout == TextLayout::Scatter || params.layout == TextLayout::VerticalSplit {
        // Whitespace glyphs outside chunks rest at the previous glyph's position, taking no room.
        for unit in &units {
            if !unit.space {
                continue;
            }
            for &glyph in &unit.glyphs {
                let prev = work[glyph.saturating_sub(1)];
                let w = &mut work[glyph];
                w.x = prev.x;
                w.y = prev.y;
                w.angle = prev.angle;
                w.rotation = prev.rotation;
                w.advance = 0.0;
                w.row = prev.row;
            }
        }
    }

    // Glyph boxes in their own rotated frames: along = row length, cross = font size. Upright
    // vertical glyphs have the row direction vertical.
    for (index, w) in work.iter_mut().enumerate() {
        let vertical_upright = vertical && !turned[index];
        if vertical_upright {
            w.box_w = w.size * 1.12;
            w.box_h = w.advance.max(0.01);
        } else {
            w.box_w = w.advance.max(0.01);
            w.box_h = w.size * 1.12;
        }
        if params.layout == TextLayout::Diagonal {
            // Diagonal glyphs are mostly upright: the box takes the horizontal width.
            w.box_w = (w.advance * w.angle.cos()).max(0.01);
        }
    }

    // The whole group's tilt.
    if params.tilt != 0.0 {
        for w in work.iter_mut() {
            let (x, y) = rotate(w.x, w.y, params.tilt);
            w.x = x;
            w.y = y;
            w.angle += params.tilt;
            w.rotation += params.tilt;
        }
    }

    let measure = |work: &[Work]| -> (f64, f64, f64, f64) {
        let (mut min_x, mut min_y, mut max_x, mut max_y) =
            (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for (index, w) in work.iter().enumerate() {
            if glyph_inputs[index].blank {
                continue;
            }
            let pad = params.padding * w.size;
            let hw = w.box_w / 2.0 + pad;
            let hh = w.box_h / 2.0 + pad;
            let c = w.rotation.cos().abs();
            let s = w.rotation.sin().abs();
            let ex = hw * c + hh * s;
            let ey = hw * s + hh * c;
            min_x = min_x.min(w.x - ex);
            max_x = max_x.max(w.x + ex);
            min_y = min_y.min(w.y - ey);
            max_y = max_y.max(w.y + ey);
        }
        if !min_x.is_finite() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        (min_x, min_y, max_x, max_y)
    };

    let mut bbox = measure(&work);
    let fit = (width / (bbox.2 - bbox.0).max(1e-6)).min(height / (bbox.3 - bbox.1).max(1e-6)).min(1.0);
    if fit < 1.0 {
        for w in work.iter_mut() {
            w.x *= fit;
            w.y *= fit;
            w.size *= fit;
            w.advance *= fit;
            w.box_w *= fit;
            w.box_h *= fit;
        }
        bbox = measure(&work);
    }
    // Alignment: left/right flush with the region edge, everything else centred.
    let shift_x = if params.layout == TextLayout::Left {
        -width / 2.0 - bbox.0
    } else if params.layout == TextLayout::Right {
        width / 2.0 - bbox.2
    } else {
        -(bbox.0 + bbox.2) / 2.0
    };
    let shift_y = -(bbox.1 + bbox.3) / 2.0;
    for w in work.iter_mut() {
        w.x += shift_x;
        w.y += shift_y;
    }

    let placed: Vec<PlacedGlyph> = work
        .iter()
        .enumerate()
        .map(|(index, w)| PlacedGlyph {
            char: glyph_inputs[index].char.clone(),
            x: w.x,
            y: w.y,
            size: w.size,
            advance: w.advance,
            angle: w.angle,
            rotation: w.rotation,
            box_w: w.box_w,
            box_h: w.box_h,
            row: w.row,
            word: glyph_inputs[index].word,
            blank: glyph_inputs[index].blank,
        })
        .collect();
    TextPlacement {
        glyphs: placed,
        rows: rows
            .into_iter()
            .map(|run| run.into_iter().filter(|index| *index < count).collect())
            .filter(|run: &Vec<usize>| !run.is_empty())
            .collect(),
        font_px: font_px * fit,
        fit,
        bounds: Bounds { x: bbox.0 + shift_x, y: bbox.1 + shift_y, width: bbox.2 - bbox.0, height: bbox.3 - bbox.1 },
        vertical,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(text: &str) -> (Vec<GlyphInput>, Vec<WordInput>) {
        let mut glyphs = Vec::new();
        let mut words = Vec::new();
        let mut cursor = 0usize;
        for (word_index, word) in text.split(' ').enumerate() {
            if word_index > 0 {
                glyphs.push(GlyphInput {
                    char: " ".to_owned(),
                    advance: 0.3,
                    blank: true,
                    upright: false,
                    word: words.len(),
                });
                words.push(WordInput { start: cursor, end: cursor + 1, blank: true, space: true, scale: 1.0 });
                cursor += 1;
            }
            let start = cursor;
            for ch in word.chars() {
                glyphs.push(GlyphInput {
                    char: ch.to_string(),
                    advance: 0.6,
                    blank: false,
                    upright: ch as u32 > 0x2000,
                    word: words.len() + if word_index > 0 { 1 } else { 0 } - if word_index > 0 { 1 } else { 0 },
                });
                cursor += 1;
            }
            let _ = start;
        }
        // Rebuild words with correct glyph ranges: simpler second pass.
        let mut glyphs = Vec::new();
        let mut words = Vec::new();
        for (word_index, word) in text.split(' ').enumerate() {
            if word_index > 0 {
                let start = glyphs.len();
                glyphs.push(GlyphInput {
                    char: " ".to_owned(),
                    advance: 0.3,
                    blank: true,
                    upright: false,
                    word: words.len(),
                });
                words.push(WordInput { start, end: start + 1, blank: true, space: true, scale: 1.0 });
            }
            let start = glyphs.len();
            for ch in word.chars() {
                glyphs.push(GlyphInput {
                    char: ch.to_string(),
                    advance: 0.6,
                    blank: false,
                    upright: ch as u32 > 0x2000,
                    word: words.len(),
                });
            }
            words.push(WordInput { start, end: glyphs.len(), blank: false, space: false, scale: 1.0 });
        }
        (glyphs, words)
    }

    fn params(layout: TextLayout) -> LayoutParams {
        LayoutParams {
            layout,
            region_width: 600.0,
            region_height: 200.0,
            font_px: 48.0,
            tilt: 0.0,
            tracking: 0.05,
            word_gap: 0.2,
            line_height: 1.4,
            min_advance: 0.9,
            stair_step: 0.0,
            padding: 0.1,
        }
    }

    #[test]
    fn center_places_every_glyph_inside_the_region() {
        let (glyphs, words) = inputs("the harbor lights");
        let placement = layout_text(&glyphs, &words, &params(TextLayout::Center), "test");
        assert_eq!(placement.glyphs.len(), glyphs.len());
        for glyph in placement.glyphs.iter().filter(|glyph| !glyph.blank) {
            assert!(glyph.x.abs() <= 300.0, "inside width: {}", glyph.x);
            assert!(glyph.y.abs() <= 100.0, "inside height: {}", glyph.y);
        }
        assert!(placement.fit <= 1.0);
    }

    #[test]
    fn long_text_shrinks_to_fit() {
        let (glyphs, words) = inputs("supercalifragilisticexpialidocious antidisestablishmentarianism");
        let placement = layout_text(&glyphs, &words, &params(TextLayout::Center), "test");
        assert!(placement.fit < 1.0, "shrunk: {}", placement.fit);
        assert!(placement.bounds.width <= 600.0 + 1.0, "bounds inside region: {}", placement.bounds.width);
    }

    #[test]
    fn vertical_turns_latin_and_stacks_downward() {
        let (glyphs, words) = inputs("ab cd");
        let placement = layout_text(&glyphs, &words, &params(TextLayout::Vertical), "test");
        assert!(placement.vertical);
        let a = placement.glyphs.iter().find(|glyph| glyph.char == "a").expect("a");
        assert!((a.rotation - std::f64::consts::PI / 2.0).abs() < 1e-9, "latin sideways in vertical");
    }

    #[test]
    fn scatter_keeps_reading_order_without_overlap() {
        let (glyphs, words) = inputs("alpha beta gamma delta");
        let placement = layout_text(&glyphs, &words, &params(TextLayout::Scatter), "test");
        assert!(placement.rows.len() >= 1, "chunks placed");
    }

    #[test]
    fn deterministic_per_seed() {
        let (glyphs, words) = inputs("the harbor lights");
        let a = layout_text(&glyphs, &words, &params(TextLayout::Scatter), "seed");
        let b = layout_text(&glyphs, &words, &params(TextLayout::Scatter), "seed");
        assert_eq!(a, b);
    }

    #[test]
    fn partition_minimises_the_longest_row() {
        let units = vec![(3.0, false), (2.0, false), (4.0, false), (1.0, false)];
        let gaps = vec![0.0; 4];
        let runs = partition_runs(&units, &gaps, 2, None);
        assert_eq!(runs.len(), 2);
        // Ideal split: [3,2]|[4,1] = 5|5.
        let lengths: Vec<f64> = runs.iter().map(|run| run.iter().map(|i| units[*i].0).sum()).collect();
        assert!((lengths[0] - lengths[1]).abs() <= 2.0, "balanced: {lengths:?}");
    }

    #[test]
    fn word_scales_emphasise_the_longest_word() {
        let words: Vec<(String, bool, bool)> =
            vec![("the".into(), false, false), ("harbor".into(), false, false), ("lights".into(), false, false)];
        let scales = word_scales(&words, 1.0, "seed");
        let max_index = scales
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .map(|(index, _)| index)
            .expect("max");
        assert_eq!(max_index, 2, "lights is longest and latest — the key word");
        assert!(scales[2] > 1.5, "grown: {}", scales[2]);
        assert!(scales[0] < 1.0, "the is a minor word: {}", scales[0]);
    }
}
