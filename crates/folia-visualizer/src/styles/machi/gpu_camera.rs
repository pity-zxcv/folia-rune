// Orthographic tilt-shift camera matrices for the machi GPU mesh pass. The fitting logic is
// the pure port in camera.rs; this module only turns a settled view into wgpu's right-handed
// view/projection pair (clip depth 0..1), including the subtitle strip's asymmetric frustum.

use crate::math3d::Mat4;

use super::camera::{MachiView, Vec3, fit_framing, frustum_fit, ground_axes, orbit_direction};

/// The bottom strip reserved for subtitles (camera.rs keeps the constant private; the value
/// is part of the original's framing contract — see applyFrustum in engine/camera.ts).
const SUBTITLE_RESERVE: f64 = 0.05;

/// The original keeps the orbit camera a long way from the miniature so the orthographic
/// view direction is stable; the exact distance only affects near/far depth precision.
pub const CAMERA_DISTANCE: f64 = 60.0;
pub const CAMERA_NEAR: f64 = 0.1;
pub const CAMERA_FAR: f64 = 200.0;

/// A camera ready for upload: view and projection matrices, plus the eye position for
/// specular lighting. `view_proj` is proj × view in the column-major convention Mat4 uses.
#[derive(Debug, Clone, Copy)]
pub struct CameraFrame {
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub half_height: f32,
}

/// Right-handed look-at view matrix: camera space looks down -z, x right, y up.
pub fn look_at_view(position: Vec3, target: Vec3, up_hint: Vec3) -> Mat4 {
    let forward = target.sub(position).normalized();
    let mut right = forward.cross(up_hint);
    if right.length() < 1e-8 {
        right = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
    }
    let right = right.normalized();
    let up = right.cross(forward).normalized();
    let tx = -right.dot(position);
    let ty = -up.dot(position);
    let tz = forward.dot(position);
    Mat4([
        right.x as f32,
        up.x as f32,
        -forward.x as f32,
        0.0,
        right.y as f32,
        up.y as f32,
        -forward.y as f32,
        0.0,
        right.z as f32,
        up.z as f32,
        -forward.z as f32,
        0.0,
        tx as f32,
        ty as f32,
        tz as f32,
        1.0,
    ])
}

/// Orthographic projection for a right-handed camera looking down -z, depth remapped to
/// wgpu's [0, 1]. Unlike three.js the z row is not the OpenGL [-1, 1] mapping.
pub fn orthographic(left: f64, right: f64, bottom: f64, top: f64, near: f64, far: f64) -> Mat4 {
    let sx = 2.0 / (right - left);
    let sy = 2.0 / (top - bottom);
    let sz = 1.0 / (near - far);
    let tx = -(right + left) / (right - left);
    let ty = -(top + bottom) / (top - bottom);
    let tz = near / (near - far);
    Mat4([
        sx as f32, 0.0, 0.0, 0.0, 0.0, sy as f32, 0.0, 0.0, 0.0, 0.0, sz as f32, 0.0, tx as f32, ty as f32, tz as f32,
        1.0,
    ])
}

