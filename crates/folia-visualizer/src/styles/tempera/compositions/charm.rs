// Original tempera/compositions/temperaCharmCompositions.ts: the rounded family, after the
// motion design of visual novel promo PVs: bubbles, frills, hearts, sparkles and sticker
// plates. Every other family cuts the frame with straight edges; these lay curved shapes *on*
// a flat field instead, so the type reads as printed on a sticker rather than as straddling a
// panel seam.
//
// Two rules hold the family to the rest of Tempera: the ink outline stays (a soft shape with
// no outline dissolves into the field and gives the inversion filter nothing to cut against),
// and nothing here pulses with audio — the float is the shared deterministic `drift`.
use crate::seed_hash::hash01;

use super::CompCtx;
use crate::styles::tempera::blocks::BlockOptions;
use crate::styles::tempera::curves::{
    Disc, arc_ribbon_polygon, disc_field, ellipse_polygon, heart_polygon, lobed_polygon, rounded_rect_polygon,
    scallop_band_polygon, star_polygon,
};
use crate::styles::tempera::hatch::{hatch_spec, rect_polygon, rotate_polygon};
use crate::styles::tempera::tgart::{Fill, Mesh, fill_disc};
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

fn add_field(ctx: &mut CompCtx, color: Rgb, alpha: f64) {
    let mesh = ctx.polygon_mesh(
        &rect(-ctx.bleed, -ctx.bleed, ctx.width + ctx.bleed * 2.0, ctx.height + ctx.bleed * 2.0),
        color,
        alpha,
    );
    ctx.add(mesh, BlockOptions { span: Some(0.5), ..opts() });
}

/// drawDiscs: filled circles at each disc.
fn discs_mesh(ctx: &CompCtx, discs: &[Disc], color: Rgb, alpha: f64) -> Mesh {
    let mut mesh = Mesh::default();
    for disc in discs {
        fill_disc(&mut mesh, disc.x as f32, disc.y as f32, disc.radius as f32, &ctx.tone_fill(color, alpha), 40);
    }
    mesh.pivot = Some(super::discs_center(&discs.iter().map(|d| (d.x, d.y, d.radius)).collect::<Vec<_>>()));
    mesh
}

/// Adds a mesh inside a translated group: the charms draw in local coordinates so `drift`
/// scales and rotates about the shape's own centre instead of orbiting the frame origin.
fn add_in_group(ctx: &mut CompCtx, mut mesh: Mesh, x: f64, y: f64, options: BlockOptions) {
    for vertex in mesh.vertices.chunks_exact_mut(6) {
        vertex[0] += x as f32;
        vertex[1] += y as f32;
    }
    // Inside a positioned group the original's zero pivot is the group origin itself.
    let pivot = mesh.pivot.unwrap_or((0.0, 0.0));
    mesh.pivot = Some((pivot.0 + x, pivot.1 + y));
    ctx.add(mesh, options);
}

pub fn draw(ctx: &mut CompCtx) {
    match ctx.kind {
        TemperaShotKind::BubbleDrift => bubble_drift(ctx),
        TemperaShotKind::CloudWindow => cloud_window(ctx),
        TemperaShotKind::HeartBurst => heart_burst(ctx),
        TemperaShotKind::SparkleField => sparkle_field(ctx),
        TemperaShotKind::PetalArc => petal_arc(ctx),
        TemperaShotKind::ScallopBand => scallop_band(ctx),
        TemperaShotKind::RibbonLoop => ribbon_loop(ctx),
        TemperaShotKind::RoundPlate => round_plate(ctx),
        TemperaShotKind::HaloBurst => halo_burst(ctx),
        _ => {}
    }
}

