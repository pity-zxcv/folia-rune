// Original tempera/temperaCurves.ts: pure, seed-driven generators for Tempera's rounded
// vocabulary: discs, lobed medallions, scalloped frills, arced ribbons and sticker plates.
// No randomness beyond the seed, geometry only — every curve is emitted as a polygon so the
// fill/outline factories take them unchanged.
//
// Convexity is load bearing: the hatch clipper cuts a line against edge half-planes, which
// only holds for convex shapes. `ellipse_polygon` and `rounded_rect_polygon` are convex and
// may be hatched; everything else here is concave (lobes, tips, notches), fill/outline only.
use crate::seed_hash::hash01;

/// A circle in composition space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disc {
    pub x: f64,
    pub y: f64,
    pub radius: f64,
}

/// Convex.
pub fn ellipse_polygon(cx: f64, cy: f64, rx: f64, ry: f64, segments: u32) -> Vec<(f32, f32)> {
    let count = segments.max(8) as usize;
    (0..count)
        .map(|index| {
            let angle = index as f64 / count as f64 * std::f64::consts::TAU;
            ((cx + angle.cos() * rx) as f32, (cy + angle.sin() * ry) as f32)
        })
        .collect()
}

/// Convex. The sticker plate: a rectangle whose corners are quarter arcs.
pub fn rounded_rect_polygon(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
    corner_segments: u32,
) -> Vec<(f32, f32)> {
    let limit = radius.min(width.min(height) / 2.0).max(0.0);
    let steps = corner_segments.max(1) as usize;
    let corners = [
        (x + width - limit, y + limit, -std::f64::consts::FRAC_PI_2),
        (x + width - limit, y + height - limit, 0.0),
        (x + limit, y + height - limit, std::f64::consts::FRAC_PI_2),
        (x + limit, y + limit, std::f64::consts::PI),
    ];
    let mut points = Vec::new();
    for (ccx, ccy, start) in corners {
        for step in 0..=steps {
            let angle = start + step as f64 / steps as f64 * std::f64::consts::FRAC_PI_2;
            points.push(((ccx + angle.cos() * limit) as f32, (ccy + angle.sin() * limit) as f32));
        }
    }
    points
}

/// Concave. An outline with `lobes` sinusoidal bumps, normalised so it still fits exactly in
/// rx/ry. A small amplitude reads as a cloud or a lace medallion, a large one as a rosette.
pub fn lobed_polygon(cx: f64, cy: f64, rx: f64, ry: f64, lobes: u32, amplitude: f64, segments: u32) -> Vec<(f32, f32)> {
    let count = segments.max(24) as usize;
    let petals = lobes.max(1) as f64;
    let swell = amplitude.max(0.0);
    (0..count)
        .map(|index| {
            let angle = index as f64 / count as f64 * std::f64::consts::TAU;
            let scale = (1.0 + (angle * petals).cos() * swell) / (1.0 + swell);
            ((cx + angle.cos() * rx * scale) as f32, (cy + angle.sin() * ry * scale) as f32)
        })
        .collect()
}

/// Concave. A band with a flat edge at `flat_y` and a row of tangent half-round bumps hanging
/// off `base_y` — the frill. Bump radius is half the bump width, so the count alone sets how
/// fine the lace reads.
pub fn scallop_band_polygon(
    x0: f64,
    x1: f64,
    flat_y: f64,
    base_y: f64,
    bumps: u32,
    segments_per_bump: u32,
) -> Vec<(f32, f32)> {
    let count = bumps.max(1) as usize;
    let steps = segments_per_bump.max(3) as usize;
    let span = (x1 - x0) / count as f64;
    let radius = span.abs() / 2.0;
    let direction = if base_y >= flat_y { 1.0 } else { -1.0 };
    let mut points: Vec<(f32, f32)> = vec![(x0 as f32, flat_y as f32), (x1 as f32, flat_y as f32)];
    // Walked right to left so the bumps chain onto the flat edge in one winding.
    for bump in (0..count).rev() {
        let cx = x0 + span * (bump as f64 + 0.5);
        for step in 0..=steps {
            let angle = step as f64 / steps as f64 * std::f64::consts::PI;
            points.push(((cx + angle.cos() * (span / 2.0)) as f32, (base_y + direction * angle.sin() * radius) as f32));
        }
    }
    points
}

