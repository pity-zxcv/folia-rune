// Original sonnet/sonnetShotMgMusic.ts: eight music-themed extended backgrounds (geo variants
// 68-75). Staves and ribbons stay open-ended (they bleed or dissolve at the edges); notes,
// forks and grooves are split into short commands for layered staggered growth.

use super::mgart::Graphics;
use super::mggeo::shot_bleed;
use super::mghud::hash01;

const TAU: f32 = std::f32::consts::TAU;

pub const MUSIC_GEO_VARIANT_COUNT: u32 = 8;
pub const MUSIC_GEO_VARIANT_START: u32 = 20;

/// The music slice of the extended drawer table — global indexes 20-27 of the 48-99 range.
#[allow(clippy::too_many_arguments)]
pub fn draw_music(
    g: &mut Graphics,
    index: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let Some(local) = index.checked_sub(MUSIC_GEO_VARIANT_START) else { return false };
    if local >= MUSIC_GEO_VARIANT_COUNT {
        return false;
    }
    match local {
        0 => sound_wave(g, radius, width, height, seed, primary, secondary),
        1 => vinyl_grooves(g, radius, seed, primary, secondary),
        2 => equalizer_bloom(g, radius, seed, primary, secondary),
        3 => note_arc(g, radius, seed, primary, secondary),
        4 => tuning_fork(g, radius, seed, primary, secondary),
        5 => piano_ribbon(g, radius, width, height, seed, primary, secondary),
        6 => metronome(g, radius, seed, primary, secondary),
        _ => staff_wave(g, radius, width, height, seed, primary, secondary),
    }
    true
}

/// 68: symmetric waveform mirrored around an open center axis.
#[allow(clippy::too_many_arguments)]
fn sound_wave(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let steps = 72u32;
    let envelope =
        |t: f32| (t * std::f32::consts::PI).sin() * (0.4 + 0.6 * hash01(seed, (t * 12.0).round() as u32, 401));
    for mirror in [-1.0f32, 1.0] {
        g.move_to(-bleed_x, 0.0);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let x = -bleed_x + t * bleed_x * 2.0;
            let y = mirror * (t * TAU * 5.0 + seed as f32 * 0.13).sin() * radius * 0.22 * envelope(t);
            g.line_to(x, y);
        }
        g.stroke(if mirror < 0.0 { primary } else { secondary }, if mirror < 0.0 { 2.0 } else { 1.0 }, 0.55);
    }
    g.line(-bleed_x, 0.0, bleed_x, 0.0, primary, 1.0, 0.18);
}

/// 69: vinyl record — grooved arcs with gaps (never closed rings) and a tonearm.
fn vinyl_grooves(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for groove in 0..7u32 {
        let r = radius * (0.2 + groove as f32 * 0.08);
        let gap_at = hash01(seed, groove, 409) * TAU;
        g.arc(0.0, 0.0, r, gap_at, gap_at + TAU * 0.86, false);
        g.stroke(
            if groove % 3 == 0 { secondary } else { primary },
            if groove % 3 == 0 { 2.0 } else { 1.0 },
            0.3 + groove as f32 * 0.05,
        );
    }
    g.circle_stroke(0.0, 0.0, radius * 0.12, primary, 2.0, 0.6);
    g.circle_fill(0.0, 0.0, radius * 0.03, secondary, 0.8);
    let pivot_x = radius * 0.62;
    let pivot_y = -radius * 0.52;
    g.circle_stroke(pivot_x, pivot_y, radius * 0.035, primary, 2.0, 0.6);
    g.line(pivot_x, pivot_y, radius * 0.18, -radius * 0.1, primary, 3.0, 0.5);
    g.circle_fill(radius * 0.18, -radius * 0.1, 3.0, secondary, 0.8);
}

