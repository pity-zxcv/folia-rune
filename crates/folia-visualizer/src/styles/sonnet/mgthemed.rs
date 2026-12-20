// Original sonnet/sonnetThemedShotMg.ts + sonnetShotMgFlora/Botanical/Architecture/Landscape:
// the twelve themed poster backgrounds (variants 24-35) — camellia, tulip field, wildflower,
// fern, ginkgo, climbing vine, greenhouse, pagoda, city facade, terraces, mountain lake,
// coastal cliff — plus the shared leaf/petal path recipes of sonnetThemedShotMgPrimitives.

use super::mgart::Graphics;
use super::mggeo::shot_bleed;

pub const THEMED_GEO_VARIANT_START: u32 = 24;
pub const THEMED_GEO_VARIANT_COUNT: u32 = 12;

/// drawThemedSonnetShotMg — false when the variant lies outside 24-35.
#[allow(clippy::too_many_arguments)]
pub fn draw_themed(
    g: &mut Graphics,
    variant: u32,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let index = variant.wrapping_sub(THEMED_GEO_VARIANT_START);
    if index >= THEMED_GEO_VARIANT_COUNT {
        return false;
    }
    match index {
        0 => camellia(g, radius, seed, primary, secondary),
        1 => tulip_field(g, radius, seed, primary, secondary),
        2 => wildflower(g, radius, seed, primary, secondary),
        3 => fern(g, radius, seed, primary, secondary),
        4 => ginkgo(g, radius, seed, primary, secondary),
        5 => climbing_vine(g, radius, seed, primary, secondary),
        6 => greenhouse(g, radius, width, height, seed, primary, secondary),
        7 => pagoda(g, radius, width, height, seed, primary, secondary),
        8 => city_facade(g, radius, width, height, seed, primary, secondary),
        9 => terraces(g, radius, width, height, seed, primary, secondary),
        10 => mountain_lake(g, radius, width, height, seed, primary, secondary),
        _ => coastal_cliff(g, radius, width, height, seed, primary, secondary),
    }
    true
}

/// tracePolygon: close the loop back onto the first point, like the original.
fn trace_polygon(g: &mut Graphics, points: &[(f32, f32)]) {
    for (index, &(x, y)) in points.iter().enumerate() {
        if index == 0 {
            g.move_to(x, y);
        } else {
            g.line_to(x, y);
        }
    }
    g.line_to(points[0].0, points[0].1);
}

fn fill_polygon(g: &mut Graphics, points: &[(f32, f32)], color: [f32; 3], alpha: f32) {
    trace_polygon(g, points);
    g.fill(color, alpha);
}

fn stroke_polygon(g: &mut Graphics, points: &[(f32, f32)], color: [f32; 3], alpha: f32, width: f32) {
    trace_polygon(g, points);
    g.stroke(color, width, alpha);
}

/// drawLeaf: a quadratic leaf lens — filled, then outlined, with a centre vein.
#[allow(clippy::too_many_arguments)]
fn draw_leaf(g: &mut Graphics, x: f32, y: f32, length: f32, width: f32, angle: f32, color: [f32; 3], fill_alpha: f32) {
    let dx = angle.cos();
    let dy = angle.sin();
    let nx = -dy;
    let ny = dx;
    let tip_x = x + dx * length;
    let tip_y = y + dy * length;
    let (c1x, c1y) = (x + dx * length * 0.45 + nx * width, y + dy * length * 0.45 + ny * width);
    let (c2x, c2y) = (x + dx * length * 0.45 - nx * width, y + dy * length * 0.45 - ny * width);
    g.move_to(x, y)
        .quadratic_curve_to(c1x, c1y, tip_x, tip_y)
        .quadratic_curve_to(c2x, c2y, x, y)
        .fill(color, fill_alpha);
    g.move_to(x, y).quadratic_curve_to(c1x, c1y, tip_x, tip_y).quadratic_curve_to(c2x, c2y, x, y).stroke(
        color,
        1.5,
        (fill_alpha * 3.2).min(0.8),
    );
    g.line(x, y, tip_x, tip_y, color, 1.0, 0.32);
}

fn draw_petal(
    g: &mut Graphics,
    cx: f32,
    cy: f32,
    length: f32,
    width: f32,
    angle: f32,
    color: [f32; 3],
    fill_alpha: f32,
) {
    draw_leaf(g, cx, cy, length, width, angle, color, fill_alpha);
}

