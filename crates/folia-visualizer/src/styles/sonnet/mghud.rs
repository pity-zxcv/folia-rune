// Original sonnet/sonnetBackgroundMgVariants.ts: the seeded HUD frame compositions of the
// background MG layer, drawn on every shot at the same margins — only the furniture (crosses,
// brackets, rulers, arcs, dots) changes. Origin-centred shot-local space like the geo chaos.

use super::mgart::Graphics;

pub const BACKGROUND_MG_VARIANT_COUNT: u32 = 8;

/// mixVisualizerSeed: decorrelate the subsystem seeds with a salt.
pub fn mix_seed(seed: u32, salt: u32) -> u32 {
    (seed ^ salt).wrapping_mul(2654435761)
}

/// visualizerHash01: deterministic 0..1 jitter per element index — seek-safe and
/// rebuild-stable. .
pub fn hash01(seed: u32, index: u32, salt: u32) -> f32 {
    mix_seed(seed.wrapping_add((index + 1).wrapping_mul(97)), salt) as f32 / 4294967296.0
}

/// resolveSonnetBackgroundMgVariant.
pub fn background_mg_variant(seed: u32) -> u32 {
    mix_seed(seed, 0x9e3779b9) % BACKGROUND_MG_VARIANT_COUNT
}

/// Small X marker used by several variants as a rivet/node accent.
fn cross(g: &mut Graphics, x: f32, y: f32, size: f32, color: [f32; 3], alpha: f32) {
    g.line(x - size, y - size, x + size, y + size, color, 1.0, alpha);
    g.line(x + size, y - size, x - size, y + size, color, 1.0, alpha);
}

struct Frame {
    hw: f32,
    hh: f32,
    margin_x: f32,
    margin_y: f32,
}

/// drawSonnetBackgroundMgHud — unknown variants fall back to classic-cross.
#[allow(clippy::too_many_arguments)]
pub fn draw_background_hud(
    g: &mut Graphics,
    variant: u32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let frame = Frame { hw: width / 2.0, hh: height / 2.0, margin_x: width * 0.05, margin_y: height * 0.05 };
    match variant % BACKGROUND_MG_VARIANT_COUNT {
        1 => corner_brackets(g, &frame, seed, primary, secondary),
        2 => marquee_strips(g, &frame, primary, secondary),
        3 => diagonal_corners(g, &frame, primary, secondary),
        4 => dotted_columns(g, &frame, primary, secondary),
        5 => double_frame(g, &frame, primary, secondary),
        6 => ruler_frame(g, &frame, primary, secondary),
        7 => arc_gauge(g, &frame, seed, primary, secondary),
        _ => classic_cross(g, &frame, primary, secondary),
    }
}

/// Variant 0: the original HUD — corner crosses, left cross column, bottom progress bar.
fn classic_cross(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let size = 4.0;
    cross(g, -f.hw + f.margin_x, -f.hh + f.margin_y, size, primary, 0.4);
    cross(g, f.hw - f.margin_x, -f.hh + f.margin_y, size, primary, 0.4);
    cross(g, -f.hw + f.margin_x, f.hh - f.margin_y, size, primary, 0.4);
    cross(g, f.hw - f.margin_x, f.hh - f.margin_y, size, primary, 0.4);
    for i in 0..8u32 {
        cross(g, -f.hw + f.margin_x, -f.hh + f.margin_y + i as f32 * 20.0 + 30.0, 3.0, primary, 0.3);
    }
    let bar_y = f.hh - f.margin_y - 10.0;
    g.line(-f.hw + f.margin_x + 20.0, bar_y, f.hw - f.margin_x - 20.0, bar_y, primary, 1.0, 0.3);
    cross(g, -f.hw + f.margin_x + 10.0, bar_y, 3.0, primary, 0.5);
    cross(g, -f.hw + f.margin_x + 30.0, bar_y, 3.0, primary, 0.5);
    cross(g, f.hw - f.margin_x - 10.0, bar_y, 3.0, primary, 0.5);
    g.circle_fill(0.0, bar_y, 2.0, secondary, 0.8);
}

