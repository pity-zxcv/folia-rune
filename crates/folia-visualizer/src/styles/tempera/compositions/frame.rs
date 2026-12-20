// Original tempera/compositions/temperaFrameCompositions.ts: outlined windows. These hold the
// type in a quiet pocket and let the surrounding tone do the work, so they are what a
// paragraph cuts to when it needs to breathe.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{circle_polygon, cross_row, diamond_polygon, dot_row, hatch_spec, rect_polygon};
use crate::styles::tempera::types::TemperaShotKind;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> ((f32, f32), (f32, f32)) {
    ((x1 as f32, y1 as f32), (x2 as f32, y2 as f32))
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::FrameWindow => frame_window(ctx),
        TemperaShotKind::DoubleFrame => double_frame(ctx),
        TemperaShotKind::CircleWindow => circle_window(ctx),
        TemperaShotKind::LadderFrame => ladder_frame(ctx),
        TemperaShotKind::CornerBrackets => corner_brackets(ctx),
        TemperaShotKind::InsetBox => inset_box(ctx),
        TemperaShotKind::BracketPair => bracket_pair(ctx),
        TemperaShotKind::ArchWindow => arch_window(ctx),
        TemperaShotKind::GridCells => grid_cells(ctx),
        TemperaShotKind::Keyhole => keyhole(ctx),
        _ => {}
    }
}

fn frame_window(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let cx = width / 2.0;
    let cy = height / 2.0;
    let rx = width * 0.42;
    let ry = height * 0.44;
    let hatch = ctx.hatch_mesh(
        &diamond_polygon(cx as f32, cy as f32, (rx * 0.78) as f32, (ry * 0.78) as f32),
        hatch_spec(ctx.seed, 23, 1.4),
        ctx.palette.tone2,
        0.45,
    );
    ctx.add(hatch, BlockOptions { grow: true, span: Some(0.6), ..opts() });
    let diamonds = ctx.concentric_diamonds_mesh(cx, cy, rx, ry, 3, ctx.palette.ink, 0.9);
    ctx.add(diamonds, BlockOptions { delay: Some(0.08), enter_dy: Some(height * 0.06), span: Some(0.55), ..opts() });

    if !ctx.show_decor {
        return;
    }
    let crosses = ctx.cross_marks_mesh(
        &cross_row(ctx.seed, 29, width * 0.08, height * 0.14, 3, width * 0.045, 8.0, 0.0),
        ctx.palette.tone4,
        1.8,
        0.85,
    );
    ctx.add(crosses, BlockOptions { delay: Some(0.22), ..opts() });
    let squares = ctx.square_marks_mesh(
        &dot_row(ctx.seed, 37, width * 0.92, height * 0.62, 4, height * 0.06, 7.0, std::f64::consts::FRAC_PI_2),
        ctx.palette.tone4,
        0.8,
    );
    ctx.add(squares, BlockOptions { delay: Some(0.28), ..opts() });
}

/// Two offset rectangles: the type sits inside one and overlaps the edge of the other.
fn double_frame(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let offset = width * 0.05;
    let bx = rect(width * 0.16, height * 0.2, width * 0.68, height * 0.6);
    let shifted = rect(width * 0.16 + offset, height * 0.2 + offset * 0.6, width * 0.68, height * 0.6);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let fill = ctx.polygon_mesh(&shifted, ctx.palette.tone3, 0.8);
    ctx.add(fill, BlockOptions { delay: Some(0.06), span: Some(0.55), enter_dx: Some(offset * 3.0), ..opts() });
    let hatch = ctx.hatch_mesh(&shifted, hatch_spec(ctx.seed, 43, 1.0), ctx.palette.tone4, 0.4);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.55), grow: true, ..opts() });
    let outline = ctx.outline_mesh(&bx, ctx.palette.ink, 3.5, 0.9);
    ctx.add(outline, BlockOptions { delay: Some(0.14), span: Some(0.5), enter_dy: Some(-height * 0.08), ..opts() });
}

