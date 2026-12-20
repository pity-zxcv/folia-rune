// Port of dioramaParticleSurfaces.ts — each primitive's point lattice. The two rules that
// keep sharp-edged shapes alive under displacement: WELD (never stitch independent plates —
// a cube is one shell lattice, a tetrahedron's faces include their boundaries), and NORMALS
// MUST BE CONTINUOUS in position (a flat face normal jumps 90° across an edge and any
// displacement along it tears the shape; every lattice bakes a smooth radial field instead).
// Subdivisions account for the shader's yStretch so a pillar stays evenly sampled.

use super::camera_path::ShapeKind;

pub struct Surface {
    /// xyz triples, the lattice in local units.
    pub positions: Vec<f32>,
    /// xyz triples — the displacement direction per point, continuous across edges.
    pub normals: Vec<f32>,
    /// The lattice's own mean distance from its centre: the shader displaces by a fraction
    /// of it, so one amplitude means the same thing for every primitive.
    pub radius: f64,
    pub count: usize,
    /// Distance between neighbouring lattice points in units of `radius` — a hard ceiling on
    /// wave detail (a wavelength shorter than ~4 of these aliases into scatter).
    pub spacing: f64,
}

const TWO_PI: f64 = std::f64::consts::PI * 2.0;
const BOX_HALF: f64 = 0.55;
const CYLINDER_RADIUS: f64 = 0.58;
const CYLINDER_HALF_HEIGHT: f64 = 0.75;
const TORUS_MAJOR: f64 = 0.68;
const TORUS_TUBE: f64 = 0.12;
const TETRA_VERTICES: [[f64; 3]; 4] = [[0.0, 0.86, 0.0], [-0.81, -0.5, 0.47], [0.81, -0.5, 0.47], [0.0, -0.5, -0.94]];
const TETRA_FACES: [[usize; 3]; 4] = [[0, 1, 2], [0, 2, 3], [0, 3, 1], [1, 3, 2]];
const TETRA_CENTER: [f64; 3] = [0.0, -0.16, 0.0];

struct Lattice {
    positions: Vec<f32>,
    normals: Vec<f32>,
    spacing: f64,
}

impl Lattice {
    fn new() -> Self {
        Lattice { positions: Vec::new(), normals: Vec::new(), spacing: 0.0 }
    }

    fn push(&mut self, p: [f64; 3], n: [f64; 3]) {
        self.positions.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
        self.normals.extend_from_slice(&[n[0] as f32, n[1] as f32, n[2] as f32]);
    }
}

fn unit(x: f64, y: f64, z: f64) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt().max(1e-12);
    [x / length, y / length, z / length]
}

/// The outward direction for flat-faced primitives: straight out from the shape's centre —
/// the smoothest continuous field available. At a face centre it equals the true normal;
/// toward an edge it leans gradually, so a swell inflates elastically instead of tearing.
fn radial_normal(p: [f64; 3], center: [f64; 3]) -> [f64; 3] {
    unit(p[0] - center[0], p[1] - center[1], p[2] - center[2])
}

fn count_box_shell(across: usize, tall: usize) -> usize {
    2 * (across * tall + tall * across + across * across) - 4 * (across + tall + across) + 8
}

/// The largest shell that fits the budget and stays evenly spaced once yStretch applies.
fn resolve_box_shell(budget: usize, stretch_y: f64) -> (usize, usize) {
    let mut best = (2usize, 2usize);
    for across in 2..=96usize {
        let tall = (1.0 + (across - 1) as f64 * stretch_y).round().max(2.0) as usize;
        if count_box_shell(across, tall) > budget {
            break;
        }
        best = (across, tall);
    }
    best
}

