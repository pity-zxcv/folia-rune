// Original tempera/compositions/temperaApertureCompositions.ts: punched plates. Holes are cut
// clean through the tone field, so the background — not a patch drawn on top — is what shows
// in the opening. The layout regions all sit on solid tone, never over an opening.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{annular_sector_polygon, circle_polygon, hatch_spec, rect_polygon};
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

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

/// The full-bleed rectangle every composition starts from.
fn field_polygon(ctx: &CompCtx) -> Vec<(f32, f32)> {
    rect(-ctx.bleed, -ctx.bleed, ctx.width + ctx.bleed * 2.0, ctx.height + ctx.bleed * 2.0)
}

/// Full-bleed tone with `holes` punched through it. Hole outlines are separate blocks.
fn add_cut_field(ctx: &mut CompCtx, color: Rgb, holes: &[Vec<(f32, f32)>], alpha: f64, delay: f64) {
    let field = field_polygon(ctx);
    let mesh = ctx.holes_mesh(&field, holes, color, alpha);
    ctx.add(mesh, BlockOptions { delay: Some(delay), span: Some(0.5), ..opts() });
}

/// The ink lip around a hole — what keeps a cutout reading as a punched plate rather than as
/// a gap in the render, and it gives the inversion filter an edge next to the opening.
fn add_hole_lip(ctx: &mut CompCtx, hole: &[(f32, f32)], width: f32, alpha: f64, delay: f64) {
    let mesh = ctx.outline_mesh(hole, ctx.palette.ink, width, alpha);
    ctx.add(mesh, BlockOptions { delay: Some(delay), span: Some(0.5), ..opts() });
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::IrisHole => iris_hole(ctx),
        TemperaShotKind::SlotRail => slot_rail(ctx),
        TemperaShotKind::PunchRow => punch_row(ctx),
        TemperaShotKind::FilmGate => film_gate(ctx),
        TemperaShotKind::CrossVent => cross_vent(ctx),
        TemperaShotKind::LouvreSlats => louvre(ctx),
        TemperaShotKind::RingEye => ring_eye(ctx),
        TemperaShotKind::NotchStack => notch_stack(ctx),
        TemperaShotKind::WedgeGap => wedge_gap(ctx),
        TemperaShotKind::DotSieve => dot_sieve(ctx),
        _ => {}
    }
}

fn iris_hole(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let unit = width.min(height);
    let cx = width * 0.68;
    let cy = height * 0.42;
    let radius = unit * 0.3;
    let hole = circle_polygon(cx as f32, cy as f32, radius as f32, 56);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &[hole.clone()], 0.94, 0.0);
    add_hole_lip(ctx, &hole, 3.0, 0.9, 0.08);
    // A bar running in from the far edge: the opening reads as mounted rather than floating.
    let bar = ctx.polygon_mesh(
        &rect(-bleed, cy - unit * 0.035, cx - radius * 0.7 + bleed, unit * 0.07),
        ctx.palette.tone4,
        0.9,
    );
    ctx.add(bar, BlockOptions { delay: Some(0.14), span: Some(0.55), enter_dx: Some(-width * 0.12), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let rings = ctx.rings_mesh(&[(cx, cy, radius * 1.14)], ctx.palette.tone4, 1.4, 0.6);
    ctx.add(rings, BlockOptions { delay: Some(0.2), span: Some(0.5), drift: true, ..opts() });
}

/// A single letterbox slit across the plate. The mass above and below it is what the type
/// sits on, so the opening reads as a horizon rather than as a window.
fn slot_rail(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let top = height * 0.22;
    let slot = rect(-bleed, top, width + bleed * 2.0, height * 0.16);
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &[slot.clone()], 0.94, 0.0);
    add_hole_lip(ctx, &slot, 2.4, 0.8, 0.1);
    // The tab straddling the slit is the focal mass; it is also the only thing crossing it.
    let tab = ctx.polygon_mesh(
        &rect(width * 0.66, top - height * 0.06, width * 0.12, height * 0.28),
        ctx.palette.tone2,
        0.95,
    );
    ctx.add(tab, BlockOptions { delay: Some(0.16), span: Some(0.55), enter_dy: Some(-height * 0.1), ..opts() });
    let guide = ctx.lines_mesh(
        &[line(-bleed, top + height * 0.22, width + bleed, top + height * 0.22)],
        ctx.palette.tone2,
        1.4,
        0.55,
    );
    ctx.add(guide, BlockOptions { delay: Some(0.22), span: Some(0.5), enter_dx: Some(width * 0.14), ..opts() });
}

