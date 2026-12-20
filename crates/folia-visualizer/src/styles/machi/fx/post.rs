// Port of machi/engine/fx/post.ts — the post-processing chain's pure orchestration logic.
// GPU objects (composer, render targets, FXAA/SMAA passes) are deferred. What is ported exactly:
// pipeline order and pass gating, HDR target sample replacement, quarter-scale bloom constant,
// glow enable/black-texture fallback rules, integer drawing-buffer sizing semantics, fullscreen
// triangle data, and the per-frame atmosphere/depth/lens uniform computation.

use super::lens_pass::{LensConfiguration, MachiLensSettings, configure_lens};
use super::math::{Color, Vec2, Vec4};
use crate::styles::machi::quality::PostAA;

/// Bloom starts at one quarter of full resolution.
pub const BLOOM_SCALE: f64 = 4.0;
pub const GLOW_ENABLE_THRESHOLD: f64 = 0.005;
pub const INK_THRESHOLD_FLOOR: f64 = 0.004;
pub const INK_WORLD_SCALE: f64 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostPassKind {
    Atmosphere,
    Bloom,
    Streaks,
    Lens,
    Fxaa,
    Smaa,
}

/// Exact composer insertion order. The last enabled AA pass renders to screen; with both off,
/// the lens pass itself is final.
pub const POST_CHAIN: [PostPassKind; 6] = [
    PostPassKind::Atmosphere,
    PostPassKind::Bloom,
    PostPassKind::Streaks,
    PostPassKind::Lens,
    PostPassKind::Fxaa,
    PostPassKind::Smaa,
];

/// The quality subset consumed by post-processing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiPostQuality {
    pub samples: u32,
    pub bloom: bool,
    pub streaks: bool,
    pub dof: bool,
    pub post_aa: PostAA,
    pub ink_scale: f64,
}

/// Scene-target allocation metadata: half-float color, unsigned-int depth texture, optional MSAA.
/// `lit` is a separate half-float non-depth target written by atmosphere so later passes never
/// sample a texture attached to their current framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneTargetSpec {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub half_float_color: bool,
    pub depth_texture: bool,
}

pub fn scene_target_spec(width: u32, height: u32, samples: u32) -> SceneTargetSpec {
    SceneTargetSpec { width: width.max(1), height: height.max(1), samples, half_float_color: true, depth_texture: true }
}

/// MSAA sample count is the only quality field requiring target replacement; atmosphere/lens
/// read through the shared MachiSceneTarget handle and follow automatically.
pub fn should_replace_scene_target(current_samples: u32, new_samples: u32) -> bool {
    current_samples != new_samples
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AntialiasEnablement {
    pub fxaa: bool,
    pub smaa: bool,
}

pub fn antialias_enablement(post_aa: PostAA) -> AntialiasEnablement {
    AntialiasEnablement { fxaa: post_aa == PostAA::Fxaa, smaa: post_aa == PostAA::Smaa }
}

/// Atmosphere inputs supplied by the runtime each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiAtmosphereFrame {
    pub time: f64,
    pub mist_color: Color,
    pub mist_amount: f64,
    pub cloud_color: Color,
    pub cloud_amount: f64,
    pub stars: f64,
    pub haze: f64,
    pub lightning: f64,
    /// xyz position + radius; colors already include brightness.
    pub glow_a: Vec4,
    pub glow_color_a: Color,
    pub glow_b: Vec4,
    pub glow_color_b: Color,
    pub wind: Vec2,
}

/// Result of the glow strength/quality gate. Disabled passes are not merely zero-strength: their
/// texture binding is replaced by a black 1×1 texture so the lens pass can still unconditionally add.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowPassState {
    pub bloom_strength: f64,
    pub streak_strength: f64,
    pub bloom_enabled: bool,
    pub streaks_enabled: bool,
    pub bloom_texture_is_black: bool,
    pub streak_texture_is_black: bool,
}