/// Variant 1: drafting-style corner L brackets with tick rulers along the bottom.
fn corner_brackets(g: &mut Graphics, f: &Frame, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let arm = f.hw.min(f.hh) * 0.08;
    let inset = 6.0;
    let corners = [
        (-f.hw + f.margin_x, -f.hh + f.margin_y, 1.0f32, 1.0f32),
        (f.hw - f.margin_x, -f.hh + f.margin_y, -1.0, 1.0),
        (-f.hw + f.margin_x, f.hh - f.margin_y, 1.0, -1.0),
        (f.hw - f.margin_x, f.hh - f.margin_y, -1.0, -1.0),
    ];
    for (index, &(cx, cy, sx, sy)) in corners.iter().enumerate() {
        g.move_to(cx + sx * arm, cy).line_to(cx, cy).line_to(cx, cy + sy * arm).stroke(primary, 2.0, 0.55);
        g.move_to(cx + sx * (arm + inset), cy + sy * inset)
            .line_to(cx + sx * inset, cy + sy * inset)
            .line_to(cx + sx * inset, cy + sy * (arm + inset))
            .stroke(primary, 1.0, 0.25);
        if index % 2 == 0 {
            g.rect_fill(cx + sx * arm * 0.4 - 2.0, cy + sy * arm * 0.4 - 2.0, 4.0, 4.0, secondary, 0.6);
        }
    }
    let ruler_y = f.hh - f.margin_y + inset;
    g.line(-f.hw + f.margin_x + arm + 12.0, ruler_y, f.hw - f.margin_x - arm - 12.0, ruler_y, primary, 1.0, 0.3);
    let ticks = 24u32;
    let span = (f.hw - f.margin_x - arm - 12.0) * 2.0;
    for i in 0..=ticks {
        let x = -f.hw + f.margin_x + arm + 12.0 + span * i as f32 / ticks as f32;
        let long = i % 6 == 0;
        g.line(
            x,
            ruler_y,
            x,
            ruler_y - if long { 8.0 } else { 4.0 },
            if long { secondary } else { primary },
            1.0,
            if long { 0.55 } else { 0.3 },
        );
    }
    for i in 0..5u32 {
        let y = -f.hh + f.margin_y + arm + 14.0 + i as f32 * ((f.hh - f.margin_y - arm - 14.0) * 2.0) / 5.0;
        g.circle_fill(-f.hw + f.margin_x - 4.0, y, 1.5, primary, 0.35);
        g.circle_fill(f.hw - f.margin_x + 4.0, y + (seed % 7) as f32, 1.5, primary, 0.35);
    }
}

/// Variant 2: top/bottom marquee strips with hanging ticks and end blocks.
fn marquee_strips(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let left = -f.hw + f.margin_x;
    let right = f.hw - f.margin_x;
    for direction in [-1.0f32, 1.0] {
        let strip_y = f.hh - f.margin_y;
        let y = direction * strip_y;
        g.line(left, y, right, y, primary, 2.0, 0.45);
        g.line(left, y + direction * 6.0, right, y + direction * 6.0, primary, 1.0, 0.2);
        g.rect_fill(left, y - 3.0, 14.0, 6.0, secondary, 0.55);
        g.rect_fill(right - 14.0, y - 3.0, 14.0, 6.0, secondary, 0.55);
        let ticks = 18u32;
        for i in 1..ticks {
            let x = left + (right - left) * i as f32 / ticks as f32;
            if i % 3 == 0 {
                g.line(x, y, x, y + direction * 6.0, primary, 1.0, 0.35);
            }
        }
    }
    cross(g, 0.0, -f.hh + f.margin_y, 4.0, primary, 0.5);
    g.move_to(-6.0, f.hh - f.margin_y - 14.0)
        .line_to(0.0, f.hh - f.margin_y - 8.0)
        .line_to(6.0, f.hh - f.margin_y - 14.0)
        .stroke(secondary, 1.0, 0.6);
}

