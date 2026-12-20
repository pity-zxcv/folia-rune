// Original sonnet/sonnetShotMgMarine.ts: ten marine extended backgrounds (geo variants 58-67).
// Open compositions only: wave rows and currents bleed past the viewport, shells and coral stay
// unframed, and every stroke is its own command for staggered growth.

use super::mgart::Graphics;
use super::mggeo::shot_bleed;
use super::mghud::hash01;

const TAU: f32 = std::f32::consts::TAU;

pub const MARINE_GEO_VARIANT_COUNT: u32 = 10;
pub const MARINE_GEO_VARIANT_START: u32 = 10;

/// The marine slice of the extended drawer table — global indexes 10-19 of the 48-99 range.
#[allow(clippy::too_many_arguments)]
pub fn draw_marine(
    g: &mut Graphics,
    index: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let Some(local) = index.checked_sub(MARINE_GEO_VARIANT_START) else { return false };
    if local >= MARINE_GEO_VARIANT_COUNT {
        return false;
    }
    match local {
        0 => wave_scrolls(g, radius, width, height, seed, primary, secondary),
        1 => nautilus(g, radius, seed, primary, secondary),
        2 => coral_branch(g, radius, seed, primary, secondary),
        3 => lighthouse_beam(g, radius, seed, primary, secondary),
        4 => compass_rose(g, radius, seed, primary, secondary),
        5 => sail_regatta(g, radius, seed, primary, secondary),
        6 => bubble_rise(g, radius, seed, primary, secondary),
        7 => tide_pools(g, radius, seed, primary, secondary),
        8 => seaweed_sway(g, radius, seed, primary, secondary),
        _ => deep_current(g, radius, width, height, seed, primary, secondary),
    }
    true
}

/// 58: rows of repeating wave-crest arcs across the full bleed width.
#[allow(clippy::too_many_arguments)]
fn wave_scrolls(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    for row in 0..4u32 {
        let y = -radius * 0.3 + row as f32 * radius * 0.22;
        let crest_r = radius * 0.1;
        let step = crest_r * 2.1;
        let count = ((bleed_x * 2.0) / step).ceil() as u32;
        for i in 0..count {
            let x = -bleed_x + i as f32 * step + (row % 2) as f32 * crest_r;
            g.arc(x, y, crest_r, std::f32::consts::PI, TAU, false);
            g.stroke(
                if (i + row) % 3 == 0 { secondary } else { primary },
                if row == 1 { 2.0 } else { 1.0 },
                0.42 - row as f32 * 0.06,
            );
        }
    }
    for i in 0..6u32 {
        g.circle_fill(
            (hash01(seed, i, 263) - 0.5) * bleed_x * 1.4,
            -radius * 0.55 + hash01(seed, i, 269) * radius * 0.25,
            1.6,
            secondary,
            0.4,
        );
    }
}

/// 59: nautilus shell — sampled log spiral with chamber dividers, open outer tip.
fn nautilus(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let turns = 2.6f32;
    let steps = 90u32;
    let start_angle = hash01(seed, 0, 271) * TAU;
    g.move_to(start_angle.cos() * radius * 0.04, start_angle.sin() * radius * 0.04);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let angle = start_angle + t * turns * TAU;
        let r = radius * (0.04 + t * 0.5);
        g.line_to(angle.cos() * r, angle.sin() * r * 0.94);
    }
    g.stroke(primary, 2.5, 0.65);
    for i in 1..=8u32 {
        let t = i as f32 / 9.0;
        let angle = start_angle + t * turns * TAU;
        let r = radius * (0.04 + t * 0.5);
        g.line(
            angle.cos() * r * 0.55,
            angle.sin() * r * 0.52,
            angle.cos() * r,
            angle.sin() * r * 0.94,
            secondary,
            1.0,
            0.35,
        );
    }
    g.circle_stroke(0.0, 0.0, radius * 0.05, primary, 1.5, 0.5);
}

