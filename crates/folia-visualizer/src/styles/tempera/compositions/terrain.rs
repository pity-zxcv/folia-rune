// Original tempera/compositions/temperaTerrainCompositions.ts + temperaMonolithKit.ts: the
// other half of the brutalist set — masses read as ground and structure rather than as
// objects: ridges, spans, piers, revetments. One dominant solid, thin survey marks,
// everything cropped by the frame; what changes is that the horizon these make is something
// the frame is inside of rather than looking at.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{hatch_spec, rect_polygon, rotate_polygon, scribble_path};
use crate::styles::tempera::types::TemperaShotKind;
use folia_core::Rgb;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> ((f32, f32), (f32, f32)) {
    ((x1 as f32, y1 as f32), (x2 as f32, y2 as f32))
}

// ---- temperaMonolithKit.ts: the mass/ground/survey vocabulary shared with monolith ----

pub struct MassOptions {
    pub alpha: f64,
    pub delay: f64,
    pub span: f64,
    pub enter_dx: f64,
    pub enter_dy: f64,
    /// Ink silhouette. Off for masses that meet another mass rather than the ground.
    pub edge: bool,
    pub edge_width: f32,
}

impl Default for MassOptions {
    fn default() -> Self {
        MassOptions { alpha: 0.95, delay: 0.04, span: 0.6, enter_dx: 0.0, enter_dy: 0.0, edge: true, edge_width: 2.4 }
    }
}

pub fn add_mass(ctx: &mut CompCtx, polygon: &[(f32, f32)], color: Rgb, options: MassOptions) {
    let mesh = ctx.polygon_mesh(polygon, color, options.alpha);
    ctx.add(
        mesh,
        BlockOptions {
            delay: Some(options.delay),
            span: Some(options.span),
            enter_dx: Some(options.enter_dx),
            enter_dy: Some(options.enter_dy),
            ..opts()
        },
    );
    if !options.edge {
        return;
    }
    let outline = ctx.outline_mesh(polygon, ctx.palette.ink, options.edge_width, 0.8);
    ctx.add(
        outline,
        BlockOptions {
            delay: Some(options.delay + 0.06),
            span: Some(0.5),
            enter_dx: Some(options.enter_dx * 0.6),
            enter_dy: Some(options.enter_dy * 0.6),
            ..opts()
        },
    );
}

/// The full-bleed ground the mass stands on.
pub fn add_ground(ctx: &mut CompCtx, color: Rgb) {
    let mesh = ctx.polygon_mesh(
        &rect(-ctx.bleed, -ctx.bleed, ctx.width + ctx.bleed * 2.0, ctx.height + ctx.bleed * 2.0),
        color,
        0.94,
    );
    ctx.add(mesh, BlockOptions { span: Some(0.5), ..opts() });
}

/// Ruled stripes over one face of a mass. The polygon has to be convex — the hatch clipper
/// cuts against edge half-planes — so callers pass a convex slice of the mass.
pub fn add_face_ruling(ctx: &mut CompCtx, face: &[(f32, f32)], salt: u32, color: Rgb, alpha: f64) {
    let mesh = ctx.hatch_mesh(face, hatch_spec(ctx.seed, salt, 0.7), color, alpha);
    ctx.add(mesh, BlockOptions { delay: Some(0.16), span: Some(0.65), grow: true, ..opts() });
}

/// Two or three hairlines ruled across the entire picture at shallow angles — the only thing
/// that ignores the mass, and that is what gives the mass its scale.
pub fn add_survey_lines(ctx: &mut CompCtx, count: u32, salt: u32) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let lines: Vec<((f32, f32), (f32, f32))> = (0..count.max(1))
        .map(|index| {
            let anchor = height * (0.16 + ((index as f64 * 0.31 + (ctx.seed % 7) as f64 * 0.04) % 0.7));
            let lean = height * if index % 2 == 0 { 0.22 } else { -0.16 };
            line(-bleed, anchor - lean, width + bleed, anchor + lean)
        })
        .collect();
    let mesh = ctx.lines_mesh(&lines, ctx.palette.paper, 1.0, 0.45);
    ctx.add(
        mesh,
        BlockOptions {
            delay: Some(0.2 + (salt % 3) as f64 * 0.02),
            span: Some(0.7),
            enter_dx: Some(width * 0.2),
            ..opts()
        },
    );
}

