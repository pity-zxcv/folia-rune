// Original tempera/compositions/temperaMonogatariCompositions.ts: the interstitial cards —
// bare fields that are the beat of silence between sung shots. The type does the work.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{cross_row, hatch_spec, rect_polygon};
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

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::MonogatariCard => card(ctx),
        TemperaShotKind::MonogatariRule => rule(ctx),
        TemperaShotKind::MonogatariEdge => edge(ctx),
        TemperaShotKind::MonogatariStack => stack(ctx),
        TemperaShotKind::MonogatariFlash => flash(ctx),
        _ => {}
    }
}

/// The full-bleed flat field every card starts from.
fn add_field(ctx: &mut CompCtx, tone: Rgb) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let mesh = ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), tone, 1.0);
    ctx.add(mesh, BlockOptions { span: Some(0.45), ..opts() });
}

/// The field alternates which end of the tone ladder it takes, so consecutive cards in a song
/// read as a cut rather than as a hold.
fn pick_field(ctx: &CompCtx) -> Rgb {
    if hash01(ctx.seed, 167, 173) > 0.5 { ctx.palette.tone4 } else { ctx.palette.tone1 }
}

/// Bare card: flat field, nothing else. The type carries it alone.
fn card(ctx: &mut CompCtx) {
    let field = pick_field(ctx);
    add_field(ctx, field);
    if !ctx.show_decor {
        return;
    }
    // A single hairline at the very bottom, the way a title card carries a footer rule.
    let rule = ctx.lines_mesh(
        &[line(ctx.width * 0.12, ctx.height * 0.9, ctx.width * 0.88, ctx.height * 0.9)],
        ctx.palette.paper,
        1.2,
        0.45,
    );
    ctx.add(rule, BlockOptions { delay: Some(0.22), span: Some(0.6), enter_dx: Some(ctx.width * 0.15), ..opts() });
}

/// Flat field with a heavy rule under the type, splitting the card in two.
fn rule(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let field = pick_field(ctx);
    add_field(ctx, field);
    let y = height * (0.62 + hash01(ctx.seed, 179, 181) * 0.08);
    let bar = ctx.polygon_mesh(&rect(-bleed, y, width + bleed * 2.0, height * 0.012), ctx.palette.paper, 0.85);
    ctx.add(bar, BlockOptions { delay: Some(0.12), span: Some(0.55), enter_dx: Some(-width * 0.3), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let guide = ctx.lines_mesh(
        &[line(-bleed, y + height * 0.05, width + bleed, y + height * 0.05)],
        ctx.palette.paper,
        1.0,
        0.35,
    );
    ctx.add(guide, BlockOptions { delay: Some(0.2), span: Some(0.6), enter_dx: Some(width * 0.2), ..opts() });
}

/// Flat field with a contrasting band down one edge, like a bound page.
fn edge(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let field = pick_field(ctx);
    add_field(ctx, field);
    let band = width * (0.1 + hash01(ctx.seed, 191, 193) * 0.05);
    let from_left = hash01(ctx.seed, 197, 199) > 0.5;
    let spine = rect(if from_left { -bleed } else { width - band }, -bleed, band + bleed, height + bleed * 2.0);
    let spine_tone = if field == ctx.palette.tone4 { ctx.palette.tone1 } else { ctx.palette.tone4 };
    let spine_mesh = ctx.polygon_mesh(&spine, spine_tone, 0.95);
    ctx.add(
        spine_mesh,
        BlockOptions {
            delay: Some(0.1),
            span: Some(0.55),
            enter_dx: Some(if from_left { -1.0 } else { 1.0 } * width * 0.2),
            ..opts()
        },
    );
    if !ctx.show_decor {
        return;
    }
    let hatch = ctx.hatch_mesh(&spine, hatch_spec(ctx.seed, 211, 1.0), ctx.palette.paper, 0.2);
    ctx.add(hatch, BlockOptions { delay: Some(0.18), span: Some(0.6), grow: true, ..opts() });
}

/// Flat field, narrow type column: the card reads as a stacked caption.
fn stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let field = pick_field(ctx);
    add_field(ctx, field);
    let column = width * 0.5;
    let rails = ctx.lines_mesh(
        &[
            line((width - column) / 2.0, -bleed, (width - column) / 2.0, height + bleed),
            line((width + column) / 2.0, -bleed, (width + column) / 2.0, height + bleed),
        ],
        ctx.palette.paper,
        1.1,
        0.4,
    );
    ctx.add(rails, BlockOptions { delay: Some(0.14), span: Some(0.6), enter_dy: Some(height * 0.12), ..opts() });
}

/// The loud one: field at the far end of the ladder, type at its largest, a row of marks.
fn flash(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    add_field(ctx, ctx.palette.tone4);
    if !ctx.show_decor {
        return;
    }
    let crosses = ctx.cross_marks_mesh(
        &cross_row(ctx.seed, 223, width * 0.1, height * 0.18, 4, width * 0.05, 10.0, 0.0),
        ctx.palette.paper,
        2.4,
        0.6,
    );
    ctx.add(crosses, BlockOptions { delay: Some(0.2), span: Some(0.5), enter_dx: Some(-width * 0.1), ..opts() });
}
