// The machi light rig as GPU-ready data. Scene logic fills `LightRig` per frame — the
// shared hemisphere + directional sky rig (sky_lights.rs intensities, palette-derived
// colours) plus each scene's local point/spot sources scaled by its LightLevels — and the
// renderer packs it into the uniform layout the mesh WGSL expects. Capacity is fixed so the
// bind group never needs rebuilding when light levels flicker.

use bytemuck::{Pod, Zeroable};

use crate::math3d::Mat4;

use super::camera::Vec3;
use super::gpu_camera::{look_at_view, orthographic};

/// Kowloon uses six point lights + one spot; konbini and station stay within the same
/// envelope. A fixed array keeps the uniform size constant per pipeline.
pub const MAX_LOCAL_LIGHTS: usize = 8;

/// Directional shadow configuration of the original sky rig: one orthographic sun/moon
/// camera aimed at the miniature centre, PCF radius 3 and constant depth/normal biases.
pub const SHADOW_CAMERA_HALF_EXTENT: f64 = 9.5;
pub const SHADOW_CAMERA_NEAR: f64 = 1.0;
pub const SHADOW_CAMERA_FAR: f64 = 40.0;
pub const SHADOW_LIGHT_DISTANCE: f64 = 17.0;
pub const SHADOW_BIAS: f32 = -0.0006;
pub const SHADOW_NORMAL_BIAS: f32 = 0.025;
pub const SHADOW_RADIUS: f32 = 3.0;

/// One local light. Point lights ignore direction/angle; spots aim along `direction`
/// (normalized, pointing from the light toward its target) with inner/outer cone cosines.
#[derive(Debug, Clone, Copy)]
pub struct LocalLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub direction: [f32; 3],
    pub kind: LightKind,
    /// Cosine of the beam angle where the spot is at full strength.
    pub cos_inner: f32,
    /// Cosine of the beam's outer edge.
    pub cos_outer: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightKind {
    Point,
    Spot,
}

impl LocalLight {
    pub fn point(position: [f32; 3], color: [f32; 3], intensity: f32, range: f32) -> Self {
        LocalLight {
            position,
            color,
            intensity,
            range,
            direction: [0.0, -1.0, 0.0],
            kind: LightKind::Point,
            cos_inner: 1.0,
            cos_outer: 1.0,
        }
    }

