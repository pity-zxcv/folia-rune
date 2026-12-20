// Original tempera/compositions/temperaMonolithCompositions.ts: the brutalist set — one
// dominant solid, thin survey marks, everything cropped by the frame.
use crate::seed_hash::hash01;

use super::CompCtx;
use super::terrain::{
    MassOptions, add_corner_ticks, add_face_ruling, add_ground, add_mass, add_survey_lines, add_wire_trace,
};
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::rect_polygon;
use crate::styles::tempera::types::TemperaShotKind;
use folia_core::Rgb;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn mass() -> MassOptions {
    MassOptions::default()
}

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> ((f32, f32), (f32, f32)) {
    ((x1 as f32, y1 as f32), (x2 as f32, y2 as f32))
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
        TemperaShotKind::ApexMass => apex_mass(ctx),
        TemperaShotKind::Ziggurat => ziggurat(ctx),
        TemperaShotKind::SlabWall => slab_wall(ctx),
        TemperaShotKind::Cantilever => cantilever(ctx),
        TemperaShotKind::PylonPair => pylon_pair(ctx),
        TemperaShotKind::BunkerSlit => bunker_slit(ctx),
        TemperaShotKind::PlinthStack => plinth_stack(ctx),
        TemperaShotKind::ButtressRun => buttress_run(ctx),
        TemperaShotKind::VoidCore => void_core(ctx),
        TemperaShotKind::ShearBlock => shear_block(ctx),
        _ => {}
    }
}

fn apex_mass(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let apex_x = width * (0.46 + hash01(ctx.seed, 3, 227) * 0.12);
    let apex_y = height * 0.38;
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let mass_poly = poly(&[(-bleed, height + bleed), (apex_x, apex_y), (width + bleed, height + bleed)]);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &mass_poly, tone3, MassOptions { enter_dy: height * 0.1, ..mass() });
    // Ruled on one flank only. Both flanks would read as a texture rather than as a lit face.
    let face = poly(&[(apex_x, apex_y), (width + bleed, height + bleed), (apex_x + width * 0.24, height + bleed)]);
    let tone4 = ctx.palette.tone4;
    add_face_ruling(ctx, &face, 229, tone4, 0.5);
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
    add_wire_trace(ctx, width * 0.12, height * 0.84, width.min(height) * 0.09);
}