/// Sprocket holes down both edges of the plate: the frame between them is the picture.
fn punch_row(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let radius = unit * 0.028;
    let mut holes: Vec<Vec<(f32, f32)>> = Vec::new();
    for index in 0..9 {
        let x = width * (0.08 + index as f64 * 0.105);
        holes.push(circle_polygon(x as f32, (height * 0.14) as f32, radius as f32, 20));
        holes.push(circle_polygon(x as f32, (height * 0.86) as f32, radius as f32, 20));
    }
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &holes, 0.94, 0.0);
    for (index, y) in [0.22f64, 0.78].iter().enumerate() {
        let guide = ctx.lines_mesh(&[line(0.0, height * y, width, height * y)], ctx.palette.tone4, 1.6, 0.6);
        ctx.add(
            guide,
            BlockOptions {
                delay: Some(0.12 + index as f64 * 0.04),
                span: Some(0.5),
                enter_dx: Some(if index == 0 { 1.0 } else { -1.0 } * width * 0.12),
                ..opts()
            },
        );
    }
}

/// A film gate: the big rectangular opening is the frame being exposed, the small ones are
/// the transport holes pulling it past.
fn film_gate(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let gate = rect(width * 0.2, height * 0.1, width * 0.6, height * 0.52);
    let mut holes = vec![gate.clone()];
    for index in 0..4 {
        let y = height * (0.14 + index as f64 * 0.13);
        holes.push(rect(width * 0.08, y, width * 0.05, height * 0.06));
        holes.push(rect(width * 0.87, y, width * 0.05, height * 0.06));
    }
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &holes, 0.94, 0.0);
    add_hole_lip(ctx, &gate, 3.0, 0.9, 0.08);
    let hatch = ctx.hatch_mesh(
        &rect(width * 0.2, height * 0.68, width * 0.6, height * 0.1),
        hatch_spec(ctx.seed, 131, 1.2),
        ctx.palette.tone2,
        0.5,
    );
    ctx.add(hatch, BlockOptions { delay: Some(0.18), span: Some(0.6), grow: true, ..opts() });
}

/// A cross cut clean through, sitting high so the type keeps the lower mass to itself.
fn cross_vent(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let cx = width * 0.5;
    let cy = height * 0.38;
    let arm = width.min(height) * 0.3;
    let bar = width.min(height) * 0.1;
    let cross = poly(&[
        (cx - bar, cy - arm),
        (cx + bar, cy - arm),
        (cx + bar, cy - bar),
        (cx + arm, cy - bar),
        (cx + arm, cy + bar),
        (cx + bar, cy + bar),
        (cx + bar, cy + arm),
        (cx - bar, cy + arm),
        (cx - bar, cy + bar),
        (cx - arm, cy + bar),
        (cx - arm, cy - bar),
        (cx - bar, cy - bar),
    ]);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &[cross.clone()], 0.94, 0.0);
    add_hole_lip(ctx, &cross, 2.6, 0.85, 0.1);
    if !ctx.show_decor {
        return;
    }
    let rings = ctx.rings_mesh(&[(cx, cy, arm * 1.24)], ctx.palette.tone4, 1.2, 0.5);
    ctx.add(rings, BlockOptions { delay: Some(0.2), span: Some(0.5), ..opts() });
}

