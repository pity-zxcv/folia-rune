// Port of machi/engine/fx/lightCones.ts — visible cones of lamplight in rain and mist. The
// geometry extraction is exact: open 20-segment cones with apex at the lamp, bottom toward the
// target, `uv.y=1` at the lamp, per-vertex gain, then merged into one draw. The shader itself
// is deferred; its uniforms and edge/axial/noise alpha math are documented and mirrored here.

use super::math::{
    Color, Vec2, Vec3, add3, length3, normalize3, quat_from_unit_vectors, quat_rotate, scale3, sub3, value_noise2,
};

pub const CONE_RADIAL_SEGMENTS: usize = 20;
pub const LIGHT_CONE_BASE_LEVEL: f64 = 0.55;

/// One light cone: apex at the lamp head, pointing toward target, base radius and brightness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightCone {
    pub apex: Vec3,
    pub target: Vec3,
    pub radius: f64,
    pub gain: f64,
}

/// CPU mesh data equivalent of the original generated/merged BufferGeometry. Positions and
/// normals are world-space after the alignment quaternion; indices are u32 for easy GPU use later.
#[derive(Debug, Clone, PartialEq)]
pub struct LightConeMesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub gains: Vec<f64>,
    pub indices: Vec<u32>,
}

/// Quaternion rotating unit vector `from` onto `to`, exported for tests and for the GPU mesh
/// milestone. Uses three.js's opposite-vector fallback exactly.
pub fn unit_quaternion(from: Vec3, to: Vec3) -> [f64; 4] {
    quat_from_unit_vectors(from, to)
}

/// Generate one open cone. This follows three's `ConeGeometry(radius,height,20,1,true)` torso:
/// 21 seam-duplicated columns × 2 rows, apex row first at local y=+h/2 with uv.y=1, bottom row
/// second at local y=-h/2 with uv.y=0, then translated so the apex is the origin and rotated
/// from -y onto `(target-apex).normalize()` before final translation to `apex`.
pub fn cone_geometry(spec: LightCone) -> LightConeMesh {
    let height = length3(sub3(spec.target, spec.apex));
    let columns = CONE_RADIAL_SEGMENTS + 1;
    let rows = 2;
    let mut positions = Vec::with_capacity(columns * rows);
    let mut normals = Vec::with_capacity(columns * rows);
    let mut uvs = Vec::with_capacity(columns * rows);
    let slope = spec.radius / height.max(1e-12);
    let direction = if height > 1e-12 { scale3(sub3(spec.target, spec.apex), 1.0 / height) } else { [0.0, -1.0, 0.0] };
    let quaternion = unit_quaternion([0.0, -1.0, 0.0], direction);
    for y in 0..rows {
        let v = y as f64;
        let radius = v * spec.radius;
        for x in 0..columns {
            let u = x as f64 / CONE_RADIAL_SEGMENTS as f64;
            let theta = u * std::f64::consts::TAU;
            let sin = theta.sin();
            let cos = theta.cos();
            let local = [radius * sin, -v * height + height / 2.0 - height / 2.0, radius * cos];
            let local_normal = normalize3([sin, slope, cos]);
            positions.push(add3(quat_rotate(quaternion, local), spec.apex));
            normals.push(quat_rotate(quaternion, local_normal));
            uvs.push([u, 1.0 - v]);
        }
    }
    let mut indices = Vec::with_capacity(CONE_RADIAL_SEGMENTS * 6);
    let vertex_row = columns as u32;
    for x in 0..CONE_RADIAL_SEGMENTS as u32 {
        let a = x;
        let b = x + vertex_row;
        let c = x + 1 + vertex_row;
        let d = x + 1;
        indices.extend_from_slice(&[a, b, d, b, c, d]);
    }
    let gains = vec![spec.gain; positions.len()];
    LightConeMesh { positions, normals, uvs, gains, indices }
}