pub fn resolve_glow_passes(
    bloom_allowed: bool,
    streaks_allowed: bool,
    bloom_strength: f64,
    streak_strength: f64,
) -> GlowPassState {
    let bloom_enabled = bloom_allowed && bloom_strength > GLOW_ENABLE_THRESHOLD;
    let streaks_enabled = streaks_allowed && streak_strength > GLOW_ENABLE_THRESHOLD;
    GlowPassState {
        bloom_strength,
        streak_strength,
        bloom_enabled,
        streaks_enabled,
        bloom_texture_is_black: !bloom_enabled,
        streak_texture_is_black: !streaks_enabled,
    }
}

/// Per-frame uniform computation exactly corresponding to `MachiPost.render`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostFrameComputation {
    pub depth_range: f64,
    pub ink_threshold: f64,
    pub haze_range: Vec2,
    pub lens: LensConfiguration,
    /// Lens settings after `focus -= camera.near` and `stars = atmosphere.stars` are injected.
    pub adjusted_lens_settings: MachiLensSettings,
}

pub fn compute_post_frame(
    pixel_world_size: f64,
    center_distance: f64,
    camera_near: f64,
    camera_far: f64,
    ink_scale: f64,
    atmosphere: MachiAtmosphereFrame,
    lens: MachiLensSettings,
    viewport_height: f64,
    dof_enabled: bool,
) -> PostFrameComputation {
    let depth_range = camera_far - camera_near;
    let adjusted = MachiLensSettings { focus: lens.focus - camera_near, stars: Some(atmosphere.stars), ..lens };
    PostFrameComputation {
        depth_range,
        ink_threshold: (pixel_world_size * ink_scale * INK_WORLD_SCALE).max(INK_THRESHOLD_FLOOR),
        haze_range: [center_distance - camera_near - 8.0, center_distance - camera_near + 14.0],
        lens: configure_lens(adjusted, viewport_height, depth_range, atmosphere.time, dof_enabled),
        adjusted_lens_settings: adjusted,
    }
}

/// Resize contract: post target sizes are exactly the renderer drawing-buffer integers. The
/// composer is forced to pixel ratio 1 before resizing because the input size already includes DPR;
/// otherwise fractional ratios (125% Windows scale, 75% quality) made depth/ink taps differ by a texel.
pub fn post_resize_targets(drawing_buffer_width: u32, drawing_buffer_height: u32) -> (SceneTargetSpec, (u32, u32)) {
    (
        scene_target_spec(drawing_buffer_width, drawing_buffer_height, 0),
        (drawing_buffer_width.max(1), drawing_buffer_height.max(1)),
    )
}

/// The fullscreen triangle used for program warmup, identical in shape to three's FullScreenQuad
/// triangle path: position xyz triplets and uv pairs.
pub fn fullscreen_triangle() -> ([f32; 9], [f32; 6]) {
    ([-1.0, 3.0, 0.0, -1.0, -1.0, 0.0, 3.0, -1.0, 0.0], [0.0, 2.0, 0.0, 0.0, 2.0, 0.0])
}

