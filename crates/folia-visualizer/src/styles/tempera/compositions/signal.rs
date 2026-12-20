// Original tempera/compositions/temperaSignalCompositions.ts: instrument panels — hard
// geometric decoration (rules, ticks, brackets, repeated slats) arranged around one heavy
// mass that the type shares the frame with. The decoration is deliberately measured rather
// than expressive; it reads as a printed diagram. Several kinds punch their opening through
// the mass itself rather than through the field, so the hole travels with the shape.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{annular_sector_polygon, circle_polygon, hatch_spec, rect_polygon, rotate_polygon};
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

/// A rectangle centred on (cx, cy), `length` along `angle` and `width` across it.
fn axis_rect(cx: f64, cy: f64, length: f64, width: f64, angle: f64) -> Vec<(f32, f32)> {
    let r = rect(cx - length / 2.0, cy - width / 2.0, length, width);
    rotate_polygon(&r, cx as f32, cy as f32, angle)
}

/// How far a shape must run to leave the frame on both ends whatever the flow angle.
fn flow_span(ctx: &CompCtx) -> f64 {
    (ctx.width * ctx.width + ctx.height * ctx.height).sqrt() * 1.6
}

fn add_field(ctx: &mut CompCtx, color: Rgb, alpha: f64) {
    let mesh = ctx.polygon_mesh(
        &rect(-ctx.bleed, -ctx.bleed, ctx.width + ctx.bleed * 2.0, ctx.height + ctx.bleed * 2.0),
        color,
        alpha,
    );
    ctx.add(mesh, BlockOptions { span: Some(0.5), ..opts() });
}

fn add_cut_field(ctx: &mut CompCtx, color: Rgb, holes: &[Vec<(f32, f32)>], alpha: f64) {
    let field = rect(-ctx.bleed, -ctx.bleed, ctx.width + ctx.bleed * 2.0, ctx.height + ctx.bleed * 2.0);
    let mesh = ctx.holes_mesh(&field, holes, color, alpha);
    ctx.add(mesh, BlockOptions { span: Some(0.5), ..opts() });
}

fn add_hole_lip(ctx: &mut CompCtx, hole: &[(f32, f32)], width: f32, alpha: f64, delay: f64) {
    let mesh = ctx.outline_mesh(hole, ctx.palette.ink, width, alpha);
    ctx.add(mesh, BlockOptions { delay: Some(delay), span: Some(0.5), ..opts() });
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::SightMark => sight_mark(ctx),
        TemperaShotKind::DialScale => dial_scale(ctx),
        TemperaShotKind::ChevronRun => chevron_run(ctx),
        TemperaShotKind::TallyColumn => tally_column(ctx),
        TemperaShotKind::GridFocus => grid_focus(ctx),
        TemperaShotKind::AxisCaps => axis_caps(ctx),
        TemperaShotKind::StrobeSlats => strobe_slats(ctx),
        TemperaShotKind::OffsetPlate => offset_plate(ctx),
        TemperaShotKind::RadialComb => radial_comb(ctx),
        TemperaShotKind::BracketTarget => bracket_target(ctx),
        _ => {}
    }
}

/// Crosshair: full-bleed rules, a boxed centre and corner ticks. The solid block under the
/// crossing is what the lyric stands on.
fn sight_mark(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let cx = width * 0.5;
    let cy = height * 0.5;
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    let cross = ctx.lines_mesh(
        &[line(-bleed, cy, width + bleed, cy), line(cx, -bleed, cx, height + bleed)],
        ctx.palette.tone4,
        1.4,
        0.6,
    );
    ctx.add(cross, BlockOptions { delay: Some(0.04), span: Some(0.55), enter_dx: Some(width * 0.1), ..opts() });
    let block =
        ctx.polygon_mesh(&rect(width * 0.24, height * 0.36, width * 0.52, height * 0.28), ctx.palette.tone3, 0.94);
    ctx.add(block, BlockOptions { delay: Some(0.1), span: Some(0.55), enter_dy: Some(height * 0.06), ..opts() });
    let outline =
        ctx.outline_mesh(&rect(width * 0.2, height * 0.32, width * 0.6, height * 0.36), ctx.palette.ink, 2.4, 0.85);
    ctx.add(outline, BlockOptions { delay: Some(0.16), span: Some(0.5), ..opts() });
    if !ctx.show_decor {
        return;
    }
    // Corner ticks, one arm each, pointing in at the box.
    for (index, (fx, fy, sx, sy)) in
        [(0.2f64, 0.32f64, 1.0f64, 1.0f64), (0.8, 0.32, -1.0, 1.0), (0.2, 0.68, 1.0, -1.0), (0.8, 0.68, -1.0, -1.0)]
            .iter()
            .enumerate()
    {
        let x = width * fx;
        let y = height * fy;
        let tick = ctx.lines_mesh(
            &[line(x, y, x + sx * width * 0.04, y), line(x, y, x, y + sy * height * 0.05)],
            ctx.palette.ink,
            3.0,
            0.8,
        );
        ctx.add(tick, BlockOptions { delay: Some(0.2 + index as f64 * 0.03), span: Some(0.5), ..opts() });
    }
}