/// A stepped mountain of slabs. Each course is its own node so the stack builds upward.
fn ziggurat(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let tones = [ctx.palette.tone4, ctx.palette.tone3, ctx.palette.tone3, ctx.palette.tone2];
    for course in 0..4 {
        let half = width * (0.44 - course as f64 * 0.09);
        let top = height * (0.9 - course as f64 * 0.13) - height * 0.13;
        let slab = rect(width / 2.0 - half, top, half * 2.0, height * 0.13 + bleed);
        add_mass(
            ctx,
            &slab,
            tones[course],
            MassOptions { delay: 0.04 + course as f64 * 0.05, enter_dy: height * 0.08, edge_width: 2.0, ..mass() },
        );
    }
    add_survey_lines(ctx, 2, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// A wall filling most of the frame with one deep joint down its leading edge.
fn slab_wall(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let edge = width * 0.36;
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let wall = rect(edge, -bleed, width - edge + bleed, height + bleed * 2.0);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &wall, tone3, MassOptions { edge: false, ..mass() });
    let joint = ctx.lines_mesh(&[line(edge, -bleed, edge, height + bleed)], ctx.palette.ink, 3.5, 0.9);
    ctx.add(joint, BlockOptions { delay: Some(0.1), span: Some(0.55), enter_dx: Some(width * 0.06), ..opts() });
    let face = rect(width * 0.62, height * 0.1, width * 0.3, height * 0.8);
    let tone4 = ctx.palette.tone4;
    add_face_ruling(ctx, &face, 233, tone4, 0.5);
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_wire_trace(ctx, width * 0.16, height * 0.24, width.min(height) * 0.08);
}

/// A beam thrown out over nothing, with the one stub of support that makes it a cantilever.
fn cantilever(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let stub = rect(0.16 * width, height * 0.5, width * 0.1, height * 0.5 + bleed);
    let tone4 = ctx.palette.tone4;
    add_mass(ctx, &stub, tone4, MassOptions { delay: 0.02, enter_dy: height * 0.1, edge: false, ..mass() });
    let beam = rect(-bleed, height * 0.34, width * 0.78 + bleed, height * 0.16);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &beam, tone3, MassOptions { delay: 0.08, enter_dx: -width * 0.14, ..mass() });
    let face = rect(width * 0.3, height * 0.36, width * 0.44, height * 0.12);
    let paper = ctx.palette.paper;
    add_face_ruling(ctx, &face, 239, paper, 0.35);
    add_survey_lines(ctx, 2, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// Two pylons and the lintel they carry. The bay between them is cut clean out of the ground,
/// so the gap is sky rather than paper.
fn pylon_pair(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let bay = rect(width * 0.26, height * 0.3, width * 0.48, height * 0.7 + bleed);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, std::slice::from_ref(&bay), 0.94);
    add_hole_lip(ctx, &bay, 2.0, 0.6, 0.12);
    for (index, x) in [0.1f64, 0.74].iter().enumerate() {
        let pylon = rect(width * x, height * 0.28, width * 0.16, height * 0.72 + bleed);
        let tone4 = ctx.palette.tone4;
        add_mass(
            ctx,
            &pylon,
            tone4,
            MassOptions { delay: 0.04 + index as f64 * 0.05, enter_dy: height * 0.08, edge_width: 2.0, ..mass() },
        );
    }
    let lintel = rect(width * 0.04, height * 0.14, width * 0.92, height * 0.16);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &lintel, tone3, MassOptions { delay: 0.14, enter_dy: -height * 0.1, ..mass() });
    add_survey_lines(ctx, 2, 211);
}

/// A blockhouse with one observation slit. The slit is cut from the ground as well as the
/// mass: a hole in the mass alone would only show the paper behind it.
fn bunker_slit(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let slit = rect(-bleed, height * 0.62, width + bleed * 2.0, height * 0.06);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, &[slit], 0.94);
    // The mass arrives as two courses that stop either side of the slit — the halves entering
    // from opposite directions is what makes the opening read as prised apart.
    let upper =
        ctx.polygon_mesh(&rect(-bleed, height * 0.34, width + bleed * 2.0, height * 0.28), ctx.palette.tone4, 0.95);
    ctx.add(upper, BlockOptions { delay: Some(0.05), span: Some(0.6), enter_dy: Some(-height * 0.08), ..opts() });
    let lower = ctx.polygon_mesh(
        &rect(-bleed, height * 0.68, width + bleed * 2.0, height * 0.32 + bleed),
        ctx.palette.tone4,
        0.95,
    );
    ctx.add(lower, BlockOptions { delay: Some(0.08), span: Some(0.6), enter_dy: Some(height * 0.1), ..opts() });
    let seam = ctx.lines_mesh(&[line(-bleed, height * 0.34, width + bleed, height * 0.34)], ctx.palette.ink, 3.0, 0.85);
    ctx.add(seam, BlockOptions { delay: Some(0.14), span: Some(0.5), ..opts() });
    let face = rect(width * 0.08, height * 0.72, width * 0.36, height * 0.2);
    let paper = ctx.palette.paper;
    add_face_ruling(ctx, &face, 241, paper, 0.3);
    add_survey_lines(ctx, 2, 211);
}

