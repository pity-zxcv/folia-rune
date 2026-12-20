// Original sonnet/sonnetOpenFrameShotMg.ts: the twelve airy "open frame" backgrounds
// (variants 36-47). Text may sit outside the MG area, so none of these draw a closed hard
// boundary — arcs, brackets, rulers and fragments always stay open on at least one side.

use super::mgart::Graphics;

pub const OPEN_GEO_VARIANT_START: u32 = 36;
pub const OPEN_GEO_VARIANT_COUNT: u32 = 12;

const TAU: f32 = std::f32::consts::TAU;

fn rotate_point(x: f32, y: f32, angle: f32) -> (f32, f32) {
    (x * angle.cos() - y * angle.sin(), x * angle.sin() + y * angle.cos())
}

/// drawOpenSonnetShotMg — false when the variant lies outside 36-47.
#[allow(clippy::too_many_arguments)]
pub fn draw_open(
    g: &mut Graphics,
    variant: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let index = variant.wrapping_sub(OPEN_GEO_VARIANT_START);
    if index >= OPEN_GEO_VARIANT_COUNT {
        return false;
    }
    match index {
        0 => open_arc_brackets(g, width, height, radius, seed, primary, secondary),
        1 => dashed_orbits(g, radius, seed, primary, secondary),
        2 => open_fragments(g, radius, seed, primary, secondary),
        3 => horizon_bundles(g, width, height, seed, primary, secondary),
        4 => semi_wreath(g, radius, seed, primary, secondary),
        5 => side_rulers(g, width, height, seed, primary, secondary),
        6 => diagonal_stream(g, radius, seed, primary, secondary),
        7 => corner_petal_spray(g, width, height, radius, seed, primary, secondary),
        8 => dotted_windows(g, width, height, radius, seed, primary, secondary),
        9 => open_radar(g, radius, seed, primary, secondary),
        10 => brush_strokes(g, width, height, radius, seed, primary, secondary),
        _ => stitch_corners(g, width, height, radius, seed, primary, secondary),
    }
    true
}