/// Variant 3: outlined corner triangles with parallel diagonal slashes.
fn diagonal_corners(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let corner = f.hw.min(f.hh) * 0.12;
    let corners = [
        (-f.hw + f.margin_x, -f.hh + f.margin_y, 1.0f32, 1.0f32),
        (f.hw - f.margin_x, -f.hh + f.margin_y, -1.0, 1.0),
        (-f.hw + f.margin_x, f.hh - f.margin_y, 1.0, -1.0),
        (f.hw - f.margin_x, f.hh - f.margin_y, -1.0, -1.0),
    ];
    for (index, &(cx, cy, sx, sy)) in corners.iter().enumerate() {
        g.move_to(cx + sx * corner, cy)
            .line_to(cx, cy)
            .line_to(cx, cy + sy * corner)
            .line_to(cx + sx * corner, cy)
            .stroke(primary, 1.5, 0.5);
        g.line(
            cx + sx * corner * 0.55,
            cy,
            cx,
            cy + sy * corner * 0.55,
            if index % 2 == 0 { secondary } else { primary },
            1.0,
            0.4,
        );
        g.line(cx + sx * corner * 0.3, cy, cx, cy + sy * corner * 0.3, primary, 1.0, 0.25);
    }
    let bar_y = f.hh - f.margin_y - 12.0;
    g.line(-f.hw + f.margin_x + corner + 10.0, bar_y, f.hw - f.margin_x - corner - 10.0, bar_y, primary, 1.0, 0.3);
    for i in 0..5u32 {
        let x = -f.hw + f.margin_x + corner + 30.0 + i as f32 * 26.0;
        let s = if i == 2 { 5.0 } else { 3.0 };
        g.move_to(x, bar_y - s)
            .line_to(x + s, bar_y)
            .line_to(x, bar_y + s)
            .line_to(x - s, bar_y)
            .line_to(x, bar_y - s)
            .stroke(if i == 2 { secondary } else { primary }, 1.0, 0.55);
    }
}

/// Variant 4: dotted side columns with a center crosshair and baseline.
fn dotted_columns(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let rows = 14u32;
    for i in 0..rows {
        let y = -f.hh + f.margin_y + 10.0 + i as f32 * ((f.hh - f.margin_y - 10.0) * 2.0) / (rows - 1) as f32;
        let strong = i % 4 == 0;
        let (r, color, alpha) = if strong { (2.4, secondary, 0.6) } else { (1.4, primary, 0.3) };
        g.circle_fill(-f.hw + f.margin_x, y, r, color, alpha);
        g.circle_fill(f.hw - f.margin_x, y, r, color, alpha);
    }
    g.line(-18.0, 0.0, 18.0, 0.0, primary, 1.0, 0.22);
    g.line(0.0, -18.0, 0.0, 18.0, primary, 1.0, 0.22);
    g.circle_stroke(0.0, 0.0, 6.0, primary, 1.0, 0.3);
    let bar_y = f.hh - f.margin_y - 8.0;
    g.line(-f.hw + f.margin_x + 16.0, bar_y, f.hw - f.margin_x - 16.0, bar_y, primary, 1.0, 0.3);
    cross(g, -f.hw + f.margin_x + 8.0, bar_y, 3.0, primary, 0.5);
    cross(g, f.hw - f.margin_x - 8.0, bar_y, 3.0, primary, 0.5);
}

