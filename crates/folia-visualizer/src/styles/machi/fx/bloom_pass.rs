// Port of machi/engine/fx/bloomPass.ts — the deterministic sizing and sampling math of the
// customized UnrealBloom chain. The original bright-passes `scene.lit`, blurs five mip levels,
// composites into the first horizontal low-resolution target, and deliberately does not add the
// result back fullscreen: `texture` is later sampled by streak/lens through GLOW_GLSL. GPU pass
// construction is deferred; kernels, paired tap packing, mip sizes and threshold curves are pure.

use super::math::{Color, Vec2, smoothstep};

/// Machi's kernel radii when the chain starts at UnrealBloom's half resolution.
pub const KERNEL_SIZES: [usize; 5] = [6, 10, 14, 18, 22];
pub const BLOOM_MIPS: usize = 5;
pub const BLUR_X: Vec2 = [1.0, 0.0];
pub const BLUR_Y: Vec2 = [0.0, 1.0];
/// Inherited UnrealBloom composite constants (all tints are white).
pub const BLOOM_FACTORS: [f64; 5] = [1.0, 0.8, 0.6, 0.4, 0.2];
pub const BLOOM_TINT: Color = [1.0, 1.0, 1.0];
pub const HIGH_PASS_SMOOTH_WIDTH: f64 = 0.01;