/// Bubbles rising past the type. The size spread is what sells it, so a large tier the lyric
/// sits against carries the tone while a small tier drifts over it.
fn bubble_drift(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    let big = disc_field(ctx.seed, 11, width, height, 8, unit * 0.115);
    let small = disc_field(ctx.seed, 17, width, height, 13, unit * 0.042);
    let big_mesh = discs_mesh(ctx, &big, ctx.palette.tone3, 0.88);
    ctx.add(
        big_mesh,
        BlockOptions { delay: Some(0.05), span: Some(0.6), enter_dy: Some(height * 0.16), drift: true, ..opts() },
    );
    let rings =
        ctx.rings_mesh(&big.iter().map(|d| (d.x, d.y, d.radius)).collect::<Vec<_>>(), ctx.palette.ink, 2.0, 0.55);
    ctx.add(rings, BlockOptions { delay: Some(0.12), span: Some(0.55), enter_dy: Some(height * 0.12), ..opts() });
    let small_mesh = discs_mesh(ctx, &small, ctx.palette.tone4, 0.7);
    ctx.add(
        small_mesh,
        BlockOptions { delay: Some(0.18), span: Some(0.6), enter_dy: Some(height * 0.22), drift: true, ..opts() },
    );
    if !ctx.show_decor {
        return;
    }
    // Highlights on the two lead bubbles. Without them the discs read as flat dots.
    let highlights: Vec<Disc> = big
        .iter()
        .take(2)
        .map(|disc| Disc { x: disc.x - disc.radius * 0.36, y: disc.y - disc.radius * 0.36, radius: disc.radius * 0.16 })
        .collect();
    let mesh = discs_mesh(ctx, &highlights, ctx.palette.paper, 0.85);
    ctx.add(mesh, BlockOptions { delay: Some(0.28), drift: true, ..opts() });
}