/// Quarter arcs hugging four imaginary corners; nothing connects them.
#[allow(clippy::too_many_arguments)]
fn open_arc_brackets(
    g: &mut Graphics,
    width: f32,
    height: f32,
    radius: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let bx = width * 0.34;
    let by = height * 0.34;
    let arc_r = radius * 0.17;
    let corners = [
        (-bx, -by, std::f32::consts::PI, std::f32::consts::PI * 1.5),
        (bx, -by, -std::f32::consts::FRAC_PI_2, 0.0),
        (bx, by, 0.0, std::f32::consts::FRAC_PI_2),
        (-bx, by, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
    ];
    for (index, &(cx, cy, start, end)) in corners.iter().enumerate() {
        g.arc(cx, cy, arc_r, start, end, false);
        g.stroke(if index % 2 == 1 { secondary } else { primary }, 3.0, 0.6);
        g.arc(cx, cy, arc_r * 0.72, start, end, false);
        g.stroke(primary, 1.0, 0.3);
        g.line(cx - 5.0, cy, cx + 5.0, cy, primary, 1.0, 0.5);
        g.line(cx, cy - 5.0, cx, cy + 5.0, primary, 1.0, 0.5);
    }
    let dot_angle = (seed % 8) as f32 * TAU / 8.0;
    g.circle_fill(dot_angle.cos() * radius * 0.5, dot_angle.sin() * radius * 0.5, radius * 0.02, secondary, 0.7);
}

/// Concentric dashed orbits; every ring is broken into arcs with open gaps.
fn dashed_orbits(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for ring in 0..3u32 {
        let ring_radius = radius * (0.32 + ring as f32 * 0.18);
        let dashes = 12 + ring * 4;
        let offset = seed as f32 * 0.13 + ring as f32 * 0.7;
        let span = (TAU / dashes as f32) * 0.55;
        for dash in 0..dashes {
            let start = offset + dash as f32 / dashes as f32 * TAU;
            g.arc(0.0, 0.0, ring_radius, start, start + span, false);
            g.stroke(
                if ring == 1 { secondary } else { primary },
                if ring == 1 { 1.0 } else { 2.0 },
                0.28 + ring as f32 * 0.06,
            );
        }
    }
    let marker_angle = seed as f32 * 0.31;
    g.circle_fill(
        marker_angle.cos() * radius * 0.68,
        marker_angle.sin() * radius * 0.68,
        radius * 0.022,
        primary,
        0.75,
    );
    g.circle_fill(
        (marker_angle + std::f32::consts::PI).cos() * radius * 0.5,
        (marker_angle + std::f32::consts::PI).sin() * radius * 0.5,
        radius * 0.016,
        secondary,
        0.6,
    );
    g.circle_stroke(0.0, 0.0, radius * 0.05, primary, 1.5, 0.5);
}

/// Scattered three-sided square fragments; no pane is ever closed.
fn open_fragments(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for index in 0..5u32 {
        let angle = index as f32 / 5.0 * TAU + seed as f32 * 0.05;
        let distance = radius * (0.42 + ((seed + index * 7) % 30) as f32 / 100.0);
        let cx = angle.cos() * distance;
        let cy = angle.sin() * distance * 0.8;
        let size = radius * (0.07 + ((seed + index * 13) % 20) as f32 / 200.0);
        let rotation = seed as f32 * 0.11 + index as f32 * 0.9;
        let points = [
            rotate_point(-size, -size, rotation),
            rotate_point(size, -size, rotation),
            rotate_point(size, size, rotation),
            rotate_point(-size, size, rotation),
        ];
        g.move_to(cx + points[0].0, cy + points[0].1);
        for point in &points[1..] {
            g.line_to(cx + point.0, cy + point.1);
        }
        g.stroke(if index % 2 == 1 { secondary } else { primary }, 2.0, 0.5);
        if index == seed % 5 {
            g.circle_fill(cx, cy, size * 0.28, primary, 0.35);
        }
    }
}

/// Broken horizontal line bundles near the top and bottom, middle left empty.
fn horizon_bundles(g: &mut Graphics, width: f32, height: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let bundles = [(-height * 0.28, 1.0f32), (height * 0.3, -1.0)];
    for (bundle_index, &(base_y, drift)) in bundles.iter().enumerate() {
        for line in 0..3u32 {
            let y = base_y + line as f32 * 10.0 * drift;
            let break_at = width * ((((seed + line * 17 + bundle_index as u32 * 31) % 40) + 30) as f32 / 100.0 - 0.5);
            let gap_half = width * 0.045;
            let color = if line == 1 { secondary } else { primary };
            let width_ = if line == 1 { 2.0 } else { 1.0 };
            let alpha = 0.42 - line as f32 * 0.08;
            g.line(-width * 0.4, y, break_at - gap_half, y, color, width_, alpha);
            g.line(break_at + gap_half, y, width * 0.4, y, color, width_, alpha);
        }
        g.line(-width * 0.42, base_y, -width * 0.42 + 6.0, base_y, primary, 1.0, 0.4);
    }
    g.rect_fill(width * 0.36, -height * 0.28 - 3.0, width * 0.04, 6.0, secondary, 0.5);
}

/// A 270-degree wreath with radial leaf ticks and a deliberate opening.
fn semi_wreath(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let opening = (seed % 4) as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::PI / 8.0;
    let span = TAU * 0.75;
    let outer = radius * 0.58;
    let inner = radius * 0.5;
    g.arc(0.0, 0.0, outer, opening, opening + span, false);
    g.stroke(primary, 2.5, 0.55);
    g.arc(0.0, 0.0, inner, opening, opening + span, false);
    g.stroke(secondary, 1.0, 0.3);
    let ticks = 18u32;
    for index in 0..ticks {
        let angle = opening + index as f32 / ticks as f32 * span;
        g.line(
            angle.cos() * outer,
            angle.sin() * outer,
            angle.cos() * (outer + radius * 0.05),
            angle.sin() * (outer + radius * 0.05),
            primary,
            1.0,
            0.4,
        );
        if index % 6 == 0 {
            g.circle_fill(angle.cos() * inner, angle.sin() * inner, radius * 0.016, secondary, 0.6);
        }
    }
}

/// Two vertical ruler columns with ticks; the composition never closes top/bottom.
fn side_rulers(g: &mut Graphics, width: f32, height: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for side in [-1.0f32, 1.0] {
        let x = side * width * 0.36;
        g.line(x, -height * 0.3, x, height * 0.3, primary, 1.0, 0.35);
        for tick in 0..12u32 {
            let y = -height * 0.3 + tick as f32 / 11.0 * height * 0.6;
            let length = if tick % 4 == 0 { 18.0 } else { 9.0 };
            g.line(x, y, x - side * length, y, if tick % 4 == 0 { secondary } else { primary }, 1.0, 0.45);
        }
        let accent_y = -height * 0.3 + ((seed + if side > 0.0 { 5 } else { 0 }) % 11) as f32 / 11.0 * height * 0.6;
        g.rect_fill(if side > 0.0 { x } else { x - 4.0 }, accent_y - 4.0, 4.0, 8.0, secondary, 0.6);
    }
}

/// A diagonal bundle of parallel stream lines with two open diamonds.
fn diagonal_stream(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let angle = std::f32::consts::FRAC_PI_4 + (seed % 3) as f32 * (std::f32::consts::PI / 12.0);
    let dir_x = angle.cos();
    let dir_y = angle.sin();
    let normal_x = -dir_y;
    let normal_y = dir_x;
    for line in 0..7u32 {
        let offset = (line as f32 - 3.0) * radius * 0.16;
        let length = radius * (0.55 + ((seed + line * 29) % 40) as f32 / 100.0);
        let cx = normal_x * offset;
        let cy = normal_y * offset;
        g.line(
            cx - dir_x * length,
            cy - dir_y * length,
            cx + dir_x * length * 0.6,
            cy + dir_y * length * 0.6,
            if line == 3 { secondary } else { primary },
            if line == 3 { 2.0 } else { 1.0 },
            0.22 + line as f32 * 0.03,
        );
    }
    for (index, &offset) in [-radius * 0.16, radius * 0.16].iter().enumerate() {
        let cx = normal_x * offset + dir_x * radius * 0.1;
        let cy = normal_y * offset + dir_y * radius * 0.1;
        let size = radius * 0.07;
        let points = [
            rotate_point(0.0, -size, angle),
            rotate_point(size, 0.0, angle),
            rotate_point(0.0, size, angle),
            rotate_point(-size, 0.0, angle),
        ];
        g.move_to(cx + points[0].0, cy + points[0].1);
        for point in &points[1..] {
            g.line_to(cx + point.0, cy + point.1);
        }
        g.stroke(primary, 1.5, 0.55);
        if index == 0 {
            g.circle_fill(cx, cy, size * 0.22, secondary, 0.55);
        }
    }
}

/// Curved petal strokes spraying from two opposite corners only.
#[allow(clippy::too_many_arguments)]
fn corner_petal_spray(
    g: &mut Graphics,
    width: f32,
    height: f32,
    radius: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let sign = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let corners = [
        (-sign * width * 0.28, -height * 0.26, 1.0f32.atan2(sign)),
        (sign * width * 0.28, height * 0.26, (-1.0f32).atan2(-sign)),
    ];
    for (corner_index, &(cx, cy, base)) in corners.iter().enumerate() {
        for petal in 0..5u32 {
            let spread = (petal as f32 - 2.0) * 0.3;
            let angle = base + spread;
            let length = radius * (0.3 - (petal as f32 - 2.0).abs() * 0.045);
            let end_x = cx + angle.cos() * length;
            let end_y = cy + angle.sin() * length;
            let ctrl_x = cx + (angle + 0.35).cos() * length * 0.55;
            let ctrl_y = cy + (angle + 0.35).sin() * length * 0.55;
            g.move_to(cx, cy).quadratic_curve_to(ctrl_x, ctrl_y, end_x, end_y).stroke(
                if petal == 2 { secondary } else { primary },
                if petal == 2 { 2.0 } else { 1.0 },
                0.4,
            );
        }
        if corner_index == 0 {
            g.circle_fill(cx, cy, radius * 0.02, primary, 0.6);
        }
    }
}

/// A sparse dotted field with three open corner-window brackets.
#[allow(clippy::too_many_arguments)]
fn dotted_windows(
    g: &mut Graphics,
    width: f32,
    height: f32,
    radius: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let columns = 7u32;
    let rows = 5u32;
    for row in 0..rows {
        for column in 0..columns {
            if (row * columns + column + seed) % 5 == 0 {
                continue;
            }
            let x = (column as f32 - (columns - 1) as f32 / 2.0) * width * 0.11;
            let y = (row as f32 - (rows - 1) as f32 / 2.0) * height * 0.14;
            g.circle_fill(x, y, 1.5, primary, 0.35);
        }
    }
    let arm = radius * 0.1;
    for window in 0..3u32 {
        let cell_x = (((seed + window * 2) % columns) as f32 - (columns - 1) as f32 / 2.0) * width * 0.11;
        let cell_y = (((seed + window * 3 + 1) % rows) as f32 - (rows - 1) as f32 / 2.0) * height * 0.14;
        let flip_x = if (seed + window) % 2 == 0 { 1.0f32 } else { -1.0 };
        let flip_y = if (seed + window * 2) % 2 == 0 { 1.0f32 } else { -1.0 };
        g.move_to(cell_x + flip_x * arm, cell_y)
            .line_to(cell_x, cell_y)
            .line_to(cell_x, cell_y + flip_y * arm)
            .stroke(secondary, 2.0, 0.6);
    }
}

/// Open 200-degree radar arcs with a sweep line and an unclosed target mark.
fn open_radar(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let span = TAU * 0.56;
    for ring in 0..3u32 {
        let ring_radius = radius * (0.3 + ring as f32 * 0.18);
        let start = seed as f32 * 0.1 + ring as f32 * 0.9;
        g.arc(0.0, 0.0, ring_radius, start, start + span, false);
        g.stroke(
            if ring == 1 { secondary } else { primary },
            if ring == 1 { 2.0 } else { 1.0 },
            0.35 + ring as f32 * 0.06,
        );
    }
    let sweep = seed as f32 * 0.07;
    g.line(0.0, 0.0, sweep.cos() * radius * 0.66, sweep.sin() * radius * 0.66, primary, 1.5, 0.5);
    let lock_angle = sweep + 0.8;
    let lock_x = lock_angle.cos() * radius * 0.48;
    let lock_y = lock_angle.sin() * radius * 0.48;
    let tick = radius * 0.04;
    g.move_to(lock_x - tick * 2.0, lock_y - tick)
        .line_to(lock_x - tick * 2.0, lock_y - tick * 2.0)
        .line_to(lock_x - tick, lock_y - tick * 2.0)
        .stroke(secondary, 1.5, 0.7);
    g.move_to(lock_x + tick * 2.0, lock_y + tick)
        .line_to(lock_x + tick * 2.0, lock_y + tick * 2.0)
        .line_to(lock_x + tick, lock_y + tick * 2.0)
        .stroke(secondary, 1.5, 0.7);
    g.circle_fill(0.0, 0.0, radius * 0.018, primary, 0.8);
    g.circle_fill(lock_x, lock_y, radius * 0.014, secondary, 0.7);
}

/// Oversized tapered brush bars scattered loosely, paired with open squares.
#[allow(clippy::too_many_arguments)]
fn brush_strokes(
    g: &mut Graphics,
    width: f32,
    height: f32,
    radius: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    for stroke_index in 0..4u32 {
        let horizontal = stroke_index % 2 == 0;
        let along = (((seed + stroke_index * 23) % 50) as f32 / 100.0 - 0.25) * if horizontal { width } else { height };
        let across = (((seed + stroke_index * 41) % 60) as f32 / 100.0 - 0.3) * if horizontal { height } else { width };
        let length = radius * (0.3 + ((seed + stroke_index * 7) % 25) as f32 / 100.0);
        let x1 = if horizontal { along - length } else { across };
        let y1 = if horizontal { across } else { along - length };
        let x2 = if horizontal { along + length } else { across };
        let y2 = if horizontal { across } else { along + length };
        g.line(x1, y1, x2, y2, if stroke_index == 1 { secondary } else { primary }, radius * 0.04, 0.22);
        g.move_to(x1, y1 + if horizontal { radius * 0.035 } else { 0.0 })
            .line_to(if horizontal { x2 * 0.6 } else { x2 }, if horizontal { y2 + radius * 0.035 } else { y2 * 0.6 })
            .stroke(primary, radius * 0.012, 0.45);
    }
    let size = radius * 0.05;
    let anchor_x = width * 0.3;
    let anchor_y = -height * 0.3;
    g.move_to(anchor_x - size, anchor_y - size)
        .line_to(anchor_x + size, anchor_y - size)
        .line_to(anchor_x + size, anchor_y + size)
        .stroke(secondary, 1.5, 0.6);
    g.rect_fill(-anchor_x - size / 2.0, -anchor_y - size / 2.0, size, size, primary, 0.4);
}

/// Stitch-dashed L corners far apart plus a dotted center crosshair.
#[allow(clippy::too_many_arguments)]
fn stitch_corners(
    g: &mut Graphics,
    width: f32,
    height: f32,
    radius: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let arm = radius * 0.18;
    let dash = radius * 0.03;
    let corners = [
        (-width * 0.39, -height * 0.36, 1.0f32, 1.0f32),
        (width * 0.39, -height * 0.36, -1.0, 1.0),
        (width * 0.39, height * 0.36, -1.0, -1.0),
        (-width * 0.39, height * 0.36, 1.0, -1.0),
    ];
    for (index, &(cx, cy, sx, sy)) in corners.iter().enumerate() {
        let mut offset = 0.0f32;
        while offset + dash <= arm {
            let color = if index % 2 == 1 { secondary } else { primary };
            g.line(cx + sx * offset, cy, cx + sx * (offset + dash), cy, color, 2.0, 0.5);
            g.line(cx, cy + sy * offset, cx, cy + sy * (offset + dash), color, 2.0, 0.5);
            offset += dash * 2.0;
        }
    }
    let cross_arm = radius * 0.09;
    let mut offset = -cross_arm;
    while offset + dash * 0.6 <= cross_arm {
        g.line(offset, 0.0, offset + dash * 0.6, 0.0, primary, 1.0, 0.4);
        g.line(0.0, offset, 0.0, offset + dash * 0.6, primary, 1.0, 0.4);
        offset += dash * 1.2;
    }
    g.circle_fill(0.0, 0.0, radius * 0.012, secondary, 0.7);
    let accent = corners[(seed % 4) as usize];
    g.circle_fill(accent.0 + accent.2 * arm, accent.1, radius * 0.014, primary, 0.6);
}
