//! The three.js primitives the cinema seats and audience are built from, ported
//! exactly: `BoxGeometry`, `RoundedBoxGeometry` (examples/jsm), `SphereGeometry`,
//! `CylinderGeometry`, plus the `Matrix4` composition and `applyMatrix4` transform
//! semantics. Attribute storage is f32 with f64 math between loads and stores,
//! matching how JS numbers behave inside Float32BufferAttribute — required for the
//! bit-exact fixture verification.

/// Indexed triangle soup in the exact layout a THREE.BufferGeometry carries.
#[derive(Clone, Debug, Default)]
pub struct Prim {
    /// f32 storage, as in three.js.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub indices: Vec<u32>,
}

/// `Math.sign`: unlike f64::signum, zero maps to zero.
fn js_sign(value: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        value
    } else if value > 0.0 {
        1.0
    } else {
        -1.0
    }
}

fn v3_normalize(x: f64, y: f64, z: f64) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [x / length, y / length, z / length]
    }
}

/// `BoxGeometry(width, height, depth, widthSeg, heightSeg, depthSeg)`, indexed, faces in
/// the order px nx py ny pz nz.
pub fn box_geometry(width: f64, height: f64, depth: f64, ws: usize, hs: usize, ds: usize) -> Prim {
    let mut prim = Prim::default();

    #[allow(clippy::too_many_arguments)]
    fn build_plane(
        prim: &mut Prim,
        u: usize,
        v: usize,
        w: usize,
        udir: f64,
        vdir: f64,
        width: f64,
        height: f64,
        depth: f64,
        grid_x: usize,
        grid_y: usize,
    ) {
        let segment_width = width / grid_x as f64;
        let segment_height = height / grid_y as f64;
        let width_half = width / 2.0;
        let height_half = height / 2.0;
        let depth_half = depth / 2.0;
        let grid_x1 = grid_x + 1;
        let grid_y1 = grid_y + 1;
        let number_of_vertices = prim.positions.len() / 3;

        for iy in 0..grid_y1 {
            let y = iy as f64 * segment_height - height_half;
            for ix in 0..grid_x1 {
                let x = ix as f64 * segment_width - width_half;
                let mut vector = [0.0_f64; 3];
                vector[u] = x * udir;
                vector[v] = y * vdir;
                vector[w] = depth_half;
                prim.positions.extend(vector.iter().map(|c| *c as f32));
                let mut normal = [0.0_f64; 3];
                normal[u] = 0.0;
                normal[v] = 0.0;
                normal[w] = if depth > 0.0 { 1.0 } else { -1.0 };
                prim.normals.extend(normal.iter().map(|c| *c as f32));
                prim.uvs.push((ix as f64 / grid_x as f64) as f32);
                prim.uvs.push((1.0 - (iy as f64 / grid_y as f64)) as f32);
            }
        }
        for iy in 0..grid_y {
            for ix in 0..grid_x {
                let a = (number_of_vertices + ix + grid_x1 * iy) as u32;
                let b = (number_of_vertices + ix + grid_x1 * (iy + 1)) as u32;
                let c = (number_of_vertices + (ix + 1) + grid_x1 * (iy + 1)) as u32;
                let d = (number_of_vertices + (ix + 1) + grid_x1 * iy) as u32;
                prim.indices.extend_from_slice(&[a, b, d, b, c, d]);
            }
        }
    }

    build_plane(&mut prim, 2, 1, 0, -1.0, -1.0, depth, height, width, ds, hs); // px
    build_plane(&mut prim, 2, 1, 0, 1.0, -1.0, depth, height, -width, ds, hs); // nx
    build_plane(&mut prim, 0, 2, 1, 1.0, 1.0, width, depth, height, ws, ds); // py
    build_plane(&mut prim, 0, 2, 1, 1.0, -1.0, width, depth, -height, ws, ds); // ny
    build_plane(&mut prim, 0, 1, 2, 1.0, -1.0, width, height, depth, ws, hs); // pz
    build_plane(&mut prim, 0, 1, 2, -1.0, -1.0, width, height, -depth, ws, hs); // nz
    prim
}

