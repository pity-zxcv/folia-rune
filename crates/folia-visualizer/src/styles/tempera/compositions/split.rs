// Original tempera/compositions/temperaSplitCompositions.ts: compositions that cut the frame
// into flat tone panels. These are the ones the inversion filter reacts to most strongly: a
// glyph straddling a panel edge flips colour mid-stroke.
use crate::seed_hash::hash01;

use super::{CompCtx, Panel, Tone, add_panels, add_seam};
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::rect_polygon;
use crate::styles::tempera::types::TemperaShotKind;

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

/// A rect as a flat point list, matching the original's tuple literals.
fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::DuoSplit => duo_split(ctx),
        TemperaShotKind::QuadSplit => quad_split(ctx),
        TemperaShotKind::TriColumn => tri_column(ctx),
        TemperaShotKind::ThirdsStack => thirds_stack(ctx),
        TemperaShotKind::CheckerQuad => checker_quad(ctx),
        TemperaShotKind::CornerWedge => corner_wedge(ctx),
        TemperaShotKind::DiagonalHalves => diagonal_halves(ctx),
        TemperaShotKind::CrossAxis => cross_axis(ctx),
        TemperaShotKind::OffsetHalves => offset_halves(ctx),
        TemperaShotKind::StairBlocks => stair_blocks(ctx),
        TemperaShotKind::PillarGap => pillar_gap(ctx),
        TemperaShotKind::CornerQuad => corner_quad(ctx),
        TemperaShotKind::SliverStack => sliver_stack(ctx),
        _ => {}
    }
}

fn duo_split(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let horizontal = hash01(ctx.seed, 1, 3) > 0.5;
    let panels = if horizontal {
        vec![
            Panel {
                polygon: rect(-bleed, -bleed, width + bleed * 2.0, height * 0.52 + bleed),
                tone: Tone::T1,
                enter_dx: 0.0,
                enter_dy: -height * 0.55,
            },
            Panel {
                polygon: rect(-bleed, height * 0.52, width + bleed * 2.0, height * 0.48 + bleed),
                tone: Tone::T3,
                enter_dx: 0.0,
                enter_dy: height * 0.55,
            },
        ]
    } else {
        vec![
            Panel {
                polygon: rect(-bleed, -bleed, width * 0.5 + bleed, height + bleed * 2.0),
                tone: Tone::T1,
                enter_dx: -width * 0.5,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(width * 0.5, -bleed, width * 0.5 + bleed, height + bleed * 2.0),
                tone: Tone::T3,
                enter_dx: width * 0.5,
                enter_dy: 0.0,
            },
        ]
    };
    add_panels(ctx, &panels, 0);
    let seam = if horizontal {
        rect(-bleed, height * 0.52 - 1.5, width + bleed * 2.0, 3.0)
    } else {
        rect(width * 0.5 - 1.5, -bleed, 3.0, height + bleed * 2.0)
    };
    add_seam(ctx, &seam, 0.16);
}

/// Four tone panels meeting under the type. Each quadrant arrives from its own corner.
fn quad_split(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let split_x = width * (0.42 + hash01(ctx.seed, 2, 7) * 0.16);
    let split_y = height * (0.42 + hash01(ctx.seed, 3, 11) * 0.16);
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, split_x + bleed, split_y + bleed),
                tone: Tone::T1,
                enter_dx: -width * 0.3,
                enter_dy: -height * 0.3,
            },
            Panel {
                polygon: rect(split_x, -bleed, width - split_x + bleed, split_y + bleed),
                tone: Tone::T4,
                enter_dx: width * 0.3,
                enter_dy: -height * 0.3,
            },
            Panel {
                polygon: rect(-bleed, split_y, split_x + bleed, height - split_y + bleed),
                tone: Tone::T3,
                enter_dx: -width * 0.3,
                enter_dy: height * 0.3,
            },
            Panel {
                polygon: rect(split_x, split_y, width - split_x + bleed, height - split_y + bleed),
                tone: Tone::T2,
                enter_dx: width * 0.3,
                enter_dy: height * 0.3,
            },
        ],
        3,
    );
    add_seam(ctx, &rect(split_x - 1.5, -bleed, 3.0, height + bleed * 2.0), 0.2);
    add_seam(ctx, &rect(-bleed, split_y - 1.5, width + bleed * 2.0, 3.0), 0.24);
}

