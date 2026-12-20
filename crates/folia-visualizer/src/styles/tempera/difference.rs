// Original tempera/temperaDifferenceFilter.ts — CPU side: the uniform packing for the
// difference filter WGSL (shaders/tempera/difference.wgsl). Single-pass threshold inversion
// for the lyric layer: it samples the already-rendered artwork underneath and paints each
// text pixel in whichever of ink/paper contrasts more.
use folia_core::Rgb;

pub const DIFFERENCE_SHADER: &str = include_str!("../../../shaders/tempera/difference.wgsl");

const REC709: [f32; 3] = [0.2126, 0.7152, 0.0722];

fn luminance(rgb: [f32; 3]) -> f32 {
    rgb[0] * REC709[0] + rgb[1] * REC709[1] + rgb[2] * REC709[2]
}

fn normalized(color: Rgb) -> [f32; 3] {
    [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]
}

/// The filter's uniform buffer, laid out to match `Uniforms` in difference.wgsl.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DifferenceUniforms {
    /// xy: output frame size in pixels; zw: 1 / input texture size.
    pub frame: [f32; 4],
    pub ink: [f32; 4],
    pub paper: [f32; 4],
    /// x: ink luminance, y: paper luminance, z: bias (threshold - 0.5), w: tint amount.
    pub decision: [f32; 4],
    pub tint_a: [f32; 4],
    pub tint_b: [f32; 4],
    pub tint_c: [f32; 4],
    pub tint_d: [f32; 4],
}

/// Packs the filter uniforms exactly as `createTemperaDifferenceFilter` does: fewer than two
/// tint stops mean no ramp at all, short ramps repeat their last stop, and the threshold
/// becomes a bias about neutral 0.5.
pub fn difference_uniforms(
    ink: Rgb,
    paper: Rgb,
    threshold: f64,
    tint: Option<&[Rgb]>,
    output_size: (f32, f32),
    input_size: (f32, f32),
) -> DifferenceUniforms {
    let ink_n = normalized(ink);
    let paper_n = normalized(paper);
    let ramp = tint.filter(|stops| stops.len() >= 2);
    let stop = |index: usize| {
        let rgb = ramp.map_or(ink_n, |stops| normalized(stops[index.min(stops.len() - 1)]));
        [rgb[0], rgb[1], rgb[2], 0.0]
    };
    DifferenceUniforms {
        frame: [output_size.0, output_size.1, 1.0 / input_size.0.max(1.0), 1.0 / input_size.1.max(1.0)],
        ink: [ink_n[0], ink_n[1], ink_n[2], 0.0],
        paper: [paper_n[0], paper_n[1], paper_n[2], 0.0],
        decision: [
            luminance(ink_n),
            luminance(paper_n),
            (threshold as f32) - 0.5,
            if ramp.is_some() { 1.0 } else { 0.0 },
        ],
        tint_a: stop(0),
        tint_b: stop(1),
        tint_c: stop(2),
        tint_d: stop(3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgb = Rgb { r: 255, g: 255, b: 255 };
    const BLACK: Rgb = Rgb { r: 0, g: 0, b: 0 };

    #[test]
    fn neutral_threshold_has_zero_bias() {
        let uniforms = difference_uniforms(WHITE, BLACK, 0.5, None, (800.0, 600.0), (800.0, 600.0));
        assert_eq!(uniforms.decision[2], 0.0);
        assert!((uniforms.decision[0] - 1.0).abs() < 1e-5, "white ink luminance 1");
        assert_eq!(uniforms.decision[3], 0.0, "no tint without a ramp");
    }

    #[test]
    fn short_ramps_repeat_their_last_stop() {
        let red = Rgb { r: 255, g: 0, b: 0 };
        let uniforms = difference_uniforms(WHITE, BLACK, 0.5, Some(&[red, BLACK]), (800.0, 600.0), (800.0, 600.0));
        assert_eq!(uniforms.decision[3], 1.0, "ramp active");
        assert_eq!(uniforms.tint_a[0], 1.0, "first stop red");
        assert_eq!(uniforms.tint_d[0], 0.0, "last stop repeats black");
    }

    #[test]
    fn one_stop_is_no_ramp() {
        let red = Rgb { r: 255, g: 0, b: 0 };
        let uniforms = difference_uniforms(WHITE, BLACK, 0.5, Some(&[red]), (800.0, 600.0), (800.0, 600.0));
        assert_eq!(uniforms.decision[3], 0.0);
    }

    #[test]
    fn shader_parses_as_wgsl() {
        // Keep the shader honest without a GPU: the naga front-end ships inside wgpu.
        wgpu::naga::front::wgsl::parse_str(DIFFERENCE_SHADER).expect("difference.wgsl parses");
    }
}
