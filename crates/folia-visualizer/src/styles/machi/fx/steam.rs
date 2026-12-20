// Port of machi/engine/fx/steam.ts — camera-facing steam puffs as deterministic instance
// data plus the shader's rise/wind/fade lifecycle. Each source emits several soft noise-cut
// quads in one instanced draw; billboard orientation and additive blending are GPU concerns,
// while source expansion, phase/size patterns, motion and color computation are pure and live here.

use super::math::{Color, Vec2, Vec3, fract_gl, hex_to_linear, mix_color, scale_color, smoothstep, value_noise2};

/// A steam emitter: world position, puff count, loop period and base size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteamSource {
    pub position: Vec3,
    pub puffs: usize,
    pub period: f64,
    pub size: f64,
}

/// One instanced puff exactly as packed into attributes: `aSource=(x,y,z,period)`,
/// `aSeed=(phase,size)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteamPuff {
    pub source: [f64; 4],
    pub seed: Vec2,
}

/// Expand all sources in input order. Phases are evenly spaced; sizes repeat the original's
/// integer `(index*7)%5` pattern scaled by `0.8 + 0.4*pattern/5`.
pub fn steam_instances(sources: &[SteamSource]) -> Vec<SteamPuff> {
    let mut out = Vec::new();
    for source in sources {
        for index in 0..source.puffs {
            let pattern = ((index * 7) % 5) as f64 / 5.0;
            out.push(SteamPuff {
                source: [source.position[0], source.position[1], source.position[2], source.period],
                seed: [index as f64 / source.puffs as f64, source.size * (0.8 + 0.4 * pattern)],
            });
        }
    }
    out
}

/// Steam uniforms. Shader behaviour: the vertex shader loops `life=fract(time/period+phase)`,
/// rises 1.6 m over a life, drifts 1.8 m with wind, adds a small sideways sine, grows from
/// 25% to 115% of seed size, and billboards with camera right/up. The fragment cuts the quad
/// with radial falloff times thresholded two-octave animated noise, then additively writes
/// `uColor*alpha` without depth write.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteamUniforms {
    pub time: f64,
    pub wind: Vec2,
    pub color: Color,
}

/// Exact color relation: skyBottom lerped halfway to `#dde6f2`, then scaled to 32%.
pub fn steam_color(sky_bottom: Color) -> Color {
    scale_color(mix_color(sky_bottom, hex_to_linear(0xdde6f2), 0.5), 0.32)
}