/// `toNonIndexed`: expands the triangle soup in index order.
pub fn to_non_indexed(prim: &Prim) -> Prim {
    let mut out = Prim::default();
    for &index in &prim.indices {
        let i = index as usize;
        out.positions.extend_from_slice(&prim.positions[i * 3..i * 3 + 3]);
        out.normals.extend_from_slice(&prim.normals[i * 3..i * 3 + 3]);
        out.uvs.extend_from_slice(&prim.uvs[i * 2..i * 2 + 2]);
    }
    out
}

/// `Vector3.angleTo`: the angle between two vectors.
fn angle_to(a: [f64; 3], b: [f64; 3]) -> f64 {
    let denominator = ((a[0] * a[0] + a[1] * a[1] + a[2] * a[2]) * (b[0] * b[0] + b[1] * b[1] + b[2] * b[2])).sqrt();
    if denominator == 0.0 {
        return std::f64::consts::FRAC_PI_2;
    }
    let theta = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / denominator;
    theta.clamp(-1.0, 1.0).acos()
}

/// RoundedBoxGeometry's per-corner uv helper. `uv_axis`/`projection_axis` are 0/1/2 for x/y/z.
fn get_uv(face_dir: [f64; 3], normal: [f64; 3], uv_axis: usize, projection_axis: usize, radius: f64, side_length: f64) -> f64 {
    let tot_arc_length = 2.0 * std::f64::consts::PI * radius / 4.0;
    let center_length = (side_length - 2.0 * radius).max(0.0);
    let half_arc = std::f64::consts::PI / 4.0;

    // The vector projected onto the face plane, then normalized.
    let mut temp = normal;
    temp[projection_axis] = 0.0;
    let len = (temp[0] * temp[0] + temp[1] * temp[1] + temp[2] * temp[2]).sqrt();
    if len != 0.0 {
        temp = [temp[0] / len, temp[1] / len, temp[2] / len];
    }

    let arc_uv_ratio = 0.5 * tot_arc_length / (tot_arc_length + center_length);
    let arc_angle_ratio = 1.0 - angle_to(temp, face_dir) / half_arc;

    if js_sign(temp[uv_axis]) == 1.0 {
        arc_angle_ratio * arc_uv_ratio
    } else {
        let len_uv = center_length / (tot_arc_length + center_length);
        len_uv + arc_uv_ratio + arc_uv_ratio * (1.0 - arc_angle_ratio)
    }
}

