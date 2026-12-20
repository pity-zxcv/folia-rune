// Original sonnet/sonnetShotMgKinetic.ts: fourteen kinetic/technical extended backgrounds
// (geo variants 86-99). Motion is implied with phase-staggered static poses (pendulums,
// dominos, ripples); compositions stay open — nothing draws a closed viewport boundary.

use super::mgart::Graphics;
use super::mggeo::shot_bleed;
use super::mghud::hash01;

const TAU: f32 = std::f32::consts::TAU;

pub const KINETIC_GEO_VARIANT_COUNT: u32 = 14;
pub const KINETIC_GEO_VARIANT_START: u32 = 38;

/// The kinetic slice of the extended drawer table — global indexes 38-51 of the 48-99 range.
#[allow(clippy::too_many_arguments)]
pub fn draw_kinetic(
    g: &mut Graphics,
    index: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let Some(local) = index.checked_sub(KINETIC_GEO_VARIANT_START) else { return false };
    if local >= KINETIC_GEO_VARIANT_COUNT {
        return false;
    }
    match local {
        0 => pendulum_wave(g, radius, seed, primary, secondary),
        1 => domino_arc(g, radius, seed, primary, secondary),
        2 => gear_cluster(g, radius, seed, primary, secondary),
        3 => circuit_delta(g, radius, width, height, seed, primary, secondary),
        4 => signal_tower(g, radius, seed, primary, secondary),
        5 => spiral_stair(g, radius, seed, primary, secondary),
        6 => waterfall_lines(g, radius, seed, primary, secondary),
        7 => pinwheel(g, radius, seed, primary, secondary),
        8 => ripple_drop(g, radius, seed, primary, secondary),
        9 => suspension_bridge(g, radius, width, height, seed, primary, secondary),
        10 => field_lines(g, radius, seed, primary, secondary),
        11 => prism_beam(g, radius, width, height, seed, primary, secondary),
        12 => echo_arcs(g, radius, seed, primary, secondary),
        _ => kite_string(g, radius, seed, primary, secondary),
    }
    true
}

/// 86: pendulum wave — strings and bobs at staggered phases along an arc.
fn pendulum_wave(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let pivot_y = -radius * 0.42;
    let bobs = 9u32;
    for i in 0..bobs {
        let x = -radius * 0.5 + (i as f32 / (bobs - 1) as f32) * radius;
        let len = radius * (0.4 + i as f32 * 0.035);
        let swing = (i as f32 * 0.9 + seed as f32 * 0.07).sin() * 0.35;
        let bx = x + swing.sin() * len;
        let by = pivot_y + swing.cos() * len;
        g.line(x, pivot_y, bx, by, primary, 1.0, 0.4);
        g.circle_fill(bx, by, 3.5 + (i % 3) as f32, if i % 2 == 0 { secondary } else { primary }, 0.7);
    }
    g.line(-radius * 0.58, pivot_y, radius * 0.58, pivot_y, primary, 2.0, 0.35);
}

/// 87: dominos toppling along an arc, each rotated a step further.
fn domino_arc(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let count = 10u32;
    let arc_r = radius * 0.55;
    for i in 0..count {
        let angle = std::f32::consts::PI * 1.15 + (i as f32 / (count - 1) as f32) * std::f32::consts::PI * 0.7;
        let bx = angle.cos() * arc_r;
        let by = angle.sin() * arc_r + radius * 0.5;
        let tilt = (i as f32 / (count - 1) as f32) * 1.1 * if seed % 2 == 0 { 1.0 } else { -1.0 };
        let w = radius * 0.035;
        let h = radius * 0.14;
        let (cos, sin) = (tilt.cos(), tilt.sin());
        let corner = |cx: f32, cy: f32| (bx + cx * cos - cy * sin, by + cx * sin + cy * cos);
        let (x1, y1) = corner(-w, 0.0);
        let (x2, y2) = corner(w, 0.0);
        let (x3, y3) = corner(w, -h * 2.0);
        let (x4, y4) = corner(-w, -h * 2.0);
        g.move_to(x1, y1).line_to(x2, y2).line_to(x3, y3).line_to(x4, y4).line_to(x1, y1).stroke(
            if i % 3 == 0 { secondary } else { primary },
            1.5,
            0.55,
        );
    }
}

