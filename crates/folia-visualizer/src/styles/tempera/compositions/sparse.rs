// Original tempera/compositions/temperaSparseCompositions.ts: near-empty compositions for
// breathing paragraphs — hairlines, dot fields and hand-drawn strokes, with almost no tone
// mass so the type reads as a whisper.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{DecorMark, circle_polygon, dot_grid, rect_polygon, scribble_path, wavy_path};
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
        TemperaShotKind::QuietLine => quiet_line(ctx),
        TemperaShotKind::StarfieldDots => starfield_dots(ctx),
        TemperaShotKind::RippleLines => ripple_lines(ctx),
        TemperaShotKind::HairGrid => hair_grid(ctx),
        TemperaShotKind::MarginRule => margin_rule(ctx),
        TemperaShotKind::DotDrift => dot_drift(ctx),
        TemperaShotKind::ArcSweep => arc_sweep(ctx),
        TemperaShotKind::BlankPage => blank_page(ctx),
        _ => {}
    }
}

fn quiet_line(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let grid_width = width * 0.7;
    let grid_x = (width - grid_width) / 2.0;
    let line_color = ctx.palette.line;
    for (index, ratio) in [0.38f64, 0.5, 0.62].iter().enumerate() {
        let mesh = ctx.polygon_mesh(&rect(grid_x, height * ratio, grid_width, 1.0), line_color.0, line_color.1);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.08),
                span: Some(0.6),
                enter_dx: Some(if index % 2 == 0 { -1.0 } else { 1.0 } * width * 0.2),
                ..opts()
            },
        );
    }
    if !ctx.show_decor {
        return;
    }
    let radius = width.min(height) * 0.09;
    let scribble = ctx.polyline_mesh(
        &scribble_path(ctx.decor.scribble_seed, 47, width * 0.2, height * 0.26, radius, 2),
        ctx.palette.tone4,
        1.6,
        0.7,
    );
    ctx.add(scribble, BlockOptions { delay: Some(0.24), span: Some(0.6), ..opts() });
    // Grass tufts: short strokes fanned from one baseline point.
    let tuft_x = width * 0.82;
    let tuft_y = height * 0.74;
    let strokes: Vec<((f32, f32), (f32, f32))> = (0..6)
        .map(|index| {
            let lean = (hash01(ctx.decor.scribble_seed, index, 59) - 0.5) * 34.0;
            let x = tuft_x + index as f64 * 7.0;
            line(x, tuft_y, x + lean, tuft_y - 24.0 - index as f64 * 3.0)
        })
        .collect();
    let tufts = ctx.lines_mesh(&strokes, ctx.palette.tone4, 1.4, 0.7);
    ctx.add(tufts, BlockOptions { delay: Some(0.3), span: Some(0.55), ..opts() });
}

/// A dot lattice that thins out toward one edge; the type floats in the sparse half.
fn starfield_dots(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let spacing = ((width * height) / 900.0).sqrt().max(24.0);
    let marks = dot_grid(width + bleed, height + bleed, spacing, 2.6);
    let dense: Vec<DecorMark> = marks.iter().copied().filter(|mark| mark.y > height * 0.45).collect();
    let sparse: Vec<DecorMark> =
        marks.iter().copied().filter(|mark| mark.y <= height * 0.45 && (mark.x + mark.y) % 3.0 < 1.0).collect();
    let dense_mesh = ctx.square_marks_mesh(&dense, ctx.palette.tone4, 0.45);
    ctx.add(dense_mesh, BlockOptions { span: Some(0.6), enter_dy: Some(height * 0.2), ..opts() });
    let sparse_mesh = ctx.square_marks_mesh(&sparse, ctx.palette.tone4, 0.25);
    ctx.add(sparse_mesh, BlockOptions { delay: Some(0.08), span: Some(0.6), enter_dy: Some(-height * 0.15), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let guide =
        ctx.lines_mesh(&[line(-bleed, height * 0.45, width + bleed, height * 0.45)], ctx.palette.tone4, 1.2, 0.5);
    ctx.add(guide, BlockOptions { delay: Some(0.2), span: Some(0.5), enter_dx: Some(width * 0.2), ..opts() });
}

/// Concentric wobbling lines, the surface of the water seen from just below it.
fn ripple_lines(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let count = 7;
    for index in 0..count {
        let y = height * (0.16 + index as f64 * 0.11);
        let amplitude = height * (0.006 + index as f64 * 0.004);
        let mesh = ctx.polyline_mesh(
            &wavy_path(ctx.seed, 89 + index, -bleed, width + bleed, y, amplitude, 26),
            ctx.palette.tone4,
            if index % 3 == 0 { 2.0 } else { 1.1 },
            0.55,
        );
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.045),
                span: Some(0.6),
                enter_dx: Some(if index % 2 == 0 { -1.0 } else { 1.0 } * width * 0.15),
                ..opts()
            },
        );
    }
}