/// Concave. The classic parametric heart, sampled and then normalised into the rx/ry box, so
/// callers size it like any other shape instead of carrying the curve's own scale.
pub fn heart_polygon(cx: f64, cy: f64, rx: f64, ry: f64, segments: u32) -> Vec<(f32, f32)> {
    let count = segments.max(16) as usize;
    let mut raw: Vec<(f64, f64)> = Vec::new();
    let (mut min_x, mut max_x, mut min_y, mut max_y) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for index in 0..count {
        let t = index as f64 / count as f64 * std::f64::consts::TAU;
        let x = t.sin().powi(3) * 16.0;
        // Negated: the curve is written for maths-up, compositions draw in screen-down space.
        let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        raw.push((x, y));
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let half_width = ((max_x - min_x) / 2.0).max(1e-6);
    let half_height = ((max_y - min_y) / 2.0).max(1e-6);
    let mid_x = (min_x + max_x) / 2.0;
    let mid_y = (min_y + max_y) / 2.0;
    raw.iter()
        .map(|&(x, y)| ((cx + (x - mid_x) / half_width * rx) as f32, (cy + (y - mid_y) / half_height * ry) as f32))
        .collect()
}

/// Concave. Four tips with a tight waist is the VN sparkle; more tips read as a star.
pub fn star_polygon(
    cx: f64,
    cy: f64,
    outer_radius: f64,
    inner_radius: f64,
    points: u32,
    rotation: f64,
) -> Vec<(f32, f32)> {
    let tips = points.max(3) as usize;
    (0..tips * 2)
        .map(|index| {
            let radius = if index % 2 == 0 { outer_radius } else { inner_radius };
            let angle =
                rotation - std::f64::consts::FRAC_PI_2 + index as f64 / (tips * 2) as f64 * std::f64::consts::TAU;
            ((cx + angle.cos() * radius) as f32, (cy + angle.sin() * radius) as f32)
        })
        .collect()
}

/// Concave. A band whose centreline sags along half a sine wave and whose ends are cut square,
/// so it can run past both frame edges and still read as one curved ribbon.
pub fn arc_ribbon_polygon(x0: f64, x1: f64, y: f64, thickness: f64, sag: f64, steps: u32) -> Vec<(f32, f32)> {
    let count = steps.max(4) as usize;
    let half = thickness / 2.0;
    let mut top: Vec<(f32, f32)> = Vec::new();
    let mut bottom: Vec<(f32, f32)> = Vec::new();
    for index in 0..=count {
        let progress = index as f64 / count as f64;
        let x = x0 + (x1 - x0) * progress;
        let centre = y + (progress * std::f64::consts::PI).sin() * sag;
        top.push((x as f32, (centre - half) as f32));
        bottom.push((x as f32, (centre + half) as f32));
    }
    let mut points = top;
    // Upstream walks the bottom edge backwards including BOTH endpoints (the ribbon is a
    // closed outline: top forward, bottom back) — 2*(count+1) vertices in total.
    points.extend(bottom.into_iter().rev());
    points
}

/// A seeded disc field on a jittered lattice. The lattice keeps the coverage even across the
/// frame; the per-cell jitter is what stops it reading as a grid of dots.
pub fn disc_field(seed: u32, salt: u32, width: f64, height: f64, count: u32, radius: f64) -> Vec<Disc> {
    let total = count as usize;
    if total == 0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let columns = ((total as f64 * (width / height)).sqrt().round() as usize).max(1);
    let rows = total.div_ceil(columns).max(1);
    let cell_width = width / columns as f64;
    let cell_height = height / rows as f64;
    (0..total)
        .map(|index| {
            let column = index % columns;
            let row = index / columns;
            Disc {
                x: cell_width * (column as f64 + 0.15 + hash01(seed, index as u32, salt) * 0.7),
                y: cell_height * (row as f64 + 0.15 + hash01(seed, index as u32, salt + 3) * 0.7),
                radius: radius * (0.55 + hash01(seed, index as u32, salt + 7) * 0.75),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heart_is_normalised_into_the_box() {
        let heart = heart_polygon(100.0, 100.0, 50.0, 40.0, 64);
        for &(x, y) in &heart {
            assert!((x - 100.0).abs() <= 50.5, "x inside rx: {x}");
            assert!((y - 100.0).abs() <= 40.5, "y inside ry: {y}");
        }
    }

    #[test]
    fn scallop_chains_all_bumps() {
        let band = scallop_band_polygon(0.0, 90.0, 0.0, 20.0, 9, 10);
        assert_eq!(band.len(), 2 + 9 * 11, "flat edge plus every bump vertex");
    }

    #[test]
    fn disc_field_is_seeded() {
        assert_eq!(disc_field(7, 11, 800.0, 500.0, 8, 40.0), disc_field(7, 11, 800.0, 500.0, 8, 40.0));
        assert_eq!(disc_field(7, 11, 800.0, 500.0, 8, 40.0).len(), 8);
    }
}