/// Survey marks in two opposite corners: registration for something far too big to register.
pub fn add_corner_ticks(ctx: &mut CompCtx) {
    let (width, height) = (ctx.width, ctx.height);
    let inset = width.min(height) * 0.06;
    let arm = width.min(height) * 0.05;
    for (index, (sx, sy)) in [(1.0f64, 1.0f64), (-1.0, -1.0)].iter().enumerate() {
        let x = if *sx > 0.0 { inset } else { width - inset };
        let y = if *sy > 0.0 { inset } else { height - inset };
        let mesh =
            ctx.lines_mesh(&[line(x, y, x + sx * arm, y), line(x, y, x, y + sy * arm)], ctx.palette.paper, 1.6, 0.6);
        ctx.add(mesh, BlockOptions { delay: Some(0.26 + index as f64 * 0.04), span: Some(0.5), ..opts() });
    }
}

/// A loose wire contour parked in a corner — a survey trace of a shape that is not there.
/// Drawn in local coordinates because drift scales/rotates about the mesh's own pivot.
pub fn add_wire_trace(ctx: &mut CompCtx, cx: f64, cy: f64, radius: f64) {
    let mut mesh = ctx.polyline_mesh(
        &scribble_path(ctx.decor.scribble_seed, 199, 0.0, 0.0, radius, 1),
        ctx.palette.paper,
        1.2,
        0.4,
    );
    // The group positions the local-coordinate trace in the corner; the original's zero
    // pivot inside the group is the group origin itself.
    for vertex in mesh.vertices.chunks_exact_mut(6) {
        vertex[0] += cx as f32;
        vertex[1] += cy as f32;
    }
    mesh.pivot = Some((cx, cy));
    ctx.add(mesh, BlockOptions { delay: Some(0.3), span: Some(0.6), drift: true, ..opts() });
}

/// Full-bleed tone with holes punched through — the cutout helper, shared with aperture.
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
        TemperaShotKind::RidgeLine => ridge_line(ctx),
        TemperaShotKind::Chasm => chasm(ctx),
        TemperaShotKind::Overhang => overhang(ctx),
        TemperaShotKind::StepWell => step_well(ctx),
        TemperaShotKind::PierRow => pier_row(ctx),
        TemperaShotKind::Revetment => revetment(ctx),
        TemperaShotKind::TowerCrop => tower_crop(ctx),
        TemperaShotKind::Lintel => lintel(ctx),
        TemperaShotKind::RubbleFan => rubble_fan(ctx),
        TemperaShotKind::Gnomon => gnomon(ctx),
        _ => {}
    }
}

fn ridge_line(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let lift = hash01(ctx.seed, 5, 251) * 0.06;
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    // The ridge is the composition; the type is set to straddle its highest run.
    let ridge = poly(&[
        (-bleed, height * (0.68 + lift)),
        (width * 0.34, height * (0.4 + lift)),
        (width * 0.62, height * (0.58 + lift)),
        (width + bleed, height * (0.34 + lift)),
        (width + bleed, height + bleed),
        (-bleed, height + bleed),
    ]);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &ridge, tone3, MassOptions { enter_dy: height * 0.08, ..MassOptions::default() });
    let face = poly(&[
        (width * 0.34, height * (0.42 + lift)),
        (width * 0.62, height * (0.6 + lift)),
        (width * 0.62, height + bleed),
        (width * 0.34, height + bleed),
    ]);
    let tone4 = ctx.palette.tone4;
    add_face_ruling(ctx, &face, 253, tone4, 0.45);
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
    add_wire_trace(ctx, width * 0.1, height * 0.86, width.min(height) * 0.08);
}

/// Two masses that do not meet. The gap between them is cut to the background, which makes
/// it the only bright thing in the frame.
fn chasm(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let gap = rect(width * 0.46, -bleed, width * 0.1, height + bleed * 2.0);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, &[gap], 0.94);
    let left = rect(-bleed, height * 0.3, width * 0.46 + bleed, height * 0.7 + bleed);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &left, tone3, MassOptions { enter_dx: -width * 0.1, edge_width: 2.0, ..MassOptions::default() });
    let right = rect(width * 0.56, height * 0.2, width * 0.44 + bleed, height * 0.8 + bleed);
    let tone4 = ctx.palette.tone4;
    add_mass(
        ctx,
        &right,
        tone4,
        MassOptions { delay: 0.08, enter_dx: width * 0.1, edge_width: 2.0, ..MassOptions::default() },
    );
    add_survey_lines(ctx, 2, 211);
}

