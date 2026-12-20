// Original sonnet/sonnetShotMgCelestial.ts: ten celestial extended backgrounds (geo variants
// 48-57). Every composition is open — no closed viewport frames, no clip masks — and each motif
// is split into many short stroke/fill commands so the shared stagger schedule grows them in
// layered, offset waves.

use super::mgart::Graphics;
use super::mghud::hash01;

const TAU: f32 = std::f32::consts::TAU;

pub const CELESTIAL_GEO_VARIANT_COUNT: u32 = 10;

/// The celestial slice of the extended drawer table — indexes 0-9 of the 48-99 range.
#[allow(clippy::too_many_arguments)]
pub fn draw_celestial(
    g: &mut Graphics,
    index: u32,
    radius: f32,
    _width: f32,
    _height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    if index >= CELESTIAL_GEO_VARIANT_COUNT {
        return false;
    }
    match index {
        0 => spiral_galaxy(g, radius, seed, primary, secondary),
        1 => comet_trail(g, radius, seed, primary, secondary),
        2 => eclipse_corona(g, radius, seed, primary, secondary),
        3 => meteor_shower(g, radius, seed, primary, secondary),
        4 => orbit_satellites(g, radius, seed, primary, secondary),
        5 => aurora_ribbons(g, radius, seed, primary, secondary),
        6 => crescent_halo(g, radius, seed, primary, secondary),
        7 => nebula_veil(g, radius, seed, primary, secondary),
        8 => star_map(g, radius, seed, primary, secondary),
        _ => lunar_tide(g, radius, seed, primary, secondary),
    }
    true
}

/// 48: twin log-spiral arms with a bright core and free-floating star dust.
fn spiral_galaxy(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for arm in 0..2u32 {
        let offset = arm as f32 * std::f32::consts::PI + hash01(seed, arm, 101) * 0.5;
        g.move_to(offset.cos() * radius * 0.06, offset.sin() * radius * 0.05);
        let steps = 56u32;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let angle = offset + t * std::f32::consts::PI * 3.1;
            let r = radius * (0.06 + t * 0.62);
            g.line_to(angle.cos() * r, angle.sin() * r * 0.72);
        }
        g.stroke(if arm == 0 { primary } else { secondary }, 2.0, 0.5 - arm as f32 * 0.12);
    }
    g.circle_fill(0.0, 0.0, radius * 0.07, primary, 0.7);
    g.circle_stroke(0.0, 0.0, radius * 0.12, primary, 1.0, 0.3);
    for i in 0..14u32 {
        let angle = hash01(seed, i, 103) * TAU;
        let r = radius * (0.2 + hash01(seed, i, 107) * 0.55);
        g.circle_fill(
            angle.cos() * r,
            angle.sin() * r * 0.72,
            1.4 + hash01(seed, i, 109) * 2.2,
            if i % 3 == 0 { secondary } else { primary },
            0.3 + hash01(seed, i, 113) * 0.35,
        );
    }
}

/// 49: a comet head with three curved tail trails and cross sparkles.
fn comet_trail(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let hx = radius * 0.34 * direction;
    let hy = -radius * 0.18;
    for tail in 0..3u32 {
        let spread = (tail as f32 - 1.0) * radius * 0.12;
        g.move_to(hx - direction * radius * 0.04, hy + spread * 0.3)
            .bezier_curve_to(
                hx - direction * radius * 0.35,
                hy + spread,
                hx - direction * radius * 0.6,
                hy + radius * 0.16 + spread,
                hx - direction * radius * (0.85 + tail as f32 * 0.06),
                hy + radius * 0.3 + spread * 1.2,
            )
            .stroke(if tail == 1 { secondary } else { primary }, 3.0 - tail as f32, 0.55 - tail as f32 * 0.12);
    }
    g.circle_fill(hx, hy, radius * 0.09, primary, 0.75);
    g.circle_stroke(hx, hy, radius * 0.14, primary, 1.0, 0.35);
    for i in 0..5u32 {
        let x = (hash01(seed, i, 127) - 0.5) * radius * 1.4;
        let y = radius * (0.1 + hash01(seed, i, 131) * 0.5);
        let s = 2.5 + hash01(seed, i, 137) * 2.5;
        g.line(x - s, y, x + s, y, secondary, 1.0, 0.45);
        g.line(x, y - s, x, y + s, secondary, 1.0, 0.45);
    }
}