/// Gaussian weights exactly as Machi's custom shader computes them: sigma is radius/3,
/// unlike stock three.js UnrealBloom's wider radius-as-sigma table.
pub fn gaussian_weights(kernel_radius: usize) -> Vec<f64> {
    let sigma = kernel_radius as f64 / 3.0;
    (0..kernel_radius).map(|i| 0.39894 * (-0.5 * (i as f64) * (i as f64) / (sigma * sigma)).exp() / sigma).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlurTaps {
    pub center: f64,
    pub offsets: Vec<f64>,
    pub weights: Vec<f64>,
}

/// Symmetric blur taps. In paired mode neighboring taps i,i+1 are fused into one bilinear sample:
/// offset `i + w(i+1)/(w(i)+w(i+1))`, weight `w(i)+w(i+1)`. This halves texture reads without
/// changing the ideal Gaussian sum. Unpaired mode is used when reading a twice-as-large input
/// whose texels do not line up.
pub fn blur_taps(kernel_radius: usize, paired: bool) -> BlurTaps {
    let weights = gaussian_weights(kernel_radius);
    let mut offsets = Vec::new();
    let mut out_weights = Vec::new();
    let mut i = 1;
    while i < kernel_radius {
        let a = weights[i];
        let b = if paired && i + 1 < kernel_radius { weights[i + 1] } else { 0.0 };
        offsets.push(i as f64 + if a + b > 0.0 { b / (a + b) } else { 0.0 });
        out_weights.push(a + b);
        i += if paired { 2 } else { 1 };
    }
    BlurTaps { center: weights[0], offsets, weights: out_weights }
}

/// Scale the half-resolution kernel table for a chain beginning at 1/`scale` resolution,
/// clamped to radius at least 2 as in the constructor.
pub fn bloom_kernel_sizes(scale: f64) -> [usize; BLOOM_MIPS] {
    let mut out = [2; BLOOM_MIPS];
    for (index, size) in KERNEL_SIZES.iter().enumerate() {
        out[index] = ((*size as f64 * 2.0 / scale).round() as usize).max(2);
    }
    out
}

/// Target dimensions at every mip, starting at rounded 1/scale then halving with round/max(1).
pub fn bloom_mip_sizes(width: u32, height: u32, scale: f64) -> [(u32, u32); BLOOM_MIPS] {
    let mut x = (width as f64 / scale).round().max(1.0) as u32;
    let mut y = (height as f64 / scale).round().max(1.0) as u32;
    let mut out = [(1, 1); BLOOM_MIPS];
    for slot in &mut out {
        *slot = (x, y);
        x = (x as f64 / 2.0).round().max(1.0) as u32;
        y = (y as f64 / 2.0).round().max(1.0) as u32;
    }
    out
}

/// High-pass spread in full-resolution uv. At scale 4 it is one quarter of a low-res pixel,
/// placing four samples at the centres of four 2×2 full-resolution blocks.
pub fn high_pass_spread(width: u32, height: u32, scale: f64) -> Vec2 {
    [scale / 4.0 / width.max(1) as f64, scale / 4.0 / height.max(1) as f64]
}

pub fn luminance(c: Color) -> f64 {
    c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
}

/// Per-sample luminosity high pass: color times smoothstep(threshold, threshold+smoothWidth).
pub fn brightness_high_pass(c: Color, threshold: f64, smooth_width: f64) -> Color {
    let gain = smoothstep(threshold, threshold + smooth_width, luminance(c));
    [c[0] * gain, c[1] * gain, c[2] * gain]
}

/// The four-spread high-pass used when scale > 2: each sample is independently thresholded,
/// then averaged. This differs subtly from averaging first and keeps tiny lamps stable.
pub fn spread_high_pass(samples: [Color; 4], threshold: f64, smooth_width: f64) -> Color {
    let mut out = [0.0; 3];
    for sample in samples {
        let bright = brightness_high_pass(sample, threshold, smooth_width);
        out[0] += bright[0] * 0.25;
        out[1] += bright[1] * 0.25;
        out[2] += bright[2] * 0.25;
    }
    out
}

/// Blur shader documentation: center weight plus symmetric offsets in `direction*invSize`;
/// horizontal pass writes horizontal target, vertical pass reads it into vertical target, then
/// the next mip uses that vertical output as input. Composite uses `BLOOM_FACTORS`, white tints,
/// strength and radius from UnrealBloom's own composite shader. The composite output is already
/// strength-multiplied and remains in horizontal target 0 (`texture`).

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn gaussian_weights_follow_radius_third_sigma() {
        let w = gaussian_weights(6);
        assert_eq!(w.len(), 6);
        close(w[0], 0.39894 / 2.0);
        close(w[1], 0.39894 * (-0.5f64 / 4.0).exp() / 2.0);
        assert!(w[0] > w[1] && w[1] > w[2], "weights fall away from center");
    }

    #[test]
    fn unpaired_taps_are_one_per_radius() {
        let taps = blur_taps(6, false);
        assert_eq!(taps.offsets, vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        let w = gaussian_weights(6);
        assert_eq!(taps.weights, w[1..]);
    }

    #[test]
    fn paired_taps_fuse_neighbors_by_weight() {
        let taps = blur_taps(6, true);
        let w = gaussian_weights(6);
        assert_eq!(taps.offsets.len(), 3);
        close(taps.offsets[0], 1.0 + w[2] / (w[1] + w[2]));
        close(taps.weights[0], w[1] + w[2]);
        close(taps.offsets[1], 3.0 + w[4] / (w[3] + w[4]));
        close(taps.weights[1], w[3] + w[4]);
        close(taps.offsets[2], 5.0);
        close(taps.weights[2], w[5]);
    }

    #[test]
    fn scale_four_kernel_table_matches_the_original() {
        assert_eq!(bloom_kernel_sizes(4.0), [3, 5, 7, 9, 11]);
        assert_eq!(bloom_kernel_sizes(2.0), KERNEL_SIZES);
    }

    #[test]
    fn mip_sizes_round_and_never_hit_zero() {
        assert_eq!(bloom_mip_sizes(1920, 1080, 4.0), [(480, 270), (240, 135), (120, 68), (60, 34), (30, 17)]);
        assert_eq!(bloom_mip_sizes(2, 2, 4.0), [(1, 1); 5]);
    }

    #[test]
    fn high_pass_spread_and_thresholding_are_exact() {
        assert_eq!(high_pass_spread(1920, 1080, 4.0), [1.0 / 1920.0, 1.0 / 1080.0]);
        let dark = brightness_high_pass([0.1, 0.1, 0.1], 0.86, 0.01);
        assert_eq!(dark, [0.0, 0.0, 0.0]);
        let bright = brightness_high_pass([4.0, 4.0, 4.0], 0.86, 0.01);
        assert_eq!(bright, [4.0, 4.0, 4.0]);
    }

    #[test]
    fn spread_thresholds_before_averaging() {
        let mixed = spread_high_pass([[2.0, 2.0, 2.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]], 0.86, 0.01);
        assert_eq!(
            mixed,
            [0.5, 0.5, 0.5],
            "one bright sample survives as a quarter, not averaged below threshold first"
        );
    }

    #[test]
    fn blur_directions_and_composite_table_are_fixed() {
        assert_eq!(BLUR_X, [1.0, 0.0]);
        assert_eq!(BLUR_Y, [0.0, 1.0]);
        assert_eq!(BLOOM_FACTORS, [1.0, 0.8, 0.6, 0.4, 0.2]);
        assert_eq!(BLOOM_TINT, [1.0, 1.0, 1.0]);
    }
}
