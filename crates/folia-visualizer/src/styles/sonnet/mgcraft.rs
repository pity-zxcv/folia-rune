// Original sonnet/sonnetShotMgCraft.ts: ten craft-themed extended backgrounds (geo variants
// 76-85): paper, textile and knot motifs. Weaves and knots use gaps instead of masks to suggest
// over/under crossings — no clip rectangles anywhere in this range.

use super::mgart::Graphics;
use super::mghud::hash01;

const TAU: f32 = std::f32::consts::TAU;

pub const CRAFT_GEO_VARIANT_COUNT: u32 = 10;
pub const CRAFT_GEO_VARIANT_START: u32 = 28;

/// The craft slice of the extended drawer table — global indexes 28-37 of the 48-99 range.
#[allow(clippy::too_many_arguments)]
pub fn draw_craft(
    g: &mut Graphics,
    index: u32,
    radius: f32,
    _width: f32,
    _height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let Some(local) = index.checked_sub(CRAFT_GEO_VARIANT_START) else { return false };
    if local >= CRAFT_GEO_VARIANT_COUNT {
        return false;
    }
    match local {
        0 => origami_crane(g, radius, seed, primary, secondary),
        1 => paper_plane_trail(g, radius, seed, primary, secondary),
        2 => weave_band(g, radius, seed, primary, secondary),
        3 => knot_loop(g, radius, seed, primary, secondary),
        4 => stitch_sampler(g, radius, seed, primary, secondary),
        5 => folded_fan(g, radius, seed, primary, secondary),
        6 => ribbon_curl(g, radius, seed, primary, secondary),
        7 => patchwork_trio(g, radius, seed, primary, secondary),
        8 => dreamcatcher(g, radius, seed, primary, secondary),
        _ => tassel_drop(g, radius, seed, primary, secondary),
    }
    true
}

/// 76: faceted origami crane in line art with two lightly filled folds.
fn origami_crane(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let s = radius * 0.34;
    g.move_to(0.0, -s * 0.3)
        .line_to(direction * s * 0.5, 0.0)
        .line_to(0.0, s * 0.35)
        .line_to(-direction * s * 0.5, 0.0)
        .line_to(0.0, -s * 0.3)
        .stroke(primary, 2.0, 0.6);
    g.move_to(0.0, -s * 0.3)
        .line_to(-direction * s * 0.15, -s * 0.95)
        .line_to(direction * s * 0.28, -s * 0.1)
        .stroke(primary, 1.5, 0.5);
    g.move_to(0.0, -s * 0.3)
        .line_to(-direction * s * 0.15, -s * 0.95)
        .line_to(-direction * s * 0.42, s * 0.02)
        .fill(primary, 0.07);
    g.move_to(direction * s * 0.5, 0.0)
        .line_to(direction * s * 0.78, -s * 0.62)
        .line_to(direction * s * 0.98, -s * 0.5)
        .stroke(secondary, 1.5, 0.6);
    g.line(-direction * s * 0.5, 0.0, -direction * s * 0.85, -s * 0.5, primary, 1.5, 0.5);
    g.line(0.0, -s * 0.3, 0.0, s * 0.35, secondary, 1.0, 0.3);
    g.line(-direction * s * 0.5, 0.0, direction * s * 0.5, 0.0, secondary, 1.0, 0.3);
}

/// 77: paper plane with a segmented looping trail behind it.
fn paper_plane_trail(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let px = radius * 0.4 * direction;
    let py = -radius * 0.28;
    let s = radius * 0.16;
    g.move_to(px + direction * s, py)
        .line_to(px - direction * s * 0.8, py - s * 0.55)
        .line_to(px - direction * s * 0.35, py)
        .line_to(px + direction * s, py)
        .stroke(primary, 2.0, 0.65);
    g.move_to(px + direction * s, py)
        .line_to(px - direction * s * 0.35, py)
        .line_to(px - direction * s * 0.8, py + s * 0.4)
        .stroke(secondary, 1.5, 0.5);
    for seg in 0..3u32 {
        let start = std::f32::consts::PI * (0.1 + seg as f32 * 0.55);
        g.arc(
            px - direction * radius * 0.35,
            py + radius * 0.3,
            radius * (0.34 + seg as f32 * 0.06),
            start,
            start + std::f32::consts::PI * 0.4,
            false,
        );
        g.stroke(if seg == 1 { secondary } else { primary }, 1.5, 0.45 - seg as f32 * 0.08);
    }
}