/// 88: three intermeshed gears built from rings and radial teeth.
fn gear_cluster(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let gears = [
        (0.0f32, 0.0f32, radius * 0.26, 10u32),
        (radius * 0.42, -radius * 0.2, radius * 0.16, 8),
        (-radius * 0.4, radius * 0.22, radius * 0.13, 7),
    ];
    for (gi, &(gx, gy, gr, teeth)) in gears.iter().enumerate() {
        let color = if gi == 1 { secondary } else { primary };
        g.circle_stroke(gx, gy, gr, color, 2.0, 0.55);
        g.circle_stroke(gx, gy, gr * 0.3, color, 1.5, 0.45);
        let offset = hash01(seed, gi as u32, 467) * TAU;
        for t in 0..teeth {
            let angle = offset + (t as f32 / teeth as f32) * TAU;
            g.line(
                gx + angle.cos() * gr,
                gy + angle.sin() * gr,
                gx + angle.cos() * gr * 1.18,
                gy + angle.sin() * gr * 1.18,
                color,
                3.0,
                0.5,
            );
        }
    }
}

/// 89: circuit traces with 45-degree bends and node pads, no board outline.
#[allow(clippy::too_many_arguments)]
fn circuit_delta(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    for lane in 0..4u32 {
        let y = -radius * 0.36 + lane as f32 * radius * 0.24;
        let bend_x = -radius * 0.3 + hash01(seed, lane, 479) * radius * 0.6;
        let drop = if lane % 2 == 0 { 1.0 } else { -1.0 } * radius * 0.08;
        g.move_to(-bleed_x, y)
            .line_to(bend_x - drop.abs(), y)
            .line_to(bend_x, y + drop)
            .line_to(bleed_x, y + drop)
            .stroke(if lane == 1 { secondary } else { primary }, 1.5, 0.45);
        g.circle_fill(bend_x, y + drop, 3.0, secondary, 0.7);
        g.circle_stroke(-bleed_x * 0.55, y, 2.5, primary, 1.0, 0.5);
    }
}

/// 90: signal tower mast with radiating wave arcs on both sides.
fn signal_tower(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let base_y = radius * 0.45;
    let top_y = -radius * 0.3;
    g.move_to(-radius * 0.12, base_y).line_to(0.0, top_y).line_to(radius * 0.12, base_y).stroke(primary, 2.0, 0.6);
    for brace in 1..=3u32 {
        let y = base_y - (base_y - top_y) * (brace as f32 / 4.0);
        let half = radius * 0.12 * (1.0 - brace as f32 / 4.5);
        g.line(-half, y, half, y - radius * 0.06, primary, 1.0, 0.4);
    }
    g.circle_fill(0.0, top_y, radius * 0.03, secondary, 0.9);
    for side in [-1.0f32, 1.0] {
        for ring in 0..3u32 {
            let r = radius * (0.12 + ring as f32 * 0.13);
            let (start, end) = if side < 0.0 {
                (std::f32::consts::PI * 0.75, std::f32::consts::PI * 1.25)
            } else {
                (-std::f32::consts::PI * 0.25, std::f32::consts::PI * 0.25)
            };
            g.arc(0.0, top_y, r, start, end, false);
            g.stroke(if ring == 1 { secondary } else { primary }, 1.5, 0.45 - ring as f32 * 0.1);
        }
    }
}

