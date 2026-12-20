// Port of machi/engine/fx/reflection.ts — planar reflection bookkeeping for wet ground. The
// render itself is GPU work, but its logic is compact and exact: half/quality-scaled target
// sizing, the REFLECT layer constant, mirrored orthographic camera pose across `y=planeY`, and
// the bias×projection×view texture matrix sampled by the ground shader.

use super::math::{Mat4, Vec3, add3, cross3, dot3, length3, mat4_mul, normalize3};

/// Objects in this layer are the only things rendered into the reflection target.
pub const MACHI_REFLECT_LAYER: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionTarget {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

pub fn reflection_target_size(width: f64, height: f64, scale: f64) -> ReflectionTarget {
    ReflectionTarget {
        width: (width * scale).round().max(1.0) as u32,
        height: (height * scale).round().max(1.0) as u32,
        scale,
    }
}

/// Pure mirror-camera state. The GPU target is a half-float mipmapped render target in the
/// original so rough wet surfaces can sample blurrier mips; allocation is deferred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiReflectionState {
    pub plane_y: f64,
    pub scale: f64,
    pub target: ReflectionTarget,
}

impl MachiReflectionState {
    pub fn new(plane_y: f64, scale: f64) -> Self {
        MachiReflectionState { plane_y, scale, target: reflection_target_size(1.0, 1.0, scale) }
    }

    pub fn set_size(&mut self, width: f64, height: f64) {
        self.target = reflection_target_size(width, height, self.scale);
    }

    pub fn set_scale(&mut self, scale: f64, width: f64, height: f64) {
        self.scale = scale;
        self.set_size(width, height);
    }
}

/// Orthographic frustum fields copied verbatim from the main camera before mirroring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrthoFrustum {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub near: f64,
    pub far: f64,
    pub zoom: f64,
}

/// Mirror pose result. Positions are world-space; `target` is the mirrored look-at point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MirrorPose {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
}

/// Mirror the camera across the horizontal plane. The original mirrors both the camera origin
/// and a point one unit along its forward direction, then negates only the up vector's y.
pub fn mirror_pose(camera_position: Vec3, camera_forward: Vec3, camera_up: Vec3, plane_y: f64) -> MirrorPose {
    let forward = normalize3(camera_forward);
    let look_target = add3(camera_position, forward);
    MirrorPose {
        position: [camera_position[0], 2.0 * plane_y - camera_position[1], camera_position[2]],
        target: [look_target[0], 2.0 * plane_y - look_target[1], look_target[2]],
        up: [camera_up[0], -camera_up[1], camera_up[2]],
    }
}

