// Original sonnet/sonnetLensFilter.ts + sonnetGlitchFilter.ts + sonnetPrintFilters.ts: the
// post-process passes, ported as WGSL in shaders/sonnet/. These are shared verbatim with
// tempera in the original — port consumers should reuse them the same way.
use bytemuck::{Pod, Zeroable};

pub const LENS_WGSL: &str = include_str!("../../../shaders/sonnet/lens.wgsl");
pub const GLITCH_WGSL: &str = include_str!("../../../shaders/sonnet/glitch.wgsl");
pub const PRINT_WGSL: &str = include_str!("../../../shaders/sonnet/print.wgsl");

/// The uniform block all sonnet post passes share: input size + output frame + two effect
/// scalars, padded to the 16-byte alignment WGSL vec4s require.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PostUniforms {
    pub input_size: [f32; 4],
    pub output_frame: [f32; 4],
    pub amount: f32,
    pub second: f32,
    pub pad0: f32,
    pub pad1: f32,
}

impl PostUniforms {
    /// Fill in the frame constants for a target of `width`×`height` pixels; effect scalars
    /// are set by the caller afterwards (`amount` = uAmount/uDistortion, `second` = uDispersion/uSeed).
    pub fn frame(width: u32, height: u32) -> Self {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        PostUniforms {
            input_size: [w, h, 1.0 / w, 1.0 / h],
            output_frame: [0.0, 0.0, w, h],
            amount: 0.0,
            second: 0.0,
            pad0: 0.0,
            pad1: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::PostUniforms;

    #[test]
    fn post_uniforms_size_is_48_bytes() {
        assert_eq!(std::mem::size_of::<PostUniforms>(), 48);
    }

    #[test]
    fn frame_fills_reciprocals() {
        let uniforms = PostUniforms::frame(1280, 720);
        assert!((uniforms.input_size[2] - 1.0 / 1280.0).abs() < 1e-9);
        assert!((uniforms.input_size[3] - 1.0 / 720.0).abs() < 1e-9);
    }
}