fn tri_column(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let edge = width * (0.26 + hash01(ctx.seed, 4, 13) * 0.06);
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, edge + bleed, height + bleed * 2.0),
                tone: Tone::T1,
                enter_dx: -width * 0.25,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(edge, -bleed, width - edge * 2.0, height + bleed * 2.0),
                tone: Tone::T4,
                enter_dx: 0.0,
                enter_dy: -height * 0.3,
            },
            Panel {
                polygon: rect(width - edge, -bleed, edge + bleed, height + bleed * 2.0),
                tone: Tone::T1,
                enter_dx: width * 0.25,
                enter_dy: 0.0,
            },
        ],
        0,
    );
}

fn thirds_stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let band = height * 0.34;
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, width + bleed * 2.0, band + bleed),
                tone: Tone::T2,
                enter_dx: -width * 0.2,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(-bleed, band, width + bleed * 2.0, band),
                tone: Tone::T4,
                enter_dx: width * 0.2,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(-bleed, band * 2.0, width + bleed * 2.0, height - band * 2.0 + bleed),
                tone: Tone::T1,
                enter_dx: -width * 0.2,
                enter_dy: 0.0,
            },
        ],
        0,
    );
}

/// Diagonally opposite quadrants share a tone, so the type alternates as it crosses the centre.
fn checker_quad(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let split_x = width * 0.5;
    let split_y = height * 0.5;
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, split_x + bleed, split_y + bleed),
                tone: Tone::T4,
                enter_dx: 0.0,
                enter_dy: -height * 0.35,
            },
            Panel {
                polygon: rect(split_x, -bleed, width - split_x + bleed, split_y + bleed),
                tone: Tone::T1,
                enter_dx: 0.0,
                enter_dy: -height * 0.35,
            },
            Panel {
                polygon: rect(-bleed, split_y, split_x + bleed, height - split_y + bleed),
                tone: Tone::T1,
                enter_dx: 0.0,
                enter_dy: height * 0.35,
            },
            Panel {
                polygon: rect(split_x, split_y, width - split_x + bleed, height - split_y + bleed),
                tone: Tone::T4,
                enter_dx: 0.0,
                enter_dy: height * 0.35,
            },
        ],
        1,
    );
}

fn corner_wedge(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_left = hash01(ctx.seed, 5, 17) > 0.5;
    let apex_x = if from_left { width * 0.78 } else { width * 0.22 };
    let wedge = if from_left {
        poly(&[(-bleed, -bleed), (apex_x, -bleed), (-bleed, height + bleed)])
    } else {
        poly(&[(width + bleed, -bleed), (apex_x, -bleed), (width + bleed, height + bleed)])
    };
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0),
                tone: Tone::T1,
                enter_dx: 0.0,
                enter_dy: 0.0,
            },
            Panel {
                polygon: wedge,
                tone: Tone::T4,
                enter_dx: if from_left { -width * 0.4 } else { width * 0.4 },
                enter_dy: 0.0,
            },
        ],
        1,
    );
}

fn diagonal_halves(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let lean = height * (0.2 + hash01(ctx.seed, 6, 19) * 0.3);
    add_panels(
        ctx,
        &[
            Panel {
                polygon: poly(&[
                    (-bleed, -bleed),
                    (width + bleed, -bleed),
                    (width + bleed, lean),
                    (-bleed, height - lean),
                ]),
                tone: Tone::T2,
                enter_dx: 0.0,
                enter_dy: -height * 0.4,
            },
            Panel {
                polygon: poly(&[
                    (-bleed, height - lean),
                    (width + bleed, lean),
                    (width + bleed, height + bleed),
                    (-bleed, height + bleed),
                ]),
                tone: Tone::T4,
                enter_dx: 0.0,
                enter_dy: height * 0.4,
            },
        ],
        1,
    );
}

/// Two heavy axes cutting the frame into quarters; the type sits on the crossing.
fn cross_axis(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let bar_x = width * 0.11;
    let bar_y = height * 0.13;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..BlockOptions::default() });
    let vertical =
        ctx.polygon_mesh(&rect((width - bar_x) / 2.0, -bleed, bar_x, height + bleed * 2.0), ctx.palette.tone4, 0.95);
    ctx.add(
        vertical,
        BlockOptions { delay: Some(0.06), span: Some(0.5), enter_dy: Some(-height * 0.5), ..BlockOptions::default() },
    );
    let horizontal =
        ctx.polygon_mesh(&rect(-bleed, (height - bar_y) / 2.0, width + bleed * 2.0, bar_y), ctx.palette.tone3, 0.95);
    ctx.add(
        horizontal,
        BlockOptions { delay: Some(0.12), span: Some(0.5), enter_dx: Some(width * 0.5), ..BlockOptions::default() },
    );
}

