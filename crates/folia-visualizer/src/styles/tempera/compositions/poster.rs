// Original tempera/compositions/temperaPosterCompositions.ts: big tilted masses — the loud
// compositions: one dominant solid shape the type has to fight, which is exactly what makes
// the inversion filter visible. Rotated groups bake their transform into the mesh at build
// time; the meshes never change after that.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::hatch::{circle_polygon, diamond_polygon, hatch_spec, rect_polygon, wavy_path};
use crate::styles::tempera::tgart::Mesh;
use crate::styles::tempera::types::TemperaShotKind;

fn rect(x: f64, y: f64, width: f64, height: f64) -> Vec<(f32, f32)> {
    rect_polygon(x as f32, y as f32, width as f32, height as f32)
}

fn opts() -> BlockOptions {
    BlockOptions::default()
}

fn poly(points: &[(f64, f64)]) -> Vec<(f32, f32)> {
    points.iter().map(|&(x, y)| (x as f32, y as f32)).collect()
}

/// The port of createGroup(rotation, x, y): rotate every vertex of the mesh about (x, y),
/// baking the group's static transform into the geometry itself.
fn bake_rotation(mesh: &mut Mesh, rotation: f64, cx: f64, cy: f64) {
    let (sin, cos) = (rotation.sin() as f32, rotation.cos() as f32);
    let (cx, cy) = (cx as f32, cy as f32);
    for vertex in mesh.vertices.chunks_exact_mut(6) {
        let dx = vertex[0] - cx;
        let dy = vertex[1] - cy;
        vertex[0] = cx + dx * cos - dy * sin;
        vertex[1] = cy + dx * sin + dy * cos;
    }
}

/// Adds a mesh inside a rotated group. Pixi group semantics are world = pos + R·local, so
/// the bake rotates about the local origin first and then translates into place.
fn add_in_group(ctx: &mut CompCtx, mut mesh: Mesh, rotation: f64, x: f64, y: f64, options: BlockOptions) {
    // The effective local pivot — the hatch/disc hint, or the group origin when the original
    // leaves the node unpivoted.
    let local = mesh.pivot.unwrap_or((0.0, 0.0));
    bake_rotation(&mut mesh, rotation, 0.0, 0.0);
    translate_mesh(&mut mesh, x, y);
    let (sin, cos) = rotation.sin_cos();
    mesh.pivot = Some((x + local.0 * cos - local.1 * sin, y + local.0 * sin + local.1 * cos));
    ctx.add(mesh, options);
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::PosterPanel => poster_panel(ctx),
        TemperaShotKind::DiamondStack => diamond_stack(ctx),
        TemperaShotKind::SlashPoster => slash_poster(ctx),
        TemperaShotKind::ArrowWedge => arrow_wedge(ctx),
        TemperaShotKind::EdgeBleed => edge_bleed(ctx),
        TemperaShotKind::TriangleMass => triangle_mass(ctx),
        TemperaShotKind::RibbonCross => ribbon_cross(ctx),
        TemperaShotKind::HalfDisc => half_disc(ctx),
        TemperaShotKind::StackedSlabs => stacked_slabs(ctx),
        TemperaShotKind::WedgePair => wedge_pair(ctx),
        _ => {}
    }
}

fn poster_panel(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let rotation = -0.06;
    let (gx, gy) = (width / 2.0, height / 2.0);
    let solid = diamond_polygon((-width * 0.12) as f32, 0.0, (width * 0.42) as f32, (height * 0.66) as f32);
    let hatched =
        diamond_polygon((width * 0.2) as f32, (-height * 0.06) as f32, (width * 0.3) as f32, (height * 0.48) as f32);
    let solid_mesh = ctx.polygon_mesh(&solid, ctx.palette.ink, 0.92);
    add_in_group(
        ctx,
        solid_mesh,
        rotation,
        gx,
        gy,
        BlockOptions { enter_dx: Some(-width * 0.6), span: Some(0.55), ..opts() },
    );
    let hatch_mesh = ctx.hatch_mesh(&hatched, hatch_spec(ctx.seed, 41, 1.0), ctx.palette.tone4, 0.7);
    add_in_group(
        ctx,
        hatch_mesh,
        rotation,
        gx,
        gy,
        BlockOptions { delay: Some(0.08), grow: true, span: Some(0.55), ..opts() },
    );
    let outline = ctx.outline_mesh(&hatched, ctx.palette.ink, 2.0, 0.8);
    add_in_group(ctx, outline, rotation, gx, gy, BlockOptions { delay: Some(0.12), span: Some(0.55), ..opts() });
    let wave = ctx.polyline_mesh(
        &wavy_path(ctx.seed, 43, -width * 0.6, width * 0.6, height * 0.42, height * 0.02, 24),
        ctx.palette.tone4,
        2.0,
        0.7,
    );
    add_in_group(
        ctx,
        wave,
        rotation,
        gx,
        gy,
        BlockOptions { delay: Some(0.2), enter_dy: Some(height * 0.1), ..opts() },
    );
}