/// `RoundedBoxGeometry(width, height, depth, segments, radius)` — non-indexed, as the
/// constructor leaves it (its `index` is null after the rounding pass).
pub fn rounded_box_geometry(width: f64, height: f64, depth: f64, segments: usize, radius: f64) -> Prim {
    let total_segments = segments * 2 + 1;
    let radius = radius.min(width / 2.0).min(height / 2.0).min(depth / 2.0);
    let base = box_geometry(1.0, 1.0, 1.0, total_segments, total_segments, total_segments);
    if total_segments == 1 {
        return base;
    }
    let mut prim = to_non_indexed(&base);

    let bx = width / 2.0 - radius;
    let by = height / 2.0 - radius;
    let bz = depth / 2.0 - radius;
    let face_tris = prim.positions.len() / 6;
    let half_segment_size = 0.5 / total_segments as f64;

    for i in (0..prim.positions.len()).step_by(3) {
        let j = i / 3 * 2;
        // Load f32-stored position as f64.
        let px = f64::from(prim.positions[i]);
        let py = f64::from(prim.positions[i + 1]);
        let pz = f64::from(prim.positions[i + 2]);
        let nx = px - js_sign(px) * half_segment_size;
        let ny = py - js_sign(py) * half_segment_size;
        let nz = pz - js_sign(pz) * half_segment_size;
        let normal = v3_normalize(nx, ny, nz);

        prim.positions[i] = (bx * js_sign(px) + normal[0] * radius) as f32;
        prim.positions[i + 1] = (by * js_sign(py) + normal[1] * radius) as f32;
        prim.positions[i + 2] = (bz * js_sign(pz) + normal[2] * radius) as f32;
        prim.normals[i] = normal[0] as f32;
        prim.normals[i + 1] = normal[1] as f32;
        prim.normals[i + 2] = normal[2] as f32;

        let side = i / face_tris;
        // faceDirVector / axis letters per face, as the switch in RoundedBoxGeometry.
        let (face_dir, axes): ([f64; 3], [(usize, usize, f64, f64, bool); 2]) = match side {
            0 => ([1.0, 0.0, 0.0], [(2, 1, radius, depth, false), (1, 2, radius, height, true)]),
            1 => ([-1.0, 0.0, 0.0], [(2, 1, radius, depth, true), (1, 2, radius, height, true)]),
            2 => ([0.0, 1.0, 0.0], [(0, 2, radius, width, true), (2, 0, radius, depth, false)]),
            3 => ([0.0, -1.0, 0.0], [(0, 2, radius, width, true), (2, 0, radius, depth, true)]),
            4 => ([0.0, 0.0, 1.0], [(0, 1, radius, width, true), (1, 0, radius, height, true)]),
            _ => ([0.0, 0.0, -1.0], [(0, 1, radius, width, false), (1, 0, radius, height, true)]),
        };
        for (uv_component, (uv_axis, projection_axis, r, side_length, complement)) in axes.iter().enumerate() {
            let value = get_uv(face_dir, normal, *uv_axis, *projection_axis, *r, *side_length);
            let value = if *complement { 1.0 - value } else { value };
            prim.uvs[j + uv_component] = value as f32;
        }
    }
    prim
}

/// `SphereGeometry(radius, widthSegments, heightSegments)` — full sphere, indexed.
pub fn sphere_geometry(radius: f64, width_segments: usize, height_segments: usize) -> Prim {
    let mut prim = Prim::default();
    let theta_start = 0.0_f64;
    let theta_length = std::f64::consts::PI;
    let phi_start = 0.0_f64;
    let phi_length = 2.0 * std::f64::consts::PI;

    let mut grid: Vec<Vec<u32>> = Vec::new();
    let mut index = 0u32;
    for iy in 0..=height_segments {
        let mut row = Vec::new();
        let v = iy as f64 / height_segments as f64;
        let theta = theta_start + v * theta_length;
        let y = radius * theta.cos();
        let ring_radius = (radius * radius - y * y).sqrt();
        let mut u_offset = 0.0;
        if iy == 0 && theta_start == 0.0 {
            u_offset = 0.5 / width_segments as f64;
        } else if iy == height_segments && theta_start + theta_length == std::f64::consts::PI {
            u_offset = -0.5 / width_segments as f64;
        }
        for ix in 0..=width_segments {
            let u = ix as f64 / width_segments as f64;
            let phi = phi_start + u * phi_length;
            let vx = -ring_radius * phi.cos();
            let vy = y;
            let vz = ring_radius * phi.sin();
            prim.positions.extend([vx as f32, vy as f32, vz as f32]);
            let n = v3_normalize(vx, vy, vz);
            prim.normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
            prim.uvs.extend([(u + u_offset) as f32, (1.0 - v) as f32]);
            row.push(index);
            index += 1;
        }
        grid.push(row);
    }
    for iy in 0..height_segments {
        for ix in 0..width_segments {
            let a = grid[iy][ix + 1];
            let b = grid[iy][ix];
            let c = grid[iy + 1][ix];
            let d = grid[iy + 1][ix + 1];
            if iy != 0 || theta_start > 0.0 {
                prim.indices.extend_from_slice(&[a, b, d]);
            }
            if iy != height_segments - 1 || theta_start + theta_length < std::f64::consts::PI {
                prim.indices.extend_from_slice(&[b, c, d]);
            }
        }
    }
    prim
}

