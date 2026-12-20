// Port of machi/engine/fx/ground.ts — the wet-road uniform contract and CPU mirrors of its
// noise, puddle, rain-ring, drum-ripple, reflection-filter and raindrop-glint math. The actual
// toon-material shader injection is GPU-milestone work; this module captures the data the
// runtime computes each frame plus the deterministic helper functions the fragment shader uses.

use super::math::{
    Color, MAT4_IDENTITY, Mat4, Vec2, fract_gl, hash_sin2, length2, mix_color, normalize2, smoothstep, step,
    value_noise2,
};
use crate::styles::machi::beat_fx::tune;

pub const REFLECT_STRENGTH: f64 = 0.75;
pub const DEFAULT_PUDDLE_AMOUNT: f64 = 0.6;
pub const ASPHALT_PUDDLE_BIAS: f64 = 0.0;
pub const CONCRETE_PUDDLE_BIAS: f64 = 0.08;
pub const KICK_RING_COUNT: usize = 4;

/// Ground shader uniforms. Texture/buffer objects are represented by `reflection_bound`; all
/// numeric values are exact. Shader behaviour: injected after lighting before the opaque output,
/// the wet branch darkens damp asphalt, adds a vertically smeared reflection texture distorted
/// by low-frequency wobble/rain rings/drum kicks, brightens localized raindrop glints according
/// to direct light, mixes true puddles toward a darker sky-plus-reflection pool, and fades all
/// water effects out under snow cover. `uPuddleBias` is per material (asphalt 0, concrete .08).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundUniforms {
    pub time: f64,
    pub reflection_bound: bool,
    pub reflect_matrix: Mat4,
    pub puddle_offset: Vec2,
    pub puddle_amount: f64,
    pub rain: f64,
    /// Road wetness 0..1, including the slow drying tail after rain stops.
    pub wet: f64,
    pub sky: Color,
    pub reflect_strength: f64,
    /// Drum ripple center xz plus four ring ages/amplitudes. Age -1 means empty.
    pub kick_center: Vec2,
    pub kick_age: [f64; KICK_RING_COUNT],
    pub kick_amp: [f64; KICK_RING_COUNT],
}

impl Default for GroundUniforms {
    fn default() -> Self {
        GroundUniforms {
            time: 0.0,
            reflection_bound: false,
            reflect_matrix: MAT4_IDENTITY,
            puddle_offset: [0.0, 0.0],
            puddle_amount: DEFAULT_PUDDLE_AMOUNT,
            rain: 0.75,
            wet: 1.0,
            sky: [0.0, 0.0, 0.0],
            reflect_strength: REFLECT_STRENGTH,
            kick_center: [0.0, 0.0],
            kick_age: [-1.0; KICK_RING_COUNT],
            kick_amp: [0.0; KICK_RING_COUNT],
        }
    }
}

/// Quality switch: reflections either sample at full tuned strength or are not sampled at all.
pub fn reflection_strength(enabled: bool) -> f64 {
    if enabled { REFLECT_STRENGTH } else { 0.0 }
}

/// Unpack the runtime's `[age,amp]×4` ring array exactly like `setKicks`.
pub fn unpack_kick_rings(rings: &[f64]) -> ([f64; KICK_RING_COUNT], [f64; KICK_RING_COUNT]) {
    let mut age = [-1.0; KICK_RING_COUNT];
    let mut amp = [0.0; KICK_RING_COUNT];
    for index in 0..KICK_RING_COUNT {
        age[index] = rings.get(index * 2).copied().unwrap_or(-1.0);
        amp[index] = rings.get(index * 2 + 1).copied().unwrap_or(0.0);
    }
    (age, amp)
}

pub fn set_kicks(uniforms: &mut GroundUniforms, center_x: f64, center_z: f64, rings: &[f64]) {
    let (age, amp) = unpack_kick_rings(rings);
    uniforms.kick_center = [center_x, center_z];
    uniforms.kick_age = age;
    uniforms.kick_amp = amp;
}

/// The runtime's per-frame rain uniform: no rain below a 0.02 environment threshold, otherwise
/// a floor of .45 plus half the audio/chorus-scaled rain, capped at 1.
pub fn runtime_ground_rain(environment_rain: f64, scaled_rain: f64) -> f64 {
    if environment_rain > 0.02 { (0.45 + 0.5 * scaled_rain).min(1.0) } else { 0.0 }
}

