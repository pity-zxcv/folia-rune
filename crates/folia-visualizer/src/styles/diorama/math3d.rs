// Minimal 3D math for the diorama GPU pipeline: column-major mat4 matching wgpu conventions,
// the perspective projection adapted for wgpu's clip z in [0, 1] (three.js uses [-1, 1] —
// porting the matrix verbatim would half-depth everything), and the view matrix derived from
// the camera rig's position + quaternion.

use super::camera_path::DioramaVec;
use super::units::Quat;

/// Column-major 4x4 matrix, as wgpu uniform buffers consume it.
#[derive(Debug, Clone, Copy)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub fn identity() -> Self {
        Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0])
    }

    /// Perspective projection, right-handed camera looking down -Z, depth mapped to wgpu's
    /// [0, 1] clip range. `fov_deg` is the VERTICAL field of view.
    pub fn perspective(fov_deg: f64, aspect: f64, near: f64, far: f64) -> Self {
        let f = 1.0 / (fov_deg.to_radians() / 2.0).tan() as f32;
        let aspect = aspect as f32;
        let (near, far) = (near as f32, far as f32);
        // Column-major. Standard GL projection is [-1,1] depth; the wgpu variant remaps z.
        Mat4([
            f / aspect,
            0.0,
            0.0,
            0.0,
            0.0,
            f,
            0.0,
            0.0,
            0.0,
            0.0,
            far / (near - far),
            -1.0,
            0.0,
            0.0,
            (far * near) / (near - far),
            0.0,
        ])
    }

    /// Inverse of a rigid transform (rotation + translation, no scale): the view matrix for
    /// a camera at `position` oriented by `quaternion`.
    pub fn view(position: DioramaVec, quaternion: Quat) -> Self {
        let rot = quat_to_mat3(quaternion);
        // Transposed rotation times negated translation.
        // t' = -R^T·t: row i of R^T is camera axis cᵢ = rot's column i (entries 3i..3i+2).
        let tx = -(rot[0] as f64 * position.x + rot[1] as f64 * position.y + rot[2] as f64 * position.z);
        let ty = -(rot[3] as f64 * position.x + rot[4] as f64 * position.y + rot[5] as f64 * position.z);
        let tz = -(rot[6] as f64 * position.x + rot[7] as f64 * position.y + rot[8] as f64 * position.z);
        // Rigid inverse: rotate columns into rows.
        Mat4([
            rot[0], rot[3], rot[6], 0.0, rot[1], rot[4], rot[7], 0.0, rot[2], rot[5], rot[8], 0.0, tx as f32,
            ty as f32, tz as f32, 1.0,
        ])
    }

    pub fn multiply(&self, other: &Mat4) -> Mat4 {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0f32;
                for k in 0..4 {
                    sum += self.0[k * 4 + row] * other.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Mat4(out)
    }

    /// Transform a point (w = 1) — the test helper for validating the math.
    pub fn transform_point(&self, p: [f64; 3]) -> [f64; 3] {
        let x = self.0[0] as f64 * p[0] + self.0[4] as f64 * p[1] + self.0[8] as f64 * p[2] + self.0[12] as f64;
        let y = self.0[1] as f64 * p[0] + self.0[5] as f64 * p[1] + self.0[9] as f64 * p[2] + self.0[13] as f64;
        let z = self.0[2] as f64 * p[0] + self.0[6] as f64 * p[1] + self.0[10] as f64 * p[2] + self.0[14] as f64;
        let w = self.0[3] as f64 * p[0] + self.0[7] as f64 * p[1] + self.0[11] as f64 * p[2] + self.0[15] as f64;
        [x / w, y / w, z / w]
    }
}