/// Variant 5: inset double frame with center gaps and filled corner squares.
fn double_frame(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let left = -f.hw + f.margin_x;
    let right = f.hw - f.margin_x;
    let top = -f.hh + f.margin_y;
    let bottom = f.hh - f.margin_y;
    let gap_x = (right - left) * 0.18;
    let gap_y = (bottom - top) * 0.22;
    let cx = (left + right) / 2.0;
    let cy = (top + bottom) / 2.0;
    g.line(left, top, cx - gap_x / 2.0, top, primary, 2.0, 0.45);
    g.line(cx + gap_x / 2.0, top, right, top, primary, 2.0, 0.45);
    g.line(left, bottom, cx - gap_x / 2.0, bottom, primary, 2.0, 0.45);
    g.line(cx + gap_x / 2.0, bottom, right, bottom, primary, 2.0, 0.45);
    g.line(left, top, left, cy - gap_y / 2.0, primary, 2.0, 0.45);
    g.line(left, cy + gap_y / 2.0, left, bottom, primary, 2.0, 0.45);
    g.line(right, top, right, cy - gap_y / 2.0, primary, 2.0, 0.45);
    g.line(right, cy + gap_y / 2.0, right, bottom, primary, 2.0, 0.45);
    let inset = 7.0;
    g.rect_stroke(
        left + inset,
        top + inset,
        right - left - inset * 2.0,
        bottom - top - inset * 2.0,
        primary,
        1.0,
        0.18,
    );
    for (index, &(x, y)) in [(left, top), (right, top), (left, bottom), (right, bottom)].iter().enumerate() {
        g.rect_fill(x - 3.0, y - 3.0, 6.0, 6.0, if index % 2 == 0 { secondary } else { primary }, 0.6);
    }
    g.line(cx - 5.0, top, cx + 5.0, top, secondary, 3.0, 0.5);
    g.line(cx - 5.0, bottom, cx + 5.0, bottom, secondary, 3.0, 0.5);
}

/// Variant 6: measurement ruler ticks along all four edges.
fn ruler_frame(g: &mut Graphics, f: &Frame, primary: [f32; 3], secondary: [f32; 3]) {
    let left = -f.hw + f.margin_x;
    let right = f.hw - f.margin_x;
    let top = -f.hh + f.margin_y;
    let bottom = f.hh - f.margin_y;
    let x_ticks = 32u32;
    let y_ticks = 18u32;
    for i in 0..=x_ticks {
        let x = left + (right - left) * i as f32 / x_ticks as f32;
        let major = i % 8 == 0;
        let mid = i % 4 == 0;
        let len = if major {
            12.0
        } else if mid {
            7.0
        } else {
            4.0
        };
        let color = if major { secondary } else { primary };
        let alpha = if major { 0.55 } else { 0.32 };
        g.line(x, top, x, top + len, color, 1.0, alpha);
        g.line(x, bottom, x, bottom - len, color, 1.0, alpha);
    }
    for i in 0..=y_ticks {
        let y = top + (bottom - top) * i as f32 / y_ticks as f32;
        let major = i % 6 == 0;
        let len = if major {
            12.0
        } else if i % 3 == 0 {
            7.0
        } else {
            4.0
        };
        let color = if major { secondary } else { primary };
        let alpha = if major { 0.55 } else { 0.32 };
        g.line(left, y, left + len, y, color, 1.0, alpha);
        g.line(right, y, right - len, y, color, 1.0, alpha);
    }
    g.circle_stroke(0.0, 0.0, 10.0, primary, 1.0, 0.25);
    g.circle_fill(0.0, 0.0, 3.0, secondary, 0.4);
}