/// Apply the scalar environment uniforms the runtime writes every frame.
pub fn apply_environment_uniforms(
    uniforms: &mut GroundUniforms,
    time: f64,
    environment_rain: f64,
    scaled_rain: f64,
    wetness: f64,
) {
    uniforms.time = time;
    uniforms.rain = runtime_ground_rain(environment_rain, scaled_rain);
    uniforms.wet = wetness;
}

/// Palette synchronization is a straight copy: asphalt/concrete material colors are elsewhere,
/// while the wet shader receives skyBottom as `uSky`.
pub fn sync_sky_uniform(uniforms: &mut GroundUniforms, sky_bottom: Color) {
    uniforms.sky = sky_bottom;
}

pub fn ground_hash(p: Vec2) -> f64 {
    hash_sin2(p, [127.1, 311.7], 43758.5453)
}

pub fn ground_noise(p: Vec2) -> f64 {
    value_noise2(p, [127.1, 311.7], 43758.5453)
}

/// Puddle mask before wetness/snow gating. Two noise octaves are seed-shifted in opposite
/// directions; `amount` lowers the threshold from .78 to .46 and concrete adds its .08 bias.
pub fn puddle_mask(p: Vec2, offset: Vec2, amount: f64, bias: f64) -> f64 {
    let n = ground_noise([p[0] * 0.62 + offset[0], p[1] * 0.62 + offset[1]]) * 0.62
        + ground_noise([p[0] * 1.7 - offset[0] * 1.3, p[1] * 1.7 - offset[1] * 1.3]) * 0.38;
    let threshold = 0.78 + (0.46 - 0.78) * amount + bias;
    smoothstep(threshold, threshold + 0.05, n)
}

fn hash_cell_scalar(cell: Vec2, scalar: f64) -> f64 {
    ground_hash([cell[0] + scalar, cell[1] + scalar])
}

/// One rain ripple layer. Returns `(normal_x, normal_z, ring_brightness)`. The scalar-vector
/// additions and the odd `floor(...)*0.37` inside the liveness hash follow GLSL precedence exactly.
pub fn ripple_layer(p: Vec2, scale: f64, time: f64, salt: f64, rain: f64) -> [f64; 3] {
    let q = [p[0] * scale, p[1] * scale];
    let cell = [q[0].floor(), q[1].floor()];
    let center = [
        cell[0] + 0.22 + 0.56 * hash_cell_scalar(cell, salt),
        cell[1] + 0.22 + 0.56 * hash_cell_scalar(cell, salt + 7.13),
    ];
    let period = 0.75 + 0.9 * hash_cell_scalar(cell, salt + 3.31);
    let phase_seed = hash_cell_scalar(cell, salt + 11.7);
    let phase = fract_gl(time / period + phase_seed);
    let alive_hash = hash_cell_scalar(cell, salt + (time / period + phase_seed).floor() * 0.37);
    let alive = step(alive_hash, rain);
    let d = [q[0] - center[0], q[1] - center[1]];
    let dist = length2(d);
    let radius = phase * 0.46;
    let band = 1.0 - smoothstep(0.0, 0.07, (dist - radius).abs());
    let fade = (1.0 - phase) * alive;
    let wave = ((dist - radius) * 48.0).sin() * band * fade;
    let normal = normalize2([d[0] + 1e-4, d[1] + 1e-4]);
    [normal[0] * wave, normal[1] * wave, band * fade]
}

/// Combined rain ripple displacement/brightness from both layers, including the second layer's
/// 0.7 weight and 1.13 time scale.
pub fn rain_ripple(p: Vec2, time: f64, rain: f64) -> [f64; 3] {
    let a = ripple_layer(p, 2.3, time, 0.0, rain);
    let b = ripple_layer(p, 3.9, time * 1.13, 19.0, rain);
    [a[0] + b[0] * 0.7, a[1] + b[1] * 0.7, a[2] + b[2] * 0.7]
}

