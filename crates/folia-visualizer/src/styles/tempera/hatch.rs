// Original tempera/temperaHatch.ts: the screentone hatch — parallel strokes clipped against
// convex polygons by half-plane intersection — plus the seeded path/mark builders that make
// up the decor grammar. Pure geometry; the mesh recording lives in tgart.
use crate::seed_hash::hash01;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HatchSpec {
    pub angle: f64,
    pub spacing: f64,
    pub width: f64,
}

/// Picks a hatch angle/spacing/width triple from the seed; density steps stay coarse so the
/// same shape reads as one tone rather than as moiré.
pub fn hatch_spec(seed: u32, salt: u32, scale: f64) -> HatchSpec {
    let angle_index = (hash01(seed, 1, salt) * 4.0).floor() as usize;
    let angle = [
        -std::f64::consts::FRAC_PI_4,
        std::f64::consts::FRAC_PI_4,
        -std::f64::consts::FRAC_PI_3,
        std::f64::consts::FRAC_PI_6,
    ]
    .get(angle_index)
    .copied()
    .unwrap_or(std::f64::consts::FRAC_PI_4);
    let density = (hash01(seed, 2, salt) * 3.0).floor() as usize;
    let spacing = [9.0, 13.0, 18.0].get(density).copied().unwrap_or(13.0) * scale;
    let width = (spacing * (0.16 + hash01(seed, 3, salt) * 0.14)).max(0.8);
    HatchSpec { angle, spacing, width }
}

pub fn rect_polygon(x: f32, y: f32, width: f32, height: f32) -> Vec<(f32, f32)> {
    vec![(x, y), (x + width, y), (x + width, y + height), (x, y + height)]
}

/// Convex polygon approximation of a circle, so the hatch clipper can fill round windows too.
pub fn circle_polygon(cx: f32, cy: f32, radius: f32, segments: usize) -> Vec<(f32, f32)> {
    let count = segments.max(6);
    (0..count)
        .map(|index| {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            (cx + angle.cos() * radius, cy + angle.sin() * radius)
        })
        .collect()
}