/// A roof pressing down from above, with the wall it runs into and the shadow it throws.
fn overhang(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let roof = rect(-bleed, -bleed, width + bleed * 2.0, height * 0.34 + bleed);
    let tone4 = ctx.palette.tone4;
    add_mass(ctx, &roof, tone4, MassOptions { enter_dy: -height * 0.1, edge_width: 3.0, ..MassOptions::default() });
    let wall = rect(width * 0.72, height * 0.34, width * 0.28 + bleed, height * 0.66 + bleed);
    let tone3 = ctx.palette.tone3;
    add_mass(
        ctx,
        &wall,
        tone3,
        MassOptions { delay: 0.08, enter_dx: width * 0.1, edge: false, ..MassOptions::default() },
    );
    // The shadow is a wash, not a mass: it must not be able to carry type on its own.
    let shadow =
        ctx.polygon_mesh(&rect(-bleed, height * 0.34, width + bleed * 2.0, height * 0.14), ctx.palette.tone2, 0.5);
    ctx.add(shadow, BlockOptions { delay: Some(0.16), span: Some(0.6), ..opts() });
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// A stepwell: courses descending inward to a shaft cut through every one of them.
fn step_well(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let shaft = rect(width * 0.36, height * 0.6, width * 0.28, height * 0.4 + bleed);
    let tone2 = ctx.palette.tone2;
    add_cut_field(ctx, tone2, std::slice::from_ref(&shaft), 0.94);
    let courses = [(0.14f64, 0.3f64, 0.72f64, ctx.palette.tone3), (0.24, 0.44, 0.52, ctx.palette.tone4)];
    for (index, (x, y, w, tone)) in courses.iter().enumerate() {
        let course = rect(width * x, height * y, width * w, height * (1.0 - y) + bleed);
        let mesh = ctx.holes_mesh(&course, std::slice::from_ref(&shaft), *tone, 0.95);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(0.06 + index as f64 * 0.06),
                span: Some(0.6),
                enter_dy: Some(height * 0.06),
                ..opts()
            },
        );
    }
    add_hole_lip(ctx, &shaft, 3.0, 0.85, 0.18);
    add_survey_lines(ctx, 2, 211);
}

/// Piers standing in an opened band, with the deck they carry running across all of them.
fn pier_row(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let water = rect(-bleed, height * 0.46, width + bleed * 2.0, height * 0.54 + bleed);
    let tone1 = ctx.palette.tone1;
    add_cut_field(ctx, tone1, &[water], 0.94);
    for (index, x) in [0.04f64, 0.28, 0.52, 0.76].iter().enumerate() {
        let pier = rect(width * x, height * 0.46, width * 0.14, height * 0.54 + bleed);
        let tone4 = ctx.palette.tone4;
        add_mass(
            ctx,
            &pier,
            tone4,
            MassOptions {
                delay: 0.06 + index as f64 * 0.04,
                enter_dy: height * 0.1,
                edge: false,
                ..MassOptions::default()
            },
        );
    }
    // The deck has to be deeper than the type's box: it is the only solid thing over an
    // opened band, so anything hanging off it would be set against bare background.
    let deck = rect(-bleed, height * 0.32, width + bleed * 2.0, height * 0.16);
    let tone3 = ctx.palette.tone3;
    add_mass(
        ctx,
        &deck,
        tone3,
        MassOptions { delay: 0.02, enter_dx: -width * 0.12, edge_width: 2.0, ..MassOptions::default() },
    );
    add_survey_lines(ctx, 2, 211);
}

