//! The hall as the sound hears it, ported branch-for-branch from Electron
//! `src/components/scenes/cinema/cinemaAcoustics.ts`. One static mesh of quads
//! with per-triangle material ids; metres, Y up. Fixture-verified against the
//! Electron source in `tests/cinema_mesh.rs` (positions/indices/material map
//! bit-exact — the construction is integer-and-constant arithmetic only).

use crate::cinema::{
    BAYS_COUNT, BLOCKS_AISLE_INNER, BLOCKS_AISLE_OUTER, BLOCKS_SEAT_PITCH, BLOCKS_SIDE_SEATS,
    BOXES_FLOOR_Y, BOXES_RAIL_Y, BOXES_Z0, BOXES_Z1, HALL_BACK, HALL_CEILING, HALL_HALF_WIDTH,
    PROSCENIUM_HALF_WIDTH, PROSCENIUM_PILASTER_INNER, PROSCENIUM_PILASTER_OUTER, PROSCENIUM_TOP,
    PROSCENIUM_Z, ROWS_COUNT, ROWS_FIRST, ROWS_PITCH, ROWS_TREAD_FRONT, SCREEN_CENTER_Y,
    SCREEN_HEIGHT, SCREEN_WIDTH, STAGE_FRONT, STAGE_HEIGHT, bay_z, box_out, row_floor,
};

/// THX asks for thick absorbers on the side and rear walls and says nothing of the ceiling;
/// the prototype was heard with this one.
const CEILING_MATERIAL: &str = "ceiling-absorber";

/// One static mesh of the hall; triangles face the side the sound is on.
pub struct AcousticMesh {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
    pub triangle_materials: Vec<u16>,
    pub materials: Vec<String>,
}