/// 70: equalizer bars blooming along a shallow bottom arc, no baseline frame.
fn equalizer_bloom(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let bars = 17u32;
    for i in 0..bars {
        let t = i as f32 / (bars - 1) as f32;
        let x = -radius * 0.66 + t * radius * 1.32;
        let arc_y = radius * 0.5 - (t * std::f32::consts::PI).sin() * radius * 0.12;
        let h = radius * (0.08 + (t * std::f32::consts::PI).sin() * 0.3 * (0.5 + hash01(seed, i, 419) * 0.8));
        g.line(
            x,
            arc_y,
            x,
            arc_y - h,
            if i % 4 == 0 { secondary } else { primary },
            3.0,
            0.5 + (t * std::f32::consts::PI).sin() * 0.25,
        );
        g.circle_fill(x, arc_y - h - 4.0, 1.6, secondary, 0.55);
    }
}

/// 71: five eighth notes stepping along an arc, joined by one open beam.
fn note_arc(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let _ = seed;
    let head_r = radius * 0.045;
    let mut points = Vec::with_capacity(5);
    for i in 0..5u32 {
        let t = i as f32 / 4.0;
        let x = -radius * 0.55 + t * radius * 1.1;
        let y = radius * 0.22 - (t * std::f32::consts::PI * 0.9).sin() * radius * 0.34;
        points.push((x, y));
        g.circle_fill(x, y, head_r, if i == 2 { secondary } else { primary }, 0.8);
        g.line(x + head_r, y, x + head_r, y - radius * 0.16, if i == 2 { secondary } else { primary }, 2.0, 0.65);
    }
    g.move_to(points[0].0 + head_r, points[0].1 - radius * 0.16);
    for point in &points[1..] {
        g.line_to(point.0 + head_r, point.1 - radius * 0.16);
    }
    g.line_to(points[4].0 + radius * 0.12, points[4].1 - radius * 0.13);
    g.stroke(primary, 3.0, 0.5);
    g.move_to(points[0].0 + head_r, points[0].1 - radius * 0.16)
        .quadratic_curve_to(
            points[0].0 + radius * 0.1,
            points[0].1 - radius * 0.1,
            points[0].0 + radius * 0.06,
            points[0].1 - radius * 0.02,
        )
        .stroke(secondary, 1.5, 0.5);
}

/// 72: tuning fork with sound rings emanating on both sides.
fn tuning_fork(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let fx = if seed % 2 == 0 { -1.0f32 } else { 1.0 } * radius * 0.08;
    let top_y = -radius * 0.4;
    let prong_w = radius * 0.05;
    let prong_gap = radius * 0.1;
    let u_y = radius * 0.02;
    g.line(fx - prong_gap / 2.0 - prong_w, top_y, fx - prong_gap / 2.0 - prong_w, u_y, primary, 2.5, 0.65);
    g.line(fx + prong_gap / 2.0 + prong_w, top_y, fx + prong_gap / 2.0 + prong_w, u_y, primary, 2.5, 0.65);
    g.arc(fx, u_y, prong_gap / 2.0 + prong_w, 0.0, std::f32::consts::PI, false);
    g.stroke(primary, 2.5, 0.65);
    g.line(fx, u_y + prong_gap / 2.0 + prong_w, fx, radius * 0.42, primary, 3.0, 0.6);
    g.circle_stroke(fx, radius * 0.46, radius * 0.035, secondary, 2.0, 0.6);
    for side in [-1.0f32, 1.0] {
        for ring in 0..3u32 {
            let r = radius * (0.14 + ring as f32 * 0.1);
            let cx = fx + side * radius * 0.06;
            let cy = top_y + radius * 0.1;
            let (start, end) = if side < 0.0 {
                (std::f32::consts::PI * 0.6, std::f32::consts::PI * 1.4)
            } else {
                (-std::f32::consts::PI * 0.4, std::f32::consts::PI * 0.4)
            };
            g.arc(cx, cy, r, start, end, false);
            g.stroke(if ring == 1 { secondary } else { primary }, 1.5, 0.42 - ring as f32 * 0.1);
        }
    }
}