/// Variant 24: camellia — three rings of layered petals around a seeded turn.
fn camellia(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let turn = (seed % 12) as f32 * std::f32::consts::PI / 72.0;
    for ring in 0..3u32 {
        let count = 7 + ring * 4;
        for index in 0..count {
            let angle = turn + index as f32 / count as f32 * std::f32::consts::TAU + ring as f32 * 0.12;
            draw_petal(
                g,
                0.0,
                0.0,
                radius * (0.28 + ring as f32 * 0.15),
                radius * (0.075 + ring as f32 * 0.018),
                angle,
                if ring == 1 { secondary } else { primary },
                0.07 + ring as f32 * 0.045,
            );
        }
    }
    g.circle_fill(0.0, 0.0, radius * 0.1, secondary, 0.22);
    g.circle_stroke(0.0, 0.0, radius * 0.13, primary, 3.0, 0.68);
}

/// Variant 25: tulip field — bezier stems with cup blooms at seeded heights.
fn tulip_field(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    for index in 0..7u32 {
        let x = (-0.66 + index as f32 * 0.22) * radius;
        let top = (-0.3 + ((seed + index * 5) % 5) as f32 * 0.085) * radius;
        let bottom = radius * 0.68;
        g.move_to(x, bottom)
            .bezier_curve_to(
                x + radius * 0.04 * direction,
                radius * 0.28,
                x - radius * 0.05 * direction,
                top + radius * 0.12,
                x,
                top,
            )
            .stroke(if index % 2 == 1 { secondary } else { primary }, 2.0, 0.5);
        draw_leaf(
            g,
            x,
            radius * 0.24,
            radius * 0.26,
            radius * 0.055,
            if index % 2 == 1 { -2.7 } else { -0.45 },
            primary,
            0.1,
        );
        let bloom_color = if index % 3 == 0 { secondary } else { primary };
        for pass in 0..2u32 {
            g.move_to(x, top + radius * 0.14)
                .quadratic_curve_to(x - radius * 0.18, top - radius * 0.04, x - radius * 0.11, top - radius * 0.2)
                .line_to(x, top - radius * 0.1)
                .line_to(x + radius * 0.11, top - radius * 0.2)
                .quadratic_curve_to(x + radius * 0.18, top - radius * 0.04, x, top + radius * 0.14);
            if pass == 0 {
                g.fill(bloom_color, 0.12 + (index % 3) as f32 * 0.045);
            } else {
                g.stroke(bloom_color, 2.0, 0.65);
            }
        }
    }
}

/// Variant 26: wildflower rows — leaning stems, five-petal heads.
fn wildflower(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    for stem in 0..9u32 {
        let x = (-0.72 + stem as f32 * 0.18) * radius;
        let lean = (((seed + stem * 7) % 9) as f32 - 4.0) * radius * 0.018;
        let flower_y = (-0.45 + ((seed + stem * 3) % 6) as f32 * 0.08) * radius;
        g.move_to(x, radius * 0.72).quadratic_curve_to(x - lean, radius * 0.12, x + lean, flower_y).stroke(
            if stem % 2 == 1 { secondary } else { primary },
            1.5,
            0.42,
        );
        for petal in 0..5u32 {
            let angle = petal as f32 / 5.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            draw_petal(
                g,
                x + lean,
                flower_y,
                radius * 0.105,
                radius * 0.032,
                angle,
                if stem % 3 != 0 { primary } else { secondary },
                0.1,
            );
        }
        g.circle_fill(x + lean, flower_y, radius * 0.025, secondary, 0.48);
    }
}

/// Variant 27: fern frond — a curved spine with paired leaflets shrinking toward the tip.
fn fern(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let tilt = if seed % 2 == 1 { 0.18f32 } else { -0.18 };
    g.move_to(-radius * 0.12, radius * 0.72)
        .bezier_curve_to(-radius * 0.04, radius * 0.2, radius * 0.12, -radius * 0.24, radius * 0.02, -radius * 0.72)
        .stroke(primary, 3.0, 0.62);
    for index in 0..13u32 {
        let ratio = index as f32 / 13.0;
        let x = -radius * 0.12 + radius * 0.14 * ratio;
        let y = radius * (0.63 - ratio * 1.23);
        let length = radius * (0.3 - (ratio - 0.5).abs() * 0.18);
        draw_leaf(
            g,
            x,
            y,
            length,
            length * 0.22,
            std::f32::consts::PI + tilt - ratio * 0.25,
            if index % 3 != 0 { primary } else { secondary },
            0.09 + ratio * 0.05,
        );
        draw_leaf(
            g,
            x,
            y,
            length,
            length * 0.22,
            -tilt + ratio * 0.25,
            if index % 3 != 0 { secondary } else { primary },
            0.07 + ratio * 0.04,
        );
    }
}