/// 78: woven band — vertical strips pass over/under two horizontals via gaps.
fn weave_band(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let band_y = [-radius * 0.12, radius * 0.12];
    let strips = 7u32;
    for (row, &y) in band_y.iter().enumerate() {
        for i in 0..strips {
            let x0 = -radius * 0.63 + i as f32 * radius * 0.18;
            let color = if row == 0 { primary } else { secondary };
            if (i + row as u32) % 2 == 0 {
                g.line(x0 + radius * 0.02, y, x0 + radius * 0.16, y, color, 5.0, 0.4);
            } else {
                g.line(x0 - radius * 0.05, y, x0 + radius * 0.02, y, color, 5.0, 0.4);
                g.line(x0 + radius * 0.16, y, x0 + radius * 0.23, y, color, 5.0, 0.4);
            }
        }
    }
    for i in 0..strips {
        let x = -radius * 0.54 + i as f32 * radius * 0.18;
        let over_row = (i % 2) as usize;
        let y = band_y[over_row];
        g.line(x, y - radius * 0.05, x, y + radius * 0.05, primary, 6.0, 0.6);
        g.line(x, band_y[1 - over_row] - radius * 0.03, x, band_y[1 - over_row] + radius * 0.03, secondary, 2.0, 0.3);
    }
}

/// 79: figure-eight knot drawn in segments with crossing gaps for over/under.
fn knot_loop(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let s = radius * 0.34;
    g.move_to(0.0, 0.0);
    g.bezier_curve_to(-s * 0.9, -s * 0.9, -s * 1.5, -s * 0.2, -s * 0.8, s * 0.28);
    g.stroke(primary, 3.0, 0.6);
    g.move_to(-s * 0.62, s * 0.34);
    g.bezier_curve_to(-s * 0.3, s * 0.44, -s * 0.12, s * 0.2, 0.0, 0.0);
    g.stroke(primary, 3.0, 0.6);
    g.move_to(s * 0.12, -s * 0.08);
    g.bezier_curve_to(s * 0.6, -s * 0.6, s * 1.4, -s * 0.3, s * 0.9, s * 0.2);
    g.stroke(secondary, 3.0, 0.6);
    g.move_to(s * 0.72, s * 0.26);
    g.bezier_curve_to(s * 0.4, s * 0.4, s * 0.05, s * 0.14, -s * 0.06, s * 0.04);
    g.stroke(secondary, 3.0, 0.6);
    g.move_to(0.0, 0.0)
        .bezier_curve_to(-s * 0.2, s * 0.5, -s * 0.4, s * 0.8, -s * 0.3, s * 1.1)
        .stroke(primary, 2.0, 0.4);
    g.move_to(s * 0.06, -s * 0.02)
        .bezier_curve_to(s * 0.3, -s * 0.5, s * 0.5, -s * 0.8, s * 0.42, -s * 1.05)
        .stroke(secondary, 2.0, 0.4);
}