/// One forked coral limb, recursing into two smaller limbs while depth allows.
#[allow(clippy::too_many_arguments)]
fn coral_fork(
    g: &mut Graphics,
    seed: u32,
    x: f32,
    y: f32,
    angle: f32,
    len: f32,
    width: f32,
    depth: u32,
    limb: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let ex = x + angle.cos() * len;
    let ey = y + angle.sin() * len;
    g.move_to(x, y)
        .quadratic_curve_to(x + (angle + 0.3).cos() * len * 0.5, y + (angle + 0.3).sin() * len * 0.5, ex, ey)
        .stroke(if depth == 0 { secondary } else { primary }, width, 0.6 - depth as f32 * 0.12);
    g.circle_fill(ex, ey, width * 0.9, secondary, 0.5);
    if depth < 2 {
        let spread = 0.55 + hash01(seed, limb, 277) * 0.3;
        coral_fork(
            g,
            seed,
            ex,
            ey,
            angle - spread,
            len * 0.62,
            (width - 1.0).max(1.0),
            depth + 1,
            limb * 2 + 1,
            primary,
            secondary,
        );
        coral_fork(
            g,
            seed,
            ex,
            ey,
            angle + spread * 0.8,
            len * 0.68,
            (width - 1.0).max(1.0),
            depth + 1,
            limb * 2 + 2,
            primary,
            secondary,
        );
    }
}

/// 60: coral branch grown from the bottom with forked limbs and tip buds.
fn coral_branch(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let base_x = if seed % 2 == 0 { -1.0f32 } else { 1.0 } * radius * 0.12;
    coral_fork(
        g,
        seed,
        base_x,
        radius * 0.62,
        -std::f32::consts::FRAC_PI_2,
        radius * 0.34,
        3.0,
        0,
        0,
        primary,
        secondary,
    );
    for i in 0..5u32 {
        g.circle_fill(
            base_x + (hash01(seed, i, 281) - 0.5) * radius * 0.9,
            radius * (0.3 + hash01(seed, i, 283) * 0.3),
            1.8,
            primary,
            0.35,
        );
    }
}

/// 61: lighthouse on a low rock, twin light beams fanning out, open sea arcs.
fn lighthouse_beam(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let bx = -radius * 0.3 * direction;
    let base_y = radius * 0.42;
    g.move_to(bx - radius * 0.09, base_y)
        .line_to(bx - radius * 0.05, base_y - radius * 0.42)
        .line_to(bx + radius * 0.05, base_y - radius * 0.42)
        .line_to(bx + radius * 0.09, base_y)
        .stroke(primary, 2.0, 0.6);
    g.rect_stroke(bx - radius * 0.07, base_y - radius * 0.52, radius * 0.14, radius * 0.1, primary, 1.5, 0.55);
    g.circle_fill(bx, base_y - radius * 0.47, radius * 0.025, secondary, 0.9);
    for beam in 0..2u32 {
        let spread = radius * (0.1 + beam as f32 * 0.12);
        let alpha = 0.4 - beam as f32 * 0.1;
        g.line(
            bx,
            base_y - radius * 0.47,
            bx + direction * radius * 0.85,
            base_y - radius * 0.47 - spread,
            secondary,
            1.5,
            alpha,
        );
        g.line(
            bx,
            base_y - radius * 0.47,
            bx + direction * radius * 0.85,
            base_y - radius * 0.47 + spread,
            secondary,
            1.5,
            alpha,
        );
    }
    for i in 0..5u32 {
        let x = -radius * 0.6 + i as f32 * radius * 0.3;
        g.arc(x, radius * 0.56, radius * 0.1, std::f32::consts::PI, TAU, false);
        g.stroke(primary, 1.0, 0.35);
    }
}