/// Louvre slats: parallel slits leaning off the horizontal, thinning as they descend.
fn louvre(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let mut holes: Vec<Vec<(f32, f32)>> = Vec::new();
    for index in 0..6 {
        let y = height * (0.08 + index as f64 * 0.1);
        let lean = height * 0.03;
        let thickness = height * (0.05 - index as f64 * 0.004);
        holes.push(poly(&[
            (-bleed, y),
            (width + bleed, y - lean),
            (width + bleed, y - lean + thickness),
            (-bleed, y + thickness),
        ]));
    }
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &holes, 0.94, 0.0);
    let tab = ctx.polygon_mesh(&rect(width * 0.1, height * 0.72, width * 0.08, height * 0.2), ctx.palette.tone2, 0.9);
    ctx.add(tab, BlockOptions { delay: Some(0.2), span: Some(0.55), enter_dy: Some(height * 0.1), ..opts() });
}

/// A rose window: the ring is punched as twelve segments, so the spokes between them and the
/// hub inside them are still the plate itself. The type rides that hub — it only works
/// because the hub was never cut.
fn ring_eye(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let cx = width * 0.5;
    let cy = height * 0.5;
    let inner = unit * 0.31;
    let outer = unit * 0.44;
    let segments = 12;
    let gap = 0.03;
    let holes: Vec<Vec<(f32, f32)>> = (0..segments)
        .map(|index| {
            let start = index as f64 / segments as f64 * std::f64::consts::TAU + gap;
            let end = (index + 1) as f64 / segments as f64 * std::f64::consts::TAU - gap;
            annular_sector_polygon(cx as f32, cy as f32, inner as f32, outer as f32, start, end, 8)
        })
        .collect();
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &holes, 0.94, 0.0);
    let rings = ctx.rings_mesh(&[(cx, cy, inner), (cx, cy, outer)], ctx.palette.ink, 2.4, 0.85);
    ctx.add(rings, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
}

/// Square openings stepping down one side, each a size smaller than the one above it.
fn notch_stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let mut holes: Vec<Vec<(f32, f32)>> = Vec::new();
    for index in 0..4 {
        let size = unit * (0.26 - index as f64 * 0.05);
        holes.push(rect(width * (0.6 + index as f64 * 0.06), height * (0.1 + index as f64 * 0.19), size, size));
    }
    let tone4 = ctx.palette.tone4;
    add_cut_field(ctx, tone4, &holes, 0.94, 0.0);
    for (index, hole) in holes.iter().enumerate() {
        add_hole_lip(ctx, hole, 2.0, 0.75, 0.1 + index as f64 * 0.04);
    }
}

/// A wedge driven in from the top edge. The plate keeps its whole lower half, which is where
/// the type goes.
fn wedge_gap(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let apex_x = width * (0.4 + hash01(ctx.seed, 3, 137) * 0.2);
    let wedge = poly(&[(width * 0.1, -bleed), (width * 0.92, -bleed), (apex_x, height * 0.56)]);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, &[wedge.clone()], 0.94, 0.0);
    add_hole_lip(ctx, &wedge, 3.0, 0.9, 0.08);
    let guide = ctx.lines_mesh(&[line(apex_x, height * 0.58, apex_x, height + bleed)], ctx.palette.tone4, 1.6, 0.6);
    ctx.add(guide, BlockOptions { delay: Some(0.18), span: Some(0.5), enter_dy: Some(height * 0.12), ..opts() });
}

/// A sieve: small holes thinning out across the plate, so the background bleeds through as a
/// gradient of light rather than as one opening.
fn dot_sieve(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let mut holes: Vec<Vec<(f32, f32)>> = Vec::new();
    for row in 0..6u32 {
        // Five columns, not nine: the falloff has to reach zero well before the layout region
        // starts, or the last stragglers punch straight through the type's half of the plate.
        for column in 0..5u32 {
            let density = 1.0 - column as f64 / 4.5;
            if hash01(ctx.seed, row * 9 + column, 139) > density {
                continue;
            }
            let x = width * (0.06 + column as f64 * 0.105) + if row % 2 == 0 { 0.0 } else { width * 0.05 };
            holes.push(circle_polygon(
                x as f32,
                (height * (0.1 + row as f64 * 0.16)) as f32,
                (unit * 0.045 * density + unit * 0.012) as f32,
                18,
            ));
        }
    }
    let tone2 = ctx.palette.tone2;
    add_cut_field(ctx, tone2, &holes, 0.92, 0.0);
}