/// A dial: solid ring, tick marks around it, one heavy pointer. The hub is left solid for
/// type — a drawn annulus, not a disc with a hole cut in it.
fn dial_scale(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let cx = width * 0.5;
    let cy = height * 0.5;
    let tone2 = ctx.palette.tone2;
    add_field(ctx, tone2, 0.92);
    let annulus = annular_sector_polygon(
        cx as f32,
        cy as f32,
        (unit * 0.34) as f32,
        (unit * 0.44) as f32,
        0.0,
        std::f64::consts::TAU - 0.006,
        60,
    );
    let ring = ctx.polygon_mesh(&annulus, ctx.palette.tone4, 0.92);
    ctx.add(ring, BlockOptions { delay: Some(0.05), span: Some(0.6), ..opts() });
    let ticks: Vec<((f32, f32), (f32, f32))> = (0..24)
        .map(|index| {
            let angle = index as f64 / 24.0 * std::f64::consts::TAU;
            let inner = unit * if index % 6 == 0 { 0.46 } else { 0.475 };
            line(
                cx + angle.cos() * inner,
                cy + angle.sin() * inner,
                cx + angle.cos() * unit * 0.5,
                cy + angle.sin() * unit * 0.5,
            )
        })
        .collect();
    let tick_mesh = ctx.lines_mesh(&ticks, ctx.palette.ink, 1.6, 0.7);
    ctx.add(tick_mesh, BlockOptions { delay: Some(0.14), span: Some(0.55), ..opts() });
    let pointer = 0.4 + hash01(ctx.seed, 5, 149) * 0.5;
    let angle = pointer * std::f64::consts::TAU;
    let needle =
        axis_rect(cx + angle.cos() * unit * 0.2, cy + angle.sin() * unit * 0.2, unit * 0.4, unit * 0.035, angle);
    let needle_mesh = ctx.polygon_mesh(&needle, ctx.palette.ink, 0.9);
    ctx.add(needle_mesh, BlockOptions { delay: Some(0.2), span: Some(0.5), ..opts() });
}

/// Chevrons repeating down the frame with one inverted: the repeat is what makes a hand-off
/// invisible, the odd one out is what the eye lands on.
fn chevron_run(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let focus = 2;
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    for index in 0..5 {
        let y = height * (0.02 + index as f64 * 0.24);
        let rise = height * 0.12;
        let thickness = height * 0.07;
        let chevron = poly(&[
            (-bleed, y),
            (width * 0.5, y - rise),
            (width + bleed, y),
            (width + bleed, y + thickness),
            (width * 0.5, y - rise + thickness),
            (-bleed, y + thickness),
        ]);
        let tone = if index == focus { ctx.palette.tone4 } else { ctx.palette.tone3 };
        let alpha = if index == focus { 0.95 } else { 0.7 };
        let mesh = ctx.polygon_mesh(&chevron, tone, alpha);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.04),
                span: Some(0.55),
                enter_dy: Some(-height * 0.12),
                ..opts()
            },
        );
    }
}

/// A tally column hugging one edge, with the long mark as the focal element.
fn tally_column(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let x = width * 0.82;
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    let marks: Vec<((f32, f32), (f32, f32))> = (0..11)
        .map(|index| {
            let long = index % 4 == 0;
            line(
                x,
                height * (0.1 + index as f64 * 0.075),
                x + width * if long { 0.12 } else { 0.06 },
                height * (0.1 + index as f64 * 0.075),
            )
        })
        .collect();
    let tally = ctx.lines_mesh(&marks, ctx.palette.tone4, 2.4, 0.75);
    ctx.add(tally, BlockOptions { delay: Some(0.06), span: Some(0.6), enter_dx: Some(width * 0.1), ..opts() });
    let block =
        ctx.polygon_mesh(&rect(x - width * 0.02, height * 0.4, width * 0.16, height * 0.12), ctx.palette.tone4, 0.95);
    ctx.add(block, BlockOptions { delay: Some(0.16), span: Some(0.55), enter_dx: Some(width * 0.14), ..opts() });
    let rail = ctx.lines_mesh(&[line(x, height * 0.06, x, height * 0.92)], ctx.palette.ink, 1.6, 0.6);
    ctx.add(rail, BlockOptions { delay: Some(0.2), span: Some(0.5), ..opts() });
}