pub fn cinema_acoustic_world() -> AcousticMesh {
    let mut materials: Vec<String> = Vec::new();
    let mut positions: Vec<f64> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut triangle_materials: Vec<u16> = Vec::new();

    macro_rules! quad {
        ($a:expr, $b:expr, $c:expr, $d:expr, $material:expr) => {{
            let base = (positions.len() / 3) as u32;
            positions.extend_from_slice(&$a);
            positions.extend_from_slice(&$b);
            positions.extend_from_slice(&$c);
            positions.extend_from_slice(&$d);
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            let material: &str = $material;
            let m = match materials.iter().position(|known| known == material) {
                Some(index) => index as u16,
                None => {
                    materials.push(material.to_owned());
                    (materials.len() - 1) as u16
                }
            };
            triangle_materials.push(m);
            triangle_materials.push(m);
        }};
    }
    macro_rules! box_ {
        ($x0:expr, $x1:expr, $y0:expr, $y1:expr, $z0:expr, $z1:expr, $material:expr) => {{
            let (x0, x1, y0, y1, z0, z1) = ($x0, $x1, $y0, $y1, $z0, $z1);
            quad!([x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0], $material); // top
            quad!([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1], $material); // +z
            quad!([x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0], $material); // -z
            quad!([x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1], $material); // +x
            quad!([x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0], $material); // -x
            quad!([x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1], $material); // bottom
        }};
    }

    let w = HALL_HALF_WIDTH;
    let h = HALL_CEILING;
    let b = HALL_BACK;
    quad!([-w, 0.0, 0.0], [-w, 0.0, b], [w, 0.0, b], [w, 0.0, 0.0], "carpet"); // floor
    quad!([-w, h, 0.0], [w, h, 0.0], [w, h, b], [-w, h, b], CEILING_MATERIAL); // ceiling
    quad!([-w, 0.0, 0.0], [-w, h, 0.0], [-w, h, b], [-w, 0.0, b], "wall-absorber"); // left
    quad!([w, 0.0, b], [w, h, b], [w, h, 0.0], [w, 0.0, 0.0], "wall-absorber"); // right
    quad!([w, 0.0, b], [-w, 0.0, b], [-w, h, b], [w, h, b], "wall-absorber"); // rear
    // Screen wall (z = 0) inside the proscenium: the screen, with masking and curtains round it.
    let sx = SCREEN_WIDTH / 2.0;
    let sy0 = SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0;
    let sy1 = SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0;
    let px = PROSCENIUM_HALF_WIDTH;
    let pt = PROSCENIUM_TOP;
    let pz = PROSCENIUM_Z;
    let xs = [-w, -px, -sx, sx, px, w];
    let ys = [0.0, sy0, sy1, pt, h];
    for i in 0..xs.len() - 1 {
        for j in 0..ys.len() - 1 {
            let cx = (xs[i] + xs[i + 1]) / 2.0;
            let cy = (ys[j] + ys[j + 1]) / 2.0;
            let inside = cx.abs() < px && cy < pt;
            let material = if cx.abs() < sx && cy > sy0 && cy < sy1 {
                "perforated-screen"
            } else if inside {
                "velvet-heavy"
            } else {
                "wall-absorber"
            };
            let z = if inside { 0.0 } else { pz };
            quad!(
                [xs[i], ys[j], z],
                [xs[i + 1], ys[j], z],
                [xs[i + 1], ys[j + 1], z],
                [xs[i], ys[j + 1], z],
                material
            );
        }
    }
    quad!([-px, 0.0, pz], [-px, 0.0, 0.0], [-px, pt, 0.0], [-px, pt, pz], "wall-absorber"); // reveal left
    quad!([px, 0.0, 0.0], [px, 0.0, pz], [px, pt, pz], [px, pt, 0.0], "wall-absorber"); // reveal right
    quad!([-px, pt, 0.0], [px, pt, 0.0], [px, pt, pz], [-px, pt, pz], "wall-absorber"); // reveal top
    // The fluted pilasters flanking the proscenium, and one at each bay of the side walls.
    for side in [-1.0_f64, 1.0] {
        let mut pair = [side * PROSCENIUM_PILASTER_INNER, side * PROSCENIUM_PILASTER_OUTER];
        pair.sort_by(f64::total_cmp);
        let [a, bb] = pair;
        box_!(a, bb, 0.0, pt + 0.4, pz, pz + 0.34, "wall-absorber");
        for bay in 1..BAYS_COUNT {
            let z = bay_z(bay);
            let (x0, x1) = if side > 0.0 { (w - 0.3, w) } else { (-w, -w + 0.3) };
            box_!(x0, x1, 0.0, h, z - 0.28, z + 0.28, "wall-absorber");
        }
    }
    // The ceiling beams, one per bay, finished as the ceiling.
    for bay in 0..BAYS_COUNT {
        let z = bay_z(bay);
        box_!(-w, w, h - 0.62, h, z - 0.3, z + 0.3, CEILING_MATERIAL);
    }
    // The boxes: a bowed wooden front standing out of each side wall, a wooden soffit under
    // it and a carpeted floor in it; open to the hall above the rail.
    let (bz0, bz1, floor_y, rail_y) = (BOXES_Z0, BOXES_Z1, BOXES_FLOOR_Y, BOXES_RAIL_Y);
    let foot = floor_y - 0.3;
    let top = rail_y + 0.07;
    let segments = 12;
    for side in [-1.0_f64, 1.0] {
        let at = |t: f64| (side * (w - box_out(t)), bz0 + (bz1 - bz0) * t);
        let wall = side * w;
        for k in 0..segments {
            let (xa, za) = at(k as f64 / segments as f64);
            let (xb, zb) = at((k + 1) as f64 / segments as f64);
            if side < 0.0 {
                quad!([xa, foot, za], [xa, top, za], [xb, top, zb], [xb, foot, zb], "wood"); // front
                quad!([xa, foot, za], [xb, foot, zb], [wall, foot, zb], [wall, foot, za], "wood"); // soffit
                quad!([xa, floor_y, za], [wall, floor_y, za], [wall, floor_y, zb], [xb, floor_y, zb], "carpet"); // floor
            } else {
                quad!([xa, foot, za], [xb, foot, zb], [xb, top, zb], [xa, top, za], "wood");
                quad!([xa, foot, za], [wall, foot, za], [wall, foot, zb], [xb, foot, zb], "wood");
                quad!([xa, floor_y, za], [xb, floor_y, zb], [wall, floor_y, zb], [wall, floor_y, za], "carpet");
            }
        }
        // The ends of the front.
        for (t, z, facing) in [(0.0_f64, bz0, -1.0_f64), (1.0, bz1, 1.0)] {
            let (x, _) = at(t);
            let (p, q) = if (side > 0.0) == (facing > 0.0) { (x, wall) } else { (wall, x) };
            quad!([p, foot, z], [q, foot, z], [q, top, z], [p, top, z], "wood");
        }
    }
    box_!(-px, px, 0.0, STAGE_HEIGHT, 0.0, STAGE_FRONT, "wood");
    // Raked treads: straight across the hall (the 40 m arcs are ignored for the floor).
    let back_z = |row: usize| ROWS_FIRST + row as f64 * ROWS_PITCH;
    for row in 0..ROWS_COUNT {
        let hh = row_floor(row);
        if hh <= 0.0 {
            continue;
        }
        let z1 = if row == ROWS_COUNT - 1 { b } else { back_z(row) - ROWS_TREAD_FRONT + ROWS_PITCH };
        box_!(-w, w, 0.0, hh, back_z(row) - ROWS_TREAD_FRONT, z1, "carpet");
    }
    // Seat blocks: one slab per block and row, as deep as the row's tread and as high as the
    // seat backs (published seat absorption is per m2 of seating floor).
    let side_edge = BLOCKS_AISLE_OUTER + BLOCKS_SIDE_SEATS as f64 * BLOCKS_SEAT_PITCH;
    let blocks: [(f64, f64); 3] = [
        (-BLOCKS_AISLE_INNER, BLOCKS_AISLE_INNER),
        (-side_edge, -BLOCKS_AISLE_OUTER),
        (BLOCKS_AISLE_OUTER, side_edge),
    ];
    for row in 0..ROWS_COUNT {
        let hh = row_floor(row);
        let z0 = back_z(row) - ROWS_TREAD_FRONT;
        let z1 = if row == ROWS_COUNT - 1 { b } else { z0 + ROWS_PITCH };
        for (x0, x1) in blocks {
            box_!(x0, x1, hh, hh + 1.0, z0, z1, "seat-upholstered");
        }
    }

    AcousticMesh {
        positions: positions.iter().map(|v| *v as f32).collect(),
        indices,
        triangle_materials,
        materials,
    }
}

/// The two screen speakers as the sound hears them: just inside the picture's edge, at two
/// thirds of its height, and 0.3 m in front of the screen.
pub const CINEMA_SPEAKER_L: [f64; 3] = [
    -0.45 * SCREEN_WIDTH,
    SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0 + (2.0 / 3.0) * SCREEN_HEIGHT,
    0.3,
];
pub const CINEMA_SPEAKER_R: [f64; 3] = [
    0.45 * SCREEN_WIDTH,
    SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0 + (2.0 / 3.0) * SCREEN_HEIGHT,
    0.3,
];