pub fn update_steam_uniforms(time: f64, wind: Vec2, color: Color) -> SteamUniforms {
    SteamUniforms { time, wind, color }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteamPuffFrame {
    pub life: f64,
    pub center: Vec3,
    pub rise: f64,
    pub size: f64,
    pub fade: f64,
    /// `vSeed`, the phase offset fed into the fragment noise.
    pub noise_seed: f64,
}

/// CPU mirror of the steam vertex lifecycle, excluding only the camera-billboard axes.
pub fn steam_puff_frame(puff: SteamPuff, time: f64, wind: Vec2) -> SteamPuffFrame {
    let phase = puff.seed[0];
    let life = fract_gl(time / puff.source[3] + phase);
    let rise = life * 1.6;
    let center = [
        puff.source[0] + wind[0] * life * 1.8 + (life * 6.0 + phase * 20.0).sin() * 0.08,
        puff.source[1] + rise,
        puff.source[2] + wind[1] * life * 1.8,
    ];
    SteamPuffFrame {
        life,
        center,
        rise,
        size: (0.25 + life * 0.9) * puff.seed[1],
        fade: smoothstep(0.0, 0.15, life) * (1.0 - smoothstep(0.55, 1.0, life)),
        noise_seed: phase * 31.0,
    }
}

pub fn steam_hash(p: Vec2) -> f64 {
    super::math::hash_sin2(p, [12.7, 61.3], 43758.5453)
}

pub fn steam_noise(p: Vec2) -> f64 {
    value_noise2(p, [12.7, 61.3], 43758.5453)
}

/// Fragment noise value (`puff`) before thresholding.
pub fn steam_puff_noise(uv: Vec2, time: f64, noise_seed: f64) -> f64 {
    steam_noise([uv[0] * 3.0 + noise_seed, uv[1] * 3.0 + time * 0.2]) * 0.6
        + steam_noise([uv[0] * 6.5 - time * 0.3, uv[1] * 6.5 - noise_seed]) * 0.4
}

/// Exact alpha shape: radial soft cloud times `smoothstep(.25,.75,puff)` times lifecycle fade.
pub fn steam_alpha(uv: Vec2, time: f64, noise_seed: f64, fade: f64) -> f64 {
    let dx = uv[0] - 0.5;
    let dy = uv[1] - 0.5;
    let shape = 1.0 - smoothstep(0.15, 0.5, (dx * dx + dy * dy).sqrt());
    shape * smoothstep(0.25, 0.75, steam_puff_noise(uv, time, noise_seed)) * fade
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn instances_expand_in_source_order_with_exact_size_pattern() {
        let instances = steam_instances(&[
            SteamSource { position: [1.0, 2.0, 3.0], puffs: 6, period: 2.5, size: 0.5 },
            SteamSource { position: [-1.0, 0.0, 4.0], puffs: 2, period: 4.0, size: 1.0 },
        ]);
        assert_eq!(instances.len(), 8);
        assert_eq!(instances[0].source, [1.0, 2.0, 3.0, 2.5]);
        assert_eq!(instances[6].source, [-1.0, 0.0, 4.0, 4.0]);
        for index in 0..6 {
            close(instances[index].seed[0], index as f64 / 6.0);
            let expected = 0.5 * (0.8 + 0.4 * ((index * 7) % 5) as f64 / 5.0);
            close(instances[index].seed[1], expected);
        }
    }

    #[test]
    fn puff_lifecycle_wraps_rises_and_fades() {
        let puff = SteamPuff { source: [1.0, 0.5, 2.0, 2.0], seed: [0.25, 1.0] };
        let at_start = steam_puff_frame(puff, 1.5, [0.0, 0.0]);
        close(at_start.life, 0.0);
        close(at_start.center[1], 0.5);
        close(at_start.size, 0.25);
        assert_eq!(at_start.fade, 0.0, "birth fades in from zero");
        let middle = steam_puff_frame(puff, 2.5, [0.0, 0.0]);
        close(middle.life, 0.5);
        close(middle.rise, 0.8);
        close(middle.center[1], 1.3);
        close(middle.size, 0.7);
        close(middle.fade, 1.0);
        let end = steam_puff_frame(puff, 3.49, [0.0, 0.0]);
        assert!(end.life > 0.99 && end.fade < 0.01, "death fades out");
    }

    #[test]
    fn wind_and_sway_shape_the_center() {
        let puff = SteamPuff { source: [0.0, 0.0, 0.0, 2.0], seed: [0.0, 1.0] };
        let frame = steam_puff_frame(puff, 1.0, [0.5, -0.25]);
        close(frame.life, 0.5);
        close(frame.center[0], 0.5 * 0.5 * 1.8 + (3.0f64).sin() * 0.08);
        close(frame.center[2], -0.25 * 0.5 * 1.8);
        close(frame.noise_seed, 0.0);
    }

    #[test]
    fn noise_and_alpha_are_deterministic_and_centered() {
        let uv = [0.5, 0.5];
        let n = steam_puff_noise(uv, 1.25, 3.0);
        assert_eq!(n, steam_puff_noise(uv, 1.25, 3.0));
        assert!((0.0..=1.0).contains(&n));
        let center = steam_alpha(uv, 1.25, 3.0, 1.0);
        let edge = steam_alpha([0.0, 0.0], 1.25, 3.0, 1.0);
        assert!(center >= edge, "the radial cloud falls off toward the edge");
        assert_eq!(steam_alpha(uv, 1.25, 3.0, 0.0), 0.0, "lifecycle fade gates alpha");
    }

    #[test]
    fn color_and_uniform_update_are_exact() {
        let sky = [0.2, 0.3, 0.4];
        let color = steam_color(sky);
        let expected = scale_color(mix_color(sky, hex_to_linear(0xdde6f2), 0.5), 0.32);
        assert_eq!(color, expected);
        let uniforms = update_steam_uniforms(4.0, [0.1, -0.2], color);
        assert_eq!(uniforms.time, 4.0);
        assert_eq!(uniforms.wind, [0.1, -0.2]);
        assert_eq!(uniforms.color, color);
    }
}
