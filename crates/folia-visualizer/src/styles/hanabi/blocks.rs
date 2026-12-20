// Original hanabi/text/blocks.ts: the colour blocks behind glyphs — 12 BlockStyles. Where the
// original draws Graphics once and transforms per frame (or redraws on progress change), the
// port evaluates everything per frame into meshes: pieces are static construction data, eval
// gives the animated state, emit tessellates the visible geometry. Convex shapes fan around
// their centre; the curved band ribbons along the arc spine; the outline traces as quads.

use super::animations::{FxContext, clamp01, exit_pose};
use super::layout::{PlacedGlyph, TextPlacement};
use super::types::{BlockStyle, ExitFx};
use crate::seed_hash::Rng;

pub fn ease_in_out_cubic(t: f64) -> f64 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

#[derive(Debug, Clone, Copy)]
pub struct BlockLayoutParams {
    pub tracking: f64,
    pub word_gap: f64,
    pub line_height: f64,
    pub min_advance: f64,
    pub stair_step: f64,
    pub padding: f64,
}

/// Each style's typesetting demands: per-glyph blocks want tracking, per-word blocks want the
/// word gap, bands want line pitch.
pub fn block_layout_params(style: BlockStyle, hard_shadow: bool) -> BlockLayoutParams {
    let base = match style {
        BlockStyle::None => BlockLayoutParams {
            tracking: 0.02,
            word_gap: 0.12,
            line_height: 1.12,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.1,
        },
        BlockStyle::Tile => BlockLayoutParams {
            tracking: 0.14,
            word_gap: 0.12,
            line_height: 1.3,
            min_advance: 0.86,
            stair_step: 0.0,
            padding: 0.1,
        },
        BlockStyle::Band => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.14,
            line_height: 1.42,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.3,
        },
        BlockStyle::Slant => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.72,
            line_height: 1.42,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.36,
        },
        BlockStyle::Double => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.68,
            line_height: 1.5,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.4,
        },
        BlockStyle::Pill => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.6,
            line_height: 1.42,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.4,
        },
        BlockStyle::Split => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.58,
            line_height: 1.42,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.3,
        },
        BlockStyle::Ticket => BlockLayoutParams {
            tracking: 0.05,
            word_gap: 0.72,
            line_height: 1.48,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.45,
        },
        BlockStyle::Marker => BlockLayoutParams {
            tracking: 0.03,
            word_gap: 0.14,
            line_height: 1.3,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.14,
        },
        BlockStyle::Outline => BlockLayoutParams {
            tracking: 0.04,
            word_gap: 0.3,
            line_height: 1.55,
            min_advance: 0.0,
            stair_step: 0.0,
            padding: 0.32,
        },
        BlockStyle::Circle => BlockLayoutParams {
            tracking: 0.24,
            word_gap: 0.14,
            line_height: 1.4,
            min_advance: 0.95,
            stair_step: 0.0,
            padding: 0.12,
        },
        BlockStyle::Stair => BlockLayoutParams {
            tracking: 0.06,
            word_gap: 0.12,
            line_height: 1.6,
            min_advance: 0.82,
            stair_step: 0.16,
            padding: 0.3,
        },
    };
    BlockLayoutParams { padding: if hard_shadow { base.padding + 0.08 } else { base.padding }, ..base }
}

/// Glyph colour role: ink on solid blocks, paper over none/outline/marker (half-covered).
pub fn block_text_role(style: BlockStyle) -> TextRole {
    match style {
        BlockStyle::None | BlockStyle::Outline | BlockStyle::Marker => TextRole::Paper,
        _ => TextRole::Ink,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextRole {
    Ink,
    Paper,
}

/// Darken a colour (hard shadows, the second tone of single-colour palettes).
pub fn darken(color: [f64; 3], amount: f64) -> [f64; 3] {
    let k = 1.0 - amount;
    [color[0] * k, color[1] * k, color[2] * k]
}

// ─── Run frames ─────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct RunFrame {
    pub cx: f64,
    pub cy: f64,
    pub angle: f64,
    pub length: f64,
    pub thickness: f64,
    /// The row direction changes noticeably (arc): the band follows the polyline.
    pub curved: bool,
    /// Arc centreline knots (ends included) with per-knot normals and arc-length positions.
    pub points: Vec<SpinePoint>,
}

#[derive(Debug, Clone, Copy)]
pub struct SpinePoint {
    pub x: f64,
    pub y: f64,
    pub nx: f64,
    pub ny: f64,
    pub s: f64,
}

/// The block frame of a run of glyphs: project every glyph box along the row direction and
/// its normal for the range (covering size variation and stairs), pad both ends and both sides.
pub fn run_frame(glyphs: &[PlacedGlyph], indices: &[usize], pad_l: f64, pad_t: f64) -> Option<RunFrame> {
    let members: Vec<&PlacedGlyph> =
        indices.iter().filter_map(|index| glyphs.get(*index)).filter(|glyph| !glyph.blank).collect();
    if members.is_empty() {
        return None;
    }
    let (mut sin, mut cos) = (0.0, 0.0);
    for glyph in &members {
        sin += glyph.angle.sin();
        cos += glyph.angle.cos();
    }
    let angle = sin.atan2(cos);
    let (tx, ty) = (angle.cos(), angle.sin());
    let (nx, ny) = (-ty, tx);
    let origin = members[0];
    let (mut min_t, mut max_t, mut min_n, mut max_n) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    let mut curved = false;
    for glyph in &members {
        let delta = glyph.angle - angle;
        if delta.sin().atan2(delta.cos()).abs() > 0.08 {
            curved = true;
        }
        let px = glyph.x - origin.x;
        let py = glyph.y - origin.y;
        let pt = px * tx + py * ty;
        let pn = px * nx + py * ny;
        min_t = min_t.min(pt - glyph.advance / 2.0);
        max_t = max_t.max(pt + glyph.advance / 2.0);
        min_n = min_n.min(pn - glyph.size * 0.56);
        max_n = max_n.max(pn + glyph.size * 0.56);
    }
    let mid_t = (min_t + max_t) / 2.0;
    let mid_n = (min_n + max_n) / 2.0;
    let thickness = max_n - min_n + pad_t * 2.0;
    let mut frame = RunFrame {
        cx: origin.x + tx * mid_t + nx * mid_n,
        cy: origin.y + ty * mid_t + ny * mid_n,
        angle,
        length: max_t - min_t + pad_l * 2.0,
        thickness,
        curved,
        points: Vec::new(),
    };
    if curved {
        // Centreline knots: ahead of the first glyph's front edge (plus pad), between
        // neighbours, past the last glyph's back edge; normals interpolated.
        let edge = |glyph: &PlacedGlyph, side: f64, extra: f64| -> (f64, f64, f64, f64) {
            (
                glyph.x + glyph.angle.cos() * (glyph.advance / 2.0 + extra) * side,
                glyph.y + glyph.angle.sin() * (glyph.advance / 2.0 + extra) * side,
                -glyph.angle.sin(),
                glyph.angle.cos(),
            )
        };
        let mut raw: Vec<(f64, f64, f64, f64)> = vec![edge(members[0], -1.0, pad_l)];
        for k in 1..members.len() {
            let a = edge(members[k - 1], 1.0, 0.0);
            let b = edge(members[k], -1.0, 0.0);
            raw.push(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0, (a.3 + b.3) / 2.0));
        }
        raw.push(edge(members[members.len() - 1], 1.0, pad_l));
        let mut s = 0.0;
        frame.points = raw
            .iter()
            .enumerate()
            .map(|(index, point)| {
                if index > 0 {
                    s += (point.0 - raw[index - 1].0).hypot(point.1 - raw[index - 1].1);
                }
                let len = point.2.hypot(point.3).max(1e-9);
                SpinePoint { x: point.0, y: point.1, nx: point.2 / len, ny: point.3 / len, s }
            })
            .collect();
    }
    Some(frame)
}