/// Three courses of plinth, each one stepped in from the one below it.
fn plinth_stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let bottom = rect(width * 0.06, height * 0.72, width * 0.88, height * 0.28 + bleed);
    let tone4 = ctx.palette.tone4;
    add_mass(ctx, &bottom, tone4, MassOptions { edge_width: 2.0, ..mass() });
    let middle = rect(width * 0.16, height * 0.52, width * 0.68, height * 0.2);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &middle, tone3, MassOptions { delay: 0.08, edge_width: 2.0, ..mass() });
    let top = rect(width * 0.28, height * 0.34, width * 0.44, height * 0.18);
    let tone2 = ctx.palette.tone2;
    add_mass(ctx, &top, tone2, MassOptions { delay: 0.14, enter_dy: height * 0.06, ..mass() });
    let face = rect(width * 0.2, height * 0.76, width * 0.6, height * 0.16);
    let tone4b = ctx.palette.tone4;
    add_face_ruling(ctx, &face, 243, tone4b, 0.5);
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// A row of buttresses. The ground is opened in one band and the fins are set into it, so
/// the sky shows between them without every gap needing its own cut.
fn buttress_run(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let band = rect(-bleed, height * 0.42, width + bleed * 2.0, height * 0.58 + bleed);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, &[band], 0.94);
    for index in 0..5 {
        let left = width * (index as f64 * 0.2 + 0.01);
        let fin = poly(&[
            (left, height + bleed),
            (left + width * 0.09, height * 0.42),
            (left + width * 0.17, height + bleed),
        ]);
        let tone = if index % 2 == 0 { ctx.palette.tone4 } else { ctx.palette.tone3 };
        add_mass(
            ctx,
            &fin,
            tone,
            MassOptions { delay: 0.04 + index as f64 * 0.04, enter_dy: height * 0.12, edge_width: 2.0, ..mass() },
        );
    }
    let seam = ctx.lines_mesh(&[line(-bleed, height * 0.42, width + bleed, height * 0.42)], ctx.palette.ink, 2.4, 0.8);
    ctx.add(seam, BlockOptions { delay: Some(0.2), span: Some(0.5), enter_dx: Some(-width * 0.1), ..opts() });
    add_survey_lines(ctx, 2, 211);
}

/// A single mass with its middle removed. The opening is the largest in the mode, and the
/// band left above it is exactly what the type stands on.
fn void_core(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let core = rect(width * 0.22, height * 0.34, width * 0.56, height * 0.46);
    let tone3 = ctx.palette.tone3;
    add_cut_field(ctx, tone3, std::slice::from_ref(&core), 0.95);
    add_hole_lip(ctx, &core, 3.5, 0.9, 0.08);
    let face = rect(width * 0.04, height * 0.36, width * 0.14, height * 0.42);
    let tone4 = ctx.palette.tone4;
    add_face_ruling(ctx, &face, 247, tone4, 0.45);
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
    add_wire_trace(ctx, width * 0.86, height * 0.86, width.min(height) * 0.08);
}

/// One block sheared along a diagonal and the halves pushed past each other.
fn shear_block(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let left = width * 0.14;
    let right = width * 0.86;
    let top = height * 0.2;
    let bottom = height * 0.8;
    let cut_top = width * 0.56;
    let cut_bottom = width * 0.44;
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let first = poly(&[(left, top), (cut_top, top), (cut_bottom, bottom), (left, bottom)]);
    let tone3 = ctx.palette.tone3;
    add_mass(
        ctx,
        &first,
        tone3,
        MassOptions { enter_dx: -width * 0.08, enter_dy: -height * 0.03, edge_width: 2.0, ..mass() },
    );
    let second = poly(&[
        (cut_top + width * 0.03, top + height * 0.04),
        (right, top + height * 0.04),
        (right, bottom + height * 0.04),
        (cut_bottom + width * 0.03, bottom + height * 0.04),
    ]);
    let tone4 = ctx.palette.tone4;
    add_mass(
        ctx,
        &second,
        tone4,
        MassOptions { delay: 0.1, enter_dx: width * 0.08, enter_dy: height * 0.03, edge_width: 2.0, ..mass() },
    );
    add_survey_lines(ctx, 2, 211);
    if !ctx.show_decor {
        return;
    }
    let frame =
        ctx.outline_mesh(&rect(width * 0.1, height * 0.16, width * 0.8, height * 0.68), ctx.palette.paper, 1.2, 0.35);
    ctx.add(frame, BlockOptions { delay: Some(0.28), span: Some(0.55), ..opts() });
}