fn circle_window(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let radius = width.min(height) * 0.34;
    let circle = circle_polygon((width / 2.0) as f32, (height / 2.0) as f32, radius as f32, 28);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone3, 0.92);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let hatch = ctx.hatch_mesh(
        &rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0),
        hatch_spec(ctx.seed, 47, 1.0),
        ctx.palette.tone4,
        0.4,
    );
    ctx.add(hatch, BlockOptions { delay: Some(0.04), span: Some(0.6), grow: true, ..opts() });
    let disc = ctx.polygon_mesh(&circle, ctx.palette.paper, 0.95);
    ctx.add(disc, BlockOptions { delay: Some(0.08), span: Some(0.55), ..opts() });
    let outline = ctx.outline_mesh(&circle, ctx.palette.ink, 3.0, 0.9);
    ctx.add(outline, BlockOptions { delay: Some(0.14), span: Some(0.5), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let outer = circle_polygon((width / 2.0) as f32, (height / 2.0) as f32, (radius * 1.12) as f32, 28);
    let halo = ctx.outline_mesh(&outer, ctx.palette.ink, 1.2, 0.55);
    ctx.add(halo, BlockOptions { delay: Some(0.2), drift: true, ..opts() });
}

/// A stepped bracket down one side: reads as a margin rule rather than a closed box.
fn ladder_frame(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let left = width * 0.14;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let steps = 5;
    for index in 0..steps {
        let y = height * (0.18 + index as f64 * 0.14);
        let run = width * (0.06 + index as f64 * 0.03);
        let bracket = ctx.lines_mesh(
            &[line(left, y, left + run, y), line(left, y, left, y + height * 0.14)],
            ctx.palette.tone4,
            if index % 2 == 0 { 3.0 } else { 1.4 },
            0.85,
        );
        ctx.add(
            bracket,
            BlockOptions { delay: Some(index as f64 * 0.05), span: Some(0.5), enter_dx: Some(-width * 0.1), ..opts() },
        );
    }
    let rail = ctx.lines_mesh(&[line(width * 0.9, -bleed, width * 0.9, height + bleed)], ctx.palette.tone4, 1.4, 0.6);
    ctx.add(rail, BlockOptions { delay: Some(0.28), span: Some(0.5), enter_dy: Some(height * 0.2), ..opts() });
}

fn corner_brackets(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let inset = width.min(height) * 0.12;
    let arm = width.min(height) * 0.16;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone2, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let corners = [
        (inset, inset, 1.0, 1.0),
        (width - inset, inset, -1.0, 1.0),
        (inset, height - inset, 1.0, -1.0),
        (width - inset, height - inset, -1.0, -1.0),
    ];
    for (index, (x, y, sx, sy)) in corners.iter().enumerate() {
        let bracket = ctx.lines_mesh(
            &[line(*x, *y, x + sx * arm, *y), line(*x, *y, *x, y + sy * arm)],
            ctx.palette.ink,
            3.5,
            0.9,
        );
        ctx.add(
            bracket,
            BlockOptions {
                delay: Some(index as f64 * 0.05),
                span: Some(0.5),
                enter_dx: Some(sx * width * 0.06),
                enter_dy: Some(sy * height * 0.06),
                ..opts()
            },
        );
    }
    if !ctx.show_decor {
        return;
    }
    let dotted = hash01(ctx.seed, 2, 53) > 0.5;
    let mesh = if dotted {
        ctx.square_marks_mesh(
            &dot_row(ctx.seed, 59, width * 0.5, height * 0.16, 3, width * 0.03, 6.0, 0.0),
            ctx.palette.tone4,
            0.8,
        )
    } else {
        ctx.cross_marks_mesh(
            &cross_row(ctx.seed, 61, width * 0.44, height * 0.84, 3, width * 0.04, 7.0, 0.0),
            ctx.palette.tone4,
            1.8,
            0.8,
        )
    };
    ctx.add(mesh, BlockOptions { delay: Some(0.24), drift: true, ..opts() });
}

/// One inset rectangle, faintly filled: the quietest way to hold a phrase.
fn inset_box(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let bx = rect(width * 0.14, height * 0.2, width * 0.72, height * 0.6);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let fill = ctx.polygon_mesh(&bx, ctx.palette.tone3, 0.55);
    ctx.add(fill, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(height * 0.06), ..opts() });
    let outline = ctx.outline_mesh(&bx, ctx.palette.ink, 2.4, 0.85);
    ctx.add(outline, BlockOptions { delay: Some(0.1), span: Some(0.5), ..opts() });
}

