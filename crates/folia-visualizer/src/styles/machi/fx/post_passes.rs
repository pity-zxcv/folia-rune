// Port of machi/engine/fx/postPasses.ts — shared glow sampling contract, atmosphere-pass
// defaults and pure noise/ink/mist/cloud math, plus the horizontal streak pipeline's exact
// sizes, weights and spreads. The original uses fullscreen shader passes; no WGSL or render
// objects are created here. Shader behavior documented: atmosphere reads the separate MSAA HDR
// scene target/depth and writes `scene.lit` without composer swap; streak bright-passes
// `scene.lit+bloom` at quarter resolution, then blurs horizontally with spreads 1,4,14 into
// its second ping-pong texture for the lens pass to add through `machiGlowed`.

use super::math::{Color, Vec2, Vec4, hash_sin2, hex_to_linear, smoothstep, value_noise2};

pub const STREAK_TINT: Color = [0.62, 0.74, 1.0];
pub const STREAK_THRESHOLD: f64 = 1.1;
pub const STREAK_CENTER_WEIGHT: f64 = 0.2;
pub const STREAK_PAIR_WEIGHTS: [f64; 4] = [0.17, 0.13, 0.08, 0.04];
pub const STREAK_SPREADS: [f64; 3] = [1.0, 4.0, 14.0];
pub const STREAK_SCALE: f64 = 4.0;

/// Shared glow uniforms. Textures are represented as booleans in this logic extraction; a false
/// binding corresponds to MachiPost substituting its 1×1 black texture. Shader behavior:
/// `machiBloomed(uv)=tDiffuse+tBloom`; `machiGlowed` additionally adds
/// `tStreak*uStreakTint*uStreakStrength`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowUniforms {
    pub bloom_bound: bool,
    pub streak_bound: bool,
    pub streak_tint: Color,
    pub streak_strength: f64,
}

impl Default for GlowUniforms {
    fn default() -> Self {
        GlowUniforms { bloom_bound: false, streak_bound: false, streak_tint: STREAK_TINT, streak_strength: 0.0 }
    }
}

pub fn glowed_color(diffuse: Color, bloom: Color, streak: Color, uniforms: GlowUniforms) -> Color {
    let mut out = [diffuse[0] + bloom[0], diffuse[1] + bloom[1], diffuse[2] + bloom[2]];
    for channel in 0..3 {
        out[channel] += streak[channel] * uniforms.streak_tint[channel] * uniforms.streak_strength;
    }
    out
}

/// Atmosphere uniforms and exact defaults. Shader behavior: depth Laplacian ink lines (suppressed
/// on sky); reconstruct world position for ground mist, advected fbm density, warm light-shaft
/// coloring near two xz glow volumes, depth-range fog haze and lightning lift. Sky pixels instead
/// receive two drifting cloud layers, lightning inside clouds and haze grey; all sky drawing is
/// compiled out in MACHI_CUTOUT.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtmosphereUniforms {
    pub texel: Vec2,
    pub ink_scale: f64,
    pub depth_range: f64,
    pub threshold: f64,
    pub ink: Color,
    pub ink_strength: f64,
    pub time: f64,
    pub mist_color: Color,
    pub mist_amount: f64,
    pub mist_height: f64,
    pub wind: Vec2,
    pub glow_a: Vec4,
    pub glow_color_a: Color,
    pub glow_b: Vec4,
    pub glow_color_b: Color,
    pub cloud_color: Color,
    pub cloud_amount: f64,
    pub haze: f64,
    pub haze_range: Vec2,
    pub lightning: f64,
    pub lightning_color: Color,
    pub aspect: f64,
}

impl Default for AtmosphereUniforms {
    fn default() -> Self {
        AtmosphereUniforms {
            texel: [0.0, 0.0],
            ink_scale: 1.0,
            depth_range: 100.0,
            threshold: 0.05,
            ink: hex_to_linear(0x0b0f1a),
            ink_strength: 0.82,
            time: 0.0,
            mist_color: [0.0, 0.0, 0.0],
            mist_amount: 0.22,
            mist_height: 0.55,
            wind: [0.05, 0.02],
            glow_a: [0.0, 0.0, 0.0, 2.4],
            glow_color_a: [0.0, 0.0, 0.0],
            glow_b: [0.0, 0.0, 0.0, 1.8],
            glow_color_b: [0.0, 0.0, 0.0],
            cloud_color: [0.0, 0.0, 0.0],
            cloud_amount: 1.0,
            haze: 0.0,
            haze_range: [50.0, 70.0],
            lightning: 0.0,
            lightning_color: hex_to_linear(0xc9d8ff),
            aspect: 16.0 / 9.0,
        }
    }
}

/// `MachiAtmospherePass.setSize`: texel clamps dimensions to at least one; aspect is width/height.
pub fn atmosphere_size(width: u32, height: u32) -> (Vec2, f64) {
    let w = width.max(1) as f64;
    let h = height.max(1) as f64;
    ([1.0 / w, 1.0 / h], w / h)
}