/// 80: cross-stitch sampler rows that fade toward the edges.
fn stitch_sampler(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let stitch = |g: &mut Graphics, x: f32, y: f32, size: f32, color: [f32; 3], alpha: f32| {
        g.line(x - size, y - size, x + size, y + size, color, 1.5, alpha);
        g.line(x + size, y - size, x - size, y + size, color, 1.5, alpha);
    };
    for row in 0..4u32 {
        let y = -radius * 0.36 + row as f32 * radius * 0.24;
        // JS keeps `count` fractional (5.5/6.5/6.5/5.5): the `i < count` loop then runs the
        // ceiling number of stitches and the centering math uses the fractional value.
        let count = 7.0 - (row as f32 - 1.5).abs();
        let mut i = 0u32;
        while (i as f32) < count {
            let x = (i as f32 - (count - 1.0) / 2.0) * radius * 0.16 + (row % 2) as f32 * radius * 0.08;
            let edge_fade = 1.0 - (i as f32 - (count - 1.0) / 2.0).abs() / (count / 2.0 + 0.5);
            stitch(
                g,
                x,
                y,
                4.0 + (row % 2) as f32,
                if (i + row) % 3 == 0 { secondary } else { primary },
                0.25 + edge_fade * 0.4,
            );
            i += 1;
        }
    }
}

/// 81: folded fan — ribs from a pivot, double guard arc, open at the top.
fn folded_fan(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let pivot_y = radius * 0.42;
    let ribs = 11u32;
    let spread = std::f32::consts::PI * 0.9;
    for i in 0..ribs {
        let angle = -std::f32::consts::FRAC_PI_2 - spread / 2.0 + (i as f32 / (ribs - 1) as f32) * spread;
        let len = radius * (0.5 + ((i as f32 / (ribs - 1) as f32) * std::f32::consts::PI).sin() * 0.12);
        g.line(
            0.0,
            pivot_y,
            angle.cos() * len,
            pivot_y + angle.sin() * len,
            if i % 2 == 0 { primary } else { secondary },
            if i == 5 { 2.5 } else { 1.5 },
            0.5,
        );
    }
    g.arc(
        0.0,
        pivot_y,
        radius * 0.5,
        -std::f32::consts::FRAC_PI_2 - spread / 2.0,
        -std::f32::consts::FRAC_PI_2 + spread / 2.0,
        false,
    );
    g.stroke(primary, 2.0, 0.45);
    g.arc(
        0.0,
        pivot_y,
        radius * 0.58,
        -std::f32::consts::FRAC_PI_2 - spread / 2.0 + 0.06,
        -std::f32::consts::FRAC_PI_2 + spread / 2.0 - 0.06,
        false,
    );
    g.stroke(secondary, 1.0, 0.3);
    g.circle_fill(0.0, pivot_y, radius * 0.03, secondary, 0.8);
}

/// 82: curling gift ribbon — sampled spiral with a parallel echo stroke.
fn ribbon_curl(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let cx = radius * 0.15 * if seed % 2 == 0 { 1.0 } else { -1.0 };
    let start = hash01(seed, 0, 449) * TAU;
    for echo in 0..2u32 {
        let offset = echo as f32 * radius * 0.035;
        g.move_to(cx + start.cos() * radius * 0.06, -radius * 0.1 + start.sin() * radius * 0.06 + offset);
        let steps = 64u32;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let angle = start + t * TAU * 2.4;
            let r = radius * (0.06 + t * 0.42);
            g.line_to(cx + angle.cos() * r, -radius * 0.1 + angle.sin() * r * 0.8 + offset);
        }
        g.stroke(
            if echo == 0 { primary } else { secondary },
            if echo == 0 { 3.0 } else { 1.0 },
            if echo == 0 { 0.55 } else { 0.3 },
        );
    }
    let end_angle = start + TAU * 2.4;
    let ex = cx + end_angle.cos() * radius * 0.48;
    let ey = -radius * 0.1 + end_angle.sin() * radius * 0.38;
    g.move_to(ex, ey)
        .quadratic_curve_to(ex + radius * 0.1, ey - radius * 0.12, ex + radius * 0.16, ey - radius * 0.04)
        .stroke(primary, 2.0, 0.5);
}