/// `CylinderGeometry(radiusTop, radiusBottom, height, radialSegments)` — heightSegments 1,
/// closed caps, indexed.
pub fn cylinder_geometry(radius_top: f64, radius_bottom: f64, height: f64, radial_segments: usize) -> Prim {
    let mut prim = Prim::default();
    let height_segments = 1usize;
    let theta_start = 0.0_f64;
    let theta_length = 2.0 * std::f64::consts::PI;
    let half_height = height / 2.0;
    let mut index = 0u32;
    let mut index_array: Vec<Vec<u32>> = Vec::new();

    // Torso.
    let slope = (radius_bottom - radius_top) / height;
    for y in 0..=height_segments {
        let mut row = Vec::new();
        let v = y as f64 / height_segments as f64;
        let radius = v * (radius_bottom - radius_top) + radius_top;
        for x in 0..=radial_segments {
            let u = x as f64 / radial_segments as f64;
            let theta = u * theta_length + theta_start;
            let sin = theta.sin();
            let cos = theta.cos();
            prim.positions.extend([(radius * sin) as f32, (-v * height + half_height) as f32, (radius * cos) as f32]);
            let n = v3_normalize(sin, slope, cos);
            prim.normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
            prim.uvs.extend([u as f32, (1.0 - v) as f32]);
            row.push(index);
            index += 1;
        }
        index_array.push(row);
    }
    for x in 0..radial_segments {
        for y in 0..height_segments {
            let a = index_array[y][x];
            let b = index_array[y + 1][x];
            let c = index_array[y + 1][x + 1];
            let d = index_array[y][x + 1];
            if radius_top > 0.0 || y != 0 {
                prim.indices.extend_from_slice(&[a, b, d]);
            }
            if radius_bottom > 0.0 || y != height_segments - 1 {
                prim.indices.extend_from_slice(&[b, c, d]);
            }
        }
    }

    // Caps.
    for top in [true, false] {
        if (top && radius_top <= 0.0) || (!top && radius_bottom <= 0.0) {
            continue;
        }
        let center_index_start = index;
        let radius = if top { radius_top } else { radius_bottom };
        let sign = if top { 1.0_f64 } else { -1.0 };
        for _x in 1..=radial_segments {
            prim.positions.extend([0.0, (half_height * sign) as f32, 0.0]);
            prim.normals.extend([0.0, sign as f32, 0.0]);
            prim.uvs.extend([0.5, 0.5]);
            index += 1;
        }
        let center_index_end = index;
        for x in 0..=radial_segments {
            let u = x as f64 / radial_segments as f64;
            let theta = u * theta_length + theta_start;
            let cos = theta.cos();
            let sin = theta.sin();
            prim.positions.extend([(radius * sin) as f32, (half_height * sign) as f32, (radius * cos) as f32]);
            prim.normals.extend([0.0, sign as f32, 0.0]);
            prim.uvs.extend([(cos * 0.5 + 0.5) as f32, (sin * 0.5 * sign + 0.5) as f32]);
            index += 1;
        }
        for x in 0..radial_segments {
            let c = center_index_start + x as u32;
            let i = center_index_end + x as u32;
            if top {
                prim.indices.extend_from_slice(&[i, i + 1, c]);
            } else {
                prim.indices.extend_from_slice(&[i + 1, i, c]);
            }
        }
    }
    prim
}

// ---- Matrix4, in three.js semantics (column-major elements) ----

/// Column-major 4×4, f64 — Matrix4 in three.js is plain JS numbers, not float32.
pub type Mat4 = [f64; 16];