/// Variant 28: ginkgo branch — fan leaves on stem ticks along a sweeping bough.
fn ginkgo(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    g.move_to(-radius * 0.72 * direction, radius * 0.55)
        .bezier_curve_to(
            -radius * 0.25 * direction,
            radius * 0.16,
            radius * 0.08 * direction,
            -radius * 0.12,
            radius * 0.65 * direction,
            -radius * 0.5,
        )
        .stroke(primary, 5.0, 0.38);
    for index in 0..8u32 {
        let ratio = index as f32 / 7.0;
        let x = (-0.58 + ratio * 1.12) * radius * direction;
        let y = (0.4 - ratio * 0.78 + (index as f32 * 1.8).sin() * 0.08) * radius;
        let angle = -1.1 + (index % 3) as f32 * 0.7;
        let size = radius * (0.13 + (index % 4) as f32 * 0.018);
        g.line(x, y, x + angle.cos() * size * 0.7, y + angle.sin() * size * 0.7, secondary, 1.5, 0.42);
        let cx = x + angle.cos() * size;
        let cy = y + angle.sin() * size;
        for pass in 0..2u32 {
            g.move_to(cx, cy);
            g.arc(cx, cy, size, angle + std::f32::consts::PI * 0.1, angle + std::f32::consts::PI * 0.9, false);
            g.line_to(cx, cy);
            if pass == 0 {
                g.fill(if index % 2 == 1 { primary } else { secondary }, 0.09 + (index % 3) as f32 * 0.04);
            } else {
                g.stroke(primary, 1.5, 0.58);
            }
        }
    }
}

/// Variant 29: climbing vine — three mirrored bezier runners with alternating leaves.
fn climbing_vine(g: &mut Graphics, radius: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let mirror = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    for vine in 0..3u32 {
        let offset = (vine as f32 - 1.0) * radius * 0.3;
        g.move_to(offset, radius * 0.76)
            .bezier_curve_to(
                offset + radius * 0.5 * mirror,
                radius * 0.38,
                offset - radius * 0.48 * mirror,
                -radius * 0.1,
                offset + radius * 0.22 * mirror,
                -radius * 0.76,
            )
            .stroke(if vine == 1 { secondary } else { primary }, if vine == 1 { 3.0 } else { 1.5 }, 0.46);
        for leaf in 0..5u32 {
            let ratio = (leaf + 1) as f32 / 6.0;
            let x = offset + (ratio * std::f32::consts::PI * 4.0 + vine as f32).sin() * radius * 0.16;
            let y = radius * (0.7 - ratio * 1.36);
            draw_leaf(
                g,
                x,
                y,
                radius * 0.2,
                radius * 0.055,
                if leaf % 2 == 1 { -0.25 } else { std::f32::consts::PI + 0.25 },
                if leaf % 2 == 1 { secondary } else { primary },
                0.08 + vine as f32 * 0.035,
            );
        }
    }
}

/// Variant 30: greenhouse — paned glass shell with a door and ground lines running to the bleed.
#[allow(clippy::too_many_arguments)]
fn greenhouse(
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
    let shell = [
        (-radius * 0.7, radius * 0.58),
        (-radius * 0.7, -radius * 0.12),
        (0.0, -radius * 0.62),
        (radius * 0.7, -radius * 0.12),
        (radius * 0.7, radius * 0.58),
    ];
    fill_polygon(g, &shell, primary, 0.055);
    stroke_polygon(g, &shell, primary, 0.68, 3.0);
    g.line(0.0, -radius * 0.62, 0.0, radius * 0.58, secondary, 2.0, 0.5);
    for pane in -3i32..=3 {
        let x = pane as f32 * radius * 0.18;
        g.line(
            x,
            radius * 0.58,
            x * 0.38,
            -radius * (0.58 - pane.unsigned_abs() as f32 * 0.04),
            if pane % 2 != 0 { secondary } else { primary },
            1.0,
            0.32,
        );
    }
    let door_x = radius * 0.2 * direction;
    g.rect_fill(door_x - radius * 0.13, radius * 0.08, radius * 0.26, radius * 0.5, secondary, 0.1);
    g.rect_stroke(door_x - radius * 0.13, radius * 0.08, radius * 0.26, radius * 0.5, secondary, 2.0, 0.62);
    g.line(-bleed_x, radius * 0.58, -radius * 0.7, radius * 0.58, primary, 1.0, 0.3);
    g.line(radius * 0.7, radius * 0.58, bleed_x, radius * 0.58, primary, 1.0, 0.3);
}