/// Three solids marching off the frame at descending size; the type rides the largest one.
fn diamond_stack(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let tones = [ctx.palette.ink, ctx.palette.tone4, ctx.palette.tone3];
    for (index, tone) in tones.iter().enumerate() {
        let scale = 1.0 - index as f64 * 0.28;
        let cx = width * (0.34 + index as f64 * 0.24);
        let cy = height * (0.52 - index as f64 * 0.14);
        let diamond =
            diamond_polygon(cx as f32, cy as f32, (width * 0.3 * scale) as f32, (height * 0.46 * scale) as f32);
        let mesh = ctx.polygon_mesh(&diamond, *tone, 0.93);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.07),
                span: Some(0.55),
                enter_dx: Some(width * 0.25),
                enter_dy: Some(-height * 0.12),
                ..opts()
            },
        );
    }
}

/// One broad slash across the frame with the counter-hatch running the other way.
fn slash_poster(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let lean = height * 0.34;
    let band = poly(&[
        (-bleed, height * 0.24 + lean),
        (width + bleed, height * 0.24 - lean),
        (width + bleed, height * 0.72 - lean),
        (-bleed, height * 0.72 + lean),
    ]);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let slab = ctx.polygon_mesh(&band, ctx.palette.tone4, 0.94);
    ctx.add(slab, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dx: Some(-width * 0.4), ..opts() });
    let mut spec = hatch_spec(ctx.seed, 67, 1.0);
    spec.angle = std::f64::consts::FRAC_PI_3;
    let hatch = ctx.hatch_mesh(&band, spec, ctx.palette.paper, 0.3);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.55), grow: true, ..opts() });
    let outline = ctx.outline_mesh(&band, ctx.palette.ink, 2.2, 0.8);
    ctx.add(outline, BlockOptions { delay: Some(0.14), span: Some(0.5), ..opts() });
}

/// A chevron pointing across the frame, echoing the roof-line motif of the reference art.
fn arrow_wedge(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let apex = height * (0.24 + hash01(ctx.seed, 3, 71) * 0.14);
    let thickness = height * 0.2;
    let chevron = poly(&[
        (-bleed, height + bleed),
        (width * 0.5, apex),
        (width + bleed, height + bleed),
        (width + bleed, height + bleed),
        (width * 0.5, apex + thickness),
        (-bleed, height + bleed),
    ]);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let wedge = poly(&[(-bleed, height + bleed), (width * 0.5, apex), (width + bleed, height + bleed)]);
    let wedge_mesh = ctx.polygon_mesh(&wedge, ctx.palette.tone4, 0.94);
    ctx.add(wedge_mesh, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(height * 0.3), ..opts() });
    let mut spec = hatch_spec(ctx.seed, 73, 1.0);
    spec.angle = -std::f64::consts::FRAC_PI_4;
    let hatch = ctx.hatch_mesh(&chevron, spec, ctx.palette.paper, 0.35);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.55), grow: true, ..opts() });
    let ridge = poly(&[(-bleed, height * 0.9), (width * 0.5, apex - thickness * 0.4), (width + bleed, height * 0.9)]);
    let ridge_mesh = ctx.polyline_mesh(&ridge, ctx.palette.ink, 2.0, 0.7);
    ctx.add(ridge_mesh, BlockOptions { delay: Some(0.16), span: Some(0.5), enter_dy: Some(-height * 0.1), ..opts() });
}

/// A single mass pushed in from one edge, leaving the type on the exposed paper beside it.
fn edge_bleed(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_left = hash01(ctx.seed, 4, 79) > 0.5;
    let cover = width * 0.42;
    let mass = if from_left {
        rect(-bleed, -bleed, cover + bleed, height + bleed * 2.0)
    } else {
        rect(width - cover, -bleed, cover + bleed, height + bleed * 2.0)
    };
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let mass_mesh = ctx.polygon_mesh(&mass, ctx.palette.ink, 0.93);
    ctx.add(
        mass_mesh,
        BlockOptions {
            delay: Some(0.05),
            span: Some(0.55),
            enter_dx: Some(if from_left { -1.0 } else { 1.0 } * width * 0.4),
            ..opts()
        },
    );
    let hatch = ctx.hatch_mesh(&mass, hatch_spec(ctx.seed, 83, 1.0), ctx.palette.paper, 0.22);
    ctx.add(hatch, BlockOptions { delay: Some(0.12), span: Some(0.55), grow: true, ..opts() });
}

/// One triangle anchored on an edge, filling most of the frame.
fn triangle_mass(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_left = hash01(ctx.seed, 91, 89) > 0.5;
    let apex_x = if from_left { width * 1.02 } else { -width * 0.02 };
    let edge_x = if from_left { -bleed } else { width + bleed };
    let triangle =
        poly(&[(edge_x, -bleed), (edge_x, height + bleed), (apex_x, height * (0.3 + hash01(ctx.seed, 93, 97) * 0.3))]);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let tri = ctx.polygon_mesh(&triangle, ctx.palette.tone4, 0.94);
    ctx.add(
        tri,
        BlockOptions {
            delay: Some(0.05),
            span: Some(0.55),
            enter_dx: Some(if from_left { -1.0 } else { 1.0 } * width * 0.35),
            ..opts()
        },
    );
    let hatch = ctx.hatch_mesh(&triangle, hatch_spec(ctx.seed, 101, 1.0), ctx.palette.paper, 0.24);
    ctx.add(hatch, BlockOptions { delay: Some(0.12), span: Some(0.55), grow: true, ..opts() });
}