    /// A spot aimed from `position` at `target`, matching three.js SpotLight semantics:
    /// `angle` is the outer cone half-angle in radians, `penumbra` the fraction of the cone
    /// over which intensity falls to zero (1 − penumbra is the full-strength core).
    pub fn spot(
        position: [f32; 3],
        target: [f32; 3],
        color: [f32; 3],
        intensity: f32,
        range: f32,
        angle: f32,
        penumbra: f32,
    ) -> Self {
        let d = [target[0] - position[0], target[1] - position[1], target[2] - position[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        let outer = angle.clamp(0.01, std::f32::consts::FRAC_PI_2 - 0.01).cos();
        let inner_angle = angle * (1.0 - penumbra.clamp(0.0, 1.0));
        LocalLight {
            position,
            color,
            intensity,
            range,
            direction: [d[0] / len, d[1] / len, d[2] / len],
            kind: LightKind::Spot,
            cos_inner: inner_angle.cos().max(outer + 1e-4),
            cos_outer: outer,
        }
    }
}

/// One frame's full lighting state. Colours are linear rgb, already scaled by any
/// lightning/weather multipliers the environment computes; intensities mirror the original.
#[derive(Debug, Clone)]
pub struct LightRig {
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub hemi_intensity: f32,
    /// Direction pointing AT the light (same convention as sky_lights.rs).
    pub sun_direction: [f32; 3],
    pub sun_color: [f32; 3],
    pub sun_intensity: f32,
    /// Rain wetness 0..1 feeding the specular sheen.
    pub wetness: f32,
    /// Quality-scaled directional shadow texture size; zero disables shadow mapping.
    pub shadow_map_size: u32,
    /// sky_lights' on-demand invalidation for this frame — the shadow depth pass only
    /// re-renders when this is set (or when the GPU-side texture has never been drawn).
    pub shadow_redraw: bool,
    pub lights: Vec<LocalLight>,
}

impl Default for LightRig {
    /// The neutral night rig: useful in tests and as a fallback before environment logic
    /// wires in. Values mirror art direction constants converted to linear.
    fn default() -> Self {
        let direction = {
            let d = [-6.5f32, 14.0, -5.0];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            [d[0] / len, d[1] / len, d[2] / len]
        };
        LightRig {
            hemi_sky: [0.045, 0.075, 0.16],
            hemi_ground: [0.007, 0.010, 0.017],
            hemi_intensity: 2.1,
            sun_direction: direction,
            sun_color: [0.33, 0.46, 0.72],
            sun_intensity: 1.35,
            wetness: 0.0,
            shadow_map_size: 1024,
            shadow_redraw: true,
            lights: Vec::new(),
        }
    }
}

/// Uniform layout shared with mesh.wgsl. Vec4-aligned throughout; lights are 64 bytes each
/// so the WGSL struct can use plain vec4 fields.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct LightingUniform {
    pub view_proj: [f32; 16],
    pub shadow_view_proj: [f32; 16],
    pub camera_position: [f32; 4],
    pub hemi_sky: [f32; 4],
    pub hemi_ground: [f32; 4],
    pub sun_color: [f32; 4],
    /// xyz direction at the light, w wetness.
    pub sun_direction: [f32; 4],
    /// x local light count, y hemi intensity, z sun intensity, w unused.
    pub counts: [f32; 4],
    /// x depth bias, y normal bias, z PCF radius in texels, w shadow enabled.
    pub shadow_params: [f32; 4],
    pub lights: [PackedLight; MAX_LOCAL_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct PackedLight {
    /// xyz position, w range.
    pub position_range: [f32; 4],
    /// rgb colour, w intensity.
    pub color_intensity: [f32; 4],
    /// xyz spot direction, w kind (0 point, 1 spot).
    pub direction_kind: [f32; 4],
    /// x cos_inner, y cos_outer, zw unused.
    pub spot: [f32; 4],
}

/// The directional shadow camera matrix. The light sits seventeen units along the direction
/// pointing at it and looks at the origin — skyLights.ts's LIGHT_DISTANCE and fixed ortho
/// frustum. Depth is already wgpu's [0, 1], so the shader only remaps x/y into UV space.
pub fn shadow_view_proj(direction: [f32; 3]) -> Mat4 {
    let dir = Vec3 { x: direction[0] as f64, y: direction[1] as f64, z: direction[2] as f64 }.normalized();
    let position = dir.scale(SHADOW_LIGHT_DISTANCE);
    let target = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    let view = look_at_view(position, target, Vec3 { x: 0.0, y: 1.0, z: 0.0 });
    orthographic(
        -SHADOW_CAMERA_HALF_EXTENT,
        SHADOW_CAMERA_HALF_EXTENT,
        -SHADOW_CAMERA_HALF_EXTENT,
        SHADOW_CAMERA_HALF_EXTENT,
        SHADOW_CAMERA_NEAR,
        SHADOW_CAMERA_FAR,
    )
    .multiply(&view)
}

impl LightingUniform {
    pub fn new(view_proj: [f32; 16], camera_position: [f32; 3], rig: &LightRig) -> Self {
        let mut lights = [PackedLight {
            position_range: [0.0; 4],
            color_intensity: [0.0; 4],
            direction_kind: [0.0; 4],
            spot: [1.0, 1.0, 0.0, 0.0],
        }; MAX_LOCAL_LIGHTS];
        let count = rig.lights.len().min(MAX_LOCAL_LIGHTS);
        for (index, light) in rig.lights.iter().take(count).enumerate() {
            lights[index] = PackedLight {
                position_range: [light.position[0], light.position[1], light.position[2], light.range.max(0.01)],
                color_intensity: [light.color[0], light.color[1], light.color[2], light.intensity],
                direction_kind: [
                    light.direction[0],
                    light.direction[1],
                    light.direction[2],
                    if light.kind == LightKind::Spot { 1.0 } else { 0.0 },
                ],
                spot: [light.cos_inner, light.cos_outer, 0.0, 0.0],
            };
        }
        LightingUniform {
            view_proj,
            shadow_view_proj: shadow_view_proj(rig.sun_direction).0,
            camera_position: [camera_position[0], camera_position[1], camera_position[2], 1.0],
            hemi_sky: [rig.hemi_sky[0], rig.hemi_sky[1], rig.hemi_sky[2], 0.0],
            hemi_ground: [rig.hemi_ground[0], rig.hemi_ground[1], rig.hemi_ground[2], 0.0],
            sun_color: [rig.sun_color[0], rig.sun_color[1], rig.sun_color[2], 0.0],
            sun_direction: [
                rig.sun_direction[0],
                rig.sun_direction[1],
                rig.sun_direction[2],
                rig.wetness.clamp(0.0, 1.0),
            ],
            counts: [count as f32, rig.hemi_intensity, rig.sun_intensity, 0.0],
            shadow_params: [
                SHADOW_BIAS,
                SHADOW_NORMAL_BIAS,
                SHADOW_RADIUS,
                if rig.shadow_map_size > 0 { 1.0 } else { 0.0 },
            ],
            lights,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spot_direction_is_normalized_and_inner_tighter_than_outer() {
        let light = LocalLight::spot([0.0, 4.0, 0.0], [0.0, 0.0, 0.5], [1.0; 3], 20.0, 9.0, 0.85, 0.6);
        let len = (light.direction[0].powi(2) + light.direction[1].powi(2) + light.direction[2].powi(2)).sqrt();
        assert!((len - 1.0).abs() < 1e-4);
        assert!(light.cos_inner > light.cos_outer, "the full-strength core is narrower");
    }

    #[test]
    fn shadow_camera_matches_the_original_orthographic_rig() {
        let direction = {
            let d = [-6.5f32, 14.0, -5.0];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            [d[0] / len, d[1] / len, d[2] / len]
        };
        let matrix = shadow_view_proj(direction);
        let origin = matrix.transform_point([0.0, 0.0, 0.0]);
        assert!(origin[0].abs() < 1e-5 && origin[1].abs() < 1e-5, "centred on the miniature: {origin:?}");
        assert!(origin[2] > 0.0 && origin[2] < 1.0, "origin inside the depth range: {origin:?}");
        let light = [
            direction[0] as f64 * SHADOW_LIGHT_DISTANCE,
            direction[1] as f64 * SHADOW_LIGHT_DISTANCE,
            direction[2] as f64 * SHADOW_LIGHT_DISTANCE,
        ];
        let near_point = [
            light[0] - direction[0] as f64 * SHADOW_CAMERA_NEAR,
            light[1] - direction[1] as f64 * SHADOW_CAMERA_NEAR,
            light[2] - direction[2] as f64 * SHADOW_CAMERA_NEAR,
        ];
        let near = matrix.transform_point(near_point);
        assert!(near[2].abs() < 1e-4, "near plane maps to zero: {}", near[2]);
        let edge = matrix.transform_point([SHADOW_CAMERA_HALF_EXTENT, 0.0, 0.0]);
        assert!(edge[0].abs() <= 1.0, "ortho x is clip-scaled: {}", edge[0]);
    }

    #[test]
    fn packing_caps_at_capacity() {
        let rig = LightRig {
            lights: (0..20).map(|i| LocalLight::point([i as f32, 0.0, 0.0], [1.0; 3], 1.0, 3.0)).collect(),
            ..Default::default()
        };
        let uniform = LightingUniform::new([0.0; 16], [0.0; 3], &rig);
        assert_eq!(uniform.counts[0], MAX_LOCAL_LIGHTS as f32);
    }

    #[test]
    fn uniform_size_matches_vec4_alignment() {
        // Header: 2×16 matrices + 7×4 vec4 slots = 60 floats; lights 8 × 16 floats.
        // Total 188 floats = 752 bytes, 16-aligned throughout.
        assert_eq!(std::mem::size_of::<LightingUniform>(), 188 * 4);
        assert_eq!(std::mem::size_of::<LightingUniform>() % 16, 0);
    }
}