/// Variant 31: pagoda — four floors of curved roofs shrinking upward, spire leaning by seed.
#[allow(clippy::too_many_arguments)]
fn pagoda(g: &mut Graphics, radius: f32, width: f32, height: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let lean = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let (bleed_x, _) = shot_bleed(width, height, radius);
    for floor in 0..4u32 {
        let y = radius * (0.47 - floor as f32 * 0.27);
        let half_width = radius * (0.5 - floor as f32 * 0.075);
        let roof = [
            (-half_width * 1.18, y),
            (-half_width, y - radius * 0.11),
            (0.0, y - radius * 0.19),
            (half_width, y - radius * 0.11),
            (half_width * 1.18, y),
        ];
        fill_polygon(g, &roof, if floor % 2 == 1 { secondary } else { primary }, 0.07 + floor as f32 * 0.025);
        stroke_polygon(g, &roof, if floor % 2 == 1 { secondary } else { primary }, 0.58, 2.0);
        g.rect_fill(-half_width * 0.68, y, half_width * 1.36, radius * 0.17, primary, 0.035 + floor as f32 * 0.018);
        g.rect_stroke(-half_width * 0.68, y, half_width * 1.36, radius * 0.17, primary, 1.0, 0.36);
    }
    g.line(0.0, -radius * 0.62, radius * 0.035 * lean, -radius * 0.78, secondary, 3.0, 0.65);
    g.line(-bleed_x, radius * 0.64, -radius * 0.52, radius * 0.64, secondary, 1.0, 0.22);
    g.line(radius * 0.52, radius * 0.64, bleed_x, radius * 0.64, secondary, 1.0, 0.22);
}

/// Variant 32: city facade — a skyline of seeded towers with lit windows.
#[allow(clippy::too_many_arguments)]
fn city_facade(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let heights = [0.52f32, 0.88, 0.66, 1.08, 0.74, 0.94, 0.58];
    let building_width = radius * 0.205;
    for (index, &height_ratio) in heights.iter().enumerate() {
        let x = radius * (-0.73 + index as f32 * 0.24);
        let h = radius * height_ratio;
        let color = if index % 3 == 1 { secondary } else { primary };
        g.rect_fill(x, radius * 0.62 - h, building_width, h, color, 0.045 + (index % 3) as f32 * 0.035);
        g.rect_stroke(x, radius * 0.62 - h, building_width, h, color, if index == 3 { 3.0 } else { 1.5 }, 0.5);
        for row in 0..(height_ratio * 6.0).floor() as u32 {
            for column in 0..2u32 {
                if (row + column + index as u32 + seed) % 3 == 0 {
                    g.rect_fill(
                        x + radius * (0.035 + column as f32 * 0.085),
                        radius * 0.53 - h + row as f32 * radius * 0.13,
                        radius * 0.045,
                        radius * 0.055,
                        if column == 1 { secondary } else { primary },
                        0.2,
                    );
                }
            }
        }
    }
    g.line(-bleed_x, radius * 0.63, bleed_x, radius * 0.63, primary, 4.0, 0.48);
}

/// Variant 33: rice terraces — stacked contour bands weaving across the bleed.
#[allow(clippy::too_many_arguments)]
fn terraces(g: &mut Graphics, radius: f32, width: f32, height: f32, seed: u32, primary: [f32; 3], secondary: [f32; 3]) {
    let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
    let (bleed_x, _) = shot_bleed(width, height, radius);
    for band in 0..7u32 {
        let y = radius * (-0.5 + band as f32 * 0.16);
        let amplitude = radius * (0.09 + band as f32 * 0.012);
        g.move_to(-bleed_x, y)
            .bezier_curve_to(
                -radius * 0.35,
                y + amplitude * direction,
                radius * 0.08,
                y - amplitude * direction,
                bleed_x,
                y + amplitude * 0.35,
            )
            .line_to(bleed_x, y + radius * 0.12)
            .bezier_curve_to(
                radius * 0.12,
                y + radius * 0.04,
                -radius * 0.3,
                y + radius * 0.2,
                -bleed_x,
                y + radius * 0.12,
            )
            .fill(if band % 2 == 1 { secondary } else { primary }, 0.025 + band as f32 * 0.018);
        g.move_to(-bleed_x, y)
            .bezier_curve_to(
                -radius * 0.35,
                y + amplitude * direction,
                radius * 0.08,
                y - amplitude * direction,
                bleed_x,
                y + amplitude * 0.35,
            )
            .stroke(
                if band % 2 == 1 { secondary } else { primary },
                if band % 3 == 0 { 2.5 } else { 1.0 },
                0.34 + band as f32 * 0.04,
            );
    }
}