/// 62: compass rose with long cardinal needles and a partial degree arc.
fn compass_rose(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let rose_r = radius * 0.42;
    for i in 0..8u32 {
        let angle = i as f32 / 8.0 * TAU - std::f32::consts::FRAC_PI_2;
        let long = i % 2 == 0;
        let len = if long { rose_r } else { rose_r * 0.55 };
        let half_width = if long { 0.09 } else { 0.06 };
        let tx = angle.cos() * len;
        let ty = angle.sin() * len;
        let lx = (angle + half_width).cos() * rose_r * 0.16;
        let ly = (angle + half_width).sin() * rose_r * 0.16;
        let rx = (angle - half_width).cos() * rose_r * 0.16;
        let ry = (angle - half_width).sin() * rose_r * 0.16;
        g.move_to(lx, ly).line_to(tx, ty).line_to(rx, ry).stroke(
            if long { primary } else { secondary },
            if long { 2.0 } else { 1.0 },
            if long { 0.65 } else { 0.45 },
        );
        if long && i % 4 == 0 {
            g.move_to(lx, ly).line_to(tx, ty).line_to(rx, ry).fill(primary, 0.1);
        }
    }
    g.circle_stroke(0.0, 0.0, rose_r * 0.14, primary, 1.5, 0.6);
    g.circle_fill(0.0, 0.0, rose_r * 0.05, secondary, 0.8);
    let arc_start = hash01(seed, 0, 293) * TAU;
    for i in 0..=24u32 {
        let angle = arc_start + i as f32 / 24.0 * std::f32::consts::PI * 1.2;
        let inner = rose_r * 1.12;
        let outer = inner + if i % 6 == 0 { 10.0 } else { 5.0 };
        g.line(angle.cos() * inner, angle.sin() * inner, angle.cos() * outer, angle.sin() * outer, primary, 1.0, 0.4);
    }
}

/// 63: three abstract sailboats with curved sails and open water dashes.
fn sail_regatta(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for boat in 0..3u32 {
        let scale = 1.0 - boat as f32 * 0.24;
        let bx = (boat as f32 - 1.0) * radius * 0.44 + (hash01(seed, boat, 307) - 0.5) * radius * 0.08;
        let by = radius * (0.28 - boat as f32 * 0.12);
        let mast_h = radius * 0.34 * scale;
        g.line(bx, by, bx, by - mast_h, primary, 2.0, 0.6);
        g.move_to(bx, by - mast_h)
            .quadratic_curve_to(bx + radius * 0.2 * scale, by - mast_h * 0.55, bx, by - mast_h * 0.08)
            .stroke(if boat == 1 { secondary } else { primary }, 1.5, 0.55);
        g.move_to(bx, by - mast_h * 0.92)
            .line_to(bx - radius * 0.13 * scale, by - mast_h * 0.1)
            .line_to(bx, by - mast_h * 0.1)
            .stroke(primary, 1.0, 0.4);
        g.move_to(bx - radius * 0.15 * scale, by)
            .quadratic_curve_to(bx, by + radius * 0.07 * scale, bx + radius * 0.15 * scale, by)
            .stroke(primary, 2.0, 0.55);
    }
    for i in 0..7u32 {
        let x = -radius * 0.66 + i as f32 * radius * 0.22;
        let y = radius * (0.42 + (i % 2) as f32 * 0.05);
        g.line(x, y, x + radius * 0.1, y, secondary, 1.0, 0.35);
    }
}

/// 64: three rising bubble columns with highlight arcs on the large ones.
fn bubble_rise(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for column in 0..3u32 {
        let x = (column as f32 - 1.0) * radius * 0.34 + (hash01(seed, column, 311) - 0.5) * radius * 0.12;
        let count = 5 + column;
        for i in 0..count {
            let t = i as f32 / count as f32;
            let y = radius * 0.55 - t * radius * 1.05;
            let wobble = (hash01(seed, column * 10 + i, 313) - 0.5) * radius * 0.08;
            let r = radius * (0.02 + t * 0.055);
            g.circle_stroke(x + wobble, y, r, if i % 3 == 0 { secondary } else { primary }, 1.0, 0.35 + t * 0.35);
            if r > radius * 0.05 {
                g.arc(x + wobble, y, r * 0.55, std::f32::consts::PI * 1.1, std::f32::consts::PI * 1.6, false);
                g.stroke(secondary, 1.0, 0.5);
            }
        }
    }
}