pub fn mat4_identity() -> Mat4 {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

pub fn mat4_translation(x: f64, y: f64, z: f64) -> Mat4 {
    [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0]
}

pub fn mat4_rotation_x(theta: f64) -> Mat4 {
    let c = theta.cos();
    let s = theta.sin();
    [1.0, 0.0, 0.0, 0.0, 0.0, c, s, 0.0, 0.0, -s, c, 0.0, 0.0, 0.0, 0.0, 1.0]
}

pub fn mat4_scale(x: f64, y: f64, z: f64) -> Mat4 {
    [x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// `a.multiply(b)` = a · b in three.js (column-major; b applied first).
pub fn mat4_multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0_f64; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

/// `Vector3.applyMatrix4`: affine transform with the perspective divide (w is always 1
/// for the rigid matrices here, but the divide is part of the semantics).
pub fn apply_mat4_point(m: &Mat4, x: f64, y: f64, z: f64) -> [f64; 3] {
    let w = m[3] * x + m[7] * y + m[11] * z + m[15];
    let w = if w == 0.0 { 0.0 } else { 1.0 / w };
    [
        (m[0] * x + m[4] * y + m[8] * z + m[12]) * w,
        (m[1] * x + m[5] * y + m[9] * z + m[13]) * w,
        (m[2] * x + m[6] * y + m[10] * z + m[14]) * w,
    ]
}

/// The normal matrix exactly as `Matrix3.getNormalMatrix`: upper 3×3 of the Matrix4
/// (column-major), inverted with three.js's cofactor expansion order, transposed in
/// place. The flat layout stays column-major as in three's elements array.
pub fn normal_matrix(m: &Mat4) -> [f64; 9] {
    // setFromMatrix4 copies the upper 3x3 in column-major order.
    let mut te = [
        m[0], m[1], m[2],
        m[4], m[5], m[6],
        m[8], m[9], m[10],
    ];
    let n11 = te[0];
    let n21 = te[1];
    let n31 = te[2];
    let n12 = te[3];
    let n22 = te[4];
    let n32 = te[5];
    let n13 = te[6];
    let n23 = te[7];
    let n33 = te[8];
    let t11 = n33 * n22 - n32 * n23;
    let t12 = n32 * n13 - n33 * n12;
    let t13 = n23 * n12 - n22 * n13;
    let det = n11 * t11 + n21 * t12 + n31 * t13;
    if det == 0.0 {
        return [0.0; 9];
    }
    let det_inv = 1.0 / det;
    te[0] = t11 * det_inv;
    te[1] = (n31 * n23 - n33 * n21) * det_inv;
    te[2] = (n32 * n21 - n31 * n22) * det_inv;
    te[3] = t12 * det_inv;
    te[4] = (n33 * n11 - n31 * n13) * det_inv;
    te[5] = (n31 * n12 - n32 * n11) * det_inv;
    te[6] = t13 * det_inv;
    te[7] = (n21 * n13 - n23 * n11) * det_inv;
    te[8] = (n22 * n11 - n21 * n12) * det_inv;
    // transpose() in place.
    te.swap(1, 3);
    te.swap(2, 6);
    te.swap(5, 7);
    te
}

/// `Vector3.applyNormalMatrix`: matrix multiply then normalize.
pub fn apply_normal_matrix(nm: &[f64; 9], x: f64, y: f64, z: f64) -> [f64; 3] {
    let nx = nm[0] * x + nm[3] * y + nm[6] * z;
    let ny = nm[1] * x + nm[4] * y + nm[7] * z;
    let nz = nm[2] * x + nm[5] * y + nm[8] * z;
    v3_normalize(nx, ny, nz)
}

/// `BufferGeometry.applyMatrix4`: positions by the matrix, normals by its normal matrix,
/// in place on the f32 storage.
pub fn apply_matrix4(prim: &mut Prim, m: &Mat4) {
    let nm = normal_matrix(m);
    for i in (0..prim.positions.len()).step_by(3) {
        let p = apply_mat4_point(
            m,
            f64::from(prim.positions[i]),
            f64::from(prim.positions[i + 1]),
            f64::from(prim.positions[i + 2]),
        );
        prim.positions[i] = p[0] as f32;
        prim.positions[i + 1] = p[1] as f32;
        prim.positions[i + 2] = p[2] as f32;
        let n = apply_normal_matrix(
            &nm,
            f64::from(prim.normals[i]),
            f64::from(prim.normals[i + 1]),
            f64::from(prim.normals[i + 2]),
        );
        prim.normals[i] = n[0] as f32;
        prim.normals[i + 1] = n[1] as f32;
        prim.normals[i + 2] = n[2] as f32;
    }
}

/// Perspective projection for the wgpu z convention (clip z in [0,1]), matching a
/// three.js PerspectiveCamera's frustum shape: same x/y scaling, z remapped.
/// Column-major, as every matrix here.
pub fn mat4_perspective(fov_y_deg: f64, aspect: f64, near: f64, far: f64) -> Mat4 {
    let f = 1.0 / (fov_y_deg.to_radians() / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = far / (near - far);
    m[11] = -1.0;
    m[14] = near * far / (near - far);
    m
}

/// View matrix looking from `eye` at `target` with up +Y (the hall's cameras never roll).
/// Column-major inverse of the camera transform.
pub fn mat4_look_at(eye: [f64; 3], target: [f64; 3], up: [f64; 3]) -> Mat4 {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f64; 3], b: [f64; 3]| [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let norm = |a: [f64; 3]| {
        let l = dot(a, a).sqrt();
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let z = norm(sub(eye, target));
    let x = norm(cross(up, z));
    let y = cross(z, x);
    [
        x[0], y[0], z[0], 0.0,
        x[1], y[1], z[1], 0.0,
        x[2], y[2], z[2], 0.0,
        -dot(x, eye), -dot(y, eye), -dot(z, eye), 1.0,
    ]
}

/// Invert a 4x4, cofactor order as in the normal-matrix port. Used for uInvProj/uInvViewProj.
pub fn mat4_invert(a: &Mat4) -> Mat4 {
    // Gauss-Jordan with partial pivoting: exactness does not matter here (three.js
    // inverts these matrices in f64 too), robustness does.
    let mut m = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 {
            m[r][c] = a[c * 4 + r];
        }
        m[r][r + 4] = 1.0;
    }
    for col in 0..4 {
        let mut pivot = col;
        for r in col + 1..4 {
            if m[r][col].abs() > m[pivot][col].abs() {
                pivot = r;
            }
        }
        m.swap(col, pivot);
        let d = m[col][col];
        for c in 0..8 {
            m[col][c] /= d;
        }
        for r in 0..4 {
            if r != col {
                let f = m[r][col];
                for c in 0..8 {
                    m[r][c] -= f * m[col][c];
                }
            }
        }
    }
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = m[r][c + 4];
        }
    }
    out
}

/// View matrix for a camera at `position` with YXZ-Euler rotation (pitch, yaw) — the
/// exact construction three.js produces for `camera.rotation.set(pitch, yaw, 0, 'YXZ')`.
/// R = Ry(yaw)·Rx(pitch); the view is R^T with translation -R^T·position, column-major.
pub fn mat4_view_yxz(position: [f64; 3], pitch: f64, yaw: f64) -> Mat4 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    // Rows of R = Ry·Rx.
    let row0 = [cy, sy * sp, sy * cp];
    let row1 = [0.0, cp, -sp];
    let row2 = [-sy, cy * sp, cy * cp];
    // Translation -M·pos where M = R^T: row i of M is column i of R.
    let t = [
        -(row0[0] * position[0] + row1[0] * position[1] + row2[0] * position[2]),
        -(row0[1] * position[0] + row1[1] * position[1] + row2[1] * position[2]),
        -(row0[2] * position[0] + row1[2] * position[1] + row2[2] * position[2]),
    ];
    [
        row0[0], row0[1], row0[2], 0.0,
        row1[0], row1[1], row1[2], 0.0,
        row2[0], row2[1], row2[2], 0.0,
        t[0], t[1], t[2], 1.0,
    ]
}