/// 50: eclipsed disc with an uneven corona of alternating rays.
fn eclipse_corona(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let disc_r = radius * 0.24;
    g.circle_fill(0.0, 0.0, disc_r, primary, 0.16);
    g.circle_stroke(0.0, 0.0, disc_r, secondary, 2.0, 0.65);
    g.circle_stroke(0.0, 0.0, disc_r * 1.14, primary, 1.0, 0.25);
    let rays = 28u32;
    for i in 0..rays {
        let angle = i as f32 / rays as f32 * TAU + hash01(seed, i, 139) * 0.08;
        let inner = disc_r * 1.2;
        let outer = radius * if i % 2 == 0 { 0.6 } else { 0.42 } * (0.85 + hash01(seed, i, 149) * 0.3);
        g.line(
            angle.cos() * inner,
            angle.sin() * inner,
            angle.cos() * outer,
            angle.sin() * outer,
            if i % 4 == 0 { secondary } else { primary },
            if i % 2 == 0 { 2.0 } else { 1.0 },
            0.3 + (i % 3) as f32 * 0.1,
        );
    }
}

/// 51: diagonal meteor streaks with glowing heads, all open-ended.
fn meteor_shower(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    for i in 0..8u32 {
        let x = (hash01(seed, i, 151) - 0.5) * radius * 1.5;
        let y = -radius * 0.55 + hash01(seed, i, 157) * radius * 0.9;
        let len = radius * (0.2 + hash01(seed, i, 163) * 0.3);
        let dx = direction * len;
        let dy = len * 0.55;
        g.line(x, y, x - dx, y - dy, primary, 2.0, 0.55);
        g.line(x - dx * 0.15, y - dy * 0.15 + 3.0, x - dx * 0.85, y - dy * 0.85 + 3.0, secondary, 1.0, 0.3);
        g.circle_fill(x, y, 2.0 + hash01(seed, i, 167) * 2.0, if i % 2 == 0 { secondary } else { primary }, 0.7);
    }
}

/// 52: broken orbit rings carrying small satellite diamonds.
fn orbit_satellites(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for ring in 0..3u32 {
        let r = radius * (0.28 + ring as f32 * 0.18);
        let gap_start = hash01(seed, ring, 173) * TAU;
        let segs = 3 + ring;
        for s in 0..segs {
            let start = gap_start + s as f32 / segs as f32 * TAU;
            g.arc(0.0, 0.0, r, start, start + (TAU / segs as f32) * 0.68, false);
            g.stroke(
                if ring == 1 { secondary } else { primary },
                if ring == 0 { 2.0 } else { 1.0 },
                0.35 + ring as f32 * 0.08,
            );
        }
        let sat_angle = hash01(seed, ring, 179) * TAU;
        let sx = sat_angle.cos() * r;
        let sy = sat_angle.sin() * r;
        let d = 5.0 + ring as f32 * 2.0;
        g.move_to(sx, sy - d)
            .line_to(sx + d, sy)
            .line_to(sx, sy + d)
            .line_to(sx - d, sy)
            .line_to(sx, sy - d)
            .fill(secondary, 0.75);
    }
    g.circle_fill(0.0, 0.0, radius * 0.06, primary, 0.8);
}

/// 53: vertical aurora ribbons flowing down from the top, no edges.
fn aurora_ribbons(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for band in 0..4u32 {
        let x0 = -radius * 0.6 + band as f32 * radius * 0.38 + (hash01(seed, band, 181) - 0.5) * radius * 0.1;
        let sway = if band % 2 == 0 { 1.0 } else { -1.0 } * radius * 0.2;
        g.move_to(x0, -radius * 0.75)
            .bezier_curve_to(x0 + sway, -radius * 0.35, x0 - sway, radius * 0.1, x0 + sway * 0.6, radius * 0.55)
            .stroke(if band % 2 == 0 { primary } else { secondary }, 7.0 - band as f32, 0.16 + band as f32 * 0.05);
        g.move_to(x0 + radius * 0.06, -radius * 0.7)
            .bezier_curve_to(
                x0 + sway + radius * 0.06,
                -radius * 0.3,
                x0 - sway + radius * 0.06,
                radius * 0.12,
                x0 + sway * 0.6 + radius * 0.06,
                radius * 0.5,
            )
            .stroke(primary, 1.0, 0.3);
    }
    for i in 0..8u32 {
        g.circle_fill(
            (hash01(seed, i, 191) - 0.5) * radius * 1.5,
            -radius * 0.6 + hash01(seed, i, 193) * radius * 0.5,
            1.4,
            secondary,
            0.5,
        );
    }
}

/// 54: crescent with halo ring and hanging star pendants.
fn crescent_halo(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let moon_r = radius * 0.3;
    let cx = -radius * 0.12;
    let cy = -radius * 0.1;
    g.move_to(cx, cy - moon_r);
    g.arc(cx, cy, moon_r, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, false);
    g.quadratic_curve_to(cx - moon_r * 0.45, cy, cx, cy - moon_r);
    g.fill(primary, 0.55);
    g.circle_stroke(cx, cy, moon_r * 1.35, secondary, 1.0, 0.3);
    g.circle_stroke(cx, cy, moon_r * 1.5, primary, 1.0, 0.16);
    for i in 0..3u32 {
        let px = radius * (0.18 + i as f32 * 0.16);
        let top_y = -radius * 0.5 + hash01(seed, i, 197) * radius * 0.1;
        let len = radius * (0.14 + hash01(seed, i, 199) * 0.12);
        g.line(px, top_y, px, top_y + len, primary, 1.0, 0.4);
        let sr = 4.0 + i as f32;
        let sy = top_y + len + sr;
        g.move_to(px, sy - sr)
            .line_to(px + sr * 0.25, sy - sr * 0.25)
            .line_to(px + sr, sy)
            .line_to(px + sr * 0.25, sy + sr * 0.25)
            .line_to(px, sy + sr)
            .line_to(px - sr * 0.25, sy + sr * 0.25)
            .line_to(px - sr, sy)
            .line_to(px - sr * 0.25, sy - sr * 0.25)
            .line_to(px, sy - sr)
            .stroke(secondary, 1.0, 0.6);
    }
}