/// 91: spiral staircase ascending as staggered tread/riser polylines.
fn spiral_stair(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let steps = 12u32;
    let start_angle = hash01(seed, 0, 487) * TAU;
    for i in 0..steps {
        let angle = start_angle + i as f32 * 0.42;
        let r = radius * (0.14 + i as f32 * 0.04);
        let x = angle.cos() * r;
        let y = radius * 0.4 - i as f32 * radius * 0.055;
        let tread = radius * 0.09;
        g.move_to(x, y).line_to(x + angle.cos() * tread, y + angle.sin() * tread * 0.4).stroke(
            if i % 3 == 0 { secondary } else { primary },
            2.0,
            0.55,
        );
        g.move_to(x + angle.cos() * tread, y + angle.sin() * tread * 0.4)
            .line_to(x + angle.cos() * tread, y + angle.sin() * tread * 0.4 - radius * 0.055)
            .stroke(primary, 1.0, 0.35);
    }
    g.line(0.0, radius * 0.45, 0.0, -radius * 0.35, primary, 2.0, 0.3);
}

/// 92: falling vertical streams of staggered length with splash arcs below.
fn waterfall_lines(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let streams = 9u32;
    for i in 0..streams {
        let x =
            -radius * 0.5 + (i as f32 / (streams - 1) as f32) * radius + (hash01(seed, i, 491) - 0.5) * radius * 0.05;
        let top_y = -radius * 0.6 + hash01(seed, i, 499) * radius * 0.15;
        let len = radius * (0.55 + hash01(seed, i, 503) * 0.35);
        g.line(
            x,
            top_y,
            x,
            top_y + len,
            if i % 3 == 0 { secondary } else { primary },
            if i % 3 == 0 { 2.0 } else { 1.0 },
            0.4 + (i % 3) as f32 * 0.08,
        );
    }
    for i in 0..5u32 {
        let x = -radius * 0.4 + i as f32 * radius * 0.2;
        g.arc(x, radius * 0.5, radius * 0.07, std::f32::consts::PI, TAU, false);
        g.stroke(secondary, 1.0, 0.4);
    }
}

/// 93: four-blade pinwheel with curved sails around a hub.
fn pinwheel(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let hub_r = radius * 0.05;
    for blade in 0..4u32 {
        let angle = blade as f32 / 4.0 * TAU + hash01(seed, 0, 509) * 0.5;
        let tip_r = radius * 0.5;
        let tx = angle.cos() * tip_r;
        let ty = angle.sin() * tip_r;
        let edge_angle = angle + 0.7;
        let color = if blade % 2 == 0 { primary } else { secondary };
        g.move_to(angle.cos() * hub_r, angle.sin() * hub_r)
            .quadratic_curve_to(edge_angle.cos() * tip_r * 0.55, edge_angle.sin() * tip_r * 0.55, tx, ty)
            .stroke(color, 2.0, 0.55);
        g.line(tx, ty, (angle + 0.45).cos() * tip_r * 0.62, (angle + 0.45).sin() * tip_r * 0.62, color, 1.5, 0.4);
    }
    g.circle_fill(0.0, 0.0, hub_r, secondary, 0.8);
    g.circle_stroke(0.0, 0.0, radius * 0.56, primary, 1.0, 0.15);
}

/// 94: falling drop above broken ripple arcs — nothing touches the edges.
fn ripple_drop(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let dx = (hash01(seed, 0, 521) - 0.5) * radius * 0.2;
    g.move_to(dx, -radius * 0.52);
    g.bezier_curve_to(dx + radius * 0.07, -radius * 0.36, dx + radius * 0.06, -radius * 0.3, dx, -radius * 0.27);
    g.bezier_curve_to(dx - radius * 0.06, -radius * 0.3, dx - radius * 0.07, -radius * 0.36, dx, -radius * 0.52);
    g.stroke(secondary, 2.0, 0.65);
    for ring in 0..4u32 {
        let r = radius * (0.14 + ring as f32 * 0.13);
        let y = radius * 0.25;
        let gap_at = hash01(seed, ring, 523) * TAU;
        g.arc(dx, y, r, gap_at, gap_at + TAU * 0.72, false);
        g.stroke(
            if ring % 2 == 0 { primary } else { secondary },
            if ring == 0 { 2.0 } else { 1.0 },
            0.5 - ring as f32 * 0.09,
        );
    }
    g.line(dx - radius * 0.05, radius * 0.2, dx - radius * 0.02, radius * 0.12, primary, 1.5, 0.5);
    g.line(dx + radius * 0.05, radius * 0.2, dx + radius * 0.02, radius * 0.12, primary, 1.5, 0.5);
}