/// Two facing brackets instead of a closed box; the phrase sits between the jaws.
fn bracket_pair(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let inset = width * 0.16;
    let arm = width * 0.09;
    let top = height * 0.26;
    let bottom = height * 0.74;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone2, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    for (index, side) in [1.0f64, -1.0].iter().enumerate() {
        let x = if *side == 1.0 { inset } else { width - inset };
        let bracket = ctx.lines_mesh(
            &[line(x, top, x + side * arm, top), line(x, top, x, bottom), line(x, bottom, x + side * arm, bottom)],
            ctx.palette.ink,
            4.0,
            0.9,
        );
        ctx.add(
            bracket,
            BlockOptions {
                delay: Some(index as f64 * 0.07),
                span: Some(0.5),
                enter_dx: Some(side * width * 0.08),
                ..opts()
            },
        );
    }
}

/// A rounded-top window: half disc riding a rectangle.
fn arch_window(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let radius = width * 0.24;
    let cx = width / 2.0;
    let shoulder = height * 0.42;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone3, 0.92);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let arch = circle_polygon(cx as f32, shoulder as f32, radius as f32, 48);
    let body = rect(cx - radius, shoulder, radius * 2.0, height * 0.4);
    let arch_fill = ctx.polygon_mesh(&arch, ctx.palette.paper, 0.95);
    ctx.add(arch_fill, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(-height * 0.08), ..opts() });
    let body_fill = ctx.polygon_mesh(&body, ctx.palette.paper, 0.95);
    ctx.add(body_fill, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(height * 0.08), ..opts() });
    let arch_line = ctx.outline_mesh(&arch, ctx.palette.ink, 2.4, 0.8);
    ctx.add(arch_line, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
    let body_line = ctx.outline_mesh(&body, ctx.palette.ink, 2.4, 0.8);
    ctx.add(body_line, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
}

/// A hairline 3x3 lattice; the lyric runs across the middle row.
fn grid_cells(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let left = width * 0.12;
    let top = height * 0.18;
    let cell_width = (width * 0.76) / 3.0;
    let cell_height = (height * 0.64) / 3.0;
    for row in 0..3 {
        for column in 0..3 {
            let cell = rect(left + cell_width * column as f64, top + cell_height * row as f64, cell_width, cell_height);
            let index = row * 3 + column;
            if row == 1 && column == 1 {
                let fill = ctx.polygon_mesh(&cell, ctx.palette.tone4, 0.75);
                ctx.add(fill, BlockOptions { delay: Some(index as f64 * 0.03), span: Some(0.5), ..opts() });
            }
            let outline = ctx.outline_mesh(&cell, ctx.palette.tone4, 1.2, 0.6);
            ctx.add(outline, BlockOptions { delay: Some(index as f64 * 0.03), span: Some(0.5), ..opts() });
        }
    }
}

/// Disc over a narrow shaft: the silhouette reads as a keyhole cut in the tone.
fn keyhole(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let radius = width.min(height) * 0.19;
    let cx = width / 2.0;
    let cy = height * 0.36;
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone4, 0.94);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let head = circle_polygon(cx as f32, cy as f32, radius as f32, 48);
    let shaft = rect(cx - radius * 0.55, cy, radius * 1.1, height * 0.46);
    let head_fill = ctx.polygon_mesh(&head, ctx.palette.paper, 0.96);
    ctx.add(head_fill, BlockOptions { delay: Some(0.05), span: Some(0.55), ..opts() });
    let shaft_fill = ctx.polygon_mesh(&shaft, ctx.palette.paper, 0.96);
    ctx.add(shaft_fill, BlockOptions { delay: Some(0.08), span: Some(0.55), enter_dy: Some(height * 0.1), ..opts() });
    let head_line = ctx.outline_mesh(&head, ctx.palette.ink, 2.0, 0.7);
    ctx.add(head_line, BlockOptions { delay: Some(0.14), span: Some(0.5), ..opts() });
}