/// 55: nested organic nebula veils — closed bezier blobs, no straight edges.
fn nebula_veil(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for blob in 0..4u32 {
        let bx = (hash01(seed, blob, 211) - 0.5) * radius * 0.5;
        let by = (hash01(seed, blob, 223) - 0.5) * radius * 0.4;
        let br = radius * (0.2 + blob as f32 * 0.1);
        let wobble = hash01(seed, blob, 227) * 0.6;
        g.move_to(bx + br, by);
        g.bezier_curve_to(
            bx + br,
            by - br * (0.6 + wobble * 0.3),
            bx + br * 0.5,
            by - br,
            bx,
            by - br * (0.9 - wobble * 0.2),
        );
        g.bezier_curve_to(
            bx - br * 0.6,
            by - br * 0.8,
            bx - br,
            by - br * 0.3,
            bx - br * (0.85 + wobble * 0.2),
            by + br * 0.2,
        );
        g.bezier_curve_to(
            bx - br * 0.7,
            by + br * 0.7,
            bx - br * 0.2,
            by + br,
            bx + br * 0.3,
            by + br * (0.8 + wobble * 0.2),
        );
        g.bezier_curve_to(bx + br * 0.8, by + br * 0.6, bx + br, by + br * 0.4, bx + br, by);
        g.stroke(if blob % 2 == 0 { primary } else { secondary }, 1.5, 0.35 - blob as f32 * 0.04);
        if blob < 2 {
            g.fill(primary, 0.05);
        }
    }
    for i in 0..10u32 {
        g.circle_fill(
            (hash01(seed, i, 229) - 0.5) * radius * 1.2,
            (hash01(seed, i, 233) - 0.5) * radius * 1.0,
            1.2 + hash01(seed, i, 239) * 1.8,
            primary,
            0.25 + hash01(seed, i, 241) * 0.3,
        );
    }
}

/// 56: survey-style star map — faint cross grid plus one bright constellation.
fn star_map(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for gx in 0..5u32 {
        for gy in 0..4u32 {
            let x = -radius * 0.6 + gx as f32 * radius * 0.3;
            let y = -radius * 0.45 + gy as f32 * radius * 0.3;
            g.line(x - 3.0, y, x + 3.0, y, primary, 1.0, 0.18);
            g.line(x, y - 3.0, x, y + 3.0, primary, 1.0, 0.18);
        }
    }
    let nodes = 6u32;
    let mut px = 0.0;
    let mut py = 0.0;
    for i in 0..nodes {
        let x = -radius * 0.5 + hash01(seed, i, 251) * radius;
        let y = -radius * 0.4 + hash01(seed, i, 257) * radius * 0.8;
        if i > 0 {
            g.line(px, py, x, y, secondary, 1.5, 0.55);
        }
        g.circle_fill(x, y, 3.0, primary, 0.8);
        g.circle_stroke(x, y, 6.5, primary, 1.0, 0.3);
        px = x;
        py = y;
    }
}

/// 57: moon above, open tide arcs below — a bridge between sky and sea.
fn lunar_tide(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let mx = radius * 0.28 * if seed % 2 == 0 { 1.0 } else { -1.0 };
    let my = -radius * 0.34;
    g.circle_fill(mx, my, radius * 0.16, primary, 0.2);
    g.circle_stroke(mx, my, radius * 0.16, primary, 2.0, 0.6);
    g.arc(mx, my, radius * 0.24, std::f32::consts::PI * 0.2, std::f32::consts::PI * 0.8, false);
    g.stroke(secondary, 1.0, 0.35);
    for row in 0..4u32 {
        let y = radius * (0.05 + row as f32 * 0.14);
        let arcs = 6 - row;
        for i in 0..arcs {
            let x = -radius * 0.62 + i as f32 * radius * 0.24 + (row % 2) as f32 * radius * 0.12;
            g.arc(x, y, radius * 0.09, std::f32::consts::PI, TAU, false);
            g.stroke(
                if row % 2 == 0 { primary } else { secondary },
                if row == 0 { 2.0 } else { 1.0 },
                0.45 - row as f32 * 0.07,
            );
        }
    }
}
