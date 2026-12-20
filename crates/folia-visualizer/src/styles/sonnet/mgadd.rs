// Original sonnet/sonnetAdditionalShotMg.ts: the lightweight poster-motif variants 18-23,
// extending the deterministic MG library. Origin-centred shot-local space; the dispatch cascades
// into the themed, open-frame and extended families for the higher variant numbers.

use super::mgart::Graphics;
use super::mggeo::shot_bleed;

pub const ADDITIONAL_GEO_VARIANT_START: u32 = 18;
pub const ADDITIONAL_GEO_VARIANT_COUNT: u32 = 6;

/// drawAdditionalSonnetShotMg — false when the variant belongs to a later family.
#[allow(clippy::too_many_arguments)]
pub fn draw_additional(
    g: &mut Graphics,
    variant: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    match variant {
        18 => contour_atlas(g, radius, seed, primary, secondary),
        19 => radial_wave(g, radius, seed, primary, secondary),
        20 => transit_blueprint(g, radius, width, height, seed, primary, secondary),
        21 => chronograph(g, radius, seed, primary, secondary),
        22 => folded_ribbons(g, radius, width, height, seed, primary, secondary),
        23 => halftone_poster(g, radius, width, height, seed, primary, secondary),
        _ => {
            return super::mgthemed::draw_themed(g, variant, radius, width, height, seed, primary, secondary)
                || super::mgopen::draw_open(g, variant, radius, width, height, seed, primary, secondary)
                || super::mgext::draw_extended(g, variant, radius, width, height, seed, primary, secondary);
        }
    }
    true
}

/// Variant 18: rippled contour rings drifting sideways, plus a north-arrow-esque bracket.
fn contour_atlas(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let steps = 48u32;
    for ring in 0..8u32 {
        let base_radius = radius * (0.16 + ring as f32 * 0.075);
        for step in 0..=steps {
            let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
            let ripple = (angle * 3.0 + seed as f32 * 0.07 + ring as f32).sin() * radius * 0.018
                + (angle * 5.0 - seed as f32 * 0.03 + ring as f32 * 0.7).cos() * radius * 0.012;
            let x = angle.cos() * (base_radius + ripple) + (ring as f32 * 1.7).sin() * radius * 0.055;
            let y = angle.sin() * (base_radius + ripple) * 0.72 + (ring as f32 * 1.3).cos() * radius * 0.035;
            if step == 0 {
                g.move_to(x, y);
            } else {
                g.line_to(x, y);
            }
        }
        let major = ring % 3 == 0;
        g.stroke(if major { secondary } else { primary }, if major { 2.0 } else { 1.0 }, 0.2 + ring as f32 * 0.045);
    }
    g.move_to(-radius * 0.78, radius * 0.52)
        .line_to(-radius * 0.58, radius * 0.52)
        .line_to(-radius * 0.58, radius * 0.46)
        .line_to(-radius * 0.38, radius * 0.46)
        .stroke(primary, 3.0, 0.64);
}

/// Variant 19: radial signal bars of varying length around a thick hub ring.
fn radial_wave(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let bars = 64u32;
    for index in 0..bars {
        let angle = index as f32 / bars as f32 * std::f32::consts::TAU;
        let signal = 0.5 + 0.5 * (index as f32 * 1.83 + seed as f32 * 0.11).sin();
        let inner = radius * (0.29 + signal * 0.035);
        let outer = radius * (0.43 + signal * 0.21);
        g.line(
            angle.cos() * inner,
            angle.sin() * inner,
            angle.cos() * outer,
            angle.sin() * outer,
            if index % 8 == 0 { secondary } else { primary },
            if index % 8 == 0 { 3.0 } else { 1.0 },
            if index % 2 == 0 { 0.58 } else { 0.32 },
        );
    }
    g.circle_stroke(0.0, 0.0, radius * 0.24, primary, 5.0, 0.7);
    g.circle_stroke(0.0, 0.0, radius * 0.68, secondary, 1.0, 0.18);
    g.circle_stroke(0.0, 0.0, radius * 0.72, primary, 2.0, 0.12);
}

/// Variant 20: routed transit lines running off both edges, stations dotted along them.
#[allow(clippy::too_many_arguments)]
fn transit_blueprint(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let routes: [&[(f32, f32)]; 3] = [
        &[(-0.72, -0.38), (-0.38, -0.38), (-0.38, 0.08), (0.08, 0.08), (0.08, 0.52), (0.68, 0.52)],
        &[(-0.62, 0.58), (-0.62, 0.24), (-0.14, 0.24), (-0.14, -0.52), (0.5, -0.52), (0.5, -0.2), (0.74, -0.2)],
        &[(-0.78, -0.06), (-0.5, -0.06), (-0.5, -0.62), (0.24, -0.62), (0.24, 0.3), (0.72, 0.3)],
    ];
    for (route_index, route) in routes.iter().enumerate() {
        let first = route[0];
        let last = route[route.len() - 1];
        g.move_to(-bleed_x * direction, first.1 * radius);
        for &(x, y) in route.iter() {
            g.line_to(x * radius * direction, y * radius);
        }
        g.line_to(bleed_x * direction, last.1 * radius);
        g.stroke(
            if route_index == 1 { secondary } else { primary },
            if route_index == 0 { 5.0 } else { 2.0 },
            0.34 + route_index as f32 * 0.12,
        );
        for (point_index, &(x, y)) in route.iter().enumerate() {
            if point_index == 0 || point_index == route.len() - 1 || (point_index + route_index) % 2 == 0 {
                let px = x * radius * direction;
                let py = y * radius;
                g.circle_fill(
                    px,
                    py,
                    if point_index == 0 { 10.0 } else { 6.0 },
                    if point_index % 2 == 0 { primary } else { secondary },
                    0.72,
                );
                g.circle_stroke(px, py, if point_index == 0 { 16.0 } else { 11.0 }, primary, 1.0, 0.36);
            }
        }
    }
}