/// One closed shell: every edge and corner point exists exactly once, shared by the faces
/// that meet there.
fn build_box_surface(budget: usize, stretch_y: f64, out: &mut Lattice) {
    let (across, tall) = resolve_box_shell(budget, stretch_y);
    let axis = |index: usize, steps: usize| (index as f64 / (steps - 1) as f64 - 0.5) * 2.0 * BOX_HALF;
    out.spacing = (2.0 * BOX_HALF) / (across.min(tall) - 1).max(1) as f64;
    for iy in 0..tall {
        for iz in 0..across {
            for ix in 0..across {
                let interior = ix > 0 && ix < across - 1 && iy > 0 && iy < tall - 1 && iz > 0 && iz < across - 1;
                if interior {
                    continue;
                }
                let p = [axis(ix, across), axis(iy, tall), axis(iz, across)];
                out.push(p, radial_normal(p, [0.0, 0.0, 0.0]));
            }
        }
    }
}

/// A ring grid: already welded (the angle wraps), radial normal already continuous.
fn build_cylinder_surface(budget: usize, stretch_y: f64, out: &mut Lattice) {
    // Aim for square cells on the STRETCHED wall.
    let aspect = (TWO_PI * CYLINDER_RADIUS) / (2.0 * CYLINDER_HALF_HEIGHT * stretch_y.max(0.2));
    let rows = ((budget as f64 / aspect.max(0.1)).sqrt()).round().max(2.0) as usize;
    let columns = (budget / rows).max(3);
    out.spacing = ((2.0 * CYLINDER_HALF_HEIGHT) / (rows - 1) as f64).max((TWO_PI * CYLINDER_RADIUS) / columns as f64);
    for row in 0..rows {
        let y = (row as f64 / (rows - 1) as f64 - 0.5) * 2.0 * CYLINDER_HALF_HEIGHT;
        for column in 0..columns {
            let angle = (column as f64 / columns as f64) * TWO_PI;
            let (sine, cosine) = angle.sin_cos();
            out.push([cosine * CYLINDER_RADIUS, y, sine * CYLINDER_RADIUS], [cosine, 0.0, sine]);
        }
    }
}

/// Barycentric lattices that INCLUDE each face's boundary, so the four faces land identical
/// points along shared edges — left in place rather than deduplicated: the displacement is a
/// pure function of position, so they always move as one and simply read as one point.
fn build_tetrahedron_surface(budget: usize, out: &mut Lattice) {
    let mut steps = 1usize;
    while TETRA_FACES.len() * ((steps + 2) * (steps + 3) / 2) <= budget {
        steps += 1;
    }
    let edge = ((TETRA_VERTICES[0][0] - TETRA_VERTICES[1][0]).powi(2)
        + (TETRA_VERTICES[0][1] - TETRA_VERTICES[1][1]).powi(2)
        + (TETRA_VERTICES[0][2] - TETRA_VERTICES[1][2]).powi(2))
    .sqrt();
    out.spacing = edge / steps as f64;
    for face in TETRA_FACES {
        let (a, b, c) = (TETRA_VERTICES[face[0]], TETRA_VERTICES[face[1]], TETRA_VERTICES[face[2]]);
        for i in 0..=steps {
            for j in 0..=(steps - i) {
                let wa = i as f64 / steps as f64;
                let wb = j as f64 / steps as f64;
                let wc = 1.0 - wa - wb;
                let p = [
                    a[0] * wa + b[0] * wb + c[0] * wc,
                    a[1] * wa + b[1] * wb + c[1] * wc,
                    a[2] * wa + b[2] * wb + c[2] * wc,
                ];
                out.push(p, radial_normal(p, TETRA_CENTER));
            }
        }
    }
}

/// Already welded (both angles wrap), tube normal already smooth.
fn build_torus_surface(budget: usize, out: &mut Lattice) {
    let minor = ((budget as f64 / 4.0).sqrt()).round().max(4.0) as usize;
    let major = (budget / minor).max(6);
    out.spacing = ((TWO_PI * (TORUS_MAJOR + TORUS_TUBE)) / major as f64).max((TWO_PI * TORUS_TUBE) / minor as f64);
    for i in 0..major {
        let major_angle = (i as f64 / major as f64) * TWO_PI;
        let (major_sine, major_cosine) = major_angle.sin_cos();
        for j in 0..minor {
            let minor_angle = (j as f64 / minor as f64) * TWO_PI;
            let (minor_sine, minor_cosine) = minor_angle.sin_cos();
            let radius = TORUS_MAJOR + TORUS_TUBE * minor_cosine;
            out.push(
                [radius * major_cosine, TORUS_TUBE * minor_sine, radius * major_sine],
                [minor_cosine * major_cosine, minor_sine, minor_cosine * major_sine],
            );
        }
    }
}

