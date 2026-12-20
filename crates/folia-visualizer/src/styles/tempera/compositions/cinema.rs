// Original tempera/compositions/temperaCinemaCompositions.ts: aspect-ratio mattes — the frame
// becomes a cinema window, and the difference filter has a hard edge to cut the type against.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{hatch_spec, rect_polygon};
use crate::styles::tempera::types::TemperaShotKind;
use folia_core::Rgb;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> ((f32, f32), (f32, f32)) {
    ((x1 as f32, y1 as f32), (x2 as f32, y2 as f32))
}

#[derive(Clone, Copy)]
struct Window {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Fits a window of the given aspect inside the frame. Real pixel dimensions are used rather
/// than viewport fractions, because a "square" window has to look square on any display.
fn fit_window(width: f64, height: f64, aspect: f64, fill: f64) -> Window {
    let max_width = width * fill;
    let max_height = height * fill;
    let window_width = max_width.min(max_height * aspect);
    let window_height = window_width / aspect;
    Window {
        x: (width - window_width) / 2.0,
        y: (height - window_height) / 2.0,
        width: window_width,
        height: window_height,
    }
}

/// Draws the matte as four bars rather than a filled shape with a hole: the bars stay convex,
/// which the hatch clipper needs, and they can each carry their own entrance.
fn add_matte(ctx: &mut CompCtx, hole: Window, tone: Rgb) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let bars = [
        (rect(-bleed, -bleed, width + bleed * 2.0, hole.y + bleed), 0.0, -height * 0.2),
        (
            rect(-bleed, hole.y + hole.height, width + bleed * 2.0, height - hole.y - hole.height + bleed),
            0.0,
            height * 0.2,
        ),
        (rect(-bleed, hole.y, hole.x + bleed, hole.height), -width * 0.2, 0.0),
        (rect(hole.x + hole.width, hole.y, width - hole.x - hole.width + bleed, hole.height), width * 0.2, 0.0),
    ];
    for (index, (polygon, enter_dx, enter_dy)) in bars.iter().enumerate() {
        let mesh = ctx.polygon_mesh(polygon, tone, 0.96);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.04),
                span: Some(0.5),
                enter_dx: Some(*enter_dx),
                enter_dy: Some(*enter_dy),
                ..opts()
            },
        );
    }
    // The inner edge is the whole point of a matte, so it gets a line of its own.
    let outline = ctx.outline_mesh(&rect(hole.x, hole.y, hole.width, hole.height), ctx.palette.ink, 1.6, 0.5);
    ctx.add(outline, BlockOptions { delay: Some(0.2), span: Some(0.5), ..opts() });
}

/// Faint tone inside the window so the hole is not simply bare ground.
fn add_window_wash(ctx: &mut CompCtx, hole: Window, alpha: f64) {
    let polygon = rect(hole.x, hole.y, hole.width, hole.height);
    let wash = ctx.polygon_mesh(&polygon, ctx.palette.tone1, alpha);
    ctx.add(wash, BlockOptions { span: Some(0.55), ..opts() });
    let hatch = ctx.hatch_mesh(&polygon, hatch_spec(ctx.seed, 149, 1.5), ctx.palette.tone4, 0.2);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.6), grow: true, ..opts() });
}

fn matte(ctx: &mut CompCtx, aspect: f64, fill: f64) {
    let hole = fit_window(ctx.width, ctx.height, aspect, fill);
    add_window_wash(ctx, hole, 0.35);
    let tone4 = ctx.palette.tone4;
    add_matte(ctx, hole, tone4);
    if !ctx.show_decor {
        return;
    }
    // Registration ticks on the matte, aligned to the window edges.
    let ticks = ctx.lines_mesh(
        &[
            line(hole.x, hole.y - ctx.height * 0.05, hole.x, hole.y - ctx.height * 0.02),
            line(
                hole.x + hole.width,
                hole.y + hole.height + ctx.height * 0.02,
                hole.x + hole.width,
                hole.y + hole.height + ctx.height * 0.05,
            ),
        ],
        ctx.palette.paper,
        2.0,
        0.6,
    );
    ctx.add(ticks, BlockOptions { delay: Some(0.26), span: Some(0.5), ..opts() });
}

/// Two windows side by side; the lyric takes the wider left one.
fn cinema_twin(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let inset = height * 0.16;
    let gutter = width * 0.04;
    let left = Window { x: width * 0.08, y: inset, width: width * 0.5, height: height - inset * 2.0 };
    let right = Window {
        x: left.x + left.width + gutter,
        y: inset + height * 0.1,
        width: width * 0.28,
        height: height - inset * 2.0 - height * 0.2,
    };
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone4, 0.96);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    for (index, hole) in [left, right].iter().enumerate() {
        let polygon = rect(hole.x, hole.y, hole.width, hole.height);
        let wash = ctx.polygon_mesh(&polygon, ctx.palette.tone1, if index == 0 { 0.4 } else { 0.85 });
        ctx.add(
            wash,
            BlockOptions {
                delay: Some(index as f64 * 0.08),
                span: Some(0.55),
                enter_dx: Some(if index == 0 { -1.0 } else { 1.0 } * width * 0.14),
                ..opts()
            },
        );
        let outline = ctx.outline_mesh(&polygon, ctx.palette.ink, 1.6, 0.5);
        ctx.add(outline, BlockOptions { delay: Some(0.16 + index as f64 * 0.05), span: Some(0.5), ..opts() });
    }
    if !ctx.show_decor {
        return;
    }
    let hatch = ctx.hatch_mesh(
        &rect(right.x, right.y, right.width, right.height),
        hatch_spec(ctx.seed, 151, 1.0),
        ctx.palette.tone4,
        0.35,
    );
    ctx.add(hatch, BlockOptions { delay: Some(0.24), span: Some(0.6), grow: true, ..opts() });
}

/// A slightly off-square window drifts by seed, so the same aspect never lands identically.
fn jittered_fill(ctx: &CompCtx, base: f64) -> f64 {
    base + (hash01(ctx.seed, 157, 163) - 0.5) * 0.06
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::CinemaScope => {
            let fill = jittered_fill(ctx, 0.88);
            matte(ctx, 2.39, fill);
        }
        TemperaShotKind::CinemaWide => {
            let fill = jittered_fill(ctx, 0.84);
            matte(ctx, 1.85, fill);
        }
        TemperaShotKind::CinemaAcademy => {
            let fill = jittered_fill(ctx, 0.78);
            matte(ctx, 1.33, fill);
        }
        TemperaShotKind::CinemaSquare => {
            let fill = jittered_fill(ctx, 0.72);
            matte(ctx, 1.0, fill);
        }
        TemperaShotKind::CinemaPortrait => {
            let fill = jittered_fill(ctx, 0.72);
            matte(ctx, 0.75, fill);
        }
        TemperaShotKind::CinemaTall => {
            let fill = jittered_fill(ctx, 0.72);
            matte(ctx, 0.5625, fill);
        }
        TemperaShotKind::CinemaTwin => cinema_twin(ctx),
        _ => {}
    }
}