/// 83: three overlapping patchwork triangles with hand-built inner stripes.
fn patchwork_trio(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let configs = [
        (-radius * 0.22, -radius * 0.05, radius * 0.3, true),
        (radius * 0.18, -radius * 0.12, radius * 0.24, false),
        (radius * 0.05, radius * 0.2, radius * 0.2, true),
    ];
    for (index, &(x, y, s, up)) in configs.iter().enumerate() {
        let top_y = if up { y - s * 0.6 } else { y };
        let base_y = if up { y + s * 0.4 } else { y + s };
        g.move_to(x, top_y).line_to(x + s * 0.55, base_y).line_to(x - s * 0.55, base_y).line_to(x, top_y).stroke(
            if index == 1 { secondary } else { primary },
            2.0,
            0.55,
        );
        for stripe in 1..=3u32 {
            let t = stripe as f32 / 4.0;
            let sy = top_y + (base_y - top_y) * t;
            let half = s * 0.55 * if up { t } else { 1.0 - t };
            g.line(x - half, sy, x + half, sy, if index == 1 { primary } else { secondary }, 1.0, 0.35);
        }
    }
}

/// 84: dreamcatcher — ring, radial web to an off-center hub, hanging feathers.
fn dreamcatcher(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let ring_r = radius * 0.32;
    let cy = -radius * 0.12;
    g.circle_stroke(0.0, cy, ring_r, primary, 2.0, 0.6);
    let hub_x = radius * 0.05;
    let hub_y = cy - radius * 0.03;
    for i in 0..8u32 {
        let angle = i as f32 / 8.0 * TAU + 0.2;
        let rim_x = angle.cos() * ring_r * 0.92;
        let rim_y = cy + angle.sin() * ring_r * 0.92;
        g.line(rim_x, rim_y, hub_x, hub_y, if i % 2 == 0 { primary } else { secondary }, 1.0, 0.4);
    }
    g.circle_stroke(hub_x, hub_y, radius * 0.035, secondary, 1.5, 0.6);
    for i in -1i32..=1 {
        let sx = i as f32 * ring_r * 0.55;
        let top_y = cy + (ring_r * ring_r - sx * sx).max(0.0).sqrt();
        let len = radius * (0.22 + (1 - i.abs()) as f32 * 0.12 + hash01(seed, (i + 1) as u32, 457) * 0.06);
        g.line(sx, top_y, sx, top_y + len, primary, 1.0, 0.45);
        let feather_y = top_y + len;
        g.line(sx, feather_y, sx, feather_y + radius * 0.12, secondary, 1.5, 0.55);
        for barb in 1..=3u32 {
            let by = feather_y + barb as f32 * radius * 0.03;
            let bl = radius * 0.04 * (1.0 - barb as f32 * 0.18);
            g.line(sx, by, sx - bl, by + radius * 0.02, secondary, 1.0, 0.4);
            g.line(sx, by, sx + bl, by + radius * 0.02, secondary, 1.0, 0.4);
        }
    }
}

/// 85: tassel curtain — staggered hanging threads with bead tips from a short bar.
fn tassel_drop(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let bar_y = -radius * 0.4;
    g.line(-radius * 0.3, bar_y, radius * 0.3, bar_y, primary, 2.0, 0.4);
    let threads = 7u32;
    for i in 0..threads {
        let x = -radius * 0.27 + i as f32 * radius * 0.09;
        let len = radius * (0.3 + hash01(seed, i, 461) * 0.35);
        let sway = (hash01(seed, i, 463) - 0.5) * radius * 0.08;
        g.move_to(x, bar_y).quadratic_curve_to(x + sway, bar_y + len * 0.6, x + sway * 0.6, bar_y + len).stroke(
            if i % 2 == 0 { primary } else { secondary },
            1.5,
            0.45,
        );
        g.circle_fill(x + sway * 0.6, bar_y + len + 3.0, 2.5, if i % 3 == 0 { secondary } else { primary }, 0.6);
    }
}