/// 95: suspension bridge — sagging main cable, two towers, open deck line.
#[allow(clippy::too_many_arguments)]
fn suspension_bridge(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let _ = seed;
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let deck_y = radius * 0.3;
    let tower_x = radius * 0.34;
    let tower_top = -radius * 0.28;
    g.line(-bleed_x, deck_y, bleed_x, deck_y, primary, 2.0, 0.5);
    for side in [-1.0f32, 1.0] {
        let x = side * tower_x;
        g.line(x - radius * 0.03, deck_y, x - radius * 0.03, tower_top, primary, 2.0, 0.55);
        g.line(x + radius * 0.03, deck_y, x + radius * 0.03, tower_top, primary, 2.0, 0.55);
        g.line(
            x - radius * 0.04,
            tower_top + radius * 0.08,
            x + radius * 0.04,
            tower_top + radius * 0.08,
            secondary,
            1.5,
            0.45,
        );
    }
    g.move_to(-bleed_x, deck_y - radius * 0.1)
        .quadratic_curve_to(-tower_x, tower_top - radius * 0.06, -tower_x, tower_top)
        .stroke(secondary, 1.5, 0.5);
    g.move_to(-tower_x, tower_top)
        .quadratic_curve_to(0.0, deck_y - radius * 0.04, tower_x, tower_top)
        .stroke(secondary, 1.5, 0.5);
    g.move_to(tower_x, tower_top)
        .quadratic_curve_to(bleed_x, deck_y - radius * 0.1, bleed_x, deck_y - radius * 0.06)
        .stroke(secondary, 1.5, 0.5);
    for i in 1..7u32 {
        let t = i as f32 / 7.0;
        let x = -tower_x + t * tower_x * 2.0;
        let cable_y =
            (1.0 - t) * (1.0 - t) * tower_top + 2.0 * (1.0 - t) * t * (deck_y - radius * 0.04) + t * t * tower_top;
        g.line(x, cable_y, x, deck_y, primary, 1.0, 0.35);
    }
}

/// 96: magnetic field loops through two poles, mirrored top and bottom.
fn field_lines(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let pole_gap = radius * 0.2;
    for lop in 0..4u32 {
        let bulge = radius * (0.2 + lop as f32 * 0.16);
        for mirror in [-1.0f32, 1.0] {
            g.move_to(0.0, -pole_gap);
            g.bezier_curve_to(
                mirror * bulge,
                -pole_gap - radius * 0.1,
                mirror * bulge,
                pole_gap + radius * 0.1,
                0.0,
                pole_gap,
            );
            g.stroke(
                if lop % 2 == 0 { primary } else { secondary },
                if lop == 0 { 2.0 } else { 1.0 },
                0.5 - lop as f32 * 0.08,
            );
        }
    }
    g.circle_fill(0.0, -pole_gap, radius * 0.04, secondary, 0.85);
    g.circle_fill(0.0, pole_gap, radius * 0.04, primary, 0.85);
    g.line(-radius * 0.1, -pole_gap, radius * 0.1, -pole_gap, secondary, 1.5, 0.5);
    g.line(-radius * 0.1, pole_gap, radius * 0.1, pole_gap, primary, 1.5, 0.5);
}