/// Variant 21: chronograph — concentric rings, tick bezel and two seed-fixed hands.
fn chronograph(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for (index, &scale) in [0.2f32, 0.38, 0.62].iter().enumerate() {
        g.circle_stroke(
            0.0,
            0.0,
            radius * scale,
            if index == 1 { secondary } else { primary },
            if index == 2 { 4.0 } else { 2.0 },
            0.3 + index as f32 * 0.13,
        );
    }
    for tick in 0..48u32 {
        let angle = tick as f32 / 48.0 * std::f32::consts::TAU;
        let outer = radius * 0.72;
        let inner = outer - radius * if tick % 4 == 0 { 0.11 } else { 0.045 };
        g.line(
            angle.cos() * inner,
            angle.sin() * inner,
            angle.cos() * outer,
            angle.sin() * outer,
            if tick % 4 == 0 { secondary } else { primary },
            if tick % 4 == 0 { 3.0 } else { 1.0 },
            0.5,
        );
    }
    let hand_angle = (seed % 60) as f32 / 60.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let second_angle = ((seed * 7) % 60) as f32 / 60.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    g.line(
        -hand_angle.cos() * radius * 0.12,
        -hand_angle.sin() * radius * 0.12,
        hand_angle.cos() * radius * 0.55,
        hand_angle.sin() * radius * 0.55,
        primary,
        6.0,
        0.74,
    );
    g.line(0.0, 0.0, second_angle.cos() * radius * 0.65, second_angle.sin() * radius * 0.65, secondary, 2.0, 0.72);
    g.circle_fill(0.0, 0.0, radius * 0.055, primary, 0.85);
}

/// Variant 22: wide folded ribbons weaving across the bleed in cubic beziers.
#[allow(clippy::too_many_arguments)]
fn folded_ribbons(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let (bleed_x, bleed_y) = shot_bleed(width, height, radius);
    for band in 0..5u32 {
        let y = (-0.5 + band as f32 * 0.25) * radius;
        let offset = if band % 2 == 0 { 1.0 } else { -1.0 } * direction;
        g.move_to(-bleed_x, y)
            .bezier_curve_to(
                -radius * 0.38,
                y - radius * 0.28 * offset,
                radius * 0.18,
                y + radius * 0.28 * offset,
                bleed_x,
                y,
            )
            .stroke(
                if band % 2 == 0 { primary } else { secondary },
                if band == 2 { 12.0 } else { 5.0 },
                0.24 + band as f32 * 0.08,
            );
        g.move_to(-bleed_x, y + radius * 0.055)
            .bezier_curve_to(
                -radius * 0.38,
                y - radius * 0.28 * offset + radius * 0.055,
                radius * 0.18,
                y + radius * 0.28 * offset + radius * 0.055,
                bleed_x,
                y + radius * 0.055,
            )
            .stroke(primary, 1.0, 0.3);
    }
    g.line(-radius * 0.34, -bleed_y, -radius * 0.34, -radius * 0.18, primary, 2.0, 0.18);
    g.line(radius * 0.34, radius * 0.18, radius * 0.34, bleed_y, primary, 2.0, 0.18);
}

/// Variant 23: halftone dot field pulsing toward the centre, with crop marks.
#[allow(clippy::too_many_arguments)]
fn halftone_poster(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let spacing = radius * 0.17;
    let (bleed_x, bleed_y) = shot_bleed(width, height, radius);
    let columns = ((bleed_x * 2.0) / spacing).ceil() as i32 + 2;
    let rows = ((bleed_y * 2.0) / spacing).ceil() as i32 + 2;
    for row in 0..rows {
        for column in 0..columns {
            // Upstream divides in floats: (columns - 1) / 2 is a half-integer for even counts.
            let x = (column as f32 - (columns - 1) as f32 / 2.0) * spacing;
            let y = (row as f32 - (rows - 1) as f32 / 2.0) * spacing;
            let distance = x.hypot(y) / radius;
            let pulse = 0.5 + 0.5 * (column as f32 * 0.9 + row as f32 * 1.4 + seed as f32 * 0.08).sin();
            let dot_radius = radius * (0.009 + (0.72 - distance).max(0.0) * 0.034 + pulse * 0.012);
            g.circle_fill(
                x,
                y,
                dot_radius,
                if (row + column) % 5 == 0 { secondary } else { primary },
                0.24 + pulse * 0.5,
            );
        }
    }
    g.line(-bleed_x, -bleed_y * 0.72, bleed_x, -bleed_y * 0.72, secondary, 2.0, 0.28);
    g.line(-bleed_x * 0.58, -bleed_y, -bleed_x * 0.58, bleed_y, primary, 1.0, 0.2);
}