/// A lobed medallion: the cloud frame a promo drops one line of narration into.
fn cloud_window(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let cx = width / 2.0;
    let cy = height * 0.52;
    let rx = width * 0.3;
    let ry = height * 0.3;
    let tone3 = ctx.palette.tone3;
    add_field(ctx, tone3, 0.92);
    let cloud = lobed_polygon(cx, cy, rx, ry, 9, 0.1, 96);
    let shadow = lobed_polygon(cx, cy + height * 0.025, rx * 1.05, ry * 1.05, 9, 0.1, 96);
    let shadow_mesh = ctx.polygon_mesh(&shadow, ctx.palette.tone4, 0.5);
    ctx.add(shadow_mesh, BlockOptions { delay: Some(0.04), span: Some(0.6), ..opts() });
    let cloud_mesh = ctx.polygon_mesh(&cloud, ctx.palette.paper, 0.96);
    ctx.add(cloud_mesh, BlockOptions { delay: Some(0.08), span: Some(0.55), ..opts() });
    let outline = ctx.outline_mesh(&cloud, ctx.palette.ink, 2.4, 0.85);
    ctx.add(outline, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
    if !ctx.show_decor {
        return;
    }
    // The tail of a speech balloon, made of the two bubbles that fell off it.
    let tail = [
        Disc { x: cx - rx * 1.16, y: cy + ry * 0.66, radius: unit * 0.035 },
        Disc { x: cx - rx * 1.32, y: cy + ry * 0.9, radius: unit * 0.02 },
    ];
    let mesh = discs_mesh(ctx, &tail, ctx.palette.paper, 0.92);
    ctx.add(mesh, BlockOptions { delay: Some(0.22), drift: true, ..opts() });
}

/// Hearts at three sizes marching off frame; the largest one carries the type.
fn heart_burst(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let lean = if hash01(ctx.seed, 3, 83) > 0.5 { 1.0 } else { -1.0 };
    let cx = width * 0.5;
    let cy = height * 0.52;
    let rx = width * 0.32;
    let ry = height * 0.4;
    let tone4 = ctx.palette.tone4;
    add_field(ctx, tone4, 0.94);
    let main = rotate_polygon(&heart_polygon(cx, cy, rx, ry, 64), cx as f32, cy as f32, lean * 0.06);
    // The offset copy goes down first: it reads as a mis-registered second printing, which is
    // the same idea as the type's echo layer, not as a drop shadow.
    let echo = rotate_polygon(
        &heart_polygon(cx + lean * width * 0.022, cy + height * 0.025, rx, ry, 64),
        cx as f32,
        cy as f32,
        lean * 0.06,
    );
    let echo_mesh = ctx.polygon_mesh(&echo, ctx.palette.tone2, 0.6);
    ctx.add(echo_mesh, BlockOptions { delay: Some(0.04), span: Some(0.6), ..opts() });
    let main_mesh = ctx.polygon_mesh(&main, ctx.palette.paper, 0.95);
    ctx.add(main_mesh, BlockOptions { delay: Some(0.08), span: Some(0.55), enter_dy: Some(height * 0.1), ..opts() });
    let outline = ctx.outline_mesh(&main, ctx.palette.ink, 3.0, 0.9);
    ctx.add(outline, BlockOptions { delay: Some(0.14), span: Some(0.5), enter_dy: Some(height * 0.08), ..opts() });
    for (index, scale) in [0.4f64, 0.24].iter().enumerate() {
        let x = if lean > 0.0 { width * (0.88 + index as f64 * 0.08) } else { width * (0.12 - index as f64 * 0.08) };
        let y = height * (0.24 + index as f64 * 0.42);
        // Local coordinates inside a positioned group: `drift` scales a node about its own
        // origin, so an off-centre shape has to be centred there or it orbits.
        let small = rotate_polygon(&heart_polygon(0.0, 0.0, rx * scale, ry * scale, 64), 0.0, 0.0, -lean * 0.22);
        let mesh = ctx.polygon_mesh(&small, ctx.palette.tone2, 0.9);
        add_in_group(
            ctx,
            mesh,
            x,
            y,
            BlockOptions {
                delay: Some(0.2 + index as f64 * 0.06),
                span: Some(0.5),
                enter_dx: Some(lean * width * 0.12),
                drift: true,
                ..opts()
            },
        );
    }
}

/// Kirakira: four-tipped sparkles at two tiers over an almost bare field.
fn sparkle_field(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.88);
    let seeds = disc_field(ctx.seed, 23, width, height, 9, unit * 0.07);
    for (index, disc) in seeds.iter().take(5).enumerate() {
        // A tight waist is what makes a four-pointed star read as a glint instead of a cross.
        // Local coordinates inside a positioned group so `drift` twinkles in place.
        let star = star_polygon(0.0, 0.0, disc.radius, disc.radius * 0.16, 4, hash01(ctx.seed, index as u32, 29) * 0.9);
        let mesh = ctx.polygon_mesh(&star, ctx.palette.tone4, 0.9);
        add_in_group(
            ctx,
            mesh,
            disc.x,
            disc.y,
            BlockOptions { delay: Some(0.06 + index as f64 * 0.05), span: Some(0.5), drift: true, ..opts() },
        );
    }
    let small: Vec<Disc> = seeds.iter().skip(5).map(|disc| Disc { radius: disc.radius * 0.22, ..*disc }).collect();
    let mesh = discs_mesh(ctx, &small, ctx.palette.tone4, 0.7);
    ctx.add(mesh, BlockOptions { delay: Some(0.24), span: Some(0.55), drift: true, ..opts() });
    let guide =
        ctx.lines_mesh(&[line(width * 0.08, height * 0.74, width * 0.92, height * 0.72)], ctx.palette.tone4, 1.2, 0.5);
    ctx.add(guide, BlockOptions { delay: Some(0.3), span: Some(0.5), enter_dx: Some(-width * 0.12), ..opts() });
}