pub fn diamond_polygon(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<(f32, f32)> {
    vec![(cx, cy - ry), (cx + rx, cy), (cx, cy + ry), (cx - rx, cy)]
}

/// Clips an infinite line against a convex polygon by intersecting the edge half-planes;
/// None when the line misses the shape entirely.
fn clip_to_convex(
    polygon: &[(f32, f32)],
    ax: f32,
    ay: f32,
    dx: f32,
    dy: f32,
    span: f32,
) -> Option<((f32, f32), (f32, f32))> {
    let count = polygon.len();
    let mut cx = 0.0;
    let mut cy = 0.0;
    for point in polygon {
        cx += point.0;
        cy += point.1;
    }
    cx /= count as f32;
    cy /= count as f32;

    let mut t_min = -span;
    let mut t_max = span;
    for index in 0..count {
        let (x0, y0) = polygon[index];
        let (x1, y1) = polygon[(index + 1) % count];
        let mut nx = y1 - y0;
        let mut ny = -(x1 - x0);
        // Force the normal outward by testing it against the polygon centroid.
        if nx * (cx - x0) + ny * (cy - y0) > 0.0 {
            nx = -nx;
            ny = -ny;
        }
        let denominator = nx * dx + ny * dy;
        let numerator = nx * (ax - x0) + ny * (ay - y0);
        if denominator.abs() < 1e-9 {
            if numerator > 0.0 {
                return None;
            }
            continue;
        }
        let t = -numerator / denominator;
        if denominator > 0.0 {
            t_max = t_max.min(t);
        } else {
            t_min = t_min.max(t);
        }
        if t_min > t_max {
            return None;
        }
    }
    if t_max - t_min < 0.5 {
        return None;
    }
    Some(((ax + dx * t_min, ay + dy * t_min), (ax + dx * t_max, ay + dy * t_max)))
}

const MAX_HATCH_LINES: usize = 320;

/// Fills a convex polygon with parallel strokes; `coverage` (0..1) trims the ends so the fill
/// can grow open from the shape center during a shot enter animation.
pub fn hatch_lines(polygon: &[(f32, f32)], spec: HatchSpec, coverage: f64) -> Vec<((f32, f32), (f32, f32))> {
    if polygon.len() < 3 || spec.spacing <= 0.0 {
        return Vec::new();
    }
    let (mut min_x, mut max_x, mut min_y, mut max_y) =
        (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
    for point in polygon {
        min_x = min_x.min(point.0);
        max_x = max_x.max(point.0);
        min_y = min_y.min(point.1);
        max_y = max_y.max(point.1);
    }
    let center_x = (min_x + max_x) / 2.0;
    let center_y = (min_y + max_y) / 2.0;
    let diagonal = ((max_x - min_x).powi(2) + (max_y - min_y).powi(2)).sqrt();
    if diagonal <= 0.0 {
        return Vec::new();
    }
    let dx = spec.angle.cos() as f32;
    let dy = spec.angle.sin() as f32;
    // Step perpendicular to the stroke direction, sweeping the full shape diagonal.
    let px = -dy;
    let py = dx;
    // The sweep runs both ways from the shape center, so half the diagonal is enough.
    let steps = ((diagonal / (spec.spacing as f32 * 2.0)).ceil() as usize + 2).min(MAX_HATCH_LINES / 2);
    let coverage = coverage.clamp(0.0, 1.0) as f32;
    let mut lines = Vec::new();
    for step in -(steps as i32)..=steps as i32 {
        let offset = step as f32 * spec.spacing as f32;
        let Some(((x1, y1), (x2, y2))) =
            clip_to_convex(polygon, center_x + px * offset, center_y + py * offset, dx, dy, diagonal)
        else {
            continue;
        };
        if coverage >= 1.0 {
            lines.push(((x1, y1), (x2, y2)));
            continue;
        }
        let mid_x = (x1 + x2) / 2.0;
        let mid_y = (y1 + y2) / 2.0;
        lines.push((
            (mid_x + (x1 - mid_x) * coverage, mid_y + (y1 - mid_y) * coverage),
            (mid_x + (x2 - mid_x) * coverage, mid_y + (y2 - mid_y) * coverage),
        ));
    }
    lines
}

// ---- seeded path/mark builders (the decor grammar shared by every composition) ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecorMark {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub rotation: f64,
}

/// Hand-drawn look without textures: a jittered spiral polyline that reads as a scribbled loop.
pub fn scribble_path(seed: u32, salt: u32, cx: f64, cy: f64, radius: f64, turns: u32) -> Vec<(f32, f32)> {
    let per_turn = 13usize;
    let total = per_turn.max((per_turn as f64 * turns.max(1) as f64).round() as usize);
    let mut points = Vec::new();
    for index in 0..=total {
        let progress = index as f64 / total as f64;
        let angle = progress * std::f64::consts::TAU * turns.max(1) as f64;
        let jitter_r = (hash01(seed, index as u32, salt) - 0.5) * radius * 0.26;
        let jitter_a = (hash01(seed, index as u32, salt + 7) - 0.5) * 0.22;
        let current_radius = radius * (0.52 + 0.48 * progress) + jitter_r;
        points.push((
            (cx + (angle + jitter_a).cos() * current_radius) as f32,
            (cy + (angle + jitter_a).sin() * current_radius * 0.82) as f32,
        ));
    }
    points
}

/// Wobbling horizontal edge used along the bottom of poster compositions.
pub fn wavy_path(seed: u32, salt: u32, x0: f64, x1: f64, y: f64, amplitude: f64, steps: u32) -> Vec<(f32, f32)> {
    let safe_steps = steps.max(2) as usize;
    let mut points = Vec::new();
    for index in 0..=safe_steps {
        let progress = index as f64 / safe_steps as f64;
        let wave = (progress * std::f64::consts::TAU * 1.5 + hash01(seed, 0, salt) * std::f64::consts::TAU).sin();
        let jitter = (hash01(seed, index as u32, salt) - 0.5) * amplitude * 0.5;
        points.push(((x0 + (x1 - x0) * progress) as f32, (y + wave * amplitude + jitter) as f32));
    }
    points
}

/// Evenly spaced marks along a direction, with per-mark seed jitter so the row never looks printed.
fn mark_row(seed: u32, salt: u32, x: f64, y: f64, count: u32, spacing: f64, size: f64, angle: f64) -> Vec<DecorMark> {
    let mut marks = Vec::new();
    let dx = angle.cos();
    let dy = angle.sin();
    for index in 0..count {
        let jitter = (hash01(seed, index, salt) - 0.5) * spacing * 0.16;
        let distance = index as f64 * spacing + jitter;
        marks.push(DecorMark {
            x: x + dx * distance,
            y: y + dy * distance,
            size: size * (0.82 + hash01(seed, index, salt + 3) * 0.36),
            rotation: (hash01(seed, index, salt + 11) - 0.5) * 0.3,
        });
    }
    marks
}

pub fn cross_row(
    seed: u32,
    salt: u32,
    x: f64,
    y: f64,
    count: u32,
    spacing: f64,
    size: f64,
    angle: f64,
) -> Vec<DecorMark> {
    mark_row(seed, salt, x, y, count, spacing, size, angle)
}

pub fn dot_row(
    seed: u32,
    salt: u32,
    x: f64,
    y: f64,
    count: u32,
    spacing: f64,
    size: f64,
    angle: f64,
) -> Vec<DecorMark> {
    mark_row(seed, salt, x, y, count, spacing, size, angle)
}

/// Even dot lattice used for the faint paper screentone behind the whole scene.
pub fn dot_grid(width: f64, height: f64, spacing: f64, size: f64) -> Vec<DecorMark> {
    let mut marks = Vec::new();
    if spacing <= 0.0 || width <= 0.0 || height <= 0.0 {
        return marks;
    }
    let columns = ((width / spacing).ceil() as usize + 1).min(200);
    let rows = ((height / spacing).ceil() as usize + 1).min(200);
    for row in 0..rows {
        for column in 0..columns {
            // Offset every other row so the lattice reads as halftone rather than as a grid.
            marks.push(DecorMark {
                x: column as f64 * spacing + if row % 2 == 0 { 0.0 } else { spacing / 2.0 },
                y: row as f64 * spacing,
                size,
                rotation: 0.0,
            });
        }
    }
    marks
}

/// One to three shallow lines that run past the viewport edges and carry the composition.
pub fn crossing_lines(seed: u32, salt: u32, width: f64, height: f64, count: u32) -> Vec<((f32, f32), (f32, f32))> {
    let total = count.min(3);
    let mut lines = Vec::new();
    for index in 0..total {
        let anchor_y = height * (0.18 + hash01(seed, index, salt) * 0.64);
        let sign = if hash01(seed, index, salt + 5) > 0.5 { 1.0 } else { -1.0 };
        let angle = sign * (0.07 + hash01(seed, index, salt + 9) * 0.11);
        // Reach well past both edges: the layer slides with the composition, and a line that
        // stopped at the frame would visibly detach from it.
        let reach = width * 0.9;
        lines.push(
            ((-width * 0.3) as f32, (anchor_y - angle.tan() * reach) as f32)
                .into_pair((width * 1.3) as f32, (anchor_y + angle.tan() * reach) as f32),
        );
    }
    lines
}

// Keeps the line construction readable: (start).into_pair(end-x, end-y).
trait IntoPair {
    fn into_pair(self, x2: f32, y2: f32) -> ((f32, f32), (f32, f32));
}

impl IntoPair for (f32, f32) {
    fn into_pair(self, x2: f32, y2: f32) -> ((f32, f32), (f32, f32)) {
        (self, (x2, y2))
    }
}

/// Rotates a polygon about (cx, cy) — temperaCurves.rotatePolygon.
pub fn rotate_polygon(polygon: &[(f32, f32)], cx: f32, cy: f32, angle: f64) -> Vec<(f32, f32)> {
    let (cos, sin) = (angle.cos() as f32, angle.sin() as f32);
    polygon
        .iter()
        .map(|&(x, y)| {
            let dx = x - cx;
            let dy = y - cy;
            (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos)
        })
        .collect()
}

/// Concave. One segment of a ring, from start to end angle. A ring of these leaves the spokes
/// between them and the hub inside them standing — how a ring gets punched out of a plate
/// without the middle falling out of it.
pub fn annular_sector_polygon(
    cx: f32,
    cy: f32,
    inner_radius: f32,
    outer_radius: f32,
    start_angle: f64,
    end_angle: f64,
    segments: u32,
) -> Vec<(f32, f32)> {
    let steps = segments.max(2) as usize;
    let mut points = Vec::new();
    for step in 0..=steps {
        let angle = start_angle + (end_angle - start_angle) * step as f64 / steps as f64;
        points.push((cx + (angle.cos() as f32) * outer_radius, cy + (angle.sin() as f32) * outer_radius));
    }
    for step in (0..=steps).rev() {
        let angle = start_angle + (end_angle - start_angle) * step as f64 / steps as f64;
        points.push((cx + (angle.cos() as f32) * inner_radius, cy + (angle.sin() as f32) * inner_radius));
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hatch_fills_a_rect() {
        let rect = rect_polygon(0.0, 0.0, 100.0, 60.0);
        let spec = HatchSpec { angle: std::f64::consts::FRAC_PI_4, spacing: 10.0, width: 1.5 };
        let lines = hatch_lines(&rect, spec, 1.0);
        assert!(lines.len() > 8, "dense hatch coverage: {}", lines.len());
        for ((x1, y1), (x2, y2)) in &lines {
            // Endpoints sit inside the rect (with tessellation slack).
            for (x, y) in [(*x1, *y1), (*x2, *y2)] {
                assert!(x >= -1.0 && x <= 101.0 && y >= -1.0 && y <= 61.0, "clipped inside: ({x}, {y})");
            }
        }
    }

    #[test]
    fn coverage_trims_from_the_center() {
        let rect = rect_polygon(0.0, 0.0, 100.0, 100.0);
        let spec = HatchSpec { angle: 0.0, spacing: 10.0, width: 1.0 };
        let full = hatch_lines(&rect, spec, 1.0);
        let half = hatch_lines(&rect, spec, 0.5);
        assert_eq!(full.len(), half.len(), "same lines, trimmed ends");
        for (full_line, half_line) in full.iter().zip(half.iter()) {
            let full_len = (full_line.1.0 - full_line.0.0).abs();
            let half_len = (half_line.1.0 - half_line.0.0).abs();
            assert!(
                (half_len - full_len * 0.5).abs() < 0.01,
                "half coverage halves the line: {half_len} vs {full_len}"
            );
        }
    }

    #[test]
    fn distant_lines_miss_entirely() {
        let rect = rect_polygon(0.0, 0.0, 10.0, 10.0);
        assert!(clip_to_convex(&rect, 500.0, 500.0, 1.0, 0.0, 20.0).is_none());
    }

    #[test]
    fn builders_are_seeded_and_deterministic() {
        assert_eq!(scribble_path(7, 3, 0.0, 0.0, 20.0, 2), scribble_path(7, 3, 0.0, 0.0, 20.0, 2));
        assert_ne!(scribble_path(7, 3, 0.0, 0.0, 20.0, 2), scribble_path(8, 3, 0.0, 0.0, 20.0, 2));
        assert!(!crossing_lines(1, 31, 800.0, 500.0, 2).is_empty());
        assert_eq!(cross_row(1, 17, 0.0, 0.0, 4, 20.0, 9.0, 0.0).len(), 4);
    }
}