/// A hairline grid where one cell is filled and two are punched clean through.
fn grid_focus(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let left = width * 0.08;
    let top = height * 0.12;
    let cell_width = (width * 0.84) / 4.0;
    let cell_height = (height * 0.76) / 3.0;
    let cell =
        |column: f64, row: f64| rect(left + cell_width * column, top + cell_height * row, cell_width, cell_height);
    let holes = [cell(0.0, 0.0), cell(3.0, 2.0)];
    let tone2 = ctx.palette.tone2;
    add_cut_field(ctx, tone2, &holes, 0.94);
    add_hole_lip(ctx, &cell(0.0, 0.0), 2.0, 0.7, 0.1);
    add_hole_lip(ctx, &cell(3.0, 2.0), 2.0, 0.7, 0.14);
    let filled = ctx.polygon_mesh(&cell(3.0, 0.0), ctx.palette.tone4, 0.95);
    ctx.add(filled, BlockOptions { delay: Some(0.08), span: Some(0.55), enter_dx: Some(width * 0.08), ..opts() });
    let mut lines = Vec::new();
    for column in 0..=4 {
        lines.push(line(
            left + cell_width * column as f64,
            top,
            left + cell_width * column as f64,
            top + cell_height * 3.0,
        ));
    }
    for row in 0..=3 {
        lines.push(line(left, top + cell_height * row as f64, left + cell_width * 4.0, top + cell_height * row as f64));
    }
    let grid = ctx.lines_mesh(&lines, ctx.palette.tone4, 1.2, 0.6);
    ctx.add(grid, BlockOptions { delay: Some(0.16), span: Some(0.55), ..opts() });
}

/// One heavy axis running the length of the frame with a port bored through it and a cap
/// block at each end. The hole travels with the bar, not with the field behind it.
fn axis_caps(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let cx = width * 0.5;
    let cy = height * 0.42;
    let bar = axis_rect(cx, cy, flow_span(ctx), unit * 0.22, ctx.flow_angle);
    // The port is cut from the field as well as from the bar — a hole is only a window if
    // nothing is left behind it.
    let port = circle_polygon(cx as f32, cy as f32, (unit * 0.08) as f32, 32);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, std::slice::from_ref(&port), 0.92);
    let bar_mesh = ctx.holes_mesh(&bar, std::slice::from_ref(&port), ctx.palette.tone4, 0.94);
    ctx.add(bar_mesh, BlockOptions { delay: Some(0.05), span: Some(0.6), ..opts() });
    let ring = ctx.rings_mesh(&[(cx, cy, unit * 0.08)], ctx.palette.ink, 2.4, 0.85);
    ctx.add(ring, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
    for (index, side) in [1.0f64, -1.0].iter().enumerate() {
        let distance = unit * 0.46;
        let cap_x = cx + ctx.flow_angle.cos() * distance * side;
        let cap_y = cy + ctx.flow_angle.sin() * distance * side;
        let cap =
            ctx.polygon_mesh(&axis_rect(cap_x, cap_y, unit * 0.1, unit * 0.34, ctx.flow_angle), ctx.palette.ink, 0.85);
        ctx.add(cap, BlockOptions { delay: Some(0.16 + index as f64 * 0.04), span: Some(0.5), ..opts() });
    }
}

/// Slats of alternating width. The widest one is where the type goes, so it is drawn in the
/// pale tone while the rest close in around it.
fn strobe_slats(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    let widths = [0.06f64, 0.03, 0.09, 0.04, 0.34, 0.04, 0.08, 0.03, 0.06];
    let mut cursor = width * 0.03;
    for (index, fraction) in widths.iter().enumerate() {
        let slat = rect(cursor, -bleed, width * fraction, height + bleed * 2.0);
        let wide = *fraction > 0.2;
        let tone = if wide { ctx.palette.tone2 } else { ctx.palette.tone4 };
        let alpha = if wide { 0.9 } else { 0.85 };
        let mesh = ctx.polygon_mesh(&slat, tone, alpha);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.03),
                span: Some(0.55),
                enter_dy: Some(if index % 2 == 0 { 1.0 } else { -1.0 } * height * 0.14),
                ..opts()
            },
        );
        cursor += width * (fraction + 0.02);
    }
}