/// Compile-warmup rule: bloom/streaks are always compiled because they can turn on with night;
/// only the selected AA pass is compiled. Pass materials are compiled once into the composer's
/// intermediate target and the final enabled pass additionally to screen.
pub fn compile_pass_included(kind: PostPassKind, aa: AntialiasEnablement) -> bool {
    match kind {
        PostPassKind::Fxaa => aa.fxaa,
        PostPassKind::Smaa => aa.smaa,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    fn atmosphere() -> MachiAtmosphereFrame {
        MachiAtmosphereFrame {
            time: 9.0,
            mist_color: [0.1, 0.2, 0.3],
            mist_amount: 0.4,
            cloud_color: [0.2, 0.2, 0.2],
            cloud_amount: 0.8,
            stars: 0.6,
            haze: 0.2,
            lightning: 0.0,
            glow_a: [1.0, 2.0, 3.0, 2.4],
            glow_color_a: [1.0, 0.5, 0.2],
            glow_b: [4.0, 2.0, 1.0, 1.8],
            glow_color_b: [0.5, 0.4, 0.3],
            wind: [0.05, 0.02],
        }
    }

    fn lens() -> MachiLensSettings {
        MachiLensSettings {
            focus: 35.0,
            focus_band: 3.0,
            focus_falloff: 7.0,
            coc: 0.01,
            tilt: 0.0,
            aberration: 0.014,
            vignette: 0.55,
            grain: 0.032,
            stars: None,
            fade: Some(1.0),
        }
    }

    #[test]
    fn pipeline_order_is_exact() {
        assert_eq!(POST_CHAIN[0], PostPassKind::Atmosphere);
        assert_eq!(POST_CHAIN[3], PostPassKind::Lens);
        assert_eq!(POST_CHAIN[4], PostPassKind::Fxaa);
        assert_eq!(POST_CHAIN[5], PostPassKind::Smaa);
        close(BLOOM_SCALE, 4.0);
    }

    #[test]
    fn scene_target_replacement_depends_only_on_samples() {
        let target = scene_target_spec(1920, 1080, 4);
        assert_eq!((target.width, target.height, target.samples), (1920, 1080, 4));
        assert!(target.half_float_color && target.depth_texture);
        assert!(should_replace_scene_target(4, 0));
        assert!(!should_replace_scene_target(4, 4));
    }

    #[test]
    fn aa_enablement_is_exclusive_and_compile_filter_is_exact() {
        let fxaa = antialias_enablement(PostAA::Fxaa);
        assert_eq!(fxaa, AntialiasEnablement { fxaa: true, smaa: false });
        assert!(compile_pass_included(PostPassKind::Fxaa, fxaa));
        assert!(!compile_pass_included(PostPassKind::Smaa, fxaa));
        assert!(compile_pass_included(PostPassKind::Bloom, fxaa));
        assert!(compile_pass_included(PostPassKind::Streaks, fxaa));
    }

    #[test]
    fn glow_gate_uses_threshold_and_black_fallback() {
        let glow = resolve_glow_passes(true, true, 0.006, 0.004);
        assert!(glow.bloom_enabled);
        assert!(!glow.streaks_enabled);
        assert!(!glow.bloom_texture_is_black);
        assert!(glow.streak_texture_is_black);
        let disallowed = resolve_glow_passes(false, true, 1.0, 1.0);
        assert!(!disallowed.bloom_enabled && disallowed.bloom_texture_is_black);
        assert!(disallowed.streaks_enabled);
    }

    #[test]
    fn frame_computation_matches_threshold_haze_focus_and_star_injection() {
        let computed = compute_post_frame(0.02, 50.0, 5.0, 105.0, 2.0, atmosphere(), lens(), 800.0, true);
        close(computed.depth_range, 100.0);
        close(computed.ink_threshold, 0.028);
        assert_eq!(computed.haze_range, [37.0, 59.0]);
        close(computed.adjusted_lens_settings.focus, 30.0);
        close(computed.adjusted_lens_settings.stars.unwrap_or(0.0), 0.6);
        close(computed.lens.focus, 30.0);
        close(computed.lens.time, 9.0);
    }

    #[test]
    fn ink_threshold_never_falls_below_floor() {
        let computed = compute_post_frame(0.001, 50.0, 5.0, 105.0, 1.0, atmosphere(), lens(), 800.0, true);
        close(computed.ink_threshold, 0.004);
    }

    #[test]
    fn resize_targets_use_integer_drawing_buffer_exactly() {
        let (scene, lit) = post_resize_targets(1441, 901);
        assert_eq!((scene.width, scene.height), (1441, 901));
        assert_eq!(lit, (1441, 901));
    }

    #[test]
    fn fullscreen_triangle_coordinates_are_exact() {
        let (position, uv) = fullscreen_triangle();
        assert_eq!(position, [-1.0, 3.0, 0.0, -1.0, -1.0, 0.0, 3.0, -1.0, 0.0]);
        assert_eq!(uv, [0.0, 2.0, 0.0, 0.0, 2.0, 0.0]);
    }
}