/// 97: prism splitting one inbound beam into a fanned spectrum.
#[allow(clippy::too_many_arguments)]
fn prism_beam(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let _ = seed;
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let s = radius * 0.24;
    let top_y = -s * 0.7;
    let base_y = s * 0.55;
    g.move_to(0.0, top_y)
        .line_to(s * 0.8, base_y)
        .line_to(-s * 0.8, base_y)
        .line_to(0.0, top_y)
        .stroke(primary, 2.0, 0.6);
    g.move_to(0.0, top_y).line_to(s * 0.8, base_y).line_to(-s * 0.8, base_y).line_to(0.0, top_y).fill(primary, 0.06);
    let entry_x = -s * 0.35;
    let entry_y = s * 0.05;
    g.line(-bleed_x, entry_y + radius * 0.12, entry_x, entry_y, secondary, 2.5, 0.6);
    for ray in 0..4u32 {
        let exit_y = -radius * 0.1 + ray as f32 * radius * 0.09;
        g.line(
            s * 0.4,
            entry_y - radius * 0.05,
            bleed_x,
            exit_y,
            if ray == 1 { secondary } else { primary },
            1.5,
            0.45 - ray as f32 * 0.05,
        );
    }
}

/// 98: echo arcs bouncing between two unseen walls, offset per hop.
fn echo_arcs(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    for hop in 0..5u32 {
        let side = if hop % 2 == 0 { -1.0f32 } else { 1.0 };
        let cx = side * radius * 0.52;
        let cy = -radius * 0.35 + hop as f32 * radius * 0.18;
        let r = radius * (0.14 + hop as f32 * 0.045);
        let (start, end) = if side < 0.0 {
            (-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2)
        } else {
            (std::f32::consts::FRAC_PI_2, std::f32::consts::PI * 1.5)
        };
        g.arc(cx, cy, r, start, end, false);
        g.stroke(if hop % 2 == 0 { primary } else { secondary }, 2.0 - hop as f32 * 0.2, 0.55 - hop as f32 * 0.07);
        g.circle_fill(cx + if side < 0.0 { r } else { -r } * 0.4, cy + r * 0.6, 1.8, secondary, 0.5);
    }
}

/// 99: diamond kite with cross spars, tail bows and a long free string.
fn kite_string(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let kx = radius * 0.22 * if seed % 2 == 0 { 1.0 } else { -1.0 };
    let ky = -radius * 0.3;
    let kw = radius * 0.16;
    let kh = radius * 0.22;
    g.move_to(kx, ky - kh)
        .line_to(kx + kw, ky)
        .line_to(kx, ky + kh)
        .line_to(kx - kw, ky)
        .line_to(kx, ky - kh)
        .stroke(primary, 2.0, 0.6);
    g.line(kx, ky - kh, kx, ky + kh, secondary, 1.0, 0.4);
    g.line(kx - kw, ky, kx + kw, ky, secondary, 1.0, 0.4);
    g.move_to(kx, ky - kh)
        .line_to(kx + kw, ky)
        .line_to(kx, ky + kh)
        .line_to(kx - kw, ky)
        .line_to(kx, ky - kh)
        .fill(primary, 0.06);
    let mut bows = Vec::new();
    g.move_to(kx, ky + kh);
    let string_steps = 24u32;
    for i in 1..=string_steps {
        let t = i as f32 / string_steps as f32;
        let x = kx - t * radius * 0.5 + (t * std::f32::consts::PI * 2.2).sin() * radius * 0.08;
        let y = ky + kh + t * radius * 0.6;
        g.line_to(x, y);
        if i == 7 || i == 13 || i == 19 {
            bows.push((x, y));
        }
    }
    g.stroke(primary, 1.5, 0.5);
    for (x, y) in bows {
        let bow_s = radius * 0.035;
        g.move_to(x, y)
            .line_to(x - bow_s, y - bow_s)
            .line_to(x, y - bow_s * 0.3)
            .line_to(x + bow_s, y - bow_s)
            .line_to(x, y)
            .stroke(secondary, 1.0, 0.55);
    }
}