pub fn post_hash(p: Vec2) -> f64 {
    hash_sin2(p, [127.1, 311.7], 43758.5453)
}

pub fn post_noise(p: Vec2) -> f64 {
    value_noise2(p, [127.1, 311.7], 43758.5453)
}

/// Four-octave fbm, rotating scale by 2.03 and shifting by (17.1,9.2), amplitude halved.
pub fn post_fbm(p: Vec2) -> f64 {
    let mut value = 0.0;
    let mut amplitude = 0.5;
    let mut point = p;
    for _ in 0..4 {
        value += amplitude * post_noise(point);
        point = [point[0] * 2.03 + 17.1, point[1] * 2.03 + 9.2];
        amplitude *= 0.5;
    }
    value
}

/// Depth Laplacian exactly in the ink shader: axial terms full weight, diagonal terms half.
pub fn ink_laplace(
    center: f64,
    left: f64,
    right: f64,
    up: f64,
    down: f64,
    left_up: f64,
    right_down: f64,
    right_up: f64,
    left_down: f64,
) -> f64 {
    (left + right - 2.0 * center).abs()
        + (up + down - 2.0 * center).abs()
        + 0.5 * ((left_up + right_down - 2.0 * center).abs() + (right_up + left_down - 2.0 * center).abs())
}

pub fn ink_line(laplace: f64, threshold: f64, sky: bool) -> f64 {
    smoothstep(threshold, threshold * 2.6, laplace) * if sky { 0.0 } else { 1.0 }
}

/// Cloud and wisp coverages at a sky uv before multiplying cloud/lightning colors.
pub fn cloud_cover(uv: Vec2, aspect: f64, time: f64, cloud_amount: f64) -> (f64, f64) {
    let p = [uv[0] * aspect * 2.4 + time * 0.012, uv[1] * 2.4];
    let threshold = 0.62 + (0.38 - 0.62) * cloud_amount;
    let cloud = smoothstep(threshold, 0.85, post_fbm(p)) * smoothstep(0.0, 0.55, uv[1]) * (0.35 + 0.65 * cloud_amount);
    let wisp =
        smoothstep(0.55, 0.9, post_fbm([p[0] * 2.3 + time * 0.02, p[1] * 2.3 + 3.1])) * (0.5 + 0.5 * cloud_amount);
    (cloud, wisp)
}

/// Ground mist density before clamping to the maximum mix of .85.
pub fn mist_density(world_xz: Vec2, height_y: f64, time: f64, wind: Vec2, mist_amount: f64, mist_height: f64) -> f64 {
    let drift = post_fbm([world_xz[0] * 0.32 + wind[0] * time, world_xz[1] * 0.32 + wind[1] * time]) * 0.65
        + post_fbm([world_xz[0] * 0.9 - wind[0] * time * 1.7, world_xz[1] * 0.9 - wind[1] * time * 1.7]) * 0.35;
    mist_amount * (-height_y.max(0.0) / mist_height).exp() * (0.35 + 0.9 * drift)
}

/// Warm mist color contribution of the two glow volumes, before mixing into the pixel.
pub fn mist_light(
    world_xz: Vec2,
    height_y: f64,
    mist_color: Color,
    glow_a: Vec4,
    glow_color_a: Color,
    glow_b: Vec4,
    glow_color_b: Color,
) -> Color {
    let height = height_y.max(0.0);
    let contribution = |glow: Vec4, color: Color, falloff: f64| {
        let dx = world_xz[0] - glow[0];
        let dz = world_xz[1] - glow[2];
        let amount = (-(dx * dx + dz * dz) / (glow[3] * glow[3])).exp() * (-height / falloff).exp();
        [color[0] * amount, color[1] * amount, color[2] * amount]
    };
    let a = contribution(glow_a, glow_color_a, 2.2);
    let b = contribution(glow_b, glow_color_b, 3.0);
    [mist_color[0] + a[0] + b[0], mist_color[1] + a[1] + b[1], mist_color[2] + a[2] + b[2]]
}

/// Distance haze mix factor applied with mistColor: `haze*(.3+.7*smoothstep(range,depth))`.
pub fn haze_mix(depth: f64, haze: f64, range: Vec2) -> f64 {
    haze * (0.3 + 0.7 * smoothstep(range[0], range[1], depth))
}

/// Streak target size: quarter resolution in both dimensions, rounded and clamped.
pub fn streak_target_size(width: u32, height: u32) -> (u32, u32) {
    (((width as f64) / STREAK_SCALE).round().max(1.0) as u32, ((height as f64) / STREAK_SCALE).round().max(1.0) as u32)
}

/// Bright-pass gate for one already averaged color: Rec709 luminance through
/// smoothstep(threshold,threshold+.5), multiplied back onto color.
pub fn streak_bright_gate(color: Color, threshold: f64) -> Color {
    let luminance = color[0] * 0.2126 + color[1] * 0.7152 + color[2] * 0.0722;
    let gain = smoothstep(threshold, threshold + 0.5, luminance);
    [color[0] * gain, color[1] * gain, color[2] * gain]
}

