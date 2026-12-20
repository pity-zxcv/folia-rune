//! The cinema hall as mesh data, ported branch-for-branch from Electron
//! `src/components/scenes/cinema/cinemaGeometry.ts`. Everything is CPU-side mesh
//! generation: positions, normals, uvs, per-vertex material/shade pairs and
//! indices, exactly as the THREE.js `MeshBuilder` produces them, so the GPU
//! surface can upload the buffers unchanged.
//!
//! Verification: `tests/cinema_mesh.rs` compares every buffer against the
//! binary fixtures dumped from the Electron source itself (`fixtures/cinema/`).

use crate::cinema::{
    BAYS_COUNT, BAYS_SCONCE_Y, BLOCKS_AISLE_INNER, BLOCKS_AISLE_OUTER, BLOCKS_SEAT_PITCH,
    BLOCKS_SIDE_SEATS, BOXES_BOW_OUT, BOXES_END_OUT, BOXES_FLOOR_Y, BOXES_RAIL_Y, BOXES_Z0,
    BOXES_Z1, EXIT_DOOR_HEIGHT, EXIT_DOOR_SIGN_Y, EXIT_DOOR_WIDTH, EXIT_DOOR_Z, HALL_BACK,
    HALL_CEILING, HALL_HALF_WIDTH, PROSCENIUM_HALF_WIDTH, PROSCENIUM_PILASTER_INNER,
    PROSCENIUM_PILASTER_OUTER, PROSCENIUM_TOP, PROSCENIUM_Z, ROWS_COUNT, ROWS_TREAD_FRONT,
    SCREEN_CENTER_Y, SCREEN_HEIGHT, SCREEN_WIDTH, STAGE_FRONT, STAGE_HEIGHT,
    STAGE_LIGHTS_FOOT_HALF_WIDTH, STAGE_LIGHTS_FOOT_Z, bay_z, box_lamp_positions, box_out,
    is_seat_taken, row_floor, row_yaw, row_z, seat_hash, seat_xs,
};

pub type Vec3 = [f64; 3];

/// Material ids; the room shader picks albedo, pattern and lights by these.
pub mod mat {
    pub const CARPET: f64 = 0.0;
    pub const WALL: f64 = 1.0;
    pub const PILASTER: f64 = 2.0;
    pub const PILASTER_FACE: f64 = 3.0;
    pub const CEILING: f64 = 4.0;
    pub const BEAM: f64 = 5.0;
    pub const COVE: f64 = 6.0;
    pub const PROSC_WALL: f64 = 7.0;
    pub const GOLD: f64 = 8.0;
    pub const MASKING: f64 = 9.0;
    pub const CURTAIN: f64 = 10.0;
    pub const FRINGE: f64 = 11.0;
    pub const STAGE_FRONT: f64 = 12.0;
    pub const STAGE_TOP: f64 = 13.0;
    pub const SEAT_FABRIC: f64 = 14.0;
    pub const SEAT_SHELL: f64 = 15.0;
    pub const SEAT_ARM: f64 = 16.0;
    pub const DOOR: f64 = 17.0;
    pub const EXIT_SIGN: f64 = 18.0;
    pub const EXIT_HOUSING: f64 = 19.0;
    pub const SCONCE_GLASS: f64 = 20.0;
    pub const BRASS: f64 = 21.0;
    pub const AUDIENCE: f64 = 22.0;
    pub const BOX_FRONT: f64 = 23.0;
    pub const BOX_LAMP: f64 = 24.0;
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn normalize(a: Vec3) -> Vec3 {
    // `Math.hypot(...) || 1`: a zero vector normalizes to itself (division by 1).
    let length = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    let length = if length == 0.0 { 1.0 } else { length };
    [a[0] / length, a[1] / length, a[2] / length]
}
fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn lerp(from: f64, to: f64, t: f64) -> f64 {
    from + (to - from) * t
}
fn smooth(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Vertical folds of velvet: a few sines of unrelated lengths so the pleats never look printed.
fn folds(s: f64, depth: f64) -> f64 {
    depth
        * (0.62 * (s * 2.0 * std::f64::consts::PI * 7.3 + 1.3).sin()
            + 0.28 * (s * 2.0 * std::f64::consts::PI * 15.7 + 0.4).sin()
            + 0.1 * (s * 2.0 * std::f64::consts::PI * 3.1 + 2.2).sin())
}

/// One mesh: the exact attributes the Electron `MeshBuilder.build()` emits.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub mat_shade: Vec<f32>,
    pub indices: Vec<u32>,
}

impl Geometry {
    pub fn vertex_count(&self) -> usize {
        self.positions.len() / 3
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Face {
    Px,
    Nx,
    Py,
    Ny,
    Pz,
    Nz,
}

/// Collects quads, boxes and parametric surfaces into one indexed geometry,
/// exactly as the Electron `MeshBuilder` class.
#[derive(Default)]
struct MeshBuilder {
    positions: Vec<f64>,
    normals: Vec<f64>,
    uvs: Vec<f64>,
    mat_shade: Vec<f64>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn vertex(&mut self, p: Vec3, n: Vec3, u: f64, v: f64, mat: f64, shade: f64) -> u32 {
        self.positions.extend_from_slice(&p);
        self.normals.extend_from_slice(&n);
        self.uvs.push(u);
        self.uvs.push(v);
        self.mat_shade.push(mat);
        self.mat_shade.push(shade);
        (self.positions.len() / 3 - 1) as u32
    }

    /// A flat quad a→b→c→d, counter-clockwise seen from its front; uv runs 0..1 over it.
    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, mat: f64, shade: f64) {
        let n = normalize(cross(sub(b, a), sub(d, a)));
        let first = self.vertex(a, n, 0.0, 0.0, mat, shade);
        self.vertex(b, n, 1.0, 0.0, mat, shade);
        self.vertex(c, n, 1.0, 1.0, mat, shade);
        self.vertex(d, n, 0.0, 1.0, mat, shade);
        self.indices
            .extend_from_slice(&[first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// An axis-aligned box: only the faces listed, each with its own material where given.
    fn box_(
        &mut self,
        min: Vec3,
        max: Vec3,
        mat: f64,
        faces: &[Face],
        face_mat: &[(Face, f64)],
        shade: f64,
    ) {
        let [x0, y0, z0] = min;
        let [x1, y1, z1] = max;
        let corners: [(Face, [Vec3; 4]); 6] = [
            (Face::Px, [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]]),
            (Face::Nx, [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]]),
            (Face::Py, [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]]),
            (Face::Ny, [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]),
            (Face::Pz, [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]),
            (Face::Nz, [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]]),
        ];
        for face in faces {
            let (_, corners) = corners.iter().find(|(f, _)| f == face).expect("face");
            let face_material = face_mat
                .iter()
                .find(|(f, _)| f == face)
                .map(|(_, m)| *m)
                .unwrap_or(mat);
            self.quad(corners[0], corners[1], corners[2], corners[3], face_material, shade);
        }
    }