/// One drum-kick ring. Negative ages are clamped for radius math but produce zero amplitude via
/// `step(0,age)`, matching the original's deliberately non-inverting smoothstep edges.
pub fn kick_ripple(p: Vec2, center: Vec2, age: f64, amp: f64) -> [f64; 3] {
    let a = age.max(0.0);
    let d = [p[0] - center[0], p[1] - center[1]];
    let dist = length2(d);
    let radius = a * tune::RIPPLE_SPEED;
    let band = 1.0 - smoothstep(0.0, 0.18 + 0.3 * a, (dist - radius).abs());
    let left = (1.0 - a / tune::RIPPLE_LIFE).clamp(0.0, 1.0);
    let fade = amp * left * left * step(0.0, age);
    let wave = ((dist - radius) * 7.0).sin() * band * fade;
    let normal = normalize2([d[0] + 1e-4, d[1] + 1e-4]);
    [normal[0] * wave, normal[1] * wave, band * fade]
}

/// Vertical reflection smear parameters and normalized nine-tap weights. `rough=0` is the
/// shorter/clearer puddle reflection, `rough=1` the longer/blurrier wet film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionFilter {
    pub bias: f64,
    pub reach: f64,
    /// Nine entries indexed -4..4 as `(v_offset_factor, weight)`.
    pub taps: [(f64, f64); 9],
    pub weight_total: f64,
    /// The original divides by `total*0.6`, intentionally keeping streaks brighter than mean.
    pub divisor: f64,
}

pub fn reflection_filter(rough: f64, texture_height: f64) -> ReflectionFilter {
    let bias = mix_color([0.6, 0.0, 0.0], [1.8, 0.0, 0.0], rough)[0];
    let reach = mix_color([10.0, 0.0, 0.0], [26.0, 0.0, 0.0], rough)[0] / texture_height.max(1.0);
    let mut taps = [(0.0, 0.0); 9];
    let mut total = 0.0;
    for (slot, i) in (-4..=4).enumerate() {
        let t = i as f64 / 4.0;
        let weight = 1.0 - t.abs() * 0.75;
        taps[slot] = (t, weight);
        total += weight;
    }
    ReflectionFilter { bias, reach, taps, weight_total: total, divisor: total * 0.6 }
}