/// Horizontal blur weights. They intentionally sum to 1.04, not 1: center .2 plus both sides of
/// .17/.13/.08/.04, exactly as the original shader.
pub fn streak_weight_total() -> f64 {
    STREAK_CENTER_WEIGHT + 2.0 * STREAK_PAIR_WEIGHTS.iter().sum::<f64>()
}

/// uv step for pass `spread` at a low-target width.
pub fn streak_step(spread: f64, width: u32) -> Vec2 {
    [spread / width.max(1) as f64, 0.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn glow_uniform_defaults_and_addition_match_contract() {
        let uniforms = GlowUniforms::default();
        assert_eq!(uniforms.streak_tint, [0.62, 0.74, 1.0]);
        let u = GlowUniforms { streak_strength: 0.5, ..uniforms };
        let color = glowed_color([1.0, 1.0, 1.0], [0.2, 0.1, 0.0], [1.0, 1.0, 1.0], u);
        close(color[0], 1.2 + 0.31);
        close(color[1], 1.1 + 0.37);
        close(color[2], 1.0 + 0.5);
    }

    #[test]
    fn atmosphere_defaults_and_size_are_exact() {
        let uniforms = AtmosphereUniforms::default();
        close(uniforms.mist_amount, 0.22);
        close(uniforms.mist_height, 0.55);
        close(uniforms.ink_strength, 0.82);
        assert_eq!(uniforms.glow_a[3], 2.4);
        let (texel, aspect) = atmosphere_size(1920, 1080);
        close(texel[0], 1.0 / 1920.0);
        close(texel[1], 1.0 / 1080.0);
        close(aspect, 1920.0 / 1080.0);
    }

    #[test]
    fn fbm_is_deterministic_and_bounded_by_octave_sum() {
        let value = post_fbm([1.25, -2.5]);
        assert_eq!(value, post_fbm([1.25, -2.5]));
        assert!((0.0..=0.9375).contains(&value));
        assert!(super::super::math::fract_gl(-0.25) >= 0.0, "GLSL fract semantics are positive");
    }

    #[test]
    fn ink_laplacian_weights_diagonals_half_and_suppresses_sky() {
        let laplace = ink_laplace(0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0);
        close(laplace, 6.0);
        close(ink_line(0.2, 0.04, false), 1.0);
        close(ink_line(0.1, 0.04, false), super::smoothstep(0.04, 0.104, 0.1));
        assert_eq!(ink_line(10.0, 0.04, true), 0.0);
    }

    #[test]
    fn cloud_amount_lowers_threshold_and_scales_cover() {
        let uv = [0.5, 0.8];
        let (few, _) = cloud_cover(uv, 1.7, 10.0, 0.0);
        let (many, _) = cloud_cover(uv, 1.7, 10.0, 1.0);
        assert!(many >= few, "more cloud amount cannot reduce coverage at a fixed point");
    }

    #[test]
    fn mist_decays_with_height_and_glow_is_centered() {
        let low = mist_density([0.0, 0.0], 0.0, 3.0, [0.05, 0.02], 0.5, 0.55);
        let high = mist_density([0.0, 0.0], 2.0, 3.0, [0.05, 0.02], 0.5, 0.55);
        assert!(low > high, "mist falls exponentially with height");
        let lit = mist_light(
            [0.0, 0.0],
            0.0,
            [0.1, 0.1, 0.1],
            [0.0, 0.0, 0.0, 2.0],
            [1.0, 0.5, 0.0],
            [20.0, 0.0, 20.0, 1.0],
            [0.0, 0.0, 1.0],
        );
        assert!(lit[0] > 1.0, "near glow strongly warms mist");
        assert_eq!(lit[2], 0.1, "distant glow contributes almost nothing");
    }

    #[test]
    fn haze_mix_uses_range_smoothstep() {
        close(haze_mix(50.0, 0.5, [50.0, 70.0]), 0.15);
        close(haze_mix(70.0, 0.5, [50.0, 70.0]), 0.5);
    }

    #[test]
    fn streak_sizes_weights_spreads_and_gate_are_exact() {
        assert_eq!(streak_target_size(1920, 1080), (480, 270));
        assert_eq!(streak_target_size(2, 2), (1, 1));
        close(streak_weight_total(), 1.04);
        assert_eq!(STREAK_SPREADS, [1.0, 4.0, 14.0]);
        assert_eq!(streak_step(4.0, 480), [4.0 / 480.0, 0.0]);
        assert_eq!(streak_bright_gate([0.1, 0.1, 0.1], 1.1), [0.0, 0.0, 0.0]);
        assert_eq!(streak_bright_gate([2.0, 2.0, 2.0], 1.1), [2.0, 2.0, 2.0]);
    }
}