/// 73: piano keys riding a shallow ribbon curve — alternating long/short bars.
#[allow(clippy::too_many_arguments)]
fn piano_ribbon(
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
    g.move_to(-bleed_x, radius * 0.18)
        .bezier_curve_to(-radius * 0.3, -radius * 0.05, radius * 0.3, radius * 0.3, bleed_x, radius * 0.05)
        .stroke(primary, 1.0, 0.25);
    let keys = 12u32;
    for i in 0..keys {
        let t = i as f32 / (keys - 1) as f32;
        let x = -radius * 0.6 + t * radius * 1.2;
        let base_y = radius * 0.18 + (t * std::f32::consts::PI).sin() * -radius * 0.1 + t * -radius * 0.06;
        let black = [1u32, 3, 6, 8, 10].contains(&(i % 12));
        let len = radius * if black { 0.14 } else { 0.24 };
        g.line(
            x,
            base_y,
            x,
            base_y - len,
            if black { secondary } else { primary },
            if black { 4.0 } else { 3.0 },
            if black { 0.7 } else { 0.45 },
        );
    }
}

/// 74: metronome with tilted pendulum and motion echo arcs.
fn metronome(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let cx = 0.0f32;
    let base_y = radius * 0.4;
    let top_y = -radius * 0.36;
    g.line(cx - radius * 0.2, base_y, cx - radius * 0.06, top_y, primary, 2.0, 0.6);
    g.line(cx + radius * 0.2, base_y, cx + radius * 0.06, top_y, primary, 2.0, 0.6);
    g.line(cx - radius * 0.06, top_y, cx + radius * 0.06, top_y, primary, 2.0, 0.6);
    let tilt = (hash01(seed, 0, 431) - 0.5) * 0.9;
    let pivot_y = radius * 0.16;
    let tip_x = cx + tilt.sin() * radius * 0.5;
    let tip_y = pivot_y - tilt.cos() * radius * 0.5;
    g.circle_fill(cx, pivot_y, radius * 0.03, secondary, 0.85);
    g.line(cx, pivot_y, tip_x, tip_y, secondary, 2.0, 0.7);
    g.rect_fill(tip_x - 4.0, tip_y - 4.0, 8.0, 8.0, secondary, 0.7);
    for i in 0..3u32 {
        let r = radius * (0.24 + i as f32 * 0.12);
        g.arc(
            cx,
            pivot_y,
            r,
            -std::f32::consts::FRAC_PI_2 - 0.5 - i as f32 * 0.1,
            -std::f32::consts::FRAC_PI_2 + 0.5 + i as f32 * 0.1,
            false,
        );
        g.stroke(primary, 1.0, 0.3 - i as f32 * 0.06);
    }
}

/// 75: five staff lines undulating across the bleed with a few free notes.
#[allow(clippy::too_many_arguments)]
fn staff_wave(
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
        let y0 = -radius * 0.16 + line as f32 * radius * 0.08;
        let lift = if line % 2 == 0 { 1.0 } else { -1.0 } * radius * 0.05;
        g.move_to(-bleed_x, y0).bezier_curve_to(-radius * 0.3, y0 + lift, radius * 0.3, y0 - lift, bleed_x, y0).stroke(
            primary,
            1.0,
            0.3 + if line == 2 { 0.15 } else { 0.0 },
        );
    }
    for i in 0..4u32 {
        let x = -radius * 0.45 + i as f32 * radius * 0.3 + (hash01(seed, i, 439) - 0.5) * radius * 0.08;
        let y = -radius * 0.16 + (hash01(seed, i, 443) * 5.0).floor() * radius * 0.08;
        g.circle_fill(x, y, radius * 0.032, if i % 2 == 0 { secondary } else { primary }, 0.85);
        g.line(
            x + radius * 0.032,
            y,
            x + radius * 0.032,
            y - radius * 0.14,
            if i % 2 == 0 { secondary } else { primary },
            1.5,
            0.6,
        );
    }
}
