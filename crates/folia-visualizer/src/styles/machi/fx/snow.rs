// Port of machi/engine/snow.ts — shared snow-cover uniforms and the pure half of the toon
// material injection. The shader alters `diffuseColor` before lighting: upward-facing surfaces
// mix toward snow by cover × orientation × two-scale value noise, while points sheltered under
// scene roofs stay clean. GPU injection (`onBeforeCompile` string replacement) is deferred;
// the exact uniforms, shelter test, noise and coverage curve are ported here.

use super::math::{Color, Mat4, Vec2, Vec3, hex_to_linear, mix_color, smoothstep, transform_direction, value_noise2};
use super::weather::{MAX_ROOFS, Roof};

pub const MACHI_SNOW_MAX_ROOFS: usize = MAX_ROOFS;
pub const DEFAULT_SNOW_Y: f64 = -100.0;

/// Uniforms shared by every injected toon material. `uMachiWet` is part of the same uniform
/// group because the sheen injection consumes it too. Shader behaviour: the vertex stage
/// captures world position (after instancing); the fragment computes
/// `smoothstep(.5,.85,dot(normal,uMachiViewUp))` times a noise threshold whose window lowers as
/// snow grows, zeroes sheltered fragments, then mixes at most `cover*min(1,snow*1.4)` toward
/// `uMachiSnowColor` before lighting so snow receives normal toon shading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiSnowUniforms {
    pub snow: f64,
    pub snow_color: Color,
    /// World-up transformed by the camera's inverse world matrix (view-space up), normalized.
    pub view_up: Vec3,
    /// Roof rectangles as `(x0,z0,x1,z1)`, four slots exactly like weather.
    pub roofs: [[f64; 4]; MACHI_SNOW_MAX_ROOFS],
    pub roof_y: [f64; MACHI_SNOW_MAX_ROOFS],
    pub wet: f64,
}

impl Default for MachiSnowUniforms {
    fn default() -> Self {
        MachiSnowUniforms {
            snow: 0.0,
            snow_color: hex_to_linear(0xf2f5fa),
            view_up: [0.0, 1.0, 0.0],
            roofs: [[0.0; 4]; MACHI_SNOW_MAX_ROOFS],
            roof_y: [DEFAULT_SNOW_Y; MACHI_SNOW_MAX_ROOFS],
            wet: 0.0,
        }
    }
}

/// Scene switch roof upload, in the exact order and sentinel values of `setMachiSnowRoofs`.
pub fn set_snow_roofs(uniforms: &mut MachiSnowUniforms, roofs: &[Roof]) {
    for index in 0..MACHI_SNOW_MAX_ROOFS {
        if let Some(roof) = roofs.get(index) {
            uniforms.roofs[index] = [roof.x0, roof.z0, roof.x1, roof.z1];
            uniforms.roof_y[index] = roof.y;
        } else {
            uniforms.roofs[index] = [0.0; 4];
            uniforms.roof_y[index] = DEFAULT_SNOW_Y;
        }
    }
}

/// The runtime uniform update for view-space up: `(0,1,0).transformDirection(matrixWorldInverse)`.
pub fn view_up_from_inverse_world(matrix_world_inverse: Mat4) -> Vec3 {
    transform_direction(matrix_world_inverse, [0.0, 1.0, 0.0])
}

pub fn snow_hash(p: Vec2) -> f64 {
    super::math::hash_sin2(p, [41.7, 289.3], 43758.5453)
}

/// Two-dimensional value noise exactly matching `machiSnowNoise`.
pub fn snow_noise(p: Vec2) -> f64 {
    value_noise2(p, [41.7, 289.3], 43758.5453)
}

/// Shelter test: inside a roof rectangle and at least 5 cm below its top. Edges are strict.
pub fn snow_sheltered(
    point: Vec3,
    roofs: [[f64; 4]; MACHI_SNOW_MAX_ROOFS],
    roof_y: [f64; MACHI_SNOW_MAX_ROOFS],
) -> bool {
    (0..MACHI_SNOW_MAX_ROOFS).any(|index| {
        let r = roofs[index];
        point[0] > r[0] && point[0] < r[2] && point[2] > r[1] && point[2] < r[3] && point[1] < roof_y[index] - 0.05
    })
}

/// Coverage before sheltering, with noise already evaluated. The threshold window moves from
/// roughly 1.0..1.16 at no snow down to 0.1..0.26 at full snow, so coverage starts patchy and
/// then connects into a continuous sheet.
pub fn snow_cover_from_noise(up_dot: f64, noise: f64, snow: f64) -> f64 {
    smoothstep(0.5, 0.85, up_dot) * smoothstep(1.0 - snow * 0.9, 1.16 - snow * 0.9, noise + 0.25)
}

/// Full world-space coverage including the two noise octaves and shelter test.
pub fn snow_cover(point: Vec3, up_dot: f64, snow: f64, uniforms: &MachiSnowUniforms) -> f64 {
    if snow <= 0.001 {
        return 0.0;
    }
    let noise =
        snow_noise([point[0] * 2.6, point[2] * 2.6]) * 0.65 + snow_noise([point[0] * 7.1, point[2] * 7.1]) * 0.35;
    let mut cover = snow_cover_from_noise(up_dot, noise, snow);
    if snow_sheltered(point, uniforms.roofs, uniforms.roof_y) {
        cover = 0.0;
    }
    cover
}