/// Petals swung out of an off-frame hub, plus the rosette they came from.
fn petal_arc(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let from_left = hash01(ctx.seed, 5, 89) > 0.5;
    let hub_x = if from_left { -width * 0.1 } else { width * 1.1 };
    let hub_y = height * 0.12;
    let rx = width * 0.26;
    let ry = height * 0.085;
    let tone2 = ctx.palette.tone2;
    add_field(ctx, tone2, 0.92);
    for index in 0..5 {
        // Each petal is built touching the hub, then swung around it, so the fan stays a fan
        // whichever corner the seed picked.
        let base = ellipse_polygon(hub_x + if from_left { rx } else { -rx }, hub_y, rx, ry, 28);
        let petal = rotate_polygon(
            &base,
            hub_x as f32,
            hub_y as f32,
            if from_left { 1.0 } else { -1.0 } * (0.18 + index as f64 * 0.3),
        );
        let tone = if index % 2 == 0 { ctx.palette.tone3 } else { ctx.palette.tone1 };
        let mesh = ctx.polygon_mesh(&petal, tone, 0.9);
        ctx.add(
            mesh,
            BlockOptions {
                delay: Some(index as f64 * 0.05),
                span: Some(0.55),
                enter_dy: Some(-height * 0.1),
                ..opts()
            },
        );
        let outline = ctx.outline_mesh(&petal, ctx.palette.ink, 1.6, 0.5);
        ctx.add(outline, BlockOptions { delay: Some(0.06 + index as f64 * 0.05), span: Some(0.5), ..opts() });
    }
    let hub = lobed_polygon(0.0, 0.0, width * 0.11, width * 0.11, 6, 0.34, 96);
    let hub_mesh = ctx.polygon_mesh(&hub, ctx.palette.tone4, 0.9);
    add_in_group(
        ctx,
        hub_mesh,
        hub_x,
        hub_y,
        BlockOptions { delay: Some(0.28), span: Some(0.5), drift: true, ..opts() },
    );
    if !ctx.show_decor {
        return;
    }
    // Petals that already fell, on the far side: without them the fan leaves that half bare.
    let fallen: Vec<Disc> = (0..3)
        .map(|index| Disc {
            x: if from_left { width * (0.78 + index as f64 * 0.07) } else { width * (0.22 - index as f64 * 0.07) },
            y: height * (0.7 + index as f64 * 0.1),
            radius: height * (0.03 - index as f64 * 0.006),
        })
        .collect();
    let mesh = discs_mesh(ctx, &fallen, ctx.palette.tone4, 0.75);
    ctx.add(mesh, BlockOptions { delay: Some(0.32), span: Some(0.5), drift: true, ..opts() });
}

/// Two frilled bands closing in from the edges; the lyric sits in the bright slot between them.
fn scallop_band(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.9);
    let top = scallop_band_polygon(-bleed, width + bleed, -bleed, height * 0.28, 9, 10);
    let bottom = scallop_band_polygon(-bleed, width + bleed, height + bleed, height * 0.72, 9, 10);
    let top_mesh = ctx.polygon_mesh(&top, ctx.palette.tone3, 0.92);
    ctx.add(top_mesh, BlockOptions { delay: Some(0.04), span: Some(0.55), enter_dy: Some(-height * 0.18), ..opts() });
    let bottom_mesh = ctx.polygon_mesh(&bottom, ctx.palette.tone4, 0.92);
    ctx.add(bottom_mesh, BlockOptions { delay: Some(0.1), span: Some(0.55), enter_dy: Some(height * 0.18), ..opts() });
    let top_line = ctx.outline_mesh(&top, ctx.palette.ink, 2.0, 0.75);
    ctx.add(top_line, BlockOptions { delay: Some(0.14), span: Some(0.5), enter_dy: Some(-height * 0.12), ..opts() });
    let bottom_line = ctx.outline_mesh(&bottom, ctx.palette.ink, 2.0, 0.75);
    ctx.add(bottom_line, BlockOptions { delay: Some(0.18), span: Some(0.5), enter_dy: Some(height * 0.12), ..opts() });
    if !ctx.show_decor {
        return;
    }
    // Beads pinned on the cusps where two bumps meet, so they read as sewn to the frill
    // instead of scattered on it — hence the bump pitch rather than round fractions.
    let pitch = (width + bleed * 2.0) / 9.0;
    let beads: Vec<Disc> = (0..5)
        .map(|index| Disc {
            x: -bleed + pitch * (index as f64 + 2.0),
            y: height * 0.28,
            radius: width.min(height) * 0.018,
        })
        .collect();
    let mesh = discs_mesh(ctx, &beads, ctx.palette.ink, 0.7);
    ctx.add(mesh, BlockOptions { delay: Some(0.26), drift: true, ..opts() });
}