/// A revetment slope with its ribs, running out past both edges.
fn revetment(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let slope = poly(&[
        (-bleed, height * 0.72),
        (width * 0.62, height * 0.3),
        (width + bleed, height * 0.34),
        (width + bleed, height + bleed),
        (-bleed, height + bleed),
    ]);
    let tone3 = ctx.palette.tone3;
    add_mass(ctx, &slope, tone3, MassOptions { enter_dy: height * 0.1, ..MassOptions::default() });
    let ribs: Vec<((f32, f32), (f32, f32))> = (0..9)
        .map(|index| {
            let x = width * (0.04 + index as f64 * 0.11);
            let top = height * (0.72 - (x / (width * 0.62)) * 0.42);
            line(x, top.max(height * 0.3) + height * 0.03, x - width * 0.03, height + bleed)
        })
        .collect();
    let mesh = ctx.lines_mesh(&ribs, ctx.palette.tone4, 2.4, 0.5);
    ctx.add(mesh, BlockOptions { delay: Some(0.16), span: Some(0.65), ..opts() });
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// One corner of something far larger, and a great deal of nothing. The quietest way this
/// family can state its scale.
fn tower_crop(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let tower = rect(width * 0.58, height * 0.18, width * 0.42 + bleed, height * 0.82 + bleed);
    let tone4 = ctx.palette.tone4;
    add_mass(
        ctx,
        &tower,
        tone4,
        MassOptions { enter_dx: width * 0.08, enter_dy: height * 0.06, edge_width: 3.0, ..MassOptions::default() },
    );
    let face = rect(width * 0.62, height * 0.26, width * 0.12, height * 0.6);
    let paper = ctx.palette.paper;
    add_face_ruling(ctx, &face, 257, paper, 0.3);
    add_survey_lines(ctx, 2, 211);
    if !ctx.show_decor {
        return;
    }
    add_wire_trace(ctx, width * 0.2, height * 0.7, width.min(height) * 0.1);
    add_corner_ticks(ctx);
}

/// A lintel with both bearings off frame: the span is all there is.
fn lintel(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let span_mesh = rect(-bleed, height * 0.4, width + bleed * 2.0, height * 0.2);
    let tone3 = ctx.palette.tone3;
    add_mass(
        ctx,
        &span_mesh,
        tone3,
        MassOptions { enter_dx: -width * 0.16, edge_width: 3.0, ..MassOptions::default() },
    );
    for (index, x) in [0.18f64, 0.66].iter().enumerate() {
        let bearing = rect(width * x, height * 0.6, width * 0.16, height * 0.12);
        let tone4 = ctx.palette.tone4;
        add_mass(
            ctx,
            &bearing,
            tone4,
            MassOptions {
                delay: 0.12 + index as f64 * 0.04,
                enter_dy: height * 0.06,
                edge: false,
                ..MassOptions::default()
            },
        );
    }
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
}

/// Broken slabs fanned out from a point off frame — the same mass after it has failed.
fn rubble_fan(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let hub_x = -width * 0.12;
    let hub_y = height * 1.12;
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    for index in 0..5 {
        let angle = -1.24 + index as f64 * 0.19 + hash01(ctx.seed, index, 259) * 0.05;
        let reach = (width * width + height * height).sqrt() * (0.5 + index as f64 * 0.09);
        let slab = rect(hub_x + reach * 0.34, hub_y - height * 0.06, reach * 0.5, height * 0.12 + index as f64 * 8.0);
        let rotated = rotate_polygon(&slab, hub_x as f32, hub_y as f32, angle);
        let tone = if index % 2 == 0 { ctx.palette.tone3 } else { ctx.palette.tone4 };
        add_mass(
            ctx,
            &rotated,
            tone,
            MassOptions {
                delay: 0.04 + index as f64 * 0.05,
                enter_dx: -width * 0.06,
                enter_dy: height * 0.06,
                edge_width: 2.0,
                ..MassOptions::default()
            },
        );
    }
    add_survey_lines(ctx, 2, 211);
}

/// A gnomon and the shadow it casts: two masses, one of which is only a direction.
fn gnomon(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_ground(ctx, tone1);
    let shadow = poly(&[
        (width * 0.42, height * 0.86),
        (width + bleed, height * 0.6),
        (width + bleed, height * 0.78),
        (width * 0.46, height * 0.94),
    ]);
    let shadow_mesh = ctx.polygon_mesh(&shadow, ctx.palette.tone2, 0.6);
    ctx.add(shadow_mesh, BlockOptions { delay: Some(0.1), span: Some(0.65), enter_dx: Some(width * 0.1), ..opts() });
    let blade = poly(&[
        (width * 0.3, height + bleed),
        (width * 0.36, height * 0.16),
        (width * 0.42, height * 0.16),
        (width * 0.46, height + bleed),
    ]);
    let tone4 = ctx.palette.tone4;
    add_mass(
        ctx,
        &blade,
        tone4,
        MassOptions { delay: 0.04, enter_dy: height * 0.08, edge_width: 2.0, ..MassOptions::default() },
    );
    add_survey_lines(ctx, 3, 211);
    if !ctx.show_decor {
        return;
    }
    add_corner_ticks(ctx);
    add_wire_trace(ctx, width * 0.8, height * 0.82, width.min(height) * 0.08);
}