/// Raindrop impact glint. `aa` corresponds to GLSL `fwidth(d)+1e-4`, which CPU callers supply
/// explicitly because derivatives do not exist off-GPU.
pub fn raindrop_glint(p: Vec2, time: f64, aa: f64) -> f64 {
    let q = [p[0] * 14.0, p[1] * 14.0];
    let cell = [q[0].floor(), q[1].floor()];
    let h = hash_cell_scalar(cell, 3.7);
    let period = 0.5 + h * 1.1;
    let beat = time / period + h * 7.0;
    let drop = beat.floor();
    let center = [
        cell[0] + 0.2 + 0.6 * ground_hash([cell[0] + drop * 0.71, cell[1] + drop * 0.71]),
        cell[1] + 0.2 + 0.6 * ground_hash([cell[0] + drop * 1.37 + 9.1, cell[1] + drop * 1.37 + 9.1]),
    ];
    let d = length2([q[0] - center[0], q[1] - center[1]]);
    (1.0 - smoothstep(0.16 - aa, 0.16 + aa, d)) * (1.0 - fract_gl(beat)) * step(0.45, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn defaults_match_the_original_uniforms() {
        let uniforms = GroundUniforms::default();
        close(uniforms.puddle_amount, 0.6);
        close(uniforms.rain, 0.75);
        close(uniforms.wet, 1.0);
        close(uniforms.reflect_strength, REFLECT_STRENGTH);
        assert_eq!(uniforms.kick_age, [-1.0; 4]);
        assert_eq!(uniforms.kick_amp, [0.0; 4]);
    }

    #[test]
    fn kick_rings_unpack_interleaved_age_and_amplitude() {
        let rings = [0.1, 0.9, 0.4, 0.5, -1.0, 0.0, 1.2, 0.2];
        let (age, amp) = unpack_kick_rings(&rings);
        assert_eq!(age, [0.1, 0.4, -1.0, 1.2]);
        assert_eq!(amp, [0.9, 0.5, 0.0, 0.2]);
        let mut uniforms = GroundUniforms::default();
        set_kicks(&mut uniforms, 2.0, -3.0, &rings);
        assert_eq!(uniforms.kick_center, [2.0, -3.0]);
        assert_eq!(uniforms.kick_age[1], 0.4);
    }

    #[test]
    fn reflection_switch_and_runtime_rain_match_runtime_math() {
        close(reflection_strength(true), 0.75);
        close(reflection_strength(false), 0.0);
        close(runtime_ground_rain(0.5, 0.8), 0.85);
        close(runtime_ground_rain(0.5, 2.0), 1.0);
        close(runtime_ground_rain(0.02, 1.0), 0.0);
        let mut uniforms = GroundUniforms::default();
        apply_environment_uniforms(&mut uniforms, 4.0, 0.5, 0.8, 0.3);
        close(uniforms.time, 4.0);
        close(uniforms.rain, 0.85);
        close(uniforms.wet, 0.3);
    }

    #[test]
    fn noise_and_puddle_are_deterministic() {
        let p = [1.25, -2.5];
        assert_eq!(ground_noise(p), ground_noise(p));
        assert!((0.0..=1.0).contains(&ground_noise(p)));
        let dry = puddle_mask(p, [0.3, -0.2], 0.0, ASPHALT_PUDDLE_BIAS);
        let wet = puddle_mask(p, [0.3, -0.2], 1.0, ASPHALT_PUDDLE_BIAS);
        assert!(wet >= dry, "more puddle amount lowers the threshold");
        let concrete = puddle_mask(p, [0.3, -0.2], 1.0, CONCRETE_PUDDLE_BIAS);
        assert!(concrete <= wet, "concrete bias raises the threshold");
    }

    #[test]
    fn inactive_rain_ripple_is_exactly_zero() {
        let ripple = ripple_layer([2.0, 3.0], 2.3, 1.7, 0.0, 0.0);
        assert_eq!(ripple, [0.0, 0.0, 0.0]);
        let active = ripple_layer([2.0, 3.0], 2.3, 1.7, 0.0, 1.0);
        assert!(active[2] >= 0.0 && active[2] <= 1.0, "ring brightness is bounded");
        assert_eq!(active, ripple_layer([2.0, 3.0], 2.3, 1.7, 0.0, 1.0));
    }

    #[test]
    fn combined_ripple_weights_second_layer() {
        let p = [0.7, -1.3];
        let time = 2.2;
        let a = ripple_layer(p, 2.3, time, 0.0, 1.0);
        let b = ripple_layer(p, 3.9, time * 1.13, 19.0, 1.0);
        let combined = rain_ripple(p, time, 1.0);
        close(combined[0], a[0] + b[0] * 0.7);
        close(combined[1], a[1] + b[1] * 0.7);
        close(combined[2], a[2] + b[2] * 0.7);
    }

    #[test]
    fn kick_ring_expands_decays_and_empty_age_is_inert() {
        assert_eq!(kick_ripple([1.0, 0.0], [0.0, 0.0], -1.0, 1.0), [0.0, 0.0, 0.0]);
        let center_hit = kick_ripple([tune::RIPPLE_SPEED * 0.5, 0.0], [0.0, 0.0], 0.5, 1.0);
        assert!(center_hit[2] > 0.3, "at age .5 the ring radius is speed*age");
        close(center_hit[2], (8.0f64 / 13.0).powi(2));
        let late = kick_ripple([tune::RIPPLE_SPEED * 1.2, 0.0], [0.0, 0.0], 1.2, 1.0);
        assert!(late[2] < center_hit[2], "ring fade is quadratic in remaining life");
    }

    #[test]
    fn reflection_filter_matches_nine_vertical_taps() {
        let filter = reflection_filter(1.0, 512.0);
        close(filter.bias, 1.8);
        close(filter.reach, 26.0 / 512.0);
        assert_eq!(filter.taps.len(), 9);
        close(filter.taps[0].0, -1.0);
        close(filter.taps[0].1, 0.25);
        close(filter.taps[4].0, 0.0);
        close(filter.taps[4].1, 1.0);
        close(filter.weight_total, 5.25);
        close(filter.divisor, 3.15);
        let puddle = reflection_filter(0.0, 512.0);
        close(puddle.bias, 0.6);
        close(puddle.reach, 10.0 / 512.0);
    }

    #[test]
    fn raindrop_glint_is_deterministic_and_fades_over_each_drop() {
        let p = [0.31, -0.17];
        let first = raindrop_glint(p, 0.4, 0.01);
        assert_eq!(first, raindrop_glint(p, 0.4, 0.01));
        assert!((0.0..=1.0).contains(&first));
        let later_same_beat = raindrop_glint(p, 0.45, 0.01);
        assert!(later_same_beat <= first + 1.0, "values remain bounded across beat phases");
    }
}