/// One ribbon arcing across the frame with a knot pinned on it: the caption banner of a promo.
fn ribbon_loop(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let sag = height * (0.06 + hash01(ctx.seed, 7, 97) * 0.05) * if hash01(ctx.seed, 9, 97) > 0.5 { 1.0 } else { -1.0 };
    let tone2 = ctx.palette.tone2;
    add_field(ctx, tone2, 0.92);
    let band = arc_ribbon_polygon(-bleed, width + bleed, height * 0.5, height * 0.3, sag, 28);
    let echo = arc_ribbon_polygon(-bleed, width + bleed, height * 0.68, height * 0.06, -sag, 28);
    let echo_mesh = ctx.polygon_mesh(&echo, ctx.palette.tone4, 0.7);
    ctx.add(echo_mesh, BlockOptions { delay: Some(0.04), span: Some(0.6), enter_dx: Some(-width * 0.16), ..opts() });
    let band_mesh = ctx.polygon_mesh(&band, ctx.palette.paper, 0.95);
    ctx.add(band_mesh, BlockOptions { delay: Some(0.08), span: Some(0.55), enter_dx: Some(width * 0.18), ..opts() });
    let outline = ctx.outline_mesh(&band, ctx.palette.ink, 2.6, 0.85);
    ctx.add(outline, BlockOptions { delay: Some(0.14), span: Some(0.5), enter_dx: Some(width * 0.14), ..opts() });
    // A bow on the band. It deliberately lands under the type: the lyric crossing it is what
    // the inversion filter turns into a two-colour word.
    let knot_x = width * if hash01(ctx.seed, 11, 97) > 0.5 { 0.24 } else { 0.76 };
    let knot_y = height * 0.5 + ((knot_x + bleed) / (width + bleed * 2.0) * std::f64::consts::PI).sin() * sag;
    for (index, side) in [-1.0f64, 1.0].iter().enumerate() {
        let lp = rotate_polygon(
            &ellipse_polygon(side * width * 0.055, 0.0, width * 0.05, height * 0.07, 26),
            0.0,
            0.0,
            side * 0.3,
        );
        let loop_mesh = ctx.polygon_mesh(&lp, ctx.palette.tone4, 0.92);
        add_in_group(
            ctx,
            loop_mesh,
            knot_x,
            knot_y,
            BlockOptions {
                delay: Some(0.2 + index as f64 * 0.04),
                span: Some(0.5),
                enter_dx: Some(side * width * 0.06),
                ..opts()
            },
        );
        let loop_line = ctx.outline_mesh(&lp, ctx.palette.ink, 2.0, 0.8);
        add_in_group(
            ctx,
            loop_line,
            knot_x,
            knot_y,
            BlockOptions { delay: Some(0.24 + index as f64 * 0.04), span: Some(0.5), ..opts() },
        );
    }
    let knot = rounded_rect_polygon(-width * 0.018, -height * 0.035, width * 0.036, height * 0.07, height * 0.02, 6);
    let knot_mesh = ctx.polygon_mesh(&knot, ctx.palette.tone4, 0.95);
    add_in_group(ctx, knot_mesh, knot_x, knot_y, BlockOptions { delay: Some(0.28), span: Some(0.5), ..opts() });
    let knot_line = ctx.outline_mesh(&knot, ctx.palette.ink, 2.0, 0.85);
    add_in_group(ctx, knot_line, knot_x, knot_y, BlockOptions { delay: Some(0.3), span: Some(0.5), ..opts() });
}