/// A full-bleed hairline lattice; the phrase floats on top of it.
fn hair_grid(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let columns = 6;
    let rows = 4;
    let vertical: Vec<((f32, f32), (f32, f32))> = (0..=columns)
        .map(|index| {
            line(width / columns as f64 * index as f64, -bleed, width / columns as f64 * index as f64, height + bleed)
        })
        .collect();
    let horizontal: Vec<((f32, f32), (f32, f32))> = (0..=rows)
        .map(|index| {
            line(-bleed, height / rows as f64 * index as f64, width + bleed, height / rows as f64 * index as f64)
        })
        .collect();
    let line_color = ctx.palette.line;
    let v_mesh = ctx.lines_mesh(&vertical, line_color.0, 1.0, 0.8 * line_color.1);
    ctx.add(v_mesh, BlockOptions { span: Some(0.6), enter_dy: Some(-height * 0.1), ..opts() });
    let h_mesh = ctx.lines_mesh(&horizontal, line_color.0, 1.0, 0.8 * line_color.1);
    ctx.add(h_mesh, BlockOptions { delay: Some(0.08), span: Some(0.6), enter_dx: Some(width * 0.1), ..opts() });
}

/// A single heavy rule down one margin with a few register marks beside it.
fn margin_rule(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_left = hash01(ctx.seed, 121, 127) > 0.5;
    let x = if from_left { width * 0.12 } else { width * 0.88 };
    let bar = ctx.polygon_mesh(&rect(x - 3.0, -bleed, 6.0, height + bleed * 2.0), ctx.palette.tone4, 0.9);
    ctx.add(bar, BlockOptions { span: Some(0.6), enter_dy: Some(height * 0.15), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let marks: Vec<DecorMark> = (0..3)
        .map(|index| DecorMark {
            x: x + if from_left { 22.0 } else { -22.0 },
            y: height * (0.32 + index as f64 * 0.18),
            size: 7.0,
            rotation: 0.0,
        })
        .collect();
    let mesh = ctx.square_marks_mesh(&marks, ctx.palette.tone4, 0.8);
    ctx.add(mesh, BlockOptions { delay: Some(0.22), drift: true, ..opts() });
}

/// Dot lattice thinning out along one diagonal.
fn dot_drift(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let spacing = ((width * height) / 1200.0).sqrt().max(22.0);
    let marks = dot_grid(width + bleed, height + bleed, spacing, 2.4);
    let span = width + height;
    let near: Vec<DecorMark> = marks.iter().copied().filter(|mark| mark.x + mark.y > span * 0.5).collect();
    let far: Vec<DecorMark> =
        marks.iter().copied().filter(|mark| mark.x + mark.y <= span * 0.5 && (mark.x + mark.y) % 2.0 < 1.0).collect();
    let near_mesh = ctx.square_marks_mesh(&near, ctx.palette.tone4, 0.5);
    ctx.add(near_mesh, BlockOptions { span: Some(0.6), enter_dx: Some(width * 0.12), ..opts() });
    let far_mesh = ctx.square_marks_mesh(&far, ctx.palette.tone4, 0.24);
    ctx.add(far_mesh, BlockOptions { delay: Some(0.08), span: Some(0.6), enter_dx: Some(-width * 0.12), ..opts() });
}

/// Concentric rings centred off frame, so only their arcs cross the picture.
fn arc_sweep(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let cx = width * if hash01(ctx.seed, 131, 137) > 0.5 { 1.15 } else { -0.15 };
    let cy = height * 1.05;
    let base = (width * width + height * height).sqrt() * 0.42;
    for index in 0..5 {
        let ring = circle_polygon(cx as f32, cy as f32, (base + index as f64 * base * 0.22) as f32, 72);
        let mesh = ctx.outline_mesh(&ring, ctx.palette.tone4, if index % 2 == 0 { 1.8 } else { 1.0 }, 0.55);
        ctx.add(
            mesh,
            BlockOptions { delay: Some(index as f64 * 0.05), span: Some(0.6), enter_dy: Some(height * 0.08), ..opts() },
        );
    }
}

/// Almost bare paper with one small register mark. The breath before a verse.
fn blank_page(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let line_color = ctx.palette.line;
    let rule = ctx.lines_mesh(
        &[line(width * 0.18, height * 0.7, width * 0.36, height * 0.7)],
        line_color.0,
        1.4,
        0.8 * line_color.1,
    );
    ctx.add(rule, BlockOptions { span: Some(0.6), enter_dx: Some(-width * 0.12), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let radius = width.min(height) * 0.06;
    let scribble = ctx.polyline_mesh(
        &scribble_path(ctx.decor.scribble_seed, 139, width * 0.82, height * 0.26, radius, 2),
        ctx.palette.tone4,
        1.4,
        0.6,
    );
    ctx.add(scribble, BlockOptions { delay: Some(0.28), span: Some(0.6), ..opts() });
}