/// Variant 34: mountain lake — layered peaks behind calm water lines, sun disc aside.
#[allow(clippy::too_many_arguments)]
fn mountain_lake(
    g: &mut Graphics,
    radius: f32,
    width: f32,
    height: f32,
    seed: u32,
    primary: [f32; 3],
    secondary: [f32; 3],
) {
    let (bleed_x, _) = shot_bleed(width, height, radius);
    let shift = ((seed % 7) as f32 - 3.0) / 3.0 * radius * 0.04;
    let back = [
        (-bleed_x, radius * 0.1),
        (-radius * 0.42, -radius * 0.46),
        (-radius * 0.14, -radius * 0.16),
        (radius * 0.22, -radius * 0.62),
        (bleed_x, radius * 0.1),
    ];
    let front = [
        (-bleed_x, radius * 0.22),
        (-radius * 0.28 + shift, -radius * 0.2),
        (radius * 0.06, radius * 0.05),
        (radius * 0.48 + shift, -radius * 0.28),
        (bleed_x, radius * 0.22),
    ];
    fill_polygon(g, &back, secondary, 0.07);
    stroke_polygon(g, &back, secondary, 0.46, 1.5);
    fill_polygon(g, &front, primary, 0.12);
    stroke_polygon(g, &front, primary, 0.66, 2.5);
    for line in 0..7u32 {
        let y = radius * (0.28 + line as f32 * 0.07);
        let inset = radius * (0.08 + (line % 3) as f32 * 0.08);
        g.line(
            -bleed_x + inset,
            y,
            bleed_x - inset,
            y,
            if line % 2 == 1 { secondary } else { primary },
            1.0,
            0.2 + line as f32 * 0.035,
        );
    }
    g.circle_fill(-radius * 0.48, -radius * 0.48, radius * 0.1, secondary, 0.14);
    g.circle_stroke(-radius * 0.48, -radius * 0.48, radius * 0.13, secondary, 2.0, 0.5);
}

/// Variant 35: coastal cliff — a headland silhouette, lighthouse, and layered waves.
#[allow(clippy::too_many_arguments)]
fn coastal_cliff(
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
    let cliff = [
        (-bleed_x * direction, bleed_y),
        (-radius * 0.78 * direction, -radius * 0.1),
        (-radius * 0.5 * direction, -radius * 0.34),
        (-radius * 0.18 * direction, radius * 0.08),
        (radius * 0.08 * direction, radius * 0.58),
    ];
    fill_polygon(g, &cliff, primary, 0.11);
    stroke_polygon(g, &cliff, primary, 0.62, 2.5);
    let tower_x = -radius * 0.5 * direction;
    g.rect_fill(tower_x - radius * 0.09, -radius * 0.42, radius * 0.18, radius * 0.45, secondary, 0.12);
    g.rect_stroke(tower_x - radius * 0.09, -radius * 0.42, radius * 0.18, radius * 0.45, secondary, 2.0, 0.7);
    for pass in 0..2u32 {
        g.move_to(tower_x - radius * 0.14, -radius * 0.42)
            .line_to(tower_x, -radius * 0.56)
            .line_to(tower_x + radius * 0.14, -radius * 0.42);
        if pass == 0 {
            g.fill(secondary, 0.2);
        } else {
            g.line_to(tower_x - radius * 0.14, -radius * 0.42);
            g.stroke(secondary, 2.0, 0.72);
        }
    }
    for wave in 0..6u32 {
        let y = radius * (0.14 + wave as f32 * 0.1);
        g.move_to(-radius * 0.05 * direction, y)
            .quadratic_curve_to(radius * 0.35 * direction, y - radius * 0.08, bleed_x * direction, y)
            .stroke(
                if wave % 2 == 1 { secondary } else { primary },
                if wave % 3 == 0 { 2.0 } else { 1.0 },
                0.26 + wave as f32 * 0.045,
            );
    }
}