/// Merge cones exactly in input order, rebasing indices. The original uses
/// `mergeGeometries(parts,false)`; with identical attributes this is concatenation plus offsets.
pub fn merged_cone_geometry(cones: &[LightCone]) -> LightConeMesh {
    let mut out = LightConeMesh {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        gains: Vec::new(),
        indices: Vec::new(),
    };
    for spec in cones {
        let part = cone_geometry(*spec);
        let base = out.positions.len() as u32;
        out.positions.extend(part.positions);
        out.normals.extend(part.normals);
        out.uvs.extend(part.uvs);
        out.gains.extend(part.gains);
        out.indices.extend(part.indices.into_iter().map(|index| index + base));
    }
    out
}

/// Light-cone uniforms. Shader behaviour: additive, double-sided and no depth write; alpha is
/// `facing² * pow(clamp(uv.y,0,1),1.6) * haze * gain * level`, where facing is the absolute
/// dot of view-space normal with the orthographic view direction and haze is `0.7+0.6*noise`
/// drifting downward in world space. The uv clamp is essential: interpolation can produce tiny
/// negative values and negative `pow` becomes NaN on D3D, after which bloom smears the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightConeUniforms {
    pub color: Color,
    pub time: f64,
    pub level: f64,
}

/// `MachiLightCones.update`: the public level is multiplied by the tuned base 0.55.
pub fn update_light_cone_uniforms(time: f64, level: f64, color: Color) -> LightConeUniforms {
    LightConeUniforms { color, time, level: LIGHT_CONE_BASE_LEVEL * level }
}

pub fn light_cone_noise(p: Vec2) -> f64 {
    value_noise2(p, [41.3, 289.1], 43758.5453)
}

/// Noise coordinate and range exactly as in the fragment shader.
pub fn light_cone_haze(world: Vec3, time: f64) -> f64 {
    0.7 + 0.6 * light_cone_noise([world[0] * 1.3 + world[2], world[1] * 2.0 - time * 0.6])
}

/// Final fragment alpha multiplier before color. `uv_y` is clamped before the power precisely
/// to avoid the negative-pow NaN documented above.
pub fn light_cone_alpha(facing: f64, uv_y: f64, haze: f64, gain: f64, level: f64) -> f64 {
    facing * facing * uv_y.clamp(0.0, 1.0).powf(1.6) * haze * gain * level
}