/// Row-major orthographic projection matching three's OrthographicCamera. Zoom divides the
/// horizontal/vertical frustum extents.
pub fn orthographic_projection(frustum: OrthoFrustum) -> Mat4 {
    let zoom = frustum.zoom.max(1e-12);
    let left = frustum.left / zoom;
    let right = frustum.right / zoom;
    let top = frustum.top / zoom;
    let bottom = frustum.bottom / zoom;
    let near = frustum.near;
    let far = frustum.far;
    [
        [2.0 / (right - left), 0.0, 0.0, -(right + left) / (right - left)],
        [0.0, 2.0 / (top - bottom), 0.0, -(top + bottom) / (top - bottom)],
        [0.0, 0.0, -2.0 / (far - near), -(far + near) / (far - near)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn normalize_or(v: Vec3, fallback: Vec3) -> Vec3 {
    if length3(v) > 1e-12 { normalize3(v) } else { fallback }
}

/// View matrix for a camera at `eye` looking at `target`, using three.js camera convention
/// (the camera looks down its local -z). Row-major inverse of the rotation-plus-position world matrix.
pub fn look_at_view_matrix(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let z_axis = normalize_or(super::math::sub3(eye, target), [0.0, 0.0, 1.0]);
    let x_axis = normalize_or(cross3(up, z_axis), [1.0, 0.0, 0.0]);
    let y_axis = cross3(z_axis, x_axis);
    [
        [x_axis[0], x_axis[1], x_axis[2], -dot3(x_axis, eye)],
        [y_axis[0], y_axis[1], y_axis[2], -dot3(y_axis, eye)],
        [z_axis[0], z_axis[1], z_axis[2], -dot3(z_axis, eye)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// The bias matrix mapping NDC -1..1 into texture uv 0..1.
pub fn texture_bias_matrix() -> Mat4 {
    [[0.5, 0.0, 0.0, 0.5], [0.0, 0.5, 0.0, 0.5], [0.0, 0.0, 0.5, 0.5], [0.0, 0.0, 0.0, 1.0]]
}

/// `uReflectMatrix = bias * mirrorProjection * mirrorView`.
pub fn reflection_texture_matrix(frustum: OrthoFrustum, pose: MirrorPose) -> Mat4 {
    let projection = orthographic_projection(frustum);
    let view = look_at_view_matrix(pose.position, pose.target, pose.up);
    mat4_mul(mat4_mul(texture_bias_matrix(), projection), view)
}

/// Convenience for a full camera frame: mirror pose first, then build the texture matrix.
pub fn texture_matrix_for_camera(
    frustum: OrthoFrustum,
    camera_position: Vec3,
    camera_forward: Vec3,
    camera_up: Vec3,
    plane_y: f64,
) -> Mat4 {
    reflection_texture_matrix(frustum, mirror_pose(camera_position, camera_forward, camera_up, plane_y))
}

/// Render-pass behavior deferred to GPU: temporarily clear scene background/fog, disable
/// automatic shadow updates, clear the target to opaque black, render only objects whose layer
/// intersects `MACHI_REFLECT_LAYER` through the mirrored camera, then restore every render state.
/// The compile warm-up uses the same mirrored camera and also strips fog/background so program
/// variants match the real reflection pass.

#[cfg(test)]
mod tests {
    use super::super::math::mat4_transform;
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    fn frustum() -> OrthoFrustum {
        OrthoFrustum { left: -2.0, right: 2.0, top: 1.0, bottom: -1.0, near: 1.0, far: 11.0, zoom: 1.0 }
    }

    #[test]
    fn target_size_scales_rounds_and_never_reaches_zero() {
        let target = reflection_target_size(101.0, 50.0, 0.5);
        assert_eq!((target.width, target.height), (51, 25));
        assert_eq!(reflection_target_size(0.1, 0.1, 0.1).width, 1);
        let mut state = MachiReflectionState::new(0.06, 0.3);
        state.set_size(100.0, 80.0);
        assert_eq!((state.target.width, state.target.height), (30, 24));
        state.set_scale(0.5, 100.0, 80.0);
        assert_eq!((state.target.width, state.target.height), (50, 40));
    }

    #[test]
    fn mirror_pose_reflects_position_forward_point_and_up_y() {
        let pose = mirror_pose([1.0, 10.0, 2.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], 0.25);
        assert_eq!(pose.position, [1.0, -9.5, 2.0]);
        assert_eq!(pose.target, [1.0, -8.5, 2.0]);
        assert_eq!(pose.up, [0.0, 0.0, -1.0]);
    }

    #[test]
    fn orthographic_projection_maps_near_far_and_edges() {
        let p = orthographic_projection(frustum());
        close(p[0][0], 0.5);
        close(p[1][1], 1.0);
        close(p[2][2], -0.2);
        close(p[2][3], -1.2);
        let near = mat4_transform(p, [0.0, 0.0, -1.0, 1.0]);
        let far = mat4_transform(p, [0.0, 0.0, -11.0, 1.0]);
        close(near[2] / near[3], -1.0);
        close(far[2] / far[3], 1.0);
    }

    #[test]
    fn look_at_view_places_target_down_negative_z() {
        let view = look_at_view_matrix([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let target = mat4_transform(view, [0.0, 0.0, 0.0, 1.0]);
        close(target[2], -5.0);
        close(target[0], 0.0);
        close(target[1], 0.0);
    }

    #[test]
    fn texture_matrix_is_bias_projection_view_in_order() {
        let pose = mirror_pose([0.0, 0.0, 5.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 0.0);
        let matrix = reflection_texture_matrix(frustum(), pose);
        let expected = mat4_mul(
            mat4_mul(texture_bias_matrix(), orthographic_projection(frustum())),
            look_at_view_matrix(pose.position, pose.target, pose.up),
        );
        assert_eq!(matrix, expected);
    }

    #[test]
    fn matrix_projects_a_center_point_to_texture_center() {
        let matrix = texture_matrix_for_camera(frustum(), [0.0, 0.0, 5.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 0.0);
        let center = mat4_transform(matrix, [0.0, 0.0, 0.0, 1.0]);
        close(center[0] / center[3], 0.5);
        close(center[1] / center[3], 0.5);
    }

    #[test]
    fn reflect_layer_constant_is_one() {
        assert_eq!(MACHI_REFLECT_LAYER, 1);
    }
}