/// Fit the scene's framing points into the tilt-shift orthographic frame at `view`. This is
/// the matrix form of MachiCamera.place/applyFrustum: fit at the home orientation, shift the
/// target upward when the default zoom crops the plinth, reserve the subtitle strip by making
/// bottom extend farther than top, and scale the frustum by the current zoom.
pub fn camera_frame(
    points: &[Vec3],
    home: MachiView,
    view: MachiView,
    aspect: f64,
    pan_x: f64,
    pan_z: f64,
) -> CameraFrame {
    let (fit_centre, fit_up, fit_half_width, fit_half_height) = fit_framing(points, home);
    let (half_height, lift) = frustum_fit(fit_half_width, fit_half_height, aspect.max(1e-6), home.zoom);
    let mut target = fit_centre.add(fit_up.scale(lift));
    if pan_x != 0.0 || pan_z != 0.0 {
        let (right, back) = ground_axes(home.azimuth);
        target = target.add(right.scale(pan_x)).add(back.scale(pan_z));
    }
    let direction = orbit_direction(view.azimuth, view.elevation);
    let position = target.add(direction.scale(CAMERA_DISTANCE));
    let view_matrix = look_at_view(position, target, Vec3 { x: 0.0, y: 1.0, z: 0.0 });
    let zoom = view.zoom.max(1e-6);
    let shift = half_height * SUBTITLE_RESERVE;
    // three.js OrthographicCamera.updateProjectionMatrix scales the frustum by zoom around its
    // centre, so the subtitle shift stays fixed in world units: vertical bounds are -shift ± H/zoom.
    let half_v = half_height / zoom;
    let proj = orthographic(
        -half_height * aspect / zoom,
        half_height * aspect / zoom,
        -shift - half_v,
        -shift + half_v,
        CAMERA_NEAR,
        CAMERA_FAR,
    );
    CameraFrame {
        view: view_matrix,
        proj,
        view_proj: proj.multiply(&view_matrix),
        position: [position.x as f32, position.y as f32, position.z as f32],
        target: [target.x as f32, target.y as f32, target.z as f32],
        half_height: half_height as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::camera::DEG;

    fn home() -> MachiView {
        MachiView { azimuth: 45.0 * DEG, elevation: 31.0 * DEG, zoom: 1.0 }
    }

    #[test]
    fn orthographic_maps_near_and_far_to_wgpu_depth() {
        let proj = orthographic(-2.0, 2.0, -1.0, 1.0, 0.1, 100.0);
        let near = proj.transform_point([0.0, 0.0, -0.1]);
        let far = proj.transform_point([0.0, 0.0, -100.0]);
        assert!(near[2].abs() < 1e-4, "near at zero: {}", near[2]);
        assert!((far[2] - 1.0).abs() < 1e-4, "far at one: {}", far[2]);
    }

    #[test]
    fn look_at_places_target_down_negative_z() {
        let eye = Vec3 { x: 3.0, y: 4.0, z: 5.0 };
        let target = Vec3 { x: 3.0, y: 4.0, z: 0.0 };
        let view = look_at_view(eye, target, Vec3 { x: 0.0, y: 1.0, z: 0.0 });
        let projected = view.transform_point([target.x, target.y, target.z]);
        assert!(projected[0].abs() < 1e-4 && projected[1].abs() < 1e-4, "centred: {projected:?}");
        assert!((projected[2] + 5.0).abs() < 1e-3, "five units ahead: {}", projected[2]);
    }

    #[test]
    fn zoom_scales_around_the_subtitle_shifted_centre() {
        // three.js scales the ortho frustum by zoom around its centre: vertical bounds stay
        // -shift ± H/zoom, so ty/sy == shift exactly at every zoom (the shift is not scaled).
        let points = vec![Vec3 { x: -6.0, y: 0.0, z: -6.0 }, Vec3 { x: 6.0, y: 3.0, z: 6.0 }];
        for zoom in [0.75, 1.0, 2.0, 3.6] {
            let view = MachiView { zoom, ..home() };
            let camera = camera_frame(&points, home(), view, 16.0 / 9.0, 0.0, 0.0);
            let m = &camera.proj.0;
            let sy = m[5] as f64;
            let ty = m[13] as f64;
            let shift = camera.half_height as f64 * SUBTITLE_RESERVE;
            assert!((ty / sy - shift).abs() < 1e-3, "ty/sy == shift at zoom {zoom}: {} vs {}", ty / sy, shift);
        }
    }

    #[test]
    fn framing_points_land_inside_the_fitted_frame() {
        let points = vec![
            Vec3 { x: -6.0, y: 0.0, z: -6.0 },
            Vec3 { x: 6.0, y: 0.0, z: 6.0 },
            Vec3 { x: -5.0, y: 6.0, z: 2.0 },
            Vec3 { x: 4.0, y: -1.0, z: -4.0 },
        ];
        let camera = camera_frame(&points, home(), home(), 16.0 / 9.0, 0.0, 0.0);
        for point in &points {
            let clip = camera.view_proj.transform_point([point.x, point.y, point.z]);
            assert!(clip[0] >= -1.05 && clip[0] <= 1.05, "x inside: {clip:?}");
            assert!(clip[1] >= -1.1 && clip[1] <= 1.1, "y inside: {clip:?}");
            assert!(clip[2] >= 0.0 && clip[2] <= 1.0, "depth inside: {clip:?}");
        }
    }
}
