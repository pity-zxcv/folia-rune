// The geometric-chaos motion graphics of type-impact and fragment-collage shots, ported from
// sonnetShotMg.ts variants 0-9. Each variant is a seeded deterministic drawing in shot-local
// coordinates centred on the origin; the renderer offsets and camera-poses the mesh like the
// original's shot container does.

use super::mgart::Graphics;

pub const GEO_VARIANT_COUNT: u32 = 100;

/// The original's resolveSonnetGeoVariant: the seed modulo the count, positive.
pub fn geo_variant(seed: u32) -> u32 {
    seed % GEO_VARIANT_COUNT
}

/// Sub-variants cycle independently of the primary index, exactly like resolveSonnetGeoSubVariant.
fn geo_sub_variant(seed: u32, count: u32) -> u32 {
    (seed / GEO_VARIANT_COUNT) % count
}

pub fn molecule_variant(seed: u32) -> u32 {
    geo_sub_variant(seed, 3)
}

/// Overscan extents so open paths continue beyond every viewport edge (sonnetShotMgViewport.ts).
pub fn shot_bleed(width: f32, height: f32, radius: f32) -> (f32, f32) {
    ((radius * 0.92).max(width * 0.64), (radius * 0.92).max(height * 0.64))
}

fn hexagon(_g: &mut Graphics, x: f32, y: f32, r: f32, rotation: f32) -> Vec<(f32, f32)> {
    let mut points = Vec::with_capacity(7);
    for j in 0..=6u32 {
        let angle = j as f32 * std::f32::consts::PI / 3.0 + rotation;
        points.push((x + r * angle.sin(), y - r * angle.cos()));
    }
    // f32 sin/cos of 2π misses the exact start point by ~1e-5·r, which would read as an open
    // ring downstream; the original's f64 error (~1e-16) is far below any visible scale.
    points[6] = points[0];
    points
}