/// Rotation matrix as 9 f32 column-major entries.
fn quat_to_mat3(q: Quat) -> [f32; 9] {
    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        (1.0 - (yy + zz)) as f32,
        (xy + wz) as f32,
        (xz - wy) as f32,
        (xy - wz) as f32,
        (1.0 - (xx + zz)) as f32,
        (yz + wx) as f32,
        (xz + wy) as f32,
        (yz - wx) as f32,
        (1.0 - (xx + yy)) as f32,
    ]
}

/// Model matrix for a world-positioned quad: translate × quaternion rotate × uniform scale.
pub fn model_matrix(position: [f64; 3], quaternion: Quat, scale: f64) -> Mat4 {
    let rot = quat_to_mat3(quaternion);
    let s = scale as f32;
    Mat4([
        rot[0] * s,
        rot[1] * s,
        rot[2] * s,
        0.0,
        rot[3] * s,
        rot[4] * s,
        rot[5] * s,
        0.0,
        rot[6] * s,
        rot[7] * s,
        rot[8] * s,
        0.0,
        position[0] as f32,
        position[1] as f32,
        position[2] as f32,
        1.0,
    ])
}

/// Model matrix without rotation — a screen-parallel billboard positioned in the world.
pub fn billboard_matrix(position: [f64; 3], scale: f64) -> Mat4 {
    let s = scale as f32;
    Mat4([
        s,
        0.0,
        0.0,
        0.0,
        0.0,
        s,
        0.0,
        0.0,
        0.0,
        0.0,
        s,
        0.0,
        position[0] as f32,
        position[1] as f32,
        position[2] as f32,
        1.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_depth_range_is_wgpu() {
        let proj = Mat4::perspective(55.0, 1.6, 0.1, 200.0);
        // A point at the near plane maps to z = 0 in clip space; far maps to 1.
        let near_point = proj.transform_point([0.0, 0.0, -0.1]);
        let far_point = proj.transform_point([0.0, 0.0, -200.0]);
        assert!(near_point[2].abs() < 1e-4, "near → 0: {}", near_point[2]);
        assert!((far_point[2] - 1.0).abs() < 1e-4, "far → 1: {}", far_point[2]);
    }

    #[test]
    fn view_matrix_inverts_the_camera() {
        let pos = DioramaVec { x: 1.0, y: 2.0, z: 3.0 };
        let identity_q = [0.0, 0.0, 0.0, 1.0];
        let view = Mat4::view(pos, identity_q);
        // A point AT the camera position lands at the origin.
        let at_cam = view.transform_point([1.0, 2.0, 3.0]);
        assert!(at_cam.iter().all(|c| c.abs() < 1e-4), "camera at origin: {at_cam:?}");
        // A point in front of the camera (-z) has negative view z.
        let ahead = view.transform_point([1.0, 2.0, -5.0]);
        assert!(ahead[2] < -7.9 && ahead[2] > -8.1, "ahead is -z: {}", ahead[2]);
    }

    #[test]
    fn view_projection_pipeline_is_consistent() {
        let pos = DioramaVec { x: 0.0, y: 0.0, z: 5.0 };
        let view = Mat4::view(pos, [0.0, 0.0, 0.0, 1.0]);
        let proj = Mat4::perspective(55.0, 1.6, 0.1, 200.0);
        let vp = proj.multiply(&view);
        // The world origin is 5 units ahead — centre of frame.
        let centre = vp.transform_point([0.0, 0.0, 0.0]);
        assert!(centre[0].abs() < 1e-4 && centre[1].abs() < 1e-4, "centred: {centre:?}");
        assert!(centre[2] > 0.0 && centre[2] < 1.0, "inside the depth range");
    }

    #[test]
    fn model_matrix_places_and_scales() {
        let m = model_matrix([3.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 2.0);
        let origin = m.transform_point([0.0, 0.0, 0.0]);
        assert!((origin[0] - 3.0).abs() < 1e-4, "translated");
        let unit_x = m.transform_point([1.0, 0.0, 0.0]);
        assert!((unit_x[0] - 5.0).abs() < 1e-4, "scaled by 2");
    }
}