/// The final diffuse mix amount: cover times `min(1, snow*1.4)`.
pub fn snow_mix_amount(cover: f64, snow: f64) -> f64 {
    cover * (snow * 1.4).min(1.0)
}

pub fn snowed_diffuse(diffuse: Color, snow_color: Color, cover: f64, snow: f64) -> Color {
    mix_color(diffuse, snow_color, snow_mix_amount(cover, snow).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn defaults_match_the_original_uniform_block() {
        let uniforms = MachiSnowUniforms::default();
        assert_eq!(uniforms.snow, 0.0);
        assert_eq!(uniforms.view_up, [0.0, 1.0, 0.0]);
        assert_eq!(uniforms.roof_y, [-100.0; 4]);
        assert_eq!(uniforms.wet, 0.0);
        assert_eq!(uniforms.snow_color, hex_to_linear(0xf2f5fa));
    }

    #[test]
    fn roofs_upload_in_slots_with_sentinels() {
        let mut uniforms = MachiSnowUniforms::default();
        set_snow_roofs(&mut uniforms, &[Roof { x0: 1.0, z0: 2.0, x1: 3.0, z1: 4.0, y: 5.0 }]);
        assert_eq!(uniforms.roofs[0], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(uniforms.roof_y[0], 5.0);
        assert_eq!(uniforms.roofs[1], [0.0; 4]);
        assert_eq!(uniforms.roof_y[1], -100.0);
    }

    #[test]
    fn noise_is_deterministic_and_unit_ranged() {
        for p in [[0.0, 0.0], [1.25, -3.75], [41.7, 289.3]] {
            let n = snow_noise(p);
            assert!((0.0..=1.0).contains(&n), "noise out of range: {n}");
            assert_eq!(n, snow_noise(p));
        }
        assert_eq!(
            snow_noise([0.0, 0.0]),
            snow_hash([0.0, 0.0]),
            "integer lattice points interpolate to their corner hash"
        );
    }

    #[test]
    fn shelter_requires_rectangle_and_clearance() {
        let mut uniforms = MachiSnowUniforms::default();
        set_snow_roofs(&mut uniforms, &[Roof { x0: -1.0, z0: -1.0, x1: 1.0, z1: 1.0, y: 3.0 }]);
        assert!(snow_sheltered([0.0, 2.9, 0.0], uniforms.roofs, uniforms.roof_y));
        assert!(
            !snow_sheltered([0.0, 2.96, 0.0], uniforms.roofs, uniforms.roof_y),
            "within 5 cm of the roof is not sheltered"
        );
        assert!(!snow_sheltered([1.0, 2.0, 0.0], uniforms.roofs, uniforms.roof_y), "edge is strict");
        assert!(!snow_sheltered([0.0, 3.1, 0.0], uniforms.roofs, uniforms.roof_y), "above the roof collects snow");
    }

    #[test]
    fn coverage_curve_needs_upward_faces_and_enough_snow() {
        assert_eq!(snow_cover_from_noise(0.4, 1.0, 1.0), 0.0, "steep side faces stay clean");
        close(snow_cover_from_noise(1.0, 0.8, 1.0), 1.0);
        assert_eq!(snow_cover_from_noise(1.0, 0.7, 0.0), 0.0, "no snow means no cover");
        let patchy = snow_cover_from_noise(1.0, 0.6, 0.4);
        let deep = snow_cover_from_noise(1.0, 0.6, 1.0);
        assert!(deep >= patchy, "deeper snow lowers the noise threshold");
    }

    #[test]
    fn shelter_zeroes_full_cover_and_mix_caps() {
        let mut uniforms = MachiSnowUniforms::default();
        uniforms.snow = 1.0;
        set_snow_roofs(&mut uniforms, &[Roof { x0: -10.0, z0: -10.0, x1: 10.0, z1: 10.0, y: 3.0 }]);
        assert_eq!(snow_cover([0.0, 0.0, 0.0], 1.0, 1.0, &uniforms), 0.0);
        close(snow_mix_amount(1.0, 0.5), 0.7);
        close(snow_mix_amount(1.0, 1.0), 1.0);
        let mixed = snowed_diffuse([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], 0.5, 1.0);
        assert_eq!(mixed, [0.5, 0.5, 0.5]);
    }

    #[test]
    fn inverse_world_matrix_rotates_view_up_without_translation() {
        // Rotation of +90° about z as a row-major upper 3×3; translation must not matter.
        let matrix = [[0.0, -1.0, 0.0, 100.0], [1.0, 0.0, 0.0, -20.0], [0.0, 0.0, 1.0, 5.0], [0.0, 0.0, 0.0, 1.0]];
        let up = view_up_from_inverse_world(matrix);
        close(up[0], -1.0);
        close(up[1], 0.0);
        close(up[2], 0.0);
    }
}