/// Draws the seeded geo variant. `radius` is min(width, height) of the viewport, exactly like
/// the original; primary/secondary are the theme colors. Returns false for variants not yet
/// ported — the caller simply draws nothing, as the porting notes record.
pub fn draw_geo_variant(
    g: &mut Graphics,
    variant: u32,
    seed: u32,
    width: f32,
    height: f32,
    radius: f32,
    primary: [f32; 3],
    secondary: [f32; 3],
) -> bool {
    let _ = secondary;
    match variant {
        0 => {
            // Huge circular frame with sunburst.
            g.circle_stroke(0.0, 0.0, radius * 0.6, primary, 6.0, 0.8);
            g.circle_stroke(0.0, 0.0, radius * 0.58, primary, 2.0, 0.4);
            for i in 0..32u32 {
                let angle = i as f32 / 32.0 * std::f32::consts::TAU;
                let r1 = radius * (0.3 + (i % 3) as f32 * 0.05);
                let r2 = radius * 0.55;
                g.line(
                    angle.cos() * r1,
                    angle.sin() * r1,
                    angle.cos() * r2,
                    angle.sin() * r2,
                    primary,
                    1.0,
                    0.2 + (i % 2) as f32 * 0.1,
                );
            }
        }
        1 => {
            // Nested diamonds.
            let r = radius * 0.7;
            for (scale, width_, alpha) in [(1.0f32, 6.0f32, 0.8f32), (0.96, 2.0, 0.4), (0.4, 1.0, 0.6)] {
                let points = [(0.0, -r * scale), (r * scale, 0.0), (0.0, r * scale), (-r * scale, 0.0)];
                g.stroke_polygon(&points, primary, width_, alpha);
            }
            g.line(-r, 0.0, r, 0.0, primary, 1.0, 0.3);
            g.line(0.0, -r, 0.0, r, primary, 1.0, 0.3);
        }
        2 => {
            // Tech hexagon grid.
            for (r, w, a) in [(0.6f32, 6.0f32, 0.8f32), (0.57, 2.0, 0.4), (0.25, 1.0, 0.5)] {
                let points = hexagon(g, 0.0, 0.0, radius * r, 0.0);
                let _ = g;
                g.polyline(&points, w, [primary[0], primary[1], primary[2], a], true);
            }
            for j in 0..6u32 {
                let angle = j as f32 * std::f32::consts::PI / 3.0 - std::f32::consts::PI / 6.0;
                g.line(
                    angle.cos() * radius * 0.25,
                    angle.sin() * radius * 0.25,
                    angle.cos() * radius * 0.57,
                    angle.sin() * radius * 0.57,
                    primary,
                    2.0,
                    0.4,
                );
            }
        }
        3 => {
            // Organic molecules.
            let hex_r = radius * 0.22;
            match molecule_variant(seed) {
                0 => {
                    // Benzene cluster.
                    let draw_benzene = |g: &mut Graphics, cx: f32, cy: f32, scale: f32, rotation: f32| {
                        let r = hex_r * scale;
                        let points = hexagon(g, cx, cy, r, rotation);
                        let _ = g;
                        g.polyline(&points, 3.0, [primary[0], primary[1], primary[2], 0.8], true);
                        for j in (0..6u32).step_by(2) {
                            let inner = r * 0.82;
                            let a0 = j as f32 * std::f32::consts::PI / 3.0 + rotation;
                            let a1 = (j + 1) as f32 * std::f32::consts::PI / 3.0 + rotation;
                            g.line(
                                cx + inner * a0.sin(),
                                cy - inner * a0.cos(),
                                cx + inner * a1.sin(),
                                cy - inner * a1.cos(),
                                primary,
                                2.0,
                                0.5,
                            );
                        }
                    };
                    let r_main = hex_r * 1.2;
                    draw_benzene(g, 0.0, 0.0, 1.2, 0.0);
                    let dx = (std::f32::consts::PI / 3.0).sin() * r_main * 2.0;
                    draw_benzene(g, dx, 0.0, 1.2, 0.0);
                    let branch = (std::f32::consts::PI / 3.0).sin() * r_main * 2.0;
                    draw_benzene(
                        g,
                        -(std::f32::consts::PI / 6.0).sin() * branch,
                        -(std::f32::consts::PI / 6.0).cos() * branch,
                        1.2,
                        0.0,
                    );
                    g.move_to(0.0, r_main)
                        .line_to(0.0, r_main + radius * 0.2)
                        .line_to(radius * 0.15, r_main + radius * 0.35)
                        .stroke(primary, 2.0, 0.6);
                }
                1 => {
                    // Fused hexagon + pentagon with branches.
                    let points = hexagon(g, 0.0, 0.0, hex_r, 0.0);
                    let _ = g;
                    g.polyline(&points, 3.0, [primary[0], primary[1], primary[2], 0.8], true);
                    for j in [1u32, 4] {
                        let a0 = j as f32 * std::f32::consts::PI / 3.0;
                        let a1 = (j + 1) as f32 * std::f32::consts::PI / 3.0;
                        g.line(
                            hex_r * 0.8 * a0.sin(),
                            -hex_r * 0.8 * a0.cos(),
                            hex_r * 0.8 * a1.sin(),
                            -hex_r * 0.8 * a1.cos(),
                            primary,
                            2.0,
                            0.5,
                        );
                    }
                    let px1 = hex_r * 3.0f32.sqrt() / 2.0;
                    let py1 = -hex_r / 2.0;
                    let px2 = px1;
                    let py2 = hex_r / 2.0;
                    let pent_top = (px1 + hex_r * 0.8, py1 - hex_r * 0.1);
                    let pent_mid = (px1 + hex_r * 1.2, 0.0);
                    let pent_bot = (px2 + hex_r * 0.8, py2 + hex_r * 0.1);
                    g.move_to(px1, py1)
                        .line_to(pent_top.0, pent_top.1)
                        .line_to(pent_mid.0, pent_mid.1)
                        .line_to(pent_bot.0, pent_bot.1)
                        .line_to(px2, py2)
                        .stroke(primary, 3.0, 0.8);
                    let mut branch = |g: &mut Graphics, sx: f32, sy: f32, angle: f32, len: f32, node: bool| {
                        let ex = sx + angle.cos() * len;
                        let ey = sy + angle.sin() * len;
                        g.line(sx, sy, ex, ey, primary, 2.0, 0.6);
                        if node {
                            g.circle_stroke(ex, ey, 6.0, primary, 2.0, 0.8);
                        }
                    };
                    branch(g, 0.0, -hex_r, -std::f32::consts::PI / 2.0, radius * 0.15, true);
                    branch(
                        g,
                        -hex_r * 3.0f32.sqrt() / 2.0,
                        hex_r / 2.0,
                        std::f32::consts::PI * 0.8,
                        radius * 0.2,
                        true,
                    );
                    branch(
                        g,
                        -hex_r * 3.0f32.sqrt() / 2.0,
                        -hex_r / 2.0,
                        -std::f32::consts::PI * 0.8,
                        radius * 0.15,
                        false,
                    );
                    branch(g, pent_mid.0, pent_mid.1, 0.0, radius * 0.18, false);
                    branch(g, pent_mid.0 + radius * 0.18, pent_mid.1, std::f32::consts::PI / 4.0, radius * 0.1, true);
                }
                _ => {
                    // Linear polymer chain.
                    let seg_len = radius * 0.18;
                    let steps = 7u32;
                    let start_x = -seg_len * (steps as f32 / 2.0) * (std::f32::consts::PI / 6.0).cos();
                    let mut pts = Vec::new();
                    let (mut cx, mut cy) = (start_x, 0.0f32);
                    pts.push((cx, cy));
                    for i in 0..steps {
                        cx += seg_len * (std::f32::consts::PI / 6.0).cos();
                        cy = if i % 2 == 0 { 1.0 } else { -1.0 } * seg_len * (std::f32::consts::PI / 6.0).sin();
                        pts.push((cx, cy));
                    }
                    g.polyline(&pts, 3.0, [primary[0], primary[1], primary[2], 0.8], false);
                    let nx = -(std::f32::consts::PI / 6.0).sin() * 6.0;
                    let ny = (std::f32::consts::PI / 6.0).cos() * 6.0;
                    g.line(pts[1].0 + nx, pts[1].1 + ny, pts[2].0 + nx, pts[2].1 + ny, primary, 2.0, 0.5);
                    for i in 1..steps as usize {
                        let angle = if i % 2 == 0 { std::f32::consts::PI / 2.0 } else { -std::f32::consts::PI / 2.0 };
                        let by = pts[i].1 + angle.sin() * seg_len * 0.6;
                        let bx = pts[i].0;
                        g.line(pts[i].0, pts[i].1, bx, by, primary, 2.0, 0.5);
                        if i % 2 != 0 {
                            g.circle_stroke(bx, by, 5.0, primary, 2.0, 0.8);
                        } else {
                            g.line(bx, by, bx + seg_len * 0.5, by - seg_len * 0.3, primary, 2.0, 0.5);
                        }
                    }
                }
            }
        }
        4 => {
            // Atomic electron orbitals.
            let ell_r = radius * 0.7;
            for i in 0..3u32 {
                let angle = i as f32 * std::f32::consts::PI / 3.0;
                let steps = 60u32;
                let mut points = Vec::with_capacity(steps as usize + 1);
                for j in 0..=steps {
                    let t = j as f32 * std::f32::consts::TAU / steps as f32;
                    let ex = t.cos() * ell_r;
                    let ey = t.sin() * ell_r * 0.18;
                    points.push((ex * angle.cos() - ey * angle.sin(), ex * angle.sin() + ey * angle.cos()));
                }
                g.polyline(&points, 1.0, [primary[0], primary[1], primary[2], 0.3], false);
            }
            g.circle_fill(0.0, 0.0, radius * 0.05, primary, 0.8);
        }
        5 => {
            // Planet with rings and orbits.
            let planet_r = radius * 0.25;
            // Chained `.fill().stroke()` upstream: the stroke is dropped by the recorder.
            g.circle_fill(0.0, 0.0, planet_r, primary, 0.15);
            g.move_to(-planet_r * 0.7, -planet_r * 0.5)
                .quadratic_curve_to(0.0, -planet_r * 0.2, planet_r * 0.7, -planet_r * 0.5)
                .stroke(primary, 1.0, 0.4);
            g.move_to(-planet_r * 0.9, 0.0)
                .quadratic_curve_to(0.0, planet_r * 0.3, planet_r * 0.9, 0.0)
                .stroke(primary, 1.0, 0.4);
            let angle = std::f32::consts::PI / 6.0;
            for (rx, ry, w, a) in [
                (radius * 0.6, radius * 0.15, 4.0f32, 0.5f32),
                (radius * 0.66, radius * 0.1725, 1.0, 0.3),
                (radius * 0.75, radius * 0.195, 2.0, 0.2),
            ] {
                let steps = 60u32;
                let mut points = Vec::with_capacity(steps as usize + 1);
                for j in 0..=steps {
                    let t = j as f32 * std::f32::consts::TAU / steps as f32;
                    let ex = t.cos() * rx;
                    let ey = t.sin() * ry;
                    points.push((ex * angle.cos() - ey * angle.sin(), ex * angle.sin() + ey * angle.cos()));
                }
                g.polyline(&points, w, [primary[0], primary[1], primary[2], a], false);
            }
            g.circle_stroke(0.0, 0.0, radius * 0.7, primary, 1.0, 0.2);
            let orbit_angle = std::f32::consts::PI / 4.0;
            g.circle_fill(orbit_angle.cos() * radius * 0.7, orbit_angle.sin() * radius * 0.7, 8.0, primary, 0.6);
        }
        6 => {
            // Wireframe mountains.
            let (bleed_x, bleed_y) = shot_bleed(width, height, radius);
            let w = bleed_x * 1.08;
            let h = radius * 0.8;
            let base_y = radius * 0.2;
            g.circle_stroke(0.0, base_y - h * 0.6, radius * 0.3, primary, 2.0, 0.4);
            for i in 0..5u32 {
                let y = base_y - h * 0.6 + i as f32 * 15.0;
                g.line(-bleed_x, y, bleed_x, y, primary, 1.0, 0.3);
            }
            let peaks = 7u32;
            for layer in 0..3u32 {
                let layer_w = w * (1.0 + layer as f32 * 0.2);
                let layer_h = h * (0.5 + layer as f32 * 0.25);
                let mut points = vec![(-layer_w / 2.0, base_y)];
                for i in 1..peaks {
                    let px = -layer_w / 2.0 + (layer_w / peaks as f32) * i as f32;
                    let py = base_y - layer_h * (0.3 + 0.7 * ((seed + layer * 11 + i * 7) as f32).sin().abs());
                    points.push((px, py));
                }
                points.push((layer_w / 2.0, base_y));
                g.polyline(
                    &points,
                    3.0 - layer as f32,
                    [primary[0], primary[1], primary[2], 0.6 - layer as f32 * 0.15],
                    false,
                );
            }
            g.line(-w, base_y, w, base_y, primary, 4.0, 0.8);
            for i in 0..5u32 {
                let grid_y = base_y + (i as f32).powf(1.5) * 12.0;
                g.line(-w, grid_y, w, grid_y, primary, 1.0, 0.4 - i as f32 * 0.08);
            }
            for i in -4i32..=4 {
                g.line(i as f32 * radius * 0.2, base_y, i as f32 * bleed_x * 0.32, bleed_y, primary, 1.0, 0.3);
            }
        }
        7 => {
            // Radar / concentric target.
            for i in 1..=6u32 {
                let r = radius * 0.15 * i as f32;
                g.circle_stroke(0.0, 0.0, r, primary, if i % 2 == 0 { 2.0 } else { 1.0 }, 0.2 + (i % 3) as f32 * 0.1);
            }
            g.line(-radius * 0.9, 0.0, radius * 0.9, 0.0, primary, 1.0, 0.4);
            g.line(0.0, -radius * 0.9, 0.0, radius * 0.9, primary, 1.0, 0.4);
            g.move_to(0.0, 0.0);
            g.arc(0.0, 0.0, radius * 0.75, 0.0, std::f32::consts::PI / 4.0, false);
            g.line_to(0.0, 0.0);
            g.fill(primary, 0.1);
            g.stroke(primary, 2.0, 0.5);
            let r_outer = radius * 0.8;
            for i in 0..72u32 {
                let angle = i as f32 / 72.0 * std::f32::consts::TAU;
                let len = if i % 18 == 0 {
                    20.0
                } else if i % 6 == 0 {
                    10.0
                } else {
                    5.0
                };
                g.line(
                    angle.cos() * r_outer,
                    angle.sin() * r_outer,
                    angle.cos() * (r_outer + len),
                    angle.sin() * (r_outer + len),
                    primary,
                    1.0,
                    0.4,
                );
            }
            let lock_angle = (seed % 360) as f32 * std::f32::consts::PI / 180.0;
            let lock_r = radius * 0.45;
            let lx = lock_angle.cos() * lock_r;
            let ly = lock_angle.sin() * lock_r;
            g.rect_stroke(lx - 15.0, ly - 15.0, 30.0, 30.0, primary, 2.0, 0.8);
            g.line(lx, ly - 20.0, lx, ly + 20.0, primary, 1.0, 0.6);
            g.line(lx - 20.0, ly, lx + 20.0, ly, primary, 1.0, 0.6);
        }
        8 => {
            // Technical HUD decorative frame.
            let fw = radius * 0.85;
            let fh = radius * 0.65;
            let bracket = radius * 0.15;
            for (cx, cy, sx, sy) in
                [(-fw, -fh, -1.0f32, -1.0f32), (fw, -fh, 1.0, -1.0), (-fw, fh, -1.0, 1.0), (fw, fh, 1.0, 1.0)]
            {
                g.move_to(cx - sx * bracket, cy)
                    .line_to(cx, cy)
                    .line_to(cx, cy - sy * bracket)
                    .stroke(primary, 3.0, 0.7);
                g.move_to(cx - sx * bracket * 0.8, cy - sy * 8.0)
                    .line_to(cx - sx * 8.0, cy - sy * 8.0)
                    .line_to(cx - sx * 8.0, cy - sy * bracket * 0.8)
                    .stroke(primary, 1.0, 0.4);
            }
            let mut i = -fw + 20.0;
            while i < fw - 20.0 {
                let tall = if (i as i32) % 60 == 0 { 12.0 } else { 6.0 };
                g.line(i, -fh, i, -fh - tall, primary, 1.0, 0.5);
                g.line(i, fh, i, fh + tall, primary, 1.0, 0.5);
                i += 20.0;
            }
            g.circle_stroke(0.0, 0.0, radius * 0.1, primary, 2.0, 0.4);
            g.line(-radius * 0.15, 0.0, radius * 0.15, 0.0, primary, 1.0, 0.4);
            g.line(0.0, -radius * 0.15, 0.0, radius * 0.15, primary, 1.0, 0.4);
            g.rect_fill(-fw, -fh + 20.0, 10.0, 40.0, primary, 0.5);
            g.rect_fill(-fw, -fh + 65.0, 10.0, 15.0, primary, 0.3);
            g.rect_fill(fw - 10.0, fh - 60.0, 10.0, 40.0, primary, 0.5);
        }
        9 => {
            // Isometric cubes.
            let mut cube = |g: &mut Graphics, cx: f32, cy: f32, size: f32, alpha: f32| {
                let dy = size * 0.5;
                let dx = size * 0.866;
                // The original chains `.fill(…).stroke(…)` on each face, and its recorder
                // resets the path at the fill — the strokes never render upstream. Truth is
                // what the original draws, so the cubes are flat fills without outlines.
                let top = [(cx, cy - size), (cx + dx, cy - dy), (cx, cy), (cx - dx, cy - dy)];
                g.fill_polygon(&top, primary, alpha * 0.15);
                let right = [(cx, cy), (cx + dx, cy - dy), (cx + dx, cy + size - dy), (cx, cy + size)];
                g.fill_polygon(&right, primary, alpha * 0.3);
                let left = [(cx, cy), (cx - dx, cy - dy), (cx - dx, cy + size - dy), (cx, cy + size)];
                g.fill_polygon(&left, primary, alpha * 0.05);
            };
            cube(g, 0.0, 0.0, radius * 0.35, 0.8);
            cube(g, radius * 0.4, -radius * 0.15, radius * 0.2, 0.5);
            cube(g, -radius * 0.45, radius * 0.25, radius * 0.25, 0.6);
            cube(g, 0.0, radius * 0.45, radius * 0.15, 0.4);
            g.line(0.0, 0.0, radius * 0.4, -radius * 0.15, primary, 1.0, 0.3);
            g.line(0.0, 0.0, -radius * 0.45, radius * 0.25, primary, 1.0, 0.3);
        }
        10 => {
            // Constellation network: seeded nodes, links fading with distance.
            g.circle_stroke(0.0, 0.0, radius * 0.75, primary, 1.0, 0.2);
            g.circle_stroke(0.0, 0.0, radius * 0.73, primary, 2.0, 0.1);
            let mut nodes = Vec::with_capacity(18);
            for i in 0..18u32 {
                let r = radius * (0.1 + ((seed.wrapping_mul(17).wrapping_add(i * 23)) % 65) as f32 / 100.0);
                let angle = ((seed.wrapping_mul(11).wrapping_add(i * 37)) % 360) as f32 * std::f32::consts::PI / 180.0;
                nodes.push((angle.cos() * r, angle.sin() * r));
            }
            for i in 0..nodes.len() {
                let (xi, yi) = nodes[i];
                g.circle_fill(xi, yi, 3.0, primary, 0.7);
                g.circle_stroke(xi, yi, 6.0, primary, 1.0, 0.3);
                for j in (i + 1)..nodes.len() {
                    let (xj, yj) = nodes[j];
                    let dist = (xi - xj).hypot(yi - yj);
                    if dist < radius * 0.45 {
                        g.line(xi, yi, xj, yj, primary, 1.0, 0.4 * (1.0 - dist / (radius * 0.45)));
                    }
                }
            }
        }
        11 => {
            // Crescent moon, wireframe full moon, and the phase orbit with mini moons.
            let moon_r = radius * 0.4;
            g.move_to(0.0, -moon_r);
            g.arc(0.0, 0.0, moon_r, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, false);
            g.quadratic_curve_to(-moon_r * 0.4, 0.0, 0.0, -moon_r);
            g.fill(primary, 0.8);
            g.circle_stroke(0.0, 0.0, moon_r, primary, 1.0, 0.3);
            let orbit_r = radius * 0.65;
            g.circle_stroke(0.0, 0.0, orbit_r, primary, 1.0, 0.2);
            for i in 0..8u32 {
                let angle = i as f32 / 8.0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let mx = angle.cos() * orbit_r;
                let my = angle.sin() * orbit_r;
                g.circle_stroke(mx, my, 8.0, primary, 1.0, 0.5);
                if i == 4 {
                    g.circle_fill(mx, my, 6.0, primary, 0.8);
                } else if i != 0 {
                    g.move_to(mx, my - 6.0);
                    g.arc(mx, my, 6.0, -std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2, i > 4);
                    g.line_to(mx, my - 6.0);
                    g.fill(primary, 0.5);
                }
            }
            let mut star = |g: &mut Graphics, sx: f32, sy: f32, sr: f32| {
                g.move_to(sx, sy - sr)
                    .line_to(sx + sr * 0.2, sy - sr * 0.2)
                    .line_to(sx + sr, sy)
                    .line_to(sx + sr * 0.2, sy + sr * 0.2)
                    .line_to(sx, sy + sr)
                    .line_to(sx - sr * 0.2, sy + sr * 0.2)
                    .line_to(sx - sr, sy)
                    .line_to(sx - sr * 0.2, sy - sr * 0.2)
                    .fill(primary, 0.7);
            };
            star(g, -radius * 0.4, -radius * 0.5, 12.0);
            star(g, radius * 0.5, -radius * 0.3, 8.0);
            star(g, -radius * 0.2, radius * 0.5, 15.0);
        }
        12 => {
            // Multi-layered geometric lotus with quadratic petals and bezier vines.
            let petal_len = radius * 0.5;
            let mut petal = |g: &mut Graphics, angle: f32, length: f32, width: f32, alpha: f32| {
                let end_x = angle.cos() * length;
                let end_y = angle.sin() * length;
                let ctrl_dist = length * 0.5;
                let lca = angle - width;
                let (c1x, c1y) = (lca.cos() * ctrl_dist, lca.sin() * ctrl_dist);
                let rca = angle + width;
                let (c2x, c2y) = (rca.cos() * ctrl_dist, rca.sin() * ctrl_dist);
                g.move_to(0.0, 0.0);
                g.quadratic_curve_to(c1x, c1y, end_x, end_y);
                g.quadratic_curve_to(c2x, c2y, 0.0, 0.0);
                g.stroke(primary, 1.0, alpha);
                if alpha > 0.5 {
                    g.fill(primary, alpha * 0.2);
                }
            };
            for layer in 0..4u32 {
                let petals = 8 + layer * 4;
                let current_len = petal_len * (1.0 - layer as f32 * 0.2);
                let current_width = 0.3 - layer as f32 * 0.05;
                let offset = layer as f32 * (std::f32::consts::PI / petals as f32);
                for i in 0..petals {
                    let angle = i as f32 / petals as f32 * std::f32::consts::TAU + offset;
                    petal(g, angle, current_len, current_width, 0.8 - layer as f32 * 0.15);
                }
            }
            g.circle_stroke(0.0, 0.0, radius * 0.08, primary, 2.0, 0.8);
            g.circle_fill(0.0, 0.0, radius * 0.03, primary, 0.9);
            let stem_r = radius * 0.65;
            for i in 0..3u32 {
                let start_angle = i as f32 / 3.0 * std::f32::consts::TAU;
                g.move_to(start_angle.cos() * stem_r, start_angle.sin() * stem_r);
                g.bezier_curve_to(
                    (start_angle + 1.0).cos() * stem_r * 1.2,
                    (start_angle + 1.0).sin() * stem_r * 1.2,
                    (start_angle + 2.0).cos() * stem_r * 0.8,
                    (start_angle + 2.0).sin() * stem_r * 0.8,
                    (start_angle + 3.0).cos() * stem_r,
                    (start_angle + 3.0).sin() * stem_r,
                )
                .stroke(primary, 1.0, 0.4);
                let lx = (start_angle + 1.5).cos() * stem_r * 1.05;
                let ly = (start_angle + 1.5).sin() * stem_r * 1.05;
                g.circle_fill(lx, ly, 4.0, primary, 0.6);
            }
        }
        13 => {
            // Seed of Life: intersecting circle layers, secondary-colour outer ring.
            let sofl_r = radius * 0.25;
            g.circle_stroke(0.0, 0.0, sofl_r, primary, 1.5, 0.35);
            for i in 0..6u32 {
                let angle = i as f32 / 6.0 * std::f32::consts::TAU;
                g.circle_stroke(angle.cos() * sofl_r, angle.sin() * sofl_r, sofl_r, primary, 1.5, 0.2);
            }
            for i in 0..12u32 {
                let angle = i as f32 / 12.0 * std::f32::consts::TAU;
                let dist = if i % 2 == 0 { sofl_r * 2.0 } else { sofl_r * 3.0f32.sqrt() };
                g.circle_stroke(angle.cos() * dist, angle.sin() * dist, sofl_r, secondary, 1.0, 0.1);
            }
            g.circle_stroke(0.0, 0.0, sofl_r * 3.0, primary, 1.5, 0.2);
            g.circle_stroke(0.0, 0.0, sofl_r * 3.1, secondary, 1.0, 0.08);
            for i in 0..12u32 {
                let angle = i as f32 / 12.0 * std::f32::consts::TAU;
                g.line(
                    angle.cos() * sofl_r * 0.5,
                    angle.sin() * sofl_r * 0.5,
                    angle.cos() * sofl_r * 3.0,
                    angle.sin() * sofl_r * 3.0,
                    secondary,
                    1.0,
                    0.05,
                );
            }
        }
        14 => {
            // Large translucent architectural monoliths.
            let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
            solid_cuboid(
                g,
                radius * 0.18 * direction,
                radius * 0.03,
                radius * 0.62,
                radius * 0.7,
                radius * 0.22 * direction,
                -radius * 0.16,
                primary,
                0.34,
            );
            solid_cuboid(
                g,
                -radius * 0.48 * direction,
                radius * 0.24,
                radius * 0.28,
                radius * 0.38,
                radius * 0.12 * direction,
                -radius * 0.09,
                primary,
                0.24,
            );
            solid_cuboid(
                g,
                radius * 0.55 * direction,
                -radius * 0.3,
                radius * 0.2,
                radius * 0.26,
                radius * 0.09 * direction,
                -radius * 0.07,
                primary,
                0.2,
            );
        }
        15 => {
            // Floating triangular prisms.
            let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
            triangular_prism(
                g,
                -radius * 0.12 * direction,
                radius * 0.02,
                radius * 0.72,
                radius * 0.68,
                radius * 0.18 * direction,
                -radius * 0.13,
                primary,
                0.34,
            );
            triangular_prism(
                g,
                radius * 0.48 * direction,
                radius * 0.26,
                radius * 0.28,
                radius * 0.25,
                -radius * 0.08 * direction,
                -radius * 0.06,
                primary,
                0.22,
            );
            triangular_prism(
                g,
                -radius * 0.5 * direction,
                -radius * 0.3,
                radius * 0.2,
                radius * 0.18,
                radius * 0.06 * direction,
                -radius * 0.05,
                primary,
                0.18,
            );
        }
        16 => {
            // Faceted hexagonal solids.
            let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
            hexagonal_prism(
                g,
                radius * 0.12 * direction,
                0.0,
                radius * 0.68,
                radius * 0.72,
                radius * 0.2 * direction,
                -radius * 0.14,
                primary,
                0.32,
            );
            hexagonal_prism(
                g,
                -radius * 0.48 * direction,
                radius * 0.27,
                radius * 0.25,
                radius * 0.28,
                radius * 0.07 * direction,
                -radius * 0.05,
                primary,
                0.2,
            );
            hexagonal_prism(
                g,
                radius * 0.52 * direction,
                -radius * 0.3,
                radius * 0.18,
                radius * 0.2,
                -radius * 0.06 * direction,
                -radius * 0.045,
                primary,
                0.17,
            );
        }
        17 => {
            // Trapezoid prisms and low architectural plinths.
            let direction = if seed % 2 == 0 { 1.0f32 } else { -1.0 };
            trapezoid_prism(
                g,
                radius * 0.12 * direction,
                radius * 0.04,
                radius * 0.3,
                radius * 0.68,
                radius * 0.62,
                radius * 0.18 * direction,
                -radius * 0.13,
                primary,
                0.34,
            );
            trapezoid_prism(
                g,
                -radius * 0.42 * direction,
                radius * 0.28,
                radius * 0.2,
                radius * 0.38,
                radius * 0.22,
                radius * 0.08 * direction,
                -radius * 0.06,
                primary,
                0.21,
            );
            trapezoid_prism(
                g,
                radius * 0.5 * direction,
                -radius * 0.3,
                radius * 0.2,
                radius * 0.12,
                radius * 0.22,
                -radius * 0.06 * direction,
                -radius * 0.05,
                primary,
                0.18,
            );
        }
        _ => {
            // Variants 18+ cascade through the additional, themed, open-frame and extended
            // families exactly like the original's else branch.
            return super::mgadd::draw_additional(g, variant, radius, width, height, seed, primary, secondary);
        }
    }
    true
}