#[cfg(test)]
mod tests {
    use super::super::math::dot3;
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-8, "{a} != {b}");
    }

    fn close3(a: Vec3, b: Vec3) {
        for index in 0..3 {
            close(a[index], b[index]);
        }
    }

    #[test]
    fn quaternion_aligns_down_and_horizontal_axes() {
        let down = unit_quaternion([0.0, -1.0, 0.0], [0.0, -1.0, 0.0]);
        close3(quat_rotate(down, [0.0, -1.0, 0.0]), [0.0, -1.0, 0.0]);
        let sideways = unit_quaternion([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]);
        close3(quat_rotate(sideways, [0.0, -1.0, 0.0]), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn cone_geometry_has_three_torso_layout_and_uv_orientation() {
        let mesh = cone_geometry(LightCone { apex: [0.0, 5.0, 0.0], target: [0.0, 2.0, 0.0], radius: 1.0, gain: 0.75 });
        assert_eq!(mesh.positions.len(), 42);
        assert_eq!(mesh.normals.len(), 42);
        assert_eq!(mesh.uvs.len(), 42);
        assert_eq!(mesh.indices.len(), 120);
        assert_eq!(mesh.gains, vec![0.75; 42]);
        for index in 0..21 {
            close3(mesh.positions[index], [0.0, 5.0, 0.0]);
            close(mesh.uvs[index][1], 1.0);
        }
        for index in 21..42 {
            close(mesh.positions[index][1], 2.0);
            let radial = (mesh.positions[index][0] * mesh.positions[index][0]
                + mesh.positions[index][2] * mesh.positions[index][2])
                .sqrt();
            close(radial, 1.0);
            close(mesh.uvs[index][1], 0.0);
        }
        close(mesh.uvs[0][0], 0.0);
        close(mesh.uvs[20][0], 1.0);
    }

    #[test]
    fn cone_axis_points_from_apex_to_slanted_target() {
        let spec = LightCone { apex: [1.0, 4.0, 2.0], target: [2.0, 2.0, 2.0], radius: 0.5, gain: 1.0 };
        let mesh = cone_geometry(spec);
        close3(mesh.positions[0], spec.apex);
        // The bottom ring centre is the target; average all ring vertices including the seam.
        let mut center = [0.0; 3];
        for position in mesh.positions.iter().skip(21) {
            center = add3(center, *position);
        }
        center = scale3(center, 1.0 / 21.0);
        // The duplicated seam vertex intentionally has double weight in the geometry; compare
        // against the exact weighted expectation rather than idealized centre.
        let mut exact = [0.0; 3];
        for x in 0..21 {
            let theta = x as f64 / 20.0 * std::f64::consts::TAU;
            exact = add3(exact, [theta.sin(), 0.0, theta.cos()]);
        }
        exact = scale3(exact, 1.0 / 21.0);
        let direction = normalize3(sub3(spec.target, spec.apex));
        let q = unit_quaternion([0.0, -1.0, 0.0], direction);
        let height = length3(sub3(spec.target, spec.apex));
        let offset = quat_rotate(q, [exact[0] * 0.5, -height, exact[2] * 0.5]);
        close3(center, add3(spec.apex, offset));
    }

    #[test]
    fn merge_concatenates_and_rebases_indices() {
        let mesh = merged_cone_geometry(&[
            LightCone { apex: [0.0, 4.0, 0.0], target: [0.0, 0.0, 0.0], radius: 1.0, gain: 1.0 },
            LightCone { apex: [2.0, 4.0, 0.0], target: [2.0, 0.0, 0.0], radius: 1.0, gain: 0.5 },
        ]);
        assert_eq!(mesh.positions.len(), 84);
        assert_eq!(mesh.indices.len(), 240);
        assert_eq!(*mesh.indices.iter().max().unwrap_or(&0), 83);
        assert!(mesh.indices.iter().take(120).all(|index| *index < 42));
        assert!(mesh.indices.iter().skip(120).all(|index| *index >= 42));
    }

    #[test]
    fn alpha_clamps_negative_uv_and_fades_at_edges() {
        close(light_cone_alpha(0.0, 1.0, 1.0, 1.0, 1.0), 0.0);
        close(light_cone_alpha(1.0, -1e-8, 1.0, 1.0, 1.0), 0.0);
        let top = light_cone_alpha(1.0, 1.0, 1.0, 1.0, 1.0);
        let bottom = light_cone_alpha(1.0, 0.2, 1.0, 1.0, 1.0);
        assert!(top > bottom, "the cone is brightest near the lamp head");
        close(top, 1.0);
    }

    #[test]
    fn haze_is_deterministic_and_uniform_level_scales() {
        let haze = light_cone_haze([1.0, 2.0, 3.0], 4.0);
        assert_eq!(haze, light_cone_haze([1.0, 2.0, 3.0], 4.0));
        assert!((0.7..=1.3).contains(&haze));
        let uniforms = update_light_cone_uniforms(2.0, 0.8, [1.0, 0.5, 0.25]);
        close(uniforms.level, 0.44);
        close(uniforms.time, 2.0);
        assert_eq!(uniforms.color, [1.0, 0.5, 0.25]);
    }

    #[test]
    fn normals_are_unit_length_after_rotation() {
        let mesh = cone_geometry(LightCone { apex: [1.0, 3.0, 0.0], target: [2.0, 0.0, 2.0], radius: 0.7, gain: 1.0 });
        for normal in &mesh.normals {
            close(dot3(*normal, *normal).sqrt(), 1.0);
        }
        assert_ne!(mesh.normals[0], mesh.normals[1], "normals vary around the cone");
    }
}