/// Variant 7: corner quarter arcs, edge nodes and a bottom arc gauge with needle.
fn arc_gauge(g: &mut Graphics, f: &Frame, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let arc_r = f.hw.min(f.hh) * 0.11;
    let corners = [
        (-f.hw + f.margin_x, -f.hh + f.margin_y, 0.0f32, std::f32::consts::FRAC_PI_2),
        (f.hw - f.margin_x, -f.hh + f.margin_y, std::f32::consts::FRAC_PI_2, std::f32::consts::PI),
        (f.hw - f.margin_x, f.hh - f.margin_y, std::f32::consts::PI, std::f32::consts::PI * 1.5),
        (-f.hw + f.margin_x, f.hh - f.margin_y, std::f32::consts::PI * 1.5, std::f32::consts::TAU),
    ];
    for (index, &(cx, cy, start, end)) in corners.iter().enumerate() {
        g.move_to(cx + start.cos() * arc_r, cy + start.sin() * arc_r);
        g.arc(cx, cy, arc_r, start, end, false);
        g.stroke(primary, 2.0, 0.5);
        g.move_to(cx + start.cos() * arc_r * 0.72, cy + start.sin() * arc_r * 0.72);
        g.arc(cx, cy, arc_r * 0.72, start, end, false);
        g.stroke(primary, 1.0, 0.25);
        let mid = (start + end) / 2.0;
        g.circle_fill(
            cx + mid.cos() * arc_r,
            cy + mid.sin() * arc_r,
            2.0,
            if index % 2 == 0 { secondary } else { primary },
            0.6,
        );
    }
    g.circle_fill(0.0, -f.hh + f.margin_y, 2.0, primary, 0.45);
    g.circle_fill(-f.hw + f.margin_x, 0.0, 2.0, primary, 0.45);
    g.circle_fill(f.hw - f.margin_x, 0.0, 2.0, primary, 0.45);
    let gauge_y = f.hh - f.margin_y + arc_r * 0.4;
    let gauge_r = f.hw.min(f.hh) * 0.16;
    g.move_to(-gauge_r, gauge_y);
    g.arc(0.0, gauge_y, gauge_r, std::f32::consts::PI, std::f32::consts::TAU, false);
    g.stroke(primary, 1.5, 0.4);
    for i in 0..=8u32 {
        let angle = std::f32::consts::PI + (i as f32 / 8.0) * std::f32::consts::PI;
        g.move_to(angle.cos() * (gauge_r - 5.0), gauge_y + angle.sin() * (gauge_r - 5.0))
            .line_to(angle.cos() * gauge_r, gauge_y + angle.sin() * gauge_r)
            .stroke(if i % 4 == 0 { secondary } else { primary }, 1.0, 0.45);
    }
    let needle = std::f32::consts::PI + (seed % 100) as f32 / 100.0 * std::f32::consts::PI;
    g.move_to(0.0, gauge_y)
        .line_to(needle.cos() * (gauge_r - 8.0), gauge_y + needle.sin() * (gauge_r - 8.0))
        .stroke(secondary, 2.0, 0.6);
    g.circle_fill(0.0, gauge_y, 2.5, primary, 0.7);
}

/// The kind-specific decoration the original adds to the same bg recorder after the HUD:
/// a strict grid for editorial-column, five seeded scatter squares for every other
/// non-impact kind. `seed % (i + 1)` is zero at i = 0, so the first square is always 10px.
pub fn draw_kind_decoration(
    g: &mut Graphics,
    editorial: bool,
    seed: u32,
    width: f32,
    height: f32,
    primary: [f32; 3],
) {
    let (hw, hh) = (width / 2.0, height / 2.0);
    if editorial {
        for i in 1..=6u32 {
            let x = -hw + width * (i as f32 / 7.0);
            g.line(x, -hh, x, hh, primary, 1.0, 0.15);
        }
        for i in 1..=4u32 {
            let y = -hh + height * (i as f32 / 5.0);
            g.line(-hw, y, hw, y, primary, 1.0, 0.15);
        }
        g.rect_stroke(-hw + width * 0.2, -hh + height * 0.2, width * 0.6, height * 0.6, primary, 4.0, 0.5);
    } else {
        for i in 0..5u32 {
            let size = 10.0 + (seed % (i + 1)) as f32 * 5.0;
            // f64 exactness upstream: seed·11/17 stay below 2^53, so widen rather than wrap.
            let fx = ((seed as u64 * 11 + i as u64) % 60) as f32 / 100.0;
            let fy = ((seed as u64 * 17 + i as u64) % 60) as f32 / 100.0;
            g.rect_fill(-hw + width * (0.2 + fx), -hh + height * (0.2 + fy), size, size, primary, 0.4);
        }
    }
}