/// The seeded rotation the original applies to the geo node — baked into the vertices at the
/// scene build since it never animates. `keepsUpright` variants stand except the HUD frame,
/// which rotates in quarter turns (sonnetShotMg.ts).
pub fn geo_rotation(variant: u32, seed: u32) -> f32 {
    const KEEPS_UPRIGHT: [u32; 10] = [6, 8, 9, 14, 15, 16, 17, 20, 22, 23];
    let keeps_upright = KEEPS_UPRIGHT.contains(&variant) || variant >= 24;
    if !keeps_upright {
        (seed.wrapping_mul(13) % 360) as f32 * std::f32::consts::PI / 180.0
    } else if variant == 8 {
        geo_sub_variant(seed, 4) as f32 * std::f32::consts::FRAC_PI_2
    } else {
        0.0
    }
}

/// sonnetSpatialMgGeometry.ts drawFace: a filled polygon, nothing more.
fn draw_face(g: &mut Graphics, points: &[(f32, f32)], color: [f32; 3], alpha: f32) {
    g.fill_polygon(points, color, alpha);
}

/// drawSonnetSolidCuboid: front face plus the top and side depth faces.
#[allow(clippy::too_many_arguments)]
fn solid_cuboid(
    g: &mut Graphics,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    depth_x: f32,
    depth_y: f32,
    color: [f32; 3],
    alpha: f32,
) {
    let left = x - width / 2.0;
    let right = x + width / 2.0;
    let top = y - height / 2.0;
    let bottom = y + height / 2.0;
    let front = [(left, top), (right, top), (right, bottom), (left, bottom)];
    let top_face = [(left, top), (left + depth_x, top + depth_y), (right + depth_x, top + depth_y), (right, top)];
    let side_face =
        [(right, top), (right + depth_x, top + depth_y), (right + depth_x, bottom + depth_y), (right, bottom)];
    draw_face(g, &top_face, color, alpha * 0.42);
    draw_face(g, &side_face, color, alpha * 0.68);
    draw_face(g, &front, color, alpha * 0.24);
}