// ─── Pieces ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Center,
    Start,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Rounded rect centred at origin (tile).
    TileRect,
    Circle,
    /// Stair block hanging upward from the baseline anchor, plus the bright top edge.
    StairBlock,
    /// The marker's wobbling brush stroke.
    MarkerStroke,
    /// Parallelogram slanted along the row (slant).
    SlantPoly,
    /// Plain rect from 0..length (band / double part).
    RowRect,
    Pill,
    /// split's halves: upper / lower.
    SplitTop,
    SplitBottom,
    Ticket,
    /// Per-frame redrawn: curved band ribbon.
    CurvedBand,
    /// Per-frame redrawn: outline perimeter traced from two corners.
    OutlineRect,
}

#[derive(Debug, Clone, Copy)]
struct Part {
    shape: Shape,
    /// Screen-space lag behind the piece (double's shadow layer).
    lag: f64,
    ox: f64,
    oy: f64,
    /// split's halves slide in from opposite sides.
    slide: f64,
    /// Back layer tint vs front (double): false = primary colour.
    secondary: bool,
}

#[derive(Debug, Clone)]
pub struct BlockPiece {
    parts: Vec<Part>,
    anchor: Anchor,
    x: f64,
    y: f64,
    angle: f64,
    length: f64,
    thickness: f64,
    /// Motion size unit in pixels (~ font size).
    unit: f64,
    enter_start: f64,
    enter_dur: f64,
    exit_start: f64,
    exit_end: f64,
    rand: [f64; 4],
    to_center_x: f64,
    to_center_y: f64,
    color: [f64; 3],
    color2: [f64; 3],
    /// Curved band spine (arc rows).
    spine: Vec<SpinePoint>,
    /// Glyph size at construction (tile/circle insets scale with it).
    size: f64,
    box_w: f64,
    box_h: f64,
    /// Stair: extra depth below the glyph.
    stair_depth: f64,
}

/// The per-frame evaluated state of one part.
#[derive(Debug, Clone, Copy)]
pub struct PartState {
    pub visible: bool,
    pub alpha: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    /// Visible interval along the row 0..1 (swept blocks).
    pub a: f64,
    pub b: f64,
}

fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_quart(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(4)
}

fn ease_out_expo(t: f64) -> f64 {
    if t >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * t) }
}

fn ease_out_back(t: f64, s: f64) -> f64 {
    1.0 + (s + 1.0) * (t - 1.0).powi(3) + s * (t - 1.0).powi(2)
}

const SWEEP: [BlockStyle; 5] =
    [BlockStyle::Band, BlockStyle::Slant, BlockStyle::Double, BlockStyle::Marker, BlockStyle::Outline];

pub struct BlockScene {
    pub pieces: Vec<BlockPiece>,
    /// Block colour under each glyph (for the hard shadow); None without a block.
    pub glyph_colors: Vec<Option<[f64; 3]>>,
    pub style: BlockStyle,
    pub opacity: f64,
    pub motion: f64,
    pub exit: ExitFx,
}