/// 65: overlapping organic tide-pool rings with pebble dots inside.
fn tide_pools(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for pool in 0..4u32 {
        let px = (hash01(seed, pool, 317) - 0.5) * radius * 0.7;
        let py = (hash01(seed, pool, 331) - 0.2) * radius * 0.5;
        let pr = radius * (0.16 + hash01(seed, pool, 337) * 0.12);
        g.move_to(px + pr, py);
        g.bezier_curve_to(px + pr, py - pr * 0.7, px + pr * 0.4, py - pr, px, py - pr * 0.9);
        g.bezier_curve_to(px - pr * 0.7, py - pr * 0.8, px - pr, py - pr * 0.2, px - pr * 0.9, py + pr * 0.3);
        g.bezier_curve_to(px - pr * 0.6, py + pr * 0.8, px + pr * 0.2, py + pr, px + pr * 0.6, py + pr * 0.7);
        g.bezier_curve_to(px + pr * 0.95, py + pr * 0.5, px + pr, py + pr * 0.3, px + pr, py);
        g.stroke(if pool % 2 == 0 { primary } else { secondary }, 1.5, 0.45);
        for pebble in 0..3u32 {
            g.circle_fill(
                px + (hash01(seed, pool * 4 + pebble, 347) - 0.5) * pr,
                py + (hash01(seed, pool * 4 + pebble, 349) - 0.5) * pr * 0.7,
                1.6 + pebble as f32,
                secondary,
                0.45,
            );
        }
    }
}

/// 66: tall seaweed blades swaying from the bottom with drifting air bubbles.
fn seaweed_sway(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for blade in 0..6u32 {
        let x = -radius * 0.55 + blade as f32 * radius * 0.22 + (hash01(seed, blade, 353) - 0.5) * radius * 0.06;
        let h = radius * (0.4 + hash01(seed, blade, 359) * 0.3);
        let sway = if blade % 2 == 0 { 1.0 } else { -1.0 } * radius * 0.12;
        g.move_to(x, radius * 0.62)
            .bezier_curve_to(
                x + sway,
                radius * 0.62 - h * 0.4,
                x - sway,
                radius * 0.62 - h * 0.7,
                x + sway * 0.5,
                radius * 0.62 - h,
            )
            .stroke(if blade % 2 == 0 { primary } else { secondary }, 2.0, 0.5 - blade as f32 * 0.03);
        g.circle_fill(x + sway * 0.5, radius * 0.62 - h, 2.0, secondary, 0.5);
    }
    for i in 0..6u32 {
        g.circle_stroke(
            (hash01(seed, i, 367) - 0.5) * radius * 1.1,
            -radius * 0.5 + hash01(seed, i, 373) * radius * 0.5,
            1.4 + hash01(seed, i, 379) * 1.6,
            primary,
            1.0,
            0.35,
        );
    }
}

/// 67: layered horizontal current lines with scattered fish chevrons.
#[allow(clippy::too_many_arguments)]
fn deep_current(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    for line in 0..5u32 {
        let y = -radius * 0.4 + line as f32 * radius * 0.2;
        let lift = if line % 2 == 0 { 1.0 } else { -1.0 } * radius * 0.06;
        g.move_to(-bleed_x, y).bezier_curve_to(-radius * 0.3, y + lift, radius * 0.3, y - lift, bleed_x, y).stroke(
            if line == 2 { secondary } else { primary },
            if line == 2 { 2.0 } else { 1.0 },
            0.32 + (line % 3) as f32 * 0.07,
        );
    }
    for i in 0..6u32 {
        let x = (hash01(seed, i, 383) - 0.5) * radius * 1.2;
        let y = -radius * 0.3 + hash01(seed, i, 389) * radius * 0.6;
        let s = 5.0 + hash01(seed, i, 397) * 4.0;
        let flip = if i % 2 == 0 { 1.0f32 } else { -1.0 };
        g.move_to(x - s * flip, y - s * 0.5)
            .line_to(x, y)
            .line_to(x - s * flip, y + s * 0.5)
            .stroke(secondary, 1.5, 0.55);
    }
}