/// drawSonnetExtrudedPolygon: depth-extruded front face with shaded side quads.
fn extruded_polygon(g: &mut Graphics, front: &[(f32, f32)], depth_x: f32, depth_y: f32, color: [f32; 3], alpha: f32) {
    let back: Vec<(f32, f32)> = front.iter().map(|&(x, y)| (x + depth_x, y + depth_y)).collect();
    for index in 0..front.len() {
        let next = (index + 1) % front.len();
        draw_face(
            g,
            &[front[index], back[index], back[next], front[next]],
            color,
            alpha * (0.34 + (index % 3) as f32 * 0.12),
        );
    }
    draw_face(g, front, color, alpha * 0.22);
}

#[allow(clippy::too_many_arguments)]
fn triangular_prism(
    g: &mut Graphics,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    depth_x: f32,
    depth_y: f32,
    color: [f32; 3],
    alpha: f32,
) {
    extruded_polygon(
        g,
        &[(x, y - height / 2.0), (x + width / 2.0, y + height / 2.0), (x - width / 2.0, y + height / 2.0)],
        depth_x,
        depth_y,
        color,
        alpha,
    );
}

#[allow(clippy::too_many_arguments)]
fn hexagonal_prism(
    g: &mut Graphics,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    depth_x: f32,
    depth_y: f32,
    color: [f32; 3],
    alpha: f32,
) {
    extruded_polygon(
        g,
        &[
            (x - width * 0.25, y - height / 2.0),
            (x + width * 0.25, y - height / 2.0),
            (x + width / 2.0, y),
            (x + width * 0.25, y + height / 2.0),
            (x - width * 0.25, y + height / 2.0),
            (x - width / 2.0, y),
        ],
        depth_x,
        depth_y,
        color,
        alpha,
    );
}

#[allow(clippy::too_many_arguments)]
fn trapezoid_prism(
    g: &mut Graphics,
    x: f32,
    y: f32,
    top_width: f32,
    bottom_width: f32,
    height: f32,
    depth_x: f32,
    depth_y: f32,
    color: [f32; 3],
    alpha: f32,
) {
    extruded_polygon(
        g,
        &[
            (x - top_width / 2.0, y - height / 2.0),
            (x + top_width / 2.0, y - height / 2.0),
            (x + bottom_width / 2.0, y + height / 2.0),
            (x - bottom_width / 2.0, y + height / 2.0),
        ],
        depth_x,
        depth_y,
        color,
        alpha,
    );
}