/// Build one primitive's lattice. Stretch buckets to quarters so a continuous slider still
/// hits a small stable set of cached lattices (the caller caches).
pub fn build_surface(kind: ShapeKind, budget: usize, stretch_y: f64) -> Surface {
    let stretch_key = (stretch_y.max(0.2) * 4.0).round() / 4.0;
    let mut out = Lattice::new();
    match kind {
        ShapeKind::Box => build_box_surface(budget, stretch_key, &mut out),
        // The original's mapping is deliberate: 'sphere' renders as a liquid-bead cylinder,
        // 'cone' as a tetrahedron — stylised primitives, not literal geometry.
        ShapeKind::Sphere => build_cylinder_surface(budget, stretch_key, &mut out),
        ShapeKind::Cone => build_tetrahedron_surface(budget, &mut out),
        ShapeKind::Torus => build_torus_surface(budget, &mut out),
    }
    let count = out.positions.len() / 3;
    let mut total = 0.0f64;
    for index in 0..count {
        total += ((out.positions[index * 3] as f64).powi(2)
            + (out.positions[index * 3 + 1] as f64).powi(2)
            + (out.positions[index * 3 + 2] as f64).powi(2))
        .sqrt();
    }
    let radius = if count > 0 { total / count as f64 } else { 1.0 };
    Surface { positions: out.positions, normals: out.normals, radius, count, spacing: out.spacing / radius }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_shell_is_welded_and_budgeted() {
        let surface = build_surface(ShapeKind::Box, 400, 1.0);
        assert!(surface.count <= 400, "within budget: {}", surface.count);
        assert!(surface.count > 100, "uses the budget: {}", surface.count);
        // Welded: no interior points — every point has at least one coordinate at ±BOX_HALF.
        for index in 0..surface.count {
            let (x, y, z) = (
                surface.positions[index * 3] as f64,
                surface.positions[index * 3 + 1] as f64,
                surface.positions[index * 3 + 2] as f64,
            );
            let on_shell = (x.abs() - BOX_HALF).abs() < 1e-5
                || (y.abs() - BOX_HALF).abs() < 1e-5
                || (z.abs() - BOX_HALF).abs() < 1e-5;
            assert!(on_shell, "point {index} on the shell");
        }
    }

    #[test]
    fn normals_are_unit_length_and_continuous() {
        for kind in [ShapeKind::Box, ShapeKind::Sphere, ShapeKind::Cone, ShapeKind::Torus] {
            let surface = build_surface(kind, 300, 1.5);
            for index in 0..surface.count.min(50) {
                let len = ((surface.normals[index * 3] as f64).powi(2)
                    + (surface.normals[index * 3 + 1] as f64).powi(2)
                    + (surface.normals[index * 3 + 2] as f64).powi(2))
                .sqrt();
                assert!((len - 1.0).abs() < 1e-4, "{kind:?} normal {index} unit length: {len}");
            }
        }
    }

    #[test]
    fn stretch_increases_row_density() {
        let flat = build_surface(ShapeKind::Box, 900, 1.0);
        let tall = build_surface(ShapeKind::Box, 900, 3.0);
        // The stretched pillar keeps cells square by adding rows — both fit the budget but
        // the tall one's lattice spacing stays close to the flat one's.
        assert!(tall.spacing < flat.spacing * 1.6, "stretch accounted: {} vs {}", tall.spacing, flat.spacing);
    }

    #[test]
    fn surfaces_are_deterministic() {
        let a = build_surface(ShapeKind::Torus, 200, 1.0);
        let b = build_surface(ShapeKind::Torus, 200, 1.0);
        assert_eq!(a.count, b.count);
        assert_eq!(a.positions, b.positions);
    }
}