/// Build the pieces for one line: per-glyph (tile/circle/stair/marker), per-word
/// (slant/double/pill/split/ticket) or per-row (band/outline) depending on style.
#[allow(clippy::too_many_arguments)]
pub fn build_blocks(
    style: BlockStyle,
    placement: &TextPlacement,
    word_blank: &[bool],
    palette_blocks: &[[f64; 3]],
    accent: [f64; 3],
    opacity: f64,
    motion: f64,
    exit: ExitFx,
    seed: &str,
    enter_start: &[f64],
    exit_start: &[f64],
    exit_end: &[f64],
    center_x: f64,
    center_y: f64,
) -> BlockScene {
    let default_colors = [accent];
    let colors: &[[f64; 3]] = if palette_blocks.is_empty() { &default_colors } else { palette_blocks };
    let color_at = |index: usize| colors[index % colors.len()];
    let second = |index: usize| if colors.len() > 1 { color_at(index + 1) } else { darken(color_at(index), 0.35) };
    let mut glyph_colors: Vec<Option<[f64; 3]>> = vec![None; placement.glyphs.len()];
    let mut pieces: Vec<BlockPiece> = Vec::new();
    let mut rng = Rng::from_str(&format!("{seed}:blocks"));
    let glyphs = &placement.glyphs;
    let font_px = placement.font_px;

    let times_of = |indices: &[usize]| -> (f64, f64, f64, f64) {
        let (mut first, mut last, mut xs, mut xe) =
            (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for &index in indices {
            let start = enter_start[index];
            if !start.is_finite() {
                continue;
            }
            first = first.min(start);
            last = last.max(start);
            xs = xs.min(exit_start[index]);
            xe = xe.max(exit_end[index]);
        }
        (first, last, xs, xe)
    };

    struct FrameSpec {
        x: f64,
        y: f64,
        angle: f64,
        length: f64,
        thickness: f64,
        unit: f64,
    }

    // Closure-heavy construction mirroring the original's per-style branches.
    let mut new_piece = |parts_spec: &[Part],
                         anchor: Anchor,
                         frame: FrameSpec,
                         timing: (f64, f64, f64, f64),
                         color: [f64; 3],
                         color2: [f64; 3],
                         rng: &mut Rng|
     -> BlockPiece {
        BlockPiece {
            parts: parts_spec.to_vec(),
            anchor,
            x: frame.x,
            y: frame.y,
            angle: frame.angle,
            length: frame.length,
            thickness: frame.thickness,
            unit: frame.unit,
            enter_start: timing.0,
            enter_dur: timing.1,
            exit_start: timing.2,
            exit_end: timing.3,
            rand: [rng.next(), rng.next(), rng.next(), rng.next()],
            to_center_x: (center_x - frame.x) / frame.unit.max(1.0),
            to_center_y: (center_y - frame.y) / frame.unit.max(1.0),
            color,
            color2,
            spine: Vec::new(),
            size: 0.0,
            box_w: 0.0,
            box_h: 0.0,
            stair_depth: 0.0,
        }
    };

    // ─── Per-glyph blocks (tile / circle / stair / marker) ───
    let per_glyph = matches!(style, BlockStyle::Tile | BlockStyle::Circle | BlockStyle::Stair | BlockStyle::Marker);
    // Stair: within one row+word every block extends down to the lowest glyph's bottom edge —
    // bottoms aligned, tops staggered.
    let mut stair_drop: std::collections::HashMap<usize, f64> = std::collections::HashMap::new();
    if style == BlockStyle::Stair {
        let mut groups: std::collections::HashMap<(usize, usize), Vec<usize>> = std::collections::HashMap::new();
        for (index, glyph) in glyphs.iter().enumerate() {
            if glyph.blank {
                continue;
            }
            groups.entry((glyph.row, glyph.word)).or_default().push(index);
        }
        for indices in groups.values() {
            let first = &glyphs[indices[0]];
            let (nx, ny) = (-first.angle.sin(), first.angle.cos());
            let bottoms: Vec<f64> = indices
                .iter()
                .map(|index| {
                    let glyph = &glyphs[*index];
                    (glyph.x - first.x) * nx + (glyph.y - first.y) * ny + glyph.size * 0.56
                })
                .collect();
            let lowest = bottoms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            for (k, index) in indices.iter().enumerate() {
                stair_drop.insert(*index, lowest - bottoms[k]);
            }
        }
    }
    if per_glyph {
        let mut ordinal = 0usize;
        for (index, glyph) in glyphs.iter().enumerate() {
            if glyph.blank || !enter_start[index].is_finite() {
                continue;
            }
            let color = if style == BlockStyle::Marker { color_at(glyph.word) } else { color_at(ordinal) };
            ordinal += 1;
            let timing = (
                enter_start[index] - if style == BlockStyle::Marker { 0.0 } else { 0.05 },
                if style == BlockStyle::Marker { 0.28 } else { 0.34 },
                exit_start[index],
                exit_end[index],
            );
            let size = glyph.size;
            if style == BlockStyle::Tile || style == BlockStyle::Circle {
                let shape = if style == BlockStyle::Tile { Shape::TileRect } else { Shape::Circle };
                let mut piece = new_piece(
                    &[Part { shape, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                    Anchor::Center,
                    FrameSpec {
                        x: glyph.x,
                        y: glyph.y,
                        angle: glyph.rotation,
                        length: glyph.box_w,
                        thickness: glyph.box_h,
                        unit: size,
                    },
                    timing,
                    color,
                    color,
                    &mut rng,
                );
                piece.size = size;
                piece.box_w = glyph.box_w;
                piece.box_h = glyph.box_h;
                glyph_colors[index] = Some(color);
                pieces.push(piece);
                continue;
            }
            // stair / marker flow along the row direction.
            let (tx, ty) = (glyph.angle.cos(), glyph.angle.sin());
            let (nx, ny) = (-ty, tx);
            if style == BlockStyle::Stair {
                let h = size * 1.12;
                let depth = size * 0.3 + stair_drop.get(&index).copied().unwrap_or(0.0);
                // Anchored at the bottom edge: grows upward.
                let mut piece = new_piece(
                    &[Part { shape: Shape::StairBlock, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                    Anchor::Bottom,
                    FrameSpec {
                        x: glyph.x + nx * (h / 2.0 + depth),
                        y: glyph.y + ny * (h / 2.0 + depth),
                        angle: glyph.angle,
                        length: glyph.advance,
                        thickness: h + depth,
                        unit: size,
                    },
                    timing,
                    color,
                    color,
                    &mut rng,
                );
                piece.size = size;
                piece.stair_depth = depth;
                glyph_colors[index] = Some(color);
                pieces.push(piece);
                continue;
            }
            // marker: a thick brush stroke over the glyph's lower half, swept front to back.
            let length = glyph.advance + size * 0.08;
            let mut piece = new_piece(
                &[Part { shape: Shape::MarkerStroke, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                Anchor::Start,
                FrameSpec {
                    x: glyph.x - tx * length / 2.0,
                    y: glyph.y - ty * length / 2.0,
                    angle: glyph.angle,
                    length,
                    thickness: size * 0.5,
                    unit: size,
                },
                timing,
                color,
                color,
                &mut rng,
            );
            piece.size = size;
            glyph_colors[index] = Some(color);
            pieces.push(piece);
        }
    }

    // ─── Per-word blocks (slant / double / pill / split / ticket) ───
    let per_word = matches!(
        style,
        BlockStyle::Slant | BlockStyle::Double | BlockStyle::Pill | BlockStyle::Split | BlockStyle::Ticket
    );
    if per_word {
        // Group: adjacent same-word glyphs within one row; punctuation joins the previous word.
        let mut groups: Vec<(Vec<usize>, usize)> = Vec::new();
        for (index, glyph) in glyphs.iter().enumerate() {
            if glyph.blank {
                continue;
            }
            let punct = word_blank.get(glyph.word).copied().unwrap_or(false);
            if let Some(last) = groups.last_mut() {
                let last_glyph = &glyphs[last.0[last.0.len() - 1]];
                if last_glyph.row == glyph.row && (last.1 == glyph.word || punct) {
                    last.0.push(index);
                    continue;
                }
            }
            groups.push((vec![index], glyph.word));
        }
        for (ordinal, (indices, _word)) in groups.iter().enumerate() {
            let frame = match run_frame(
                glyphs,
                indices,
                font_px * if style == BlockStyle::Pill { 0.26 } else { 0.2 },
                font_px * 0.1,
            ) {
                Some(frame) => frame,
                None => continue,
            };
            let times = times_of(indices);
            if !times.0.is_finite() {
                continue;
            }
            let color = color_at(ordinal);
            let color2 = second(ordinal);
            let (length, thick) = (frame.length, frame.thickness);
            let (tx, ty) = (frame.angle.cos(), frame.angle.sin());
            let sweep = matches!(style, BlockStyle::Slant | BlockStyle::Double);
            let timing = (times.0 - 0.08, if sweep { times.1 - times.0 + 0.42 } else { 0.44 }, times.2, times.3);
            let (anchor, x, y) = if sweep {
                (Anchor::Start, frame.cx - tx * length / 2.0, frame.cy - ty * length / 2.0)
            } else {
                (Anchor::Center, frame.cx, frame.cy)
            };
            for &index in indices {
                glyph_colors[index] = Some(color);
            }
            let frame_spec = FrameSpec { x, y, angle: frame.angle, length, thickness: thick, unit: thick / 1.3 };
            let parts: Vec<Part> = match style {
                BlockStyle::Slant => {
                    vec![Part { shape: Shape::SlantPoly, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }]
                }
                BlockStyle::Double => {
                    let off = thick * 0.13;
                    vec![
                        Part { shape: Shape::RowRect, lag: 0.09, ox: off, oy: off * 1.1, slide: 0.0, secondary: true },
                        Part { shape: Shape::RowRect, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false },
                    ]
                }
                BlockStyle::Pill => {
                    vec![Part { shape: Shape::Pill, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }]
                }
                BlockStyle::Split => vec![
                    Part { shape: Shape::SplitTop, lag: 0.0, ox: 0.0, oy: 0.0, slide: -1.0, secondary: false },
                    Part { shape: Shape::SplitBottom, lag: 0.0, ox: 0.0, oy: 0.0, slide: 1.0, secondary: true },
                ],
                _ => vec![Part { shape: Shape::Ticket, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
            };
            let piece = new_piece(&parts, anchor, frame_spec, timing, color, color2, &mut rng);
            pieces.push(piece);
        }
    }

    // ─── Per-row blocks (band / outline) ───
    if style == BlockStyle::Band || style == BlockStyle::Outline {
        for (row_index, row) in placement.rows.iter().enumerate() {
            let pad_l = font_px * if style == BlockStyle::Band { 0.32 } else { 0.26 };
            let pad_t = font_px * if style == BlockStyle::Band { 0.12 } else { 0.16 };
            let frame = match run_frame(glyphs, row, pad_l, pad_t) {
                Some(frame) => frame,
                None => continue,
            };
            let times = times_of(row);
            if !times.0.is_finite() {
                continue;
            }
            let color = color_at(row_index);
            for &index in row {
                if !glyphs[index].blank {
                    glyph_colors[index] = Some(color);
                }
            }
            let (length, thick) = (frame.length, frame.thickness);
            let (tx, ty) = (frame.angle.cos(), frame.angle.sin());
            let timing = (times.0 - 0.1, times.1 - times.0 + 0.45, times.2, times.3);
            if style == BlockStyle::Band && frame.curved {
                // Arc rows: ribbon along the spine polyline, redrawn per frame.
                let mut piece = new_piece(
                    &[Part { shape: Shape::CurvedBand, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                    Anchor::Center,
                    FrameSpec { x: 0.0, y: 0.0, angle: 0.0, length, thickness: thick, unit: thick / 1.3 },
                    timing,
                    color,
                    color,
                    &mut rng,
                );
                piece.to_center_x = 0.0;
                piece.to_center_y = 0.0;
                piece.spine = frame.points.clone();
                pieces.push(piece);
                continue;
            }
            if style == BlockStyle::Band {
                let piece = new_piece(
                    &[Part { shape: Shape::RowRect, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                    Anchor::Start,
                    FrameSpec {
                        x: frame.cx - tx * length / 2.0,
                        y: frame.cy - ty * length / 2.0,
                        angle: frame.angle,
                        length,
                        thickness: thick,
                        unit: thick / 1.3,
                    },
                    timing,
                    color,
                    second(row_index),
                    &mut rng,
                );
                pieces.push(piece);
                continue;
            }
            // outline: the perimeter traced clockwise from two opposite corners at once.
            let piece = new_piece(
                &[Part { shape: Shape::OutlineRect, lag: 0.0, ox: 0.0, oy: 0.0, slide: 0.0, secondary: false }],
                Anchor::Center,
                FrameSpec { x: frame.cx, y: frame.cy, angle: frame.angle, length, thickness: thick, unit: thick / 1.3 },
                timing,
                color,
                color,
                &mut rng,
            );
            pieces.push(piece);
        }
    }

    BlockScene { pieces, glyph_colors, style, opacity, motion, exit }
}

/// Evaluate one piece part at a time, exactly the original's update() transform chain.
pub fn eval_part(scene: &BlockScene, piece: &BlockPiece, part: usize, time: f64) -> PartState {
    let part_spec = piece.parts[part];
    let mut state = PartState {
        visible: false,
        alpha: 1.0,
        x: piece.x,
        y: piece.y,
        rotation: piece.angle,
        scale_x: 1.0,
        scale_y: 1.0,
        a: 0.0,
        b: 1.0,
    };
    let t = time - part_spec.lag;
    if t < piece.enter_start || t >= piece.exit_end {
        return state;
    }
    let q = clamp01((t - piece.enter_start) / piece.enter_dur.max(1e-3));
    let xq = if piece.exit_end > piece.exit_start {
        clamp01((t - piece.exit_start) / (piece.exit_end - piece.exit_start))
    } else {
        0.0
    };
    let (tx, ty) = (piece.angle.cos(), piece.angle.sin());
    let (mut sx, mut sy, mut rot, mut alpha, mut dx, mut dy) = (1.0, 1.0, 0.0, 1.0, 0.0, 0.0);
    let (mut a, mut b): (f64, f64) = (0.0, 1.0);
    let per_glyph =
        matches!(scene.style, BlockStyle::Tile | BlockStyle::Circle | BlockStyle::Stair | BlockStyle::Marker);
    match scene.style {
        BlockStyle::Tile => {
            let s = ease_out_back(q, 2.2);
            sx = s;
            sy = s;
            rot = (piece.rand[0] - 0.5) * 0.6 * (1.0 - ease_out_cubic(q));
            alpha = clamp01(q * 5.0);
        }
        BlockStyle::Circle => {
            let s = if q >= 1.0 {
                1.0
            } else {
                1.0 - (q * std::f64::consts::PI * 3.5).cos() * (-5.0 * q).exp() * (1.0 - q)
            };
            sx = s;
            sy = s;
            alpha = clamp01(q * 5.0);
        }
        BlockStyle::Stair => {
            sy = ease_out_back(q, 1.8).max(0.0);
            alpha = clamp01(q * 6.0);
        }
        BlockStyle::Marker => {
            b = ease_out_cubic(q);
        }
        BlockStyle::Band => {
            b = ease_out_quart(q);
            sy = if q < 0.22 { 0.14 } else { 0.14 + 0.86 * ease_out_back((q - 0.22) / 0.78, 1.8) };
        }
        BlockStyle::Slant | BlockStyle::Double => {
            b = ease_out_expo(q);
        }
        BlockStyle::Outline => {
            b = ease_in_out_cubic(q);
        }
        BlockStyle::Pill => {
            sx = 0.2 + 0.8 * ease_out_back(q, 1.4);
            sy = ease_out_back(clamp01(q * 1.5), 2.2).max(0.0);
            alpha = clamp01(q * 4.0);
        }
        BlockStyle::Split => {
            let e = ease_out_expo(q);
            dx = tx * part_spec.slide * (1.0 - e) * piece.length * 0.7;
            dy = ty * part_spec.slide * (1.0 - e) * piece.length * 0.7;
            alpha = clamp01(q * 4.0);
        }
        BlockStyle::Ticket => {
            sy = ease_out_back(q, 2.5).max(0.0);
            sx = 0.7 + 0.3 * ease_out_cubic(q);
            rot = -0.25 * (1.0 - ease_out_cubic(q));
            alpha = clamp01(q * 4.0);
        }
        BlockStyle::None => {}
    }
    if xq > 0.0 {
        let exit_context = FxContext {
            index: 0,
            count: 1,
            rand: piece.rand,
            to_center_x: piece.to_center_x,
            to_center_y: piece.to_center_y,
            dir_x: tx,
            dir_y: ty,
            time: t - piece.exit_start,
            motion: scene.motion,
            slide_distance: 7.0,
        };
        if SWEEP.contains(&scene.style) {
            // Swept blocks retract from the row start as their glyphs leave; blink/dissolve
            // flicker out in sync.
            a = a.max(ease_in_out_cubic(xq));
            if scene.exit == ExitFx::Blink || scene.exit == ExitFx::Dissolve {
                alpha *= exit_pose(scene.exit, xq, &exit_context).alpha;
            } else {
                alpha *= 1.0 - clamp01((xq - 0.85) / 0.15);
            }
        } else {
            let pose = exit_pose(scene.exit, xq, &exit_context);
            dx += pose.dx * piece.unit;
            dy += pose.dy * piece.unit;
            rot += pose.rotation * if per_glyph { 1.0 } else { 0.4 };
            sx *= pose.scale_x;
            sy *= pose.scale_y;
            alpha *= pose.alpha;
        }
    }
    if b <= a || alpha <= 0.001 {
        return state;
    }
    state.alpha = alpha * scene.opacity;
    state.rotation = piece.angle + rot;
    if matches!(part_spec.shape, Shape::CurvedBand | Shape::OutlineRect) {
        // Redrawn geometry: position/rotation apply, scale only for outline's vertical.
        state.x = piece.x + dx;
        state.y = piece.y + dy;
        state.scale_x = sx;
        state.scale_y = if scene.style == BlockStyle::Outline { sy } else { 1.0 };
        state.a = a;
        state.b = b;
        state.visible = true;
        return state;
    }
    let mut px = piece.x + dx + part_spec.ox;
    let mut py = piece.y + dy + part_spec.oy;
    if piece.anchor == Anchor::Start {
        // Geometry spans 0..length: visible interval [a, b] translates by a and squashes to b − a.
        px += tx * piece.length * a;
        py += ty * piece.length * a;
        sx *= b - a;
    }
    state.x = px;
    state.y = py;
    state.scale_x = sx;
    state.scale_y = sy;
    state.visible = true;
    state
}

// ─── Mesh emission ──────────────────────────────────────────────────────

/// Vertex sink: 6 floats per vertex (x, y, r, g, b, a), the workspace-wide mesh convention.
pub type MeshSink = Vec<f32>;

fn push_triangle(mesh: &mut MeshSink, color: [f64; 3], alpha: f64, points: [(f64, f64); 3]) {
    for (x, y) in points {
        mesh.extend_from_slice(&[x as f32, y as f32, color[0] as f32, color[1] as f32, color[2] as f32, alpha as f32]);
    }
}

/// Triangle-fan a convex polygon around its centroid.
fn push_fan(mesh: &mut MeshSink, color: [f64; 3], alpha: f64, points: &[(f64, f64)]) {
    if points.len() < 3 {
        return;
    }
    let (cx, cy) =
        points.iter().fold((0.0, 0.0), |(ax, ay), p| (ax + p.0 / points.len() as f64, ay + p.1 / points.len() as f64));
    for k in 0..points.len() {
        push_triangle(mesh, color, alpha, [(cx, cy), points[k], points[(k + 1) % points.len()]]);
    }
}

fn rounded_rect_points(hw: f64, hh: f64, radius: f64) -> Vec<(f64, f64)> {
    let r = radius.min(hw).min(hh);
    let mut points = Vec::new();
    let corners = [
        (hw - r, hh - r, 0.0),
        (-(hw - r), hh - r, std::f64::consts::FRAC_PI_2),
        (-(hw - r), -(hh - r), std::f64::consts::PI),
        (hw - r, -(hh - r), 3.0 * std::f64::consts::FRAC_PI_2),
    ];
    for (cx, cy, start) in corners {
        for step in 0..=4 {
            let angle = start + step as f64 * std::f64::consts::FRAC_PI_2 / 4.0;
            points.push((cx + r * angle.cos(), cy + r * angle.sin()));
        }
    }
    points
}

fn circle_points(radius: f64, segments: usize) -> Vec<(f64, f64)> {
    (0..segments)
        .map(|k| {
            let angle = k as f64 * std::f64::consts::TAU / segments as f64;
            (radius * angle.cos(), radius * angle.sin())
        })
        .collect()
}

/// Transform local shape points by the part state and fan them into the mesh.
fn emit_shape(mesh: &mut MeshSink, state: &PartState, color: [f64; 3], local: &[(f64, f64)]) {
    if !state.visible || local.len() < 3 {
        return;
    }
    let (cos, sin) = (state.rotation.cos(), state.rotation.sin());
    let points: Vec<(f64, f64)> = local
        .iter()
        .map(|(lx, ly)| {
            let x = lx * state.scale_x;
            let y = ly * state.scale_y;
            (state.x + x * cos - y * sin, state.y + x * sin + y * cos)
        })
        .collect();
    push_fan(mesh, color, state.alpha, &points);
}

/// Emit the visible geometry of one part. Returns the colour used (for tests).
pub fn emit_part(mesh: &mut MeshSink, scene: &BlockScene, piece: &BlockPiece, part: usize, state: &PartState) {
    if !state.visible {
        return;
    }
    let part_spec = piece.parts[part];
    let color = if part_spec.secondary { piece.color2 } else { piece.color };
    let (l, t) = (piece.length, piece.thickness);
    let size = piece.size.max(1.0);
    match part_spec.shape {
        Shape::TileRect => {
            let inset = size * 0.035;
            let hw = (piece.box_w / 2.0 - inset).max(0.5);
            let hh = piece.box_h / 2.0;
            let local = rounded_rect_points(hw, hh, size * 0.06);
            emit_shape(mesh, state, color, &local);
        }
        Shape::Circle => {
            let radius = (size * 0.64).max(piece.box_w.max(piece.box_h) * 0.5);
            emit_shape(mesh, state, color, &circle_points(radius, 28));
        }
        Shape::StairBlock => {
            // Anchored at the bottom edge: rect hanging upward, plus the bright top edge.
            let total = piece.thickness;
            let half = piece.length / 2.0;
            let local = [(-half, -total), (half, -total), (half, 0.0), (-half, 0.0)];
            emit_shape(mesh, state, color, &local);
            let edge = [(-half, -total), (half, -total), (half, -total + size * 0.07), (-half, -total + size * 0.07)];
            emit_shape(
                mesh,
                state,
                [
                    color[0] + (1.0 - color[0]) * 0.45,
                    color[1] + (1.0 - color[1]) * 0.45,
                    color[2] + (1.0 - color[2]) * 0.45,
                ],
                &edge,
            );
        }
        Shape::MarkerStroke => {
            let top = size * 0.06;
            let bottom = size * 0.58;
            let wob = size * 0.06;
            let local = [(wob, top + wob * 0.5), (l, top), (l - wob, bottom), (0.0, bottom - wob * 0.4)];
            emit_shape(mesh, state, color, &local);
        }
        Shape::SlantPoly => {
            let sk = t * 0.36;
            let local = [(sk / 2.0, -t / 2.0), (l + sk / 2.0, -t / 2.0), (l - sk / 2.0, t / 2.0), (-sk / 2.0, t / 2.0)];
            emit_shape(mesh, state, color, &local);
        }
        Shape::RowRect => {
            let local = [(0.0, -t / 2.0), (l, -t / 2.0), (l, t / 2.0), (0.0, t / 2.0)];
            emit_shape(mesh, state, color, &local);
            // Band's lower edge: a thin strip of the second colour.
            if scene.style == BlockStyle::Band {
                let strip = [(0.0, t / 2.0 - t * 0.1), (l, t / 2.0 - t * 0.1), (l, t / 2.0), (0.0, t / 2.0)];
                emit_shape(mesh, state, piece.color2, &strip);
            }
        }
        Shape::Pill => {
            let local = rounded_rect_points(l / 2.0, t / 2.0, t / 2.0);
            emit_shape(mesh, state, color, &local);
        }
        Shape::SplitTop => {
            let local = [(-l / 2.0, -t / 2.0), (l / 2.0, -t / 2.0), (l / 2.0, 0.5), (-l / 2.0, 0.5)];
            emit_shape(mesh, state, color, &local);
        }
        Shape::SplitBottom => {
            let local = [(-l / 2.0, 0.0), (l / 2.0, 0.0), (l / 2.0, t / 2.0), (-l / 2.0, t / 2.0)];
            emit_shape(mesh, state, color, &local);
        }
        Shape::Ticket => {
            // Rounded capsule with perforated stub: the arcs pinch inward at the tear line.
            let r = t * 0.2;
            let mut local: Vec<(f64, f64)> = vec![(-l / 2.0, -t / 2.0), (l / 2.0, -t / 2.0), (l / 2.0, -r)];
            for step in 0..=4 {
                let angle = -std::f64::consts::FRAC_PI_2 + step as f64 * std::f64::consts::PI / 4.0;
                local.push((l / 2.0 + r * angle.cos(), r * angle.sin()));
            }
            local.extend_from_slice(&[(l / 2.0, t / 2.0), (-l / 2.0, t / 2.0), (-l / 2.0, r)]);
            for step in 0..=4 {
                let angle = std::f64::consts::FRAC_PI_2 + step as f64 * std::f64::consts::PI / 4.0;
                local.push((-l / 2.0 + r * angle.cos(), r * angle.sin()));
            }
            emit_shape(mesh, state, color, &local);
            // Perforation dots at the tear line.
            let stub_x = l / 2.0 - (t * 0.62).min(l * 0.2);
            let mut y = -t / 2.0 + t * 0.14;
            while y < t / 2.0 - t * 0.1 {
                let dot = circle_points((0.8f64).max(t * 0.028), 8);
                let dark: Vec<(f64, f64)> = dot.iter().map(|(dx, dy)| (dx + stub_x, dy + y)).collect();
                emit_shape(mesh, state, [color[0] * 0.72, color[1] * 0.72, color[2] * 0.72], &dark);
                y += t * 0.16;
            }
        }
        Shape::CurvedBand => {
            emit_curved_band(mesh, state, color, piece);
        }
        Shape::OutlineRect => {
            emit_outline(mesh, state, color, piece);
        }
    }
}

fn spine_at(points: &[SpinePoint], s: f64) -> (f64, f64, f64, f64) {
    let mut k = 1;
    while k < points.len() - 1 && points[k].s < s {
        k += 1;
    }
    let p0 = points[k - 1];
    let p1 = points[k];
    let f = if p1.s > p0.s { clamp01((s - p0.s) / (p1.s - p0.s)) } else { 0.0 };
    (p0.x + (p1.x - p0.x) * f, p0.y + (p1.y - p0.y) * f, p0.nx + (p1.nx - p0.nx) * f, p0.ny + (p1.ny - p0.ny) * f)
}

fn emit_curved_band(mesh: &mut MeshSink, state: &PartState, color: [f64; 3], piece: &BlockPiece) {
    let (a, b) = (state.a, state.b);
    if b <= a || piece.spine.len() < 2 {
        return;
    }
    let total = piece.spine[piece.spine.len() - 1].s.max(1e-9);
    let (sa, sb) = (a * total, b * total);
    let mut spine: Vec<(f64, f64, f64, f64)> = vec![spine_at(&piece.spine, sa)];
    spine.extend(
        piece
            .spine
            .iter()
            .filter(|point| point.s > sa && point.s < sb)
            .map(|point| (point.x, point.y, point.nx, point.ny)),
    );
    spine.push(spine_at(&piece.spine, sb));
    let half = (piece.thickness / 2.0) * state.scale_y.max(0.0);
    // Ribbon as a triangle strip along the spine — positions are absolute (piece origin 0,0).
    let (cos, sin) = (state.rotation.cos(), state.rotation.sin());
    for k in 0..spine.len() - 1 {
        let (x0, y0, nx0, ny0) = spine[k];
        let (x1, y1, nx1, ny1) = spine[k + 1];
        let quad = [
            (x0 - nx0 * half, y0 - ny0 * half),
            (x1 - nx1 * half, y1 - ny1 * half),
            (x1 + nx1 * half, y1 + ny1 * half),
            (x0 + nx0 * half, y0 + ny0 * half),
        ];
        let transformed: Vec<(f64, f64)> =
            quad.iter().map(|(x, y)| (state.x + x * cos - y * sin, state.y + x * sin + y * cos)).collect();
        push_fan(mesh, color, state.alpha, &transformed);
    }
}

fn emit_outline(mesh: &mut MeshSink, state: &PartState, color: [f64; 3], piece: &BlockPiece) {
    // Two strokes each walk half the perimeter: one from the top-left corner, one from the
    // bottom-right, both clockwise over [a/2, b/2].
    let (l, t) = (piece.length, piece.thickness);
    let stroke = (t * 0.07).max(1.5);
    let perimeter = 2.0 * (l + t);
    let corners = [(-l / 2.0, -t / 2.0), (l / 2.0, -t / 2.0), (l / 2.0, t / 2.0), (-l / 2.0, t / 2.0)];
    let (cos, sin) = (state.rotation.cos(), state.rotation.sin());
    let transform = |(x, y): (f64, f64)| -> (f64, f64) {
        (
            state.x + x * state.scale_x * cos - y * state.scale_y * sin,
            state.y + x * state.scale_x * sin + y * state.scale_y * cos,
        )
    };
    for start_corner in [0usize, 2] {
        let mut polyline: Vec<(f64, f64)> = Vec::new();
        let mut travelled = 0.0;
        let (from, to) = (state.a / 2.0, state.b / 2.0);
        let mut k = 0;
        while k < 4 && travelled < to * perimeter {
            let ca = corners[(start_corner + k) % 4];
            let cb = corners[(start_corner + k + 1) % 4];
            let seg = (cb.0 - ca.0).hypot(cb.1 - ca.1);
            let s0 = (from * perimeter).max(travelled);
            let s1 = (to * perimeter).min(travelled + seg);
            if s1 > s0 {
                let f0 = (s0 - travelled) / seg;
                let f1 = (s1 - travelled) / seg;
                let p0 = (ca.0 + (cb.0 - ca.0) * f0, ca.1 + (cb.1 - ca.1) * f0);
                let p1 = (ca.0 + (cb.0 - ca.0) * f1, ca.1 + (cb.1 - ca.1) * f1);
                if polyline.is_empty() {
                    polyline.push(p0);
                }
                polyline.push(p1);
            }
            travelled += seg;
            k += 1;
        }
        // Stroke the polyline as quads.
        for segment in 0..polyline.len().saturating_sub(1) {
            let (x0, y0) = polyline[segment];
            let (x1, y1) = polyline[segment + 1];
            let len = (x1 - x0).hypot(y1 - y0);
            if len < 1e-6 {
                continue;
            }
            let (nx, ny) = (-(y1 - y0) / len * stroke / 2.0, (x1 - x0) / len * stroke / 2.0);
            let quad = [(x0 - nx, y0 - ny), (x1 - nx, y1 - ny), (x1 + nx, y1 + ny), (x0 + nx, y0 + ny)];
            let transformed: Vec<(f64, f64)> = quad.iter().map(|p| transform(*p)).collect();
            push_fan(mesh, color, state.alpha, &transformed);
        }
    }
}

/// Evaluate and emit every piece of the scene at a time, front parts after back parts
/// (double's shadow behind its face).
pub fn emit_blocks(mesh: &mut MeshSink, scene: &BlockScene, time: f64) {
    for piece in &scene.pieces {
        for part in 0..piece.parts.len() {
            let state = eval_part(scene, piece, part, time);
            emit_part(mesh, scene, piece, part, &state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::layout::{GlyphInput, LayoutParams, WordInput, layout_text};
    use crate::styles::hanabi::types::TextLayout;

    fn placed(text: &str, layout: TextLayout) -> TextPlacement {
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
        let params = LayoutParams {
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
        };
        layout_text(&glyphs, &words, &params, "test")
    }

    fn scene_for(style: BlockStyle, placement: &TextPlacement) -> (BlockScene, Vec<f64>) {
        let count = placement.glyphs.len();
        let enter_start: Vec<f64> =
            (0..count).map(|i| if placement.glyphs[i].blank { f64::NAN } else { 1.0 + i as f64 * 0.05 }).collect();
        let exit_start: Vec<f64> =
            (0..count).map(|i| if placement.glyphs[i].blank { f64::NAN } else { 5.0 + i as f64 * 0.05 }).collect();
        let exit_end: Vec<f64> = exit_start.iter().map(|s| s + 0.5).collect();
        let word_blank = vec![false, true, false, true, false, true, false, true];
        let scene = build_blocks(
            style,
            placement,
            &word_blank,
            &[[0.9, 0.3, 0.3], [0.3, 0.6, 0.9]],
            [0.9, 0.3, 0.3],
            0.85,
            1.0,
            ExitFx::Ascend,
            "test",
            &enter_start,
            &exit_start,
            &exit_end,
            0.0,
            0.0,
        );
        // Reuse the shared enter vector for the test harness.
        (scene, enter_start)
    }

    #[test]
    fn band_builds_one_piece_per_row() {
        let placement = placed("one two", TextLayout::Center);
        let (scene, _) = scene_for(BlockStyle::Band, &placement);
        assert_eq!(scene.pieces.len(), placement.rows.len().max(1));
        assert!(scene.glyph_colors.iter().any(|color| color.is_some()), "glyph colours assigned");
    }

    #[test]
    fn tile_builds_one_piece_per_glyph() {
        let placement = placed("one two", TextLayout::Center);
        let solid = placement.glyphs.iter().filter(|g| !g.blank).count();
        let (scene, _) = scene_for(BlockStyle::Tile, &placement);
        assert_eq!(scene.pieces.len(), solid);
    }

    #[test]
    fn blocks_invisible_before_entering() {
        let placement = placed("one two", TextLayout::Center);
        let (scene, _) = scene_for(BlockStyle::Tile, &placement);
        let mut mesh = Vec::new();
        emit_blocks(&mut mesh, &scene, 0.0);
        assert!(mesh.is_empty(), "nothing before the entrance");
    }

    #[test]
    fn blocks_emit_geometry_while_visible() {
        let placement = placed("one two", TextLayout::Center);
        let (scene, _) = scene_for(BlockStyle::Tile, &placement);
        let mut mesh = Vec::new();
        emit_blocks(&mut mesh, &scene, 3.0);
        assert!(!mesh.is_empty(), "visible mid-line");
        assert!(mesh.len() % 6 == 0, "whole vertices");
    }

    #[test]
    fn blocks_gone_after_exit() {
        let placement = placed("one two", TextLayout::Center);
        let (scene, _) = scene_for(BlockStyle::Tile, &placement);
        let mut mesh = Vec::new();
        emit_blocks(&mut mesh, &scene, 7.0);
        assert!(mesh.is_empty(), "nothing after the exit");
    }

    #[test]
    fn every_style_constructs_and_emits() {
        for style in [
            BlockStyle::Tile,
            BlockStyle::Band,
            BlockStyle::Slant,
            BlockStyle::Double,
            BlockStyle::Pill,
            BlockStyle::Split,
            BlockStyle::Ticket,
            BlockStyle::Marker,
            BlockStyle::Outline,
            BlockStyle::Circle,
            BlockStyle::Stair,
        ] {
            let placement = placed("one two three", TextLayout::Center);
            let (scene, _) = scene_for(style, &placement);
            assert!(!scene.pieces.is_empty(), "{style:?} built pieces");
            let mut mesh = Vec::new();
            emit_blocks(&mut mesh, &scene, 3.0);
            assert!(!mesh.is_empty(), "{style:?} emitted geometry");
        }
    }

    #[test]
    fn curved_band_ribbons_along_the_arc() {
        let placement = placed("one two", TextLayout::Arc);
        let frame = run_frame(&placement.glyphs, &placement.rows[0], 10.0, 4.0).expect("frame");
        assert!(frame.curved, "arc rows are curved");
        assert!(frame.points.len() >= 2, "spine knots");
    }

    #[test]
    fn layout_params_table_matches_style_demands() {
        let tile = block_layout_params(BlockStyle::Tile, false);
        assert_eq!(tile.min_advance, 0.86, "per-glyph blocks want even advances");
        let slant = block_layout_params(BlockStyle::Slant, false);
        assert_eq!(slant.word_gap, 0.72, "per-word blocks want wide word gaps");
        let shadowed = block_layout_params(BlockStyle::Tile, true);
        assert!(shadowed.padding > tile.padding, "hard shadow adds padding");
    }
}