/// Two tilted ribbons crossing; where they overlap the tone doubles up.
fn ribbon_cross(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let half = height * 0.14;
    let lean = height * 0.3;
    let ribbon = |sign: f64| {
        poly(&[
            (-bleed, height / 2.0 + sign * lean - half),
            (width + bleed, height / 2.0 - sign * lean - half),
            (width + bleed, height / 2.0 - sign * lean + half),
            (-bleed, height / 2.0 + sign * lean + half),
        ])
    };
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let first = ctx.polygon_mesh(&ribbon(1.0), ctx.palette.tone3, 0.8);
    ctx.add(first, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dx: Some(-width * 0.3), ..opts() });
    let second = ctx.polygon_mesh(&ribbon(-1.0), ctx.palette.tone4, 0.8);
    ctx.add(second, BlockOptions { delay: Some(0.11), span: Some(0.55), enter_dx: Some(width * 0.3), ..opts() });
}

/// A disc so large that only its shoulder is in frame.
fn half_disc(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let from_right = hash01(ctx.seed, 103, 107) > 0.5;
    let radius = (width * width + height * height).sqrt() * 0.62;
    let disc = circle_polygon(
        if from_right { (width + radius * 0.55) as f32 } else { (-radius * 0.55) as f32 },
        (height * 0.5) as f32,
        radius as f32,
        64,
    );
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let fill = ctx.polygon_mesh(&disc, ctx.palette.tone4, 0.94);
    ctx.add(
        fill,
        BlockOptions {
            delay: Some(0.05),
            span: Some(0.55),
            enter_dx: Some(if from_right { 1.0 } else { -1.0 } * width * 0.3),
            ..opts()
        },
    );
    let outline = ctx.outline_mesh(&disc, ctx.palette.ink, 2.0, 0.6);
    ctx.add(outline, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
}

/// Three rotated slabs stacked off-register, like sheets dropped on a table.
fn stacked_slabs(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let tones = [ctx.palette.tone2, ctx.palette.tone3, ctx.palette.tone4];
    for (index, tone) in tones.iter().enumerate() {
        let rotation = -0.09 + index as f64 * 0.08;
        // The slab is centered on the group origin — the original group sits at frame centre.
        let slab = rect(
            -width * (0.42 - index as f64 * 0.05),
            -height * (0.3 - index as f64 * 0.03),
            width * (0.84 - index as f64 * 0.1),
            height * (0.6 - index as f64 * 0.06),
        );
        let mut mesh = ctx.polygon_mesh(&slab, *tone, 0.93);
        // Group transform: rotate about origin, then translate to the frame centre. The slab
        // is unpivoted in the original, so the effective pivot is the group origin.
        bake_rotation(&mut mesh, rotation, 0.0, 0.0);
        translate_mesh(&mut mesh, width / 2.0, height / 2.0);
        mesh.pivot = Some((width / 2.0, height / 2.0));
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.07),
                span: Some(0.55),
                enter_dx: Some(width * 0.2),
                enter_dy: Some(height * 0.12),
                ..opts()
            },
        );
    }
}

/// Translates every vertex — the second half of a group transform (position.set).
fn translate_mesh(mesh: &mut Mesh, x: f64, y: f64) {
    for vertex in mesh.vertices.chunks_exact_mut(6) {
        vertex[0] += x as f32;
        vertex[1] += y as f32;
    }
}

/// Two wedges biting in from opposite edges, leaving an hourglass of paper.
fn wedge_pair(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let waist = width * (0.2 + hash01(ctx.seed, 109, 113) * 0.1);
    let base =
        ctx.polygon_mesh(&rect(-bleed, -bleed, width + bleed * 2.0, height + bleed * 2.0), ctx.palette.tone1, 0.9);
    ctx.add(base, BlockOptions { span: Some(0.5), ..opts() });
    let left = poly(&[(-bleed, -bleed), ((width - waist) / 2.0, height / 2.0), (-bleed, height + bleed)]);
    let left_mesh = ctx.polygon_mesh(&left, ctx.palette.tone4, 0.94);
    ctx.add(left_mesh, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dx: Some(-width * 0.25), ..opts() });
    let right =
        poly(&[(width + bleed, -bleed), ((width + waist) / 2.0, height / 2.0), (width + bleed, height + bleed)]);
    let right_mesh = ctx.polygon_mesh(&right, ctx.palette.tone4, 0.94);
    ctx.add(right_mesh, BlockOptions { delay: Some(0.11), span: Some(0.55), enter_dx: Some(width * 0.25), ..opts() });
}