/// Two halves shoved past each other; the step where they miss is the composition.
fn offset_halves(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let step = height * (0.06 + hash01(ctx.seed, 7, 23) * 0.06);
    let seam = width * 0.48;
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, seam + bleed, height * 0.5 + step + bleed),
                tone: Tone::T1,
                enter_dx: -width * 0.3,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(seam, -bleed, width - seam + bleed, height * 0.5 - step + bleed),
                tone: Tone::T3,
                enter_dx: width * 0.3,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(-bleed, height * 0.5 + step, seam + bleed, height * 0.5 - step + bleed),
                tone: Tone::T4,
                enter_dx: -width * 0.2,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(seam, height * 0.5 - step, width - seam + bleed, height * 0.5 + step + bleed),
                tone: Tone::T2,
                enter_dx: width * 0.2,
                enter_dy: 0.0,
            },
        ],
        2,
    );
}

/// Four blocks marching down the diagonal, each one a step darker.
fn stair_blocks(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tones = [ctx.palette.tone1, ctx.palette.tone2, ctx.palette.tone3, ctx.palette.tone4];
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..BlockOptions::default() });
    for (index, tone) in tones.iter().enumerate() {
        let left = width * (0.06 + index as f64 * 0.2);
        let top = height * (0.1 + index as f64 * 0.16);
        let mesh = ctx.polygon_mesh(&rect(left, top, width * 0.3, height * 0.34), *tone, 0.94);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.06),
                span: Some(0.5),
                enter_dx: Some(-width * 0.2),
                enter_dy: Some(height * 0.12),
                ..BlockOptions::default()
            },
        );
    }
}

/// Two heavy masses leave a bright vertical slot; the lyric stands in the slot.
fn pillar_gap(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let gap = width * (0.26 + hash01(ctx.seed, 8, 29) * 0.08);
    let side = (width - gap) / 2.0;
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, side + bleed, height + bleed * 2.0),
                tone: Tone::T4,
                enter_dx: -width * 0.3,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(width - side, -bleed, side + bleed, height + bleed * 2.0),
                tone: Tone::T4,
                enter_dx: width * 0.3,
                enter_dy: 0.0,
            },
        ],
        1,
    );
}

/// Quadrants of deliberately unequal weight, split off-centre in both axes.
fn corner_quad(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let split_x = width * (0.6 + hash01(ctx.seed, 9, 31) * 0.12);
    let split_y = height * (0.62 + hash01(ctx.seed, 10, 37) * 0.1);
    add_panels(
        ctx,
        &[
            Panel {
                polygon: rect(-bleed, -bleed, split_x + bleed, split_y + bleed),
                tone: Tone::T2,
                enter_dx: 0.0,
                enter_dy: -height * 0.25,
            },
            Panel {
                polygon: rect(split_x, -bleed, width - split_x + bleed, split_y + bleed),
                tone: Tone::T4,
                enter_dx: width * 0.25,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(-bleed, split_y, split_x + bleed, height - split_y + bleed),
                tone: Tone::T1,
                enter_dx: -width * 0.25,
                enter_dy: 0.0,
            },
            Panel {
                polygon: rect(split_x, split_y, width - split_x + bleed, height - split_y + bleed),
                tone: Tone::T3,
                enter_dx: 0.0,
                enter_dy: height * 0.25,
            },
        ],
        0,
    );
}

/// A stack of thin alternating slivers filling one side of the frame.
fn sliver_stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_left = hash01(ctx.seed, 11, 41) > 0.5;
    let slab_width = width * 0.46;
    let left = if from_left { -bleed } else { width - slab_width };
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..BlockOptions::default() });
    let count = 9;
    let sliver = (height + bleed * 2.0) / count as f64;
    for index in 0..count {
        if index % 2 == 1 {
            continue;
        }
        let mesh = ctx.polygon_mesh(
            &rect(left, -bleed + sliver * index as f64, slab_width + bleed, sliver),
            ctx.palette.tone4,
            0.92,
        );
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.02),
                span: Some(0.5),
                enter_dx: Some(if from_left { -1.0 } else { 1.0 } * width * 0.2),
                ..BlockOptions::default()
            },
        );
    }
}