/// A sticker plate: rounded panel, double rule, four pins. The calmest card in the family.
fn round_plate(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let tone3 = ctx.palette.tone3;
    add_field(ctx, tone3, 0.92);
    let plate = rounded_rect_polygon(width * 0.16, height * 0.24, width * 0.68, height * 0.52, unit * 0.11, 6);
    let inner = rounded_rect_polygon(width * 0.19, height * 0.29, width * 0.62, height * 0.42, unit * 0.08, 6);
    let plate_mesh = ctx.polygon_mesh(&plate, ctx.palette.paper, 0.95);
    ctx.add(plate_mesh, BlockOptions { delay: Some(0.05), span: Some(0.55), enter_dy: Some(height * 0.06), ..opts() });
    // Rounded rectangles are convex, so the hatch clipper fills them directly — a lobed plate
    // would have to go without.
    let hatch = ctx.hatch_mesh(&inner, hatch_spec(ctx.seed, 101, 1.3), ctx.palette.tone2, 0.35);
    ctx.add(hatch, BlockOptions { delay: Some(0.1), span: Some(0.6), grow: true, ..opts() });
    let plate_line = ctx.outline_mesh(&plate, ctx.palette.ink, 3.0, 0.9);
    ctx.add(plate_line, BlockOptions { delay: Some(0.12), span: Some(0.5), ..opts() });
    let inner_line = ctx.outline_mesh(&inner, ctx.palette.tone4, 1.2, 0.55);
    ctx.add(inner_line, BlockOptions { delay: Some(0.16), span: Some(0.5), ..opts() });
    if !ctx.show_decor {
        return;
    }
    let pins = [
        Disc { x: width * 0.22, y: height * 0.3, radius: unit * 0.016 },
        Disc { x: width * 0.78, y: height * 0.3, radius: unit * 0.016 },
        Disc { x: width * 0.22, y: height * 0.7, radius: unit * 0.016 },
        Disc { x: width * 0.78, y: height * 0.7, radius: unit * 0.016 },
    ];
    let mesh = discs_mesh(ctx, &pins, ctx.palette.ink, 0.75);
    ctx.add(mesh, BlockOptions { delay: Some(0.22), span: Some(0.5), ..opts() });
}

/// A soft halo: wide radial wedges out of an off-centre hub, then the disc and rings on top.
fn halo_burst(ctx: &mut CompCtx) {
    let (width, height, bleed) = (ctx.width, ctx.height, ctx.bleed);
    let _ = bleed;
    let unit = width.min(height);
    let cx = width * (0.44 + hash01(ctx.seed, 13, 103) * 0.12);
    let cy = height * 0.5;
    let reach = (width * width + height * height).sqrt() * 0.7;
    let wedges = 14;
    let tone1 = ctx.palette.tone1;
    add_field(ctx, tone1, 0.92);
    // Every other wedge only: the gap is what keeps a burst soft instead of dizzying.
    for index in (0..wedges).step_by(2) {
        let angle = index as f64 / wedges as f64 * std::f64::consts::TAU + hash01(ctx.seed, index, 107) * 0.09;
        let spread = 0.11;
        let wedge: Vec<(f32, f32)> = [
            (cx, cy),
            (cx + (angle - spread).cos() * reach, cy + (angle - spread).sin() * reach),
            (cx + (angle + spread).cos() * reach, cy + (angle + spread).sin() * reach),
        ]
        .iter()
        .map(|&(x, y)| (x as f32, y as f32))
        .collect();
        let mesh = ctx.polygon_mesh(&wedge, ctx.palette.tone3, 0.55);
        ctx.add(mesh, BlockOptions { delay: Some(0.04 + index as f64 * 0.012), span: Some(0.6), ..opts() });
    }
    let disc = ellipse_polygon(cx, cy, unit * 0.34, unit * 0.34, 48);
    let disc_mesh = ctx.polygon_mesh(&disc, ctx.palette.paper, 0.94);
    ctx.add(disc_mesh, BlockOptions { delay: Some(0.14), span: Some(0.55), ..opts() });
    // Rings pivot on the disc centre, so the halo breathes in place instead of orbiting.
    for (index, (scale, stroke)) in [(0.34f64, 3.0f32), (0.44, 1.4)].iter().enumerate() {
        let rings = ctx.rings_mesh(&[(cx, cy, unit * scale)], ctx.palette.ink, *stroke, 0.75);
        ctx.add(rings, BlockOptions { delay: Some(0.2 + index as f64 * 0.06), span: Some(0.5), drift: true, ..opts() });
    }
}