    /// A surface at(u, v), u and v in 0..1, cut into nu × nv cells. Normals come from the
    /// surface's own derivatives and are turned to face `facing`; shade_at bakes per-vertex shade.
    fn grid(
        &mut self,
        nu: usize,
        nv: usize,
        at: impl Fn(f64, f64) -> Vec3,
        mat: f64,
        facing: Vec3,
        shade_at: Option<&dyn Fn(f64, f64) -> f64>,
    ) {
        let eps = 1e-3;
        let normal_at = |u: f64, v: f64| -> Vec3 {
            let du = sub(at((u + eps).min(1.0), v), at((u - eps).max(0.0), v));
            let dv = sub(at(u, (v + eps).min(1.0)), at(u, (v - eps).max(0.0)));
            normalize(cross(du, dv))
        };
        let flip = dot(normal_at(0.5, 0.5), facing) < 0.0;
        let first = self.positions.len() / 3;
        for j in 0..=nv {
            for i in 0..=nu {
                let u = i as f64 / nu as f64;
                let v = j as f64 / nv as f64;
                let n = normal_at(u, v);
                let n = if flip { [-n[0], -n[1], -n[2]] } else { n };
                let shade = shade_at.map_or(1.0, |f| f(u, v));
                self.vertex(at(u, v), n, u, v, mat, shade);
            }
        }
        let row = nu + 1;
        for j in 0..nv {
            for i in 0..nu {
                let a = (first + j * row + i) as u32;
                let b = a + 1;
                let c = a + row as u32 + 1;
                let d = a + row as u32;
                if flip {
                    self.indices.extend_from_slice(&[a, c, b, a, d, c]);
                } else {
                    self.indices.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
        }
    }

    fn build(&self) -> Geometry {
        Geometry {
            positions: self.positions.iter().map(|v| *v as f32).collect(),
            normals: self.normals.iter().map(|v| *v as f32).collect(),
            uvs: self.uvs.iter().map(|v| *v as f32).collect(),
            mat_shade: self.mat_shade.iter().map(|v| *v as f32).collect(),
            indices: self.indices.clone(),
        }
    }
}

const W: f64 = HALL_HALF_WIDTH;
const PW: f64 = PROSCENIUM_HALF_WIDTH;
const CEIL: f64 = HALL_CEILING;
const TAU: f64 = 2.0 * std::f64::consts::PI;

pub use crate::cinema::CurtainPose;

/// Where the side curtains' inner edge hangs, untied: just outside the screen's picture.
const CURTAIN_INNER: f64 = SCREEN_WIDTH / 2.0 + 0.12;
/// The hem of the valance between its swags.
const VALANCE_HEM: f64 = SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0 + 0.245;
const CURTAIN_OUTER: f64 = PW + 0.2;
const CURTAIN_TIE_Y: f64 = 3.1;
/// Upstage of the proscenium wall, between it and the masking.
const CURTAIN_Z: f64 = 0.2;
const CURTAIN_CELLS: [usize; 2] = [160, 40];
/// Drawn, the leading edges pass the centre line by this much.
const CURTAIN_OVERLAP: f64 = 0.12;

/// A point of a side curtain hanging in `pose`, and its baked shade: u from its leading
/// edge (0) to the wall (1), v from the hem (0) to the top (1); side -1 is stage left.
pub fn curtain_point(side: f64, pose: CurtainPose, u: f64, v: f64) -> (Vec3, f64) {
    let y = lerp(STAGE_HEIGHT, PROSCENIUM_TOP + 0.1, v);
    // How far closed the leading edge is at this height: the hem trails the carriage, most at
    // the bottom; it stops at the centre, against the other curtain.
    let closure = (pose.top - (pose.top - pose.bottom) * (1.0 - v).powf(1.5)).min(1.0);
    let drawn = closure.max(0.0);
    // On the tie-back the inner edge is pulled toward the wall and swings back out above and below.
    let gather = (-(((y - CURTAIN_TIE_Y) / 1.9).powi(2))).exp() * (1.0 - drawn);
    let open_inner = CURTAIN_INNER + 0.62 * gather + 0.12 * smooth(CURTAIN_TIE_Y, PROSCENIUM_TOP, y);
    let x = lerp(lerp(open_inner, -CURTAIN_OVERLAP, closure), CURTAIN_OUTER, u);
    // Spread out, the deep folds open into shallow waves and the fabric's fine pleats show.
    let depth = (0.07 + 0.07 * gather) * (1.0 - 0.45 * drawn);
    let fine = 0.05 * drawn;
    let wave = folds(u, depth) + fine * (u * TAU * 31.0 + 0.9).sin();
    // Up under the valance the fabric hangs flatter and further back. Where they overlap, the
    // left curtain's leading edge stays in front of the right one's all the way up.
    let under = smooth(8.2, 8.8, y);
    let lip = if side < 0.0 {
        0.1 * drawn * (1.0 - smooth(0.02, 0.05, u)) * (1.0 - 0.5 * under)
    } else {
        0.0
    };
    let z = lerp(CURTAIN_Z, 0.1, under) + wave * (1.0 - 0.55 * under) + lip + 0.05 * gather;
    (
        [side * x, y, z],
        0.4 + 0.6 * smooth(-depth - fine, depth + fine, wave),
    )
}

/// Half the width of the gap between the side curtains at the screen's centre height.
pub fn curtain_gap(left: CurtainPose, right: CurtainPose) -> f64 {
    let v = (SCREEN_CENTER_Y - STAGE_HEIGHT) / (PROSCENIUM_TOP + 0.1 - STAGE_HEIGHT);
    ((curtain_point(1.0, right, 0.0, v).0[0] - curtain_point(-1.0, left, 0.0, v).0[0]) / 2.0).max(0.0)
}


fn add_side_curtain(builder: &mut MeshBuilder, side: f64, pose: CurtainPose) {
    builder.grid(
        CURTAIN_CELLS[0],
        CURTAIN_CELLS[1],
        |u, v| curtain_point(side, pose, u, v).0,
        mat::CURTAIN,
        [0.0, 0.0, 1.0],
        Some(&|u, v| curtain_point(side, pose, u, v).1),
    );
}

/// The tie-back on the wall: a gold band where the open curtain is gathered.
fn add_tie_back(builder: &mut MeshBuilder, side: f64) {
    let inner = CURTAIN_INNER + 0.62;
    builder.box_(
        [
            if side > 0.0 { inner - 0.02 } else { -CURTAIN_OUTER - 0.02 },
            CURTAIN_TIE_Y - 0.06,
            CURTAIN_Z + 0.05,
        ],
        [
            if side > 0.0 { CURTAIN_OUTER + 0.02 } else { -inner + 0.02 },
            CURTAIN_TIE_Y + 0.06,
            CURTAIN_Z + 0.2,
        ],
        mat::GOLD,
        &[Face::Pz, Face::Py, Face::Ny],
        &[],
        1.0,
    );
}

/// The two side curtains as a geometry of their own, open; `set` re-hangs them in new
/// poses. Left first, then right, as many vertices each.
pub struct SideCurtains {
    pub geometry: Geometry,
    per_side: usize,
}

impl SideCurtains {
    /// Recomputes positions and shades for new poses; normals must be recomputed by the
    /// caller's pipeline (the Electron original calls computeVertexNormals).
    pub fn set(&mut self, left: CurtainPose, right: CurtainPose) {
        let count = self.geometry.vertex_count();
        for index in 0..count {
            let u = f64::from(self.geometry.uvs[index * 2]);
            let v = f64::from(self.geometry.uvs[index * 2 + 1]);
            let (point, shade) = if index < self.per_side {
                curtain_point(-1.0, left, u, v)
            } else {
                curtain_point(1.0, right, u, v)
            };
            self.geometry.positions[index * 3] = point[0] as f32;
            self.geometry.positions[index * 3 + 1] = point[1] as f32;
            self.geometry.positions[index * 3 + 2] = point[2] as f32;
            self.geometry.mat_shade[index * 2 + 1] = shade as f32;
        }
    }
}

pub fn build_side_curtains() -> SideCurtains {
    let open = CurtainPose { top: 0.0, bottom: 0.0 };
    let mut builder = MeshBuilder::default();
    add_side_curtain(&mut builder, -1.0, open);
    add_side_curtain(&mut builder, 1.0, open);
    let geometry = builder.build();
    let per_side = geometry.vertex_count() / 2;
    SideCurtains { geometry, per_side }
}

/// The valance across the top of the proscenium: pleated swags with a gold fringe under them.
fn add_valance(builder: &mut MeshBuilder) {
    let half = PW + 0.2;
    let swags = 6.0;
    // In front of the side curtains' tops, behind the proscenium wall.
    let z0 = 0.26;
    let top = PROSCENIUM_TOP + 0.2;
    let hem = |x: f64| {
        let s = ((x + half) / (2.0 * half)) * swags;
        VALANCE_HEM - 0.34 * (std::f64::consts::PI * (s - s.floor())).sin()
    };
    let bulge = |x: f64, v: f64| {
        let s = ((x + half) / (2.0 * half)) * swags;
        0.12 * (std::f64::consts::PI * (s - s.floor())).sin() * (1.0 - v).powf(1.5)
    };
    let at = |u: f64, v: f64| -> Vec3 {
        let x = lerp(-half, half, u);
        let y = lerp(hem(x), top, v);
        [x, y, z0 + bulge(x, v) + 0.04 * (u * TAU * 34.0).sin()]
    };
    builder.grid(340, 12, at, mat::CURTAIN, [0.0, 0.0, 1.0], Some(&|u, v| {
        let pleat = 0.5 + 0.5 * (u * TAU * 34.0).sin();
        (0.55 + 0.45 * pleat) * (0.6 + 0.4 * smooth(0.0, 0.5, 1.0 - v)) * (0.75 + 0.25 * v)
    }));
    let fringe = |u: f64, v: f64| -> Vec3 {
        let x = lerp(-half, half, u);
        [x, hem(x) - 0.17 + 0.18 * v, z0 + bulge(x, 0.0) + 0.02]
    };
    builder.grid(340, 1, fringe, mat::FRINGE, [0.0, 0.0, 1.0], None);
}

fn add_floor(builder: &mut MeshBuilder) {
    // From the stage to the first row: flat.
    builder.grid(64, 4, |u, v| {
        let x = lerp(-W, W, u);
        [x, 0.0, lerp(STAGE_FRONT, row_z(0, x) - ROWS_TREAD_FRONT, v)]
    }, mat::CARPET, [0.0, 1.0, 0.0], None);
    // One curved tread per row, each with its riser.
    let last_row = ROWS_COUNT + 1;
    for row in 0..=last_row {
        let y = row_floor(row);
        let below = if row > 0 { row_floor(row - 1) } else { 0.0 };
        let edge = |r: usize, x: f64| row_z(r, x) - ROWS_TREAD_FRONT;
        builder.grid(64, 2, |u, v| {
            let x = lerp(-W, W, u);
            [x, y, lerp(edge(row, x), edge(row + 1, x), v)]
        }, mat::CARPET, [0.0, 1.0, 0.0], None);
        if y > below {
            builder.grid(64, 1, |u, v| {
                let x = lerp(-W, W, u);
                [x, lerp(below, y, v), edge(row, x)]
            }, mat::CARPET, [0.0, 0.0, -1.0], Some(&|_, _| 0.55));
        }
    }
    // Behind the last row, flat to the back wall.
    let top = row_floor(last_row);
    builder.grid(64, 2, |u, v| {
        let x = lerp(-W, W, u);
        [x, top, lerp(row_z(last_row + 1, x) - ROWS_TREAD_FRONT, HALL_BACK, v)]
    }, mat::CARPET, [0.0, 1.0, 0.0], None);
}

/// An art deco fan sconce on a pilaster: a half dome of glass on a brass plate.
fn add_sconce(builder: &mut MeshBuilder, side: f64, face: f64, z: f64) {
    let y = BAYS_SCONCE_Y;
    let out = -side;
    let inward = if side > 0.0 { Face::Nx } else { Face::Px };
    builder.box_(
        if side > 0.0 { [face - 0.03, y - 0.34, z - 0.2] } else { [face, y - 0.34, z - 0.2] },
        if side > 0.0 { [face, y + 0.06, z + 0.2] } else { [face + 0.03, y + 0.06, z + 0.2] },
        mat::BRASS,
        &[inward, Face::Py, Face::Ny, Face::Pz, Face::Nz],
        &[],
        1.0,
    );
    builder.grid(24, 6, |u, v| {
        let angle = u * std::f64::consts::PI;
        let radius = 0.05 + 0.27 * v;
        let dome = 0.11 * (1.0 - v * v);
        [face + out * (0.035 + dome), y - 0.1 + radius * angle.sin(), z + radius * angle.cos()]
    }, mat::SCONCE_GLASS, [out, 0.0, 0.0], None);
}

fn add_exit_door(builder: &mut MeshBuilder, side: f64) {
    let z = EXIT_DOOR_Z;
    let half = EXIT_DOOR_WIDTH / 2.0;
    let inward = if side > 0.0 { Face::Nx } else { Face::Px };
    let wall = side * W;
    let at = |depth: f64| wall - side * depth;
    builder.box_(
        if side > 0.0 { [at(0.02), 0.0, z - half] } else { [wall, 0.0, z - half] },
        if side > 0.0 { [wall, EXIT_DOOR_HEIGHT, z + half] } else { [at(0.02), EXIT_DOOR_HEIGHT, z + half] },
        mat::DOOR,
        &[inward],
        &[],
        1.0,
    );
    // A gold architrave around the door.
    let inward_face = inward;
    let mut frame = |builder: &mut MeshBuilder, z0: f64, z1: f64, y0: f64, y1: f64| {
        builder.box_(
            if side > 0.0 { [at(0.07), y0, z0] } else { [wall, y0, z0] },
            if side > 0.0 { [wall, y1, z1] } else { [at(0.07), y1, z1] },
            mat::GOLD,
            &[inward_face, Face::Pz, Face::Nz, Face::Py],
            &[],
            1.0,
        );
    };
    frame(builder, z - half - 0.12, z - half, 0.0, EXIT_DOOR_HEIGHT + 0.12);
    frame(builder, z + half, z + half + 0.12, 0.0, EXIT_DOOR_HEIGHT + 0.12);
    frame(builder, z - half - 0.12, z + half + 0.12, EXIT_DOOR_HEIGHT, EXIT_DOOR_HEIGHT + 0.12);
    let sign_y = EXIT_DOOR_SIGN_Y;
    builder.box_(
        if side > 0.0 { [at(0.16), sign_y - 0.13, z - 0.3] } else { [wall, sign_y - 0.13, z - 0.3] },
        if side > 0.0 { [wall, sign_y + 0.13, z + 0.3] } else { [at(0.16), sign_y + 0.13, z + 0.3] },
        mat::EXIT_HOUSING,
        &[inward, Face::Py, Face::Ny, Face::Pz, Face::Nz],
        &[(inward, mat::EXIT_SIGN)],
        1.0,
    );
}

fn add_walls(builder: &mut MeshBuilder) {
    let back = HALL_BACK;
    for side in [-1.0_f64, 1.0] {
        let x = side * W;
        let inward = if side > 0.0 { Face::Nx } else { Face::Px };
        builder.box_(
            if side > 0.0 { [x, -1.0, PROSCENIUM_Z] } else { [x - 0.1, -1.0, PROSCENIUM_Z] },
            if side > 0.0 { [x + 0.1, CEIL, back] } else { [x, CEIL, back] },
            mat::WALL,
            &[inward],
            &[],
            1.0,
        );
        // Picture rail in gold, running the length of the hall.
        builder.box_(
            if side > 0.0 { [x - 0.05, 7.3, PROSCENIUM_Z] } else { [x, 7.3, PROSCENIUM_Z] },
            if side > 0.0 { [x, 7.4, back] } else { [x + 0.05, 7.4, back] },
            mat::GOLD,
            &[inward, Face::Py, Face::Ny],
            &[],
            1.0,
        );
        for bay in 1..BAYS_COUNT {
            let z = bay_z(bay);
            let face = if side > 0.0 { W - 0.3 } else { -W + 0.3 };
            builder.box_(
                if side > 0.0 { [face, -1.0, z - 0.28] } else { [-W, -1.0, z - 0.28] },
                if side > 0.0 { [W, CEIL, z + 0.28] } else { [face, CEIL, z + 0.28] },
                mat::PILASTER,
                &[inward, Face::Pz, Face::Nz],
                &[(inward, mat::PILASTER_FACE)],
                1.0,
            );
            add_sconce(builder, side, face, z);
        }
        add_exit_door(builder, side);
    }
}

fn add_ceiling(builder: &mut MeshBuilder) {
    builder.box_(
        [-W, CEIL, PROSCENIUM_Z],
        [W, CEIL + 0.1, HALL_BACK],
        mat::CEILING,
        &[Face::Ny],
        &[],
        1.0,
    );
    for bay in 0..BAYS_COUNT {
        let z = bay_z(bay);
        builder.box_(
            [-W, CEIL - 0.62, z - 0.3],
            [W, CEIL, z + 0.3],
            mat::BEAM,
            &[Face::Ny, Face::Pz, Face::Nz],
            &[],
            1.0,
        );
        // The cove strip on the beam's lower edge, facing the audience.
        builder.box_(
            [-W, CEIL - 0.68, z + 0.26],
            [W, CEIL - 0.6, z + 0.36],
            mat::COVE,
            &[Face::Pz, Face::Ny],
            &[],
            1.0,
        );
    }
}

fn add_proscenium(builder: &mut MeshBuilder) {
    let z = PROSCENIUM_Z;
    let top = PROSCENIUM_TOP;
    builder.quad([-W, -1.0, z], [-PW, -1.0, z], [-PW, CEIL, z], [-W, CEIL, z], mat::PROSC_WALL, 1.0);
    builder.quad([PW, -1.0, z], [W, -1.0, z], [W, CEIL, z], [PW, CEIL, z], mat::PROSC_WALL, 1.0);
    builder.quad([-PW, top, z], [PW, top, z], [PW, CEIL, z], [-PW, CEIL, z], mat::PROSC_WALL, 1.0);
    // Masking: black velour around the screen, behind the opening.
    builder.quad([-PW, STAGE_HEIGHT, 0.0], [PW, STAGE_HEIGHT, 0.0], [PW, top, 0.0], [-PW, top, 0.0], mat::MASKING, 1.0);
    // Stepped gold frame around the opening.
    let trims: [(f64, f64); 2] = [(0.0, 0.24), (0.42, 0.5)];
    for (index, (from, to)) in trims.iter().enumerate() {
        let depth = z + if index == 0 { 0.16 } else { 0.08 };
        builder.box_([-PW - to, 0.0, z], [-PW - from, top + to, depth], mat::GOLD, &[Face::Pz, Face::Px, Face::Nx], &[], 1.0);
        builder.box_([PW + from, 0.0, z], [PW + to, top + to, depth], mat::GOLD, &[Face::Pz, Face::Px, Face::Nx], &[], 1.0);
        builder.box_([-PW - from, top + from, z], [PW + from, top + to, depth], mat::GOLD, &[Face::Pz, Face::Ny, Face::Py], &[], 1.0);
    }
    // Fluted pilasters flanking the stage, each with a gold capital and a lamp at its foot.
    for side in [-1.0_f64, 1.0] {
        let x0 = side * PROSCENIUM_PILASTER_INNER;
        let x1 = side * PROSCENIUM_PILASTER_OUTER;
        let (left, right) = if side > 0.0 { (x0, x1) } else { (x1, x0) };
        builder.box_(
            [left, -1.0, z],
            [right, top + 0.1, z + 0.34],
            mat::PILASTER,
            &[Face::Pz, Face::Px, Face::Nx],
            &[(Face::Pz, mat::PILASTER_FACE)],
            1.0,
        );
        builder.box_([left - 0.08, top + 0.1, z], [right + 0.08, top + 0.4, z + 0.42], mat::GOLD, &[Face::Pz, Face::Px, Face::Nx, Face::Ny], &[], 1.0);
        builder.box_([left - 0.04, 0.0, z], [right + 0.04, 0.3, z + 0.4], mat::BRASS, &[Face::Pz, Face::Px, Face::Nx, Face::Py], &[], 1.0);
    }
}

fn add_stage(builder: &mut MeshBuilder) {
    let h = STAGE_HEIGHT;
    builder.box_(
        [-PW, -1.0, 0.0],
        [PW, h, STAGE_FRONT],
        mat::STAGE_TOP,
        &[Face::Py, Face::Pz],
        &[(Face::Pz, mat::STAGE_FRONT)],
        1.0,
    );
    // Brass nosing on the stage lip, and the hooded trough of the footlights.
    builder.box_([-PW, h - 0.06, STAGE_FRONT], [PW, h, STAGE_FRONT + 0.03], mat::BRASS, &[Face::Pz, Face::Py], &[], 1.0);
    let half = STAGE_LIGHTS_FOOT_HALF_WIDTH + 0.15;
    builder.box_([-half, h, STAGE_LIGHTS_FOOT_Z + 0.02], [half, h + 0.09, STAGE_FRONT], mat::BRASS, &[Face::Pz, Face::Py], &[], 1.0);
}

/// A box on the side wall: bowed walnut front, velvet rail, gold trim, an opening framed in
/// gold with a short drape.
fn add_box(builder: &mut MeshBuilder, side: f64) {
    let (z0, z1, floor_y, rail_y) = (BOXES_Z0, BOXES_Z1, BOXES_FLOOR_Y, BOXES_RAIL_Y);
    let inward = [-side, 0.0, 0.0];
    let foot = floor_y - 0.3;
    let x_at = |t: f64, extra: f64| side * (W - box_out(t) - extra);
    let z_at = |t: f64| lerp(z0, z1, t);
    builder.grid(48, 6, |u, v| [x_at(u, 0.0), lerp(foot + 0.1, rail_y - 0.07, v), z_at(u)], mat::BOX_FRONT, inward, None);
    // Gold bands at the foot and under the rail, a little proud of the front.
    builder.grid(48, 1, |u, v| [x_at(u, 0.015), lerp(foot, foot + 0.1, v), z_at(u)], mat::GOLD, inward, None);
    builder.grid(48, 1, |u, v| [x_at(u, 0.015), lerp(rail_y - 0.07, rail_y, v), z_at(u)], mat::GOLD, inward, None);
    // The velvet rail: a rounded cushion along the top.
    builder.grid(48, 6, |u, v| [
        side * (W - box_out(u) + 0.2 - v * 0.24),
        rail_y + 0.07 * (std::f64::consts::PI * v).sin(),
        z_at(u),
    ], mat::CURTAIN, [0.0, 1.0, 0.0], None);
    // The soffit under the box.
    builder.grid(24, 2, |u, v| [side * (W - v * box_out(u)), foot, z_at(u)], mat::PROSC_WALL, [0.0, -1.0, 0.0], None);
    // Gold posts at both ends of the opening and a lintel over it, with a short drape.
    let post_in = W - BOXES_END_OUT - 0.1;
    let end_face = if side > 0.0 { Face::Nx } else { Face::Px };
    for z in [z0, z1] {
        builder.box_(
            if side > 0.0 { [post_in, rail_y, z - 0.07] } else { [-W, rail_y, z - 0.07] },
            if side > 0.0 { [W, 7.25, z + 0.07] } else { [-post_in, 7.25, z + 0.07] },
            mat::GOLD,
            &[end_face, Face::Pz, Face::Nz],
            &[],
            1.0,
        );
    }
    builder.box_(
        if side > 0.0 { [post_in, 7.05, z0 - 0.07] } else { [-W, 7.05, z0 - 0.07] },
        if side > 0.0 { [W, 7.3, z1 + 0.07] } else { [-post_in, 7.3, z1 + 0.07] },
        mat::GOLD,
        &[end_face, Face::Ny],
        &[],
        1.0,
    );
    builder.grid(60, 6, |u, v| {
        let y = lerp(6.45 + 0.18 * (std::f64::consts::PI * ((u * 2.0) % 1.0)).sin(), 7.05, v);
        [side * (post_in + 0.04 - folds(u * 0.6, 0.04)), y, z_at(u)]
    }, mat::CURTAIN, inward, Some(&|u, _v| 0.55 + 0.45 * smooth(-0.04, 0.04, folds(u * 0.6, 0.04))));
    // The lamps' little shades.
    for p in box_lamp_positions().iter().filter(|p| p[0].signum() == side) {
        let [x, y, z] = *p;
        builder.box_(
            [x - 0.06, y - 0.09, z - 0.06],
            [x + 0.06, y + 0.03, z + 0.06],
            mat::BOX_LAMP,
            &[Face::Px, Face::Nx, Face::Pz, Face::Nz, Face::Py],
            &[],
            1.0,
        );
    }
}

/// The whole room but the seats and the side curtains: walls, ceiling, stage, proscenium,
/// valance and the floor.
pub fn build_room_geometry() -> Geometry {
    let mut builder = MeshBuilder::default();
    add_floor(&mut builder);
    add_walls(&mut builder);
    add_box(&mut builder, -1.0);
    add_box(&mut builder, 1.0);
    add_ceiling(&mut builder);
    add_proscenium(&mut builder);
    add_stage(&mut builder);
    add_tie_back(&mut builder, -1.0);
    add_tie_back(&mut builder, 1.0);
    add_valance(&mut builder);
    builder.build()
}

// ---- Instance transforms and glow points (cinemaGeometry.ts tail) ----

/// Column-major 4×4, matching THREE.Matrix4's `.elements` layout exactly.
pub type Mat4 = [f64; 16];

fn mat4_compose(px: f64, py: f64, pz: f64, quat: [f64; 4], scale: f64) -> Mat4 {
    let [x, y, z, w] = quat;
    let x2 = x + x;
    let y2 = y + y;
    let z2 = z + z;
    let xx = x * x2;
    let xy = x * y2;
    let xz = x * z2;
    let yy = y * y2;
    let yz = y * z2;
    let zz = z * z2;
    let wx = w * x2;
    let wy = w * y2;
    let wz = w * z2;
    let s = scale;
    [
        (1.0 - (yy + zz)) * s, (xy + wz) * s, (xz - wy) * s, 0.0,
        (xy - wz) * s, (1.0 - (xx + zz)) * s, (yz + wx) * s, 0.0,
        (xz + wy) * s, (yz - wx) * s, (1.0 - (xx + yy)) * s, 0.0,
        px, py, pz, 1.0,
    ]
}

/// Quaternion for a rotation of `angle` about the up axis (0,1,0), as
/// `setFromAxisAngle` produces it.
fn quat_up(angle: f64) -> [f64; 4] {
    let half = angle / 2.0;
    [0.0, half.sin(), 0.0, half.cos()]
}

/// Where people sit: about a third of the seats, none in the rows the camera passes through
/// (6 and 7), and two in each box, turned toward the stage.
pub fn build_audience_matrices() -> Vec<Mat4> {
    let mut matrices = Vec::new();
    for row in 0..ROWS_COUNT - 1 {
        if row == 6 || row == 7 {
            continue;
        }
        for x in seat_xs() {
            if !is_seat_taken(row, x) {
                continue;
            }
            let lean = (seat_hash(row + 31, x) - 0.5) * 0.5;
            let rotation = quat_up(row_yaw(row, x) + lean * 0.3);
            let size = 0.92 + 0.16 * seat_hash(row + 7, x);
            matrices.push(mat4_compose(
                x + lean * 0.06,
                row_floor(row) - (1.0 - size) * 0.8,
                row_z(row, x),
                rotation,
                size,
            ));
        }
    }
    for side in [-1.0_f64, 1.0] {
        for (index, t) in [0.38_f64, 0.62].iter().enumerate() {
            // Inside the box: halfway between its rail and the wall.
            let x = side * (W - box_out(*t) / 2.0);
            let z = lerp(BOXES_Z0, BOXES_Z1, *t);
            let rotation = quat_up(x.atan2(z + 9.0) * 0.6 + (index as f64 - 0.5) * 0.2);
            // On a riser: head and shoulders clear the rail.
            matrices.push(mat4_compose(x, BOXES_FLOOR_Y + 0.15, z, rotation, 1.0));
        }
    }
    matrices
}

/// Where each seat stands.
pub fn build_seat_matrices() -> Vec<Mat4> {
    let mut matrices = Vec::new();
    let xs = seat_xs();
    for row in 0..ROWS_COUNT {
        for &x in &xs {
            let rotation = quat_up(row_yaw(row, x));
            matrices.push(mat4_compose(x, row_floor(row), row_z(row, x), rotation, 1.0));
        }
    }
    matrices
}

/// One small light in the hall drawn as a soft glow.
#[derive(Clone, Copy, Debug)]
pub struct GlowPoint {
    pub position: Vec3,
    /// Linear colour times brightness.
    pub color: Vec3,
    /// Diameter in metres.
    pub size: f64,
    /// 0 steady, 1 twinkling star, 2 tinted by the cove colour.
    pub kind: u8,
}

const AMBER: Vec3 = [1.0, 0.5, 0.16];
const WARM: Vec3 = [1.0, 0.62, 0.3];

fn scaled(color: Vec3, k: f64) -> Vec3 {
    [color[0] * k, color[1] * k, color[2] * k]
}

/// Every small light in the hall drawn as a soft glow: aisle lamps, footlights, sconces,
/// coves, stars.
pub fn build_glow_points() -> Vec<GlowPoint> {
    let mut points = Vec::new();
    let edges = [
        BLOCKS_AISLE_INNER + 0.03,
        BLOCKS_AISLE_OUTER - 0.03,
        BLOCKS_AISLE_OUTER + BLOCKS_SIDE_SEATS as f64 * BLOCKS_SEAT_PITCH + 0.03,
    ];
    for row in 0..=ROWS_COUNT {
        for side in [-1.0_f64, 1.0] {
            for edge in edges {
                points.push(GlowPoint {
                    position: [side * edge, row_floor(row) + 0.2, row_z(row, edge) - 0.3],
                    color: scaled(AMBER, 0.9),
                    size: 0.16,
                    kind: 0,
                });
            }
        }
    }
    let mut x = -STAGE_LIGHTS_FOOT_HALF_WIDTH + 0.2;
    while x <= STAGE_LIGHTS_FOOT_HALF_WIDTH - 0.2 + 1e-6 {
        points.push(GlowPoint {
            position: [x, STAGE_HEIGHT + 0.1, STAGE_LIGHTS_FOOT_Z + 0.08],
            color: scaled(WARM, 0.55),
            size: 0.24,
            kind: 0,
        });
        x += 0.5;
    }
    for bay in 1..BAYS_COUNT {
        for side in [-1.0_f64, 1.0] {
            let position = [side * (W - 0.45), BAYS_SCONCE_Y + 0.02, bay_z(bay)];
            points.push(GlowPoint { position, color: scaled(WARM, 0.22), size: 1.5, kind: 0 });
            points.push(GlowPoint { position, color: scaled(WARM, 0.9), size: 0.34, kind: 0 });
        }
    }
    for [x, y, z] in box_lamp_positions() {
        points.push(GlowPoint { position: [x, y - 0.03, z], color: scaled(WARM, 0.25), size: 1.2, kind: 0 });
        points.push(GlowPoint { position: [x, y - 0.03, z], color: scaled(WARM, 1.1), size: 0.2, kind: 0 });
    }
    for side in [-1.0_f64, 1.0] {
        points.push(GlowPoint {
            position: [side * (W - 0.2), EXIT_DOOR_SIGN_Y, EXIT_DOOR_Z],
            color: [0.05, 0.42, 0.16],
            size: 1.1,
            kind: 0,
        });
        points.push(GlowPoint {
            position: [
                side * (PROSCENIUM_PILASTER_INNER + PROSCENIUM_PILASTER_OUTER) / 2.0,
                0.32,
                PROSCENIUM_Z + 0.45,
            ],
            color: scaled(WARM, 0.6),
            size: 0.5,
            kind: 0,
        });
    }
    for bay in 0..BAYS_COUNT {
        let mut x = -W + 0.4;
        while x < W {
            points.push(GlowPoint {
                position: [x, CEIL - 0.66, bay_z(bay) + 0.37],
                color: [0.16, 0.16, 0.16],
                size: 0.65,
                kind: 2,
            });
            x += 0.75;
        }
    }
    // Stars on the ceiling between the beams, scattered by a fixed sequence so every visit
    // looks the same.
    let mut state: u64 = 7;
    let mut random = move || {
        state = (state * 16807) % 2147483647;
        state as f64 / 2147483647.0
    };
    let mut count = 0;
    while count < 170 {
        let z = lerp(PROSCENIUM_Z + 1.0, bay_z(BAYS_COUNT - 1), random());
        let nearest = ((z - crate::cinema::BAYS_FIRST) / crate::cinema::BAYS_PITCH).round() as usize;
        if (z - bay_z(nearest)).abs() < 0.45 {
            continue;
        }
        let brightness = 0.5 + 1.5 * random().powi(3);
        let x = lerp(-W + 0.3, W - 0.3, random());
        let size = 0.07 + 0.07 * random();
        points.push(GlowPoint {
            position: [x, CEIL - 0.02, z],
            color: [0.9 * brightness, 0.85 * brightness, 0.75 * brightness],
            size,
            kind: 1,
        });
        count += 1;
    }
    points
}

// ---- Seat and audience geometries (three.js primitives composition) ----

use crate::cinema_primitives::{
    Prim, apply_matrix4, cylinder_geometry, to_non_indexed, mat4_multiply, mat4_rotation_x, mat4_scale,
    mat4_translation, rounded_box_geometry, sphere_geometry,
};

fn smooth01(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Moves a part into place and gives every vertex its material and a shade, darker toward
/// the floor. Returns (prim, matshade pairs) — the prim positions/normals already transformed.
fn part(mut prim: Prim, matrix: &crate::cinema_primitives::Mat4, material: f64) -> (Prim, Vec<f32>) {
    apply_matrix4(&mut prim, matrix);
    let count = prim.positions.len() / 3;
    let mut mat_shade = Vec::with_capacity(count * 2);
    for index in 0..count {
        mat_shade.push(material as f32);
        // Under the seat little light ever reaches.
        let y = f64::from(prim.positions[index * 3 + 1]);
        mat_shade.push((0.3 + 0.7 * smooth01(0.05, 1.05, y)) as f32);
    }
    (prim, mat_shade)
}

/// `mergeGeometries` for the non-indexed parts: concatenation in order.
fn merge_parts(parts: Vec<(Prim, Vec<f32>)>) -> Geometry {
    let mut out = Geometry::default();
    for (prim, mat_shade) in parts {
        out.positions.extend_from_slice(&prim.positions);
        out.normals.extend_from_slice(&prim.normals);
        out.uvs.extend_from_slice(&prim.uvs);
        out.mat_shade.extend_from_slice(&mat_shade);
    }
    out
}

/// One seat, its back to +z: velvet back and cushion, a wooden shell behind, the arm on
/// its left.
pub fn build_seat_geometry() -> Geometry {
    let lean = mat4_rotation_x(0.17);
    let back_at = |x: f64, y: f64, z: f64| {
        mat4_multiply(&mat4_multiply(&mat4_translation(0.0, 0.78, -0.1), &lean), &mat4_translation(x, y, z))
    };
    let parts = vec![
        part(rounded_box_geometry(0.5, 0.74, 0.13, 3, 0.055), &back_at(0.0, 0.0, 0.0), mat::SEAT_FABRIC),
        part(rounded_box_geometry(0.53, 0.66, 0.05, 2, 0.022), &back_at(0.0, -0.06, 0.075), mat::SEAT_SHELL),
        part(rounded_box_geometry(0.48, 0.12, 0.46, 3, 0.045), &mat4_translation(0.0, 0.44, -0.38), mat::SEAT_FABRIC),
        part(rounded_box_geometry(0.075, 0.06, 0.5, 2, 0.026), &mat4_translation(-0.28, 0.67, -0.32), mat::SEAT_ARM),
        part(rounded_box_geometry(0.05, 0.64, 0.4, 1, 0.012), &mat4_translation(-0.28, 0.32, -0.32), mat::SEAT_SHELL),
    ];
    merge_parts(parts)
}

/// Someone seated in build_seat_geometry's seat: the back against the seat back (leaning
/// with it), the hips on the cushion, the thighs along it and the shins down to the floor.
pub fn build_audience_geometry() -> Geometry {
    let lean = mat4_rotation_x(0.17);
    let leaning = |x: f64, y: f64, z: f64| {
        mat4_multiply(&mat4_multiply(&mat4_translation(0.0, 0.78, -0.1), &lean), &mat4_translation(x, y, z))
    };
    // The head is an ellipsoid: a sphere scaled once, before it leans.
    // Rounded boxes come without an index; the sphere and cylinder are flattened the
    // same way so they merge (vertex order is the index-order expansion).
    let mut head = to_non_indexed(&sphere_geometry(0.105, 14, 10));
    apply_matrix4(&mut head, &mat4_scale(0.92, 1.12, 1.0));
    let neck = to_non_indexed(&cylinder_geometry(0.05, 0.06, 0.16, 10));
    let parts = vec![
        part(head, &leaning(0.0, 0.46, -0.18), mat::AUDIENCE),
        part(neck, &leaning(0.0, 0.35, -0.18), mat::AUDIENCE),
        part(rounded_box_geometry(0.4, 0.56, 0.2, 3, 0.08), &leaning(0.0, 0.02, -0.18), mat::AUDIENCE),
        part(rounded_box_geometry(0.36, 0.14, 0.44, 3, 0.06), &mat4_translation(0.0, 0.57, -0.4), mat::AUDIENCE),
        part(rounded_box_geometry(0.32, 0.5, 0.12, 2, 0.05), &mat4_translation(0.0, 0.26, -0.64), mat::AUDIENCE),
    ];
    merge_parts(parts)
}
