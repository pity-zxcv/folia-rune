// Shared scalar, vector, colour, quaternion and matrix helpers for the machi fx logic
// extraction. These mirror the GLSL/three.js arithmetic exactly enough for deterministic
// CPU tests; the GPU milestone reimplements the shader bodies in WGSL.
// Some helpers exist for the upcoming GPU-milestone consumers and test-side verification,
// so unused-item warnings are intentionally silenced for this toolbox module.
#![allow(dead_code)]

pub type Vec2 = [f64; 2];
pub type Vec3 = [f64; 3];
pub type Vec4 = [f64; 4];
pub type Color = [f64; 3];
/// Row-major 4×4 matrix, mathematically multiplying column vectors (`out = m * v`).
pub type Mat4 = [[f64; 4]; 4];
/// Quaternion in three.js order: x, y, z, w.
pub type Quat = [f64; 4];

pub const VEC3_ZERO: Vec3 = [0.0, 0.0, 0.0];

pub fn add2(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub2(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn scale2(a: Vec2, s: f64) -> Vec2 {
    [a[0] * s, a[1] * s]
}

pub fn dot2(a: Vec2, b: Vec2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn length2(a: Vec2) -> f64 {
    dot2(a, a).sqrt()
}

pub fn normalize2(a: Vec2) -> Vec2 {
    let length = length2(a).max(1e-12);
    scale2(a, 1.0 / length)
}

pub fn add3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale3(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn dot3(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn length3(a: Vec3) -> f64 {
    dot3(a, a).sqrt()
}

pub fn normalize3(a: Vec3) -> Vec3 {
    let length = length3(a).max(1e-12);
    scale3(a, 1.0 / length)
}

pub fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn lerp3(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    add3(a, scale3(sub3(b, a), t))
}

/// GLSL `fract`: positive-zero fractional part even for negative inputs.
pub fn fract_gl(x: f64) -> f64 {
    x - x.floor()
}

/// Arithmetic smoothstep. The original intentionally uses reversed edges in a few places;
/// this helper preserves the evaluated cubic rather than imposing the GLSL edge ordering rule.
pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// GLSL `step(edge, x)`.
pub fn step(edge: f64, x: f64) -> f64 {
    if x < edge { 0.0 } else { 1.0 }
}

/// The sine hash used throughout the original shaders, with GLSL fract semantics.
pub fn hash_sin1(n: f64, multiplier: f64) -> f64 {
    fract_gl(n.sin() * multiplier)
}

/// Two-dimensional sine hash: `fract(sin(dot(p, constants)) * multiplier)`.
pub fn hash_sin2(p: Vec2, constants: Vec2, multiplier: f64) -> f64 {
    hash_sin1(dot2(p, constants), multiplier)
}

/// Smoothly interpolated value noise over integer lattice cells, matching the small noise
/// helpers copied into several of the original shaders.
pub fn value_noise2(p: Vec2, constants: Vec2, multiplier: f64) -> f64 {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = [f[0] * f[0] * (3.0 - 2.0 * f[0]), f[1] * f[1] * (3.0 - 2.0 * f[1])];
    let h = |x: f64, y: f64| hash_sin2([i[0] + x, i[1] + y], constants, multiplier);
    let a = h(0.0, 0.0);
    let b = h(1.0, 0.0);
    let c = h(0.0, 1.0);
    let d = h(1.0, 1.0);
    (a + (b - a) * u[0]) + ((c + (d - c) * u[0]) - (a + (b - a) * u[0])) * u[1]
}

pub fn srgb_to_linear_channel(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn linear_to_srgb_channel(c: f64) -> f64 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// Hex colour in three.js ColorManagement mode: the sRGB bytes are converted to linear.
pub fn hex_to_linear(hex: u32) -> Color {
    [
        srgb_to_linear_channel(((hex >> 16) & 0xff) as f64 / 255.0),
        srgb_to_linear_channel(((hex >> 8) & 0xff) as f64 / 255.0),
        srgb_to_linear_channel((hex & 0xff) as f64 / 255.0),
    ]
}

/// `THREE.Color.getHexString()` for a linear working-space colour: encode to sRGB and round.
pub fn color_to_hex_string(color: Color) -> String {
    let byte = |channel: f64| (linear_to_srgb_channel(channel).clamp(0.0, 1.0) * 255.0).round() as u32;
    format!("{:02x}{:02x}{:02x}", byte(color[0]), byte(color[1]), byte(color[2]))
}

pub fn mix_color(a: Color, b: Color, t: f64) -> Color {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

pub fn scale_color(a: Color, s: f64) -> Color {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn add_color(a: Color, b: Color) -> Color {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub const MAT4_IDENTITY: Mat4 =
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

pub fn mat4_mul(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [[0.0; 4]; 4];
    for row in 0..4 {
        for col in 0..4 {
            out[row][col] = (0..4).map(|k| a[row][k] * b[k][col]).sum();
        }
    }
    out
}

pub fn mat4_transform(m: Mat4, v: Vec4) -> Vec4 {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2] + m[0][3] * v[3],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2] + m[1][3] * v[3],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2] + m[2][3] * v[3],
        m[3][0] * v[0] + m[3][1] * v[1] + m[3][2] * v[2] + m[3][3] * v[3],
    ]
}

/// Transform a direction by the matrix's upper 3×3 and normalize it, like three's
/// `Vector3.transformDirection`.
pub fn transform_direction(m: Mat4, v: Vec3) -> Vec3 {
    normalize3([
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ])
}

fn quat_normalize(q: Quat) -> Quat {
    let length = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-12);
    [q[0] / length, q[1] / length, q[2] / length, q[3] / length]
}

/// Quaternion rotating unit vector `from` onto unit vector `to`, following three.js's
/// `Quaternion.setFromUnitVectors`, including its arbitrary stable axis for opposite vectors.
pub fn quat_from_unit_vectors(from: Vec3, to: Vec3) -> Quat {
    let mut r = dot3(from, to) + 1.0;
    let mut q = if r < 1e-6 {
        r = 0.0;
        if from[0].abs() > from[2].abs() { [-from[1], from[0], 0.0, r] } else { [0.0, -from[2], from[1], r] }
    } else {
        let cross = cross3(from, to);
        [cross[0], cross[1], cross[2], r]
    };
    q = quat_normalize(q);
    q
}

pub fn quat_rotate(q: Quat, v: Vec3) -> Vec3 {
    let [x, y, z, w] = q;
    // Expanded form of q * (v, 0) * q⁻¹ for a normalized quaternion.
    let tx = 2.0 * (y * v[2] - z * v[1]);
    let ty = 2.0 * (z * v[0] - x * v[2]);
    let tz = 2.0 * (x * v[1] - y * v[0]);
    [v[0] + w * tx + y * tz - z * ty, v[1] + w * ty + z * tx - x * tz, v[2] + w * tz + x * ty - y * tx]
}