/// Three plates of the same size stacked out of register, in the classic misprint stagger.
/// The top plate carries a register hole punched right through the stack.
fn offset_plate(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let step = unit * 0.06;
    // One register hole drilled straight through the whole misregistered stack.
    let hole_x = width * 0.72;
    let hole_y = height * 0.36;
    let hole = circle_polygon(hole_x as f32, hole_y as f32, (unit * 0.05) as f32, 28);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, std::slice::from_ref(&hole), 0.9);
    for (index, tone) in [ctx.palette.tone2, ctx.palette.tone3, ctx.palette.tone4].iter().enumerate() {
        let plate =
            rect(width * 0.2 + step * index as f64, height * 0.2 + step * index as f64, width * 0.5, height * 0.5);
        let mesh = ctx.holes_mesh(&plate, std::slice::from_ref(&hole), *tone, if index == 2 { 0.95 } else { 0.8 });
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.06),
                span: Some(0.55),
                enter_dx: Some(-step * 2.0),
                enter_dy: Some(-step),
                ..opts()
            },
        );
    }
    let ring = ctx.rings_mesh(&[(hole_x, hole_y, unit * 0.05)], ctx.palette.ink, 2.0, 0.8);
    ctx.add(ring, BlockOptions { delay: Some(0.22), span: Some(0.5), ..opts() });
}

/// A comb of rays from a hub parked off frame, with one solid sector as the mass.
fn radial_comb(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let hub_x = width * 1.06;
    let hub_y = height * 1.1;
    let reach = (width * width + height * height).sqrt() * 1.3;
    let tone2 = ctx.palette.tone2;
    add_field(ctx, tone2, 0.92);
    let rays: Vec<((f32, f32), (f32, f32))> = (0..11)
        .map(|index| {
            let angle = std::f64::consts::PI + 0.16 + index as f64 * 0.062;
            line(hub_x, hub_y, hub_x + angle.cos() * reach, hub_y + angle.sin() * reach)
        })
        .collect();
    let comb = ctx.lines_mesh(&rays, ctx.palette.tone4, 2.6, 0.8);
    ctx.add(comb, BlockOptions { delay: Some(0.06), span: Some(0.6), ..opts() });
    let start = std::f64::consts::PI + 0.44;
    let end = std::f64::consts::PI + 0.56;
    let sector = poly(&[
        (hub_x, hub_y),
        (hub_x + start.cos() * reach, hub_y + start.sin() * reach),
        (hub_x + end.cos() * reach, hub_y + end.sin() * reach),
    ]);
    let mass = ctx.polygon_mesh(&sector, ctx.palette.tone4, 0.95);
    ctx.add(mass, BlockOptions { delay: Some(0.14), span: Some(0.6), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let hatch = ctx.hatch_mesh(
        &rect(width * 0.06, height * 0.08, width * 0.2, height * 0.14),
        hatch_spec(ctx.seed, 151, 1.0),
        ctx.palette.tone4,
        0.4,
    );
    ctx.add(hatch, BlockOptions { delay: Some(0.24), span: Some(0.6), grow: true, ..opts() });
}

/// A viewfinder: brackets around an opening low in the frame, type on the plate above it.
fn bracket_target(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let bx = rect(width * 0.28, height * 0.54, width * 0.44, height * 0.34);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, std::slice::from_ref(&bx), 0.94);
    add_hole_lip(ctx, &bx, 2.4, 0.85, 0.08);
    let arm = width.min(height) * 0.08;
    for (index, (fx, fy, sx, sy)) in
        [(0.28f64, 0.54f64, 1.0f64, 1.0f64), (0.72, 0.54, -1.0, 1.0), (0.28, 0.88, 1.0, -1.0), (0.72, 0.88, -1.0, -1.0)]
            .iter()
            .enumerate()
    {
        let x = width * fx + sx * width * 0.03;
        let y = height * fy + sy * height * 0.04;
        let bracket =
            ctx.lines_mesh(&[line(x, y, x + sx * arm, y), line(x, y, x, y + sy * arm)], ctx.palette.ink, 3.5, 0.9);
        ctx.add(
            bracket,
            BlockOptions {
                delay: Some(0.12 + index as f64 * 0.04),
                span: Some(0.5),
                enter_dx: Some(sx * width * 0.05),
                ..opts()
            },
        );
    }
    let guide =
        ctx.lines_mesh(&[line(width * 0.1, height * 0.44, width * 0.9, height * 0.44)], ctx.palette.tone4, 1.6, 0.6);
    ctx.add(guide, BlockOptions { delay: Some(0.24), span: Some(0.5), enter_dx: Some(-width * 0.1), ..opts() });
}
