// Port of machi/engine/fx/lensPass.ts — depth-of-field level selection, circle-of-confusion
// uniforms, bokeh gather weights and lens finishing math. The multi-pass GPU implementation is
// deferred. Shader behaviour documented here: prefilter/downsample store color in rgb and the
// widest signed CoC in alpha; gather samples a golden-angle disc at the selected mip, separates
// foreground/background coverage, tent-blurs it, then the full-resolution lens pass blends it
// by own CoC and foreground coverage before chromatic aberration, stars, vignette, grain, fade,
// neutral tone mapping and sRGB encoding. In cutout mode alpha comes from scene coverage, sky is
// transparent, stars are skipped, and colors remain as light spill over transparent pixels.

pub const LEVEL_MAX_COC: f64 = 8.0;
pub const LEVELS: usize = 5;
pub const MAX_TAPS: usize = 48;
pub const MIN_TAPS: usize = 12;
pub const GOLDEN_C0: [f64; 2] = [-0.73736888, 0.67549029];
pub const GOLDEN_C1: [f64; 2] = [-0.67549029, -0.73736888];
pub const GATHER_MARGIN: f64 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BokehLevel {
    pub level: usize,
    /// Largest CoC in pixels of the chosen mip level.
    pub level_coc: f64,
    pub taps: usize,
    /// Full-resolution pixels per mip pixel: 2^(level+1).
    pub scale: f64,
}

/// Choose the bokeh mip: halve the maximum full-resolution CoC until it is at most eight mip
/// pixels or level 4; sample count is approximately area/4, clamped to 12..48.
pub fn resolve_machi_bokeh_level(max_coc_px: f64) -> BokehLevel {
    let mut level = 0usize;
    let mut level_coc = max_coc_px / 2.0;
    while level_coc > LEVEL_MAX_COC && level < LEVELS - 1 {
        level += 1;
        level_coc /= 2.0;
    }
    let taps = ((std::f64::consts::PI * level_coc * level_coc) / 4.0).ceil().max(MIN_TAPS as f64).min(MAX_TAPS as f64)
        as usize;
    BokehLevel { level, level_coc, taps, scale: 2f64.powi((level + 1) as i32) }
}

/// Signed circle of confusion in full-resolution pixels. Depth before focus is negative, beyond
/// focus positive; tilt-shift contributes an unsigned vertical-edge radius treated as background
/// when larger than the depth CoC.
pub fn machi_coc(
    depth01: f64,
    uv_y: f64,
    depth_range: f64,
    focus: f64,
    focus_band: f64,
    focus_falloff: f64,
    coc_radius: f64,
    tilt_radius: f64,
) -> f64 {
    let offset = depth01 * depth_range - focus;
    let shaped = super::math::smoothstep(focus_band, focus_band + focus_falloff, offset.abs())
        * coc_radius
        * if offset < 0.0 { -1.0 } else { 1.0 };
    let tilt = super::math::smoothstep(0.2, 0.55, (uv_y - 0.5).abs()) * tilt_radius;
    if shaped.abs() >= tilt { shaped } else { tilt }
}

/// Pick the widest defocus while preserving sign.
pub fn widest(a: f64, b: f64) -> f64 {
    if a.abs() >= b.abs() { a } else { b }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MachiLensSettings {
    /// Focus distance after the caller has subtracted camera.near.
    pub focus: f64,
    pub focus_band: f64,
    pub focus_falloff: f64,
    /// Maximum depth CoC and tilt radius as fractions of frame height.
    pub coc: f64,
    pub tilt: f64,
    pub aberration: f64,
    pub vignette: f64,
    pub grain: f64,
    pub stars: Option<f64>,
    pub fade: Option<f64>,
}

/// Numeric output of `MachiLensPass.configure`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensConfiguration {
    pub dof_active: bool,
    pub bokeh: BokehLevel,
    pub depth_range: f64,
    pub focus: f64,
    pub focus_band: f64,
    pub focus_falloff: f64,
    pub coc_radius_px: f64,
    pub tilt_radius_px: f64,
    pub dof_mix: f64,
    /// Own-CoC blend window in full-resolution pixels: .5×scale .. 1.5×scale.
    pub blend: [f64; 2],
    pub aberration: f64,
    pub vignette: f64,
    pub grain: f64,
    pub stars: f64,
    pub fade: f64,
    pub time: f64,
}

pub fn configure_lens(
    settings: MachiLensSettings,
    viewport_height: f64,
    depth_range: f64,
    time: f64,
    dof_enabled: bool,
) -> LensConfiguration {
    let height = viewport_height.max(1.0);
    let coc_px = settings.coc.max(0.0) * height;
    let tilt_px = settings.tilt.max(0.0) * height;
    let dof_active = dof_enabled && (coc_px > 0.5 || tilt_px > 0.5);
    let bokeh = resolve_machi_bokeh_level(coc_px.max(tilt_px));
    LensConfiguration {
        dof_active,
        bokeh,
        depth_range,
        focus: settings.focus,
        focus_band: settings.focus_band,
        focus_falloff: settings.focus_falloff,
        coc_radius_px: if dof_active { coc_px } else { 0.0 },
        tilt_radius_px: if dof_active { tilt_px } else { 0.0 },
        dof_mix: if dof_active { 1.0 } else { 0.0 },
        blend: [0.5 * bokeh.scale, 1.5 * bokeh.scale],
        aberration: settings.aberration,
        vignette: settings.vignette,
        grain: settings.grain,
        stars: settings.stars.unwrap_or(0.0),
        fade: settings.fade.unwrap_or(1.0),
        time,
    }
}

/// Half, quarter, … 1/32 chain sizes.
pub fn lens_chain_sizes(width: u32, height: u32) -> [(u32, u32); LEVELS] {
    let mut out = [(1, 1); LEVELS];
    for (index, slot) in out.iter_mut().enumerate() {
        let divisor = 2u32.pow((index + 1) as u32);
        *slot = (
            (width as f64 / divisor as f64).round().max(1.0) as u32,
            (height as f64 / divisor as f64).round().max(1.0) as u32,
        );
    }
    out
}

/// Golden-angle matrix multiplication as written in GLSL's column-major `mat2` constructor.
pub fn golden_turn(direction: [f64; 2]) -> [f64; 2] {
    [
        GOLDEN_C0[0] * direction[0] + GOLDEN_C1[0] * direction[1],
        GOLDEN_C0[1] * direction[0] + GOLDEN_C1[1] * direction[1],
    ]
}

pub fn spiral_radius(index: usize, taps: usize, max_coc: f64) -> f64 {
    (((index as f64) + 0.5) / taps as f64).sqrt() * max_coc
}

/// Far/near gather weights for one tap. CoC values are in mip-level pixels.
pub fn gather_weights(center_coc: f64, tap_coc: f64, radius: f64) -> (f64, f64) {
    let far_coc = center_coc.min(tap_coc).max(0.0);
    let far = ((far_coc - radius + GATHER_MARGIN) / GATHER_MARGIN).clamp(0.0, 1.0);
    let near = ((-tap_coc - radius + GATHER_MARGIN) / GATHER_MARGIN).clamp(0.0, 1.0) * super::math::step(1.0, -tap_coc);
    (far, near)
}

pub fn gather_near_alpha(near_weight_sum: f64, taps: usize) -> f64 {
    (near_weight_sum * std::f64::consts::PI / taps as f64).clamp(0.0, 1.0)
}

pub fn lens_hash(p: [f64; 2]) -> f64 {
    super::math::hash_sin2(p, [12.9898, 78.233], 43758.5453)
}

/// Sparse sky-star intensity before the caller multiplies by the star color. Uses the original's
/// reversed smoothstep arithmetic for radial falloff; WGSL must implement that curve explicitly
/// rather than relying on built-in smoothstep edge-order behavior.
pub fn star_intensity(uv: [f64; 2], aspect: f64, time: f64, stars: f64, depth01: f64) -> f64 {
    if stars <= 0.001 || depth01 <= 0.9999 {
        return 0.0;
    }
    let sp = [uv[0] * aspect * 140.0, uv[1] * 140.0];
    let cell = [sp[0].floor(), sp[1].floor()];
    let seed = lens_hash(cell);
    let at =
        [lens_hash([cell[0] + 3.7, cell[1] + 3.7]) * 0.6 + 0.2, lens_hash([cell[0] + 9.1, cell[1] + 9.1]) * 0.6 + 0.2];
    let local = [sp[0] - cell[0], sp[1] - cell[1]];
    let d = ((local[0] - at[0]).powi(2) + (local[1] - at[1]).powi(2)).sqrt();
    let radial = super::math::smoothstep(0.24, 0.0, d);
    let twinkle = 0.55 + 0.45 * (time * (0.8 + seed * 3.0) + seed * 60.0).sin();
    super::math::step(0.984, seed) * radial * twinkle * stars * 1.3 * super::math::smoothstep(0.1, 0.55, uv[1])
}

/// Vignette multiplier after strength mixing; edge distances use reversed smoothstep as above.
pub fn vignette_factor(uv: [f64; 2], aspect: f64, strength: f64) -> f64 {
    let centered = [uv[0] - 0.5, uv[1] - 0.5];
    let v = [centered[0] * aspect, centered[1]];
    let vignette = super::math::smoothstep(1.15, 0.35, (v[0] * v[0] + v[1] * v[1]).sqrt() * 1.15);
    1.0 + (vignette - 1.0) * strength
}

/// Film grain scalar before multiplication by `uGrain`; luminance-dependent scaling happens in
/// the shader as `grain*uGrain*(0.25+dot(color,vec3(0.3333)))`.
pub fn grain_scalar(uv: [f64; 2], time: f64) -> f64 {
    lens_hash([uv[0] * 1733.0 + super::math::fract_gl(time * 7.31), uv[1] * 977.0 + super::math::fract_gl(time * 7.31)])
        - 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    fn settings() -> MachiLensSettings {
        MachiLensSettings {
            focus: 30.0,
            focus_band: 3.0,
            focus_falloff: 7.0,
            coc: 0.02,
            tilt: 0.01,
            aberration: 0.014,
            vignette: 0.55,
            grain: 0.032,
            stars: Some(0.7),
            fade: Some(0.8),
        }
    }

    #[test]
    fn bokeh_level_resolution_matches_boundaries() {
        assert_eq!(resolve_machi_bokeh_level(0.0), BokehLevel { level: 0, level_coc: 0.0, taps: 12, scale: 2.0 });
        let at = resolve_machi_bokeh_level(16.0);
        assert_eq!((at.level, at.scale, at.taps), (0, 2.0, 48));
        let over = resolve_machi_bokeh_level(17.0);
        assert_eq!((over.level, over.scale, over.taps), (1, 4.0, 15));
        let huge = resolve_machi_bokeh_level(4096.0);
        assert_eq!(huge.level, 4);
        assert_eq!(huge.scale, 32.0);
        assert_eq!(huge.taps, 48);
    }

    #[test]
    fn coc_is_signed_by_focus_and_tilt_is_background() {
        let before = machi_coc(0.0, 0.5, 100.0, 30.0, 3.0, 7.0, 20.0, 0.0);
        let after = machi_coc(1.0, 0.5, 100.0, 30.0, 3.0, 7.0, 20.0, 0.0);
        assert!(before < 0.0 && after > 0.0);
        close(machi_coc(0.3, 0.5, 100.0, 30.0, 3.0, 7.0, 20.0, 0.0), 0.0);
        let tilted = machi_coc(0.3, 1.0, 100.0, 30.0, 3.0, 7.0, 0.0, 5.0);
        // uv edges reach |uv.y-0.5|=0.5, which is still inside the 0.2..0.55 smoothstep ramp.
        close(tilted, 5.0 * super::super::math::smoothstep(0.2, 0.55, 0.5));
    }

    #[test]
    fn configure_scales_coc_by_height_and_builds_blend_window() {
        let config = configure_lens(settings(), 1000.0, 80.0, 12.0, true);
        assert!(config.dof_active);
        close(config.coc_radius_px, 20.0);
        close(config.tilt_radius_px, 10.0);
        close(config.dof_mix, 1.0);
        close(config.blend[0], 0.5 * config.bokeh.scale);
        close(config.blend[1], 1.5 * config.bokeh.scale);
        close(config.stars, 0.7);
        close(config.fade, 0.8);
        let disabled = configure_lens(settings(), 1000.0, 80.0, 12.0, false);
        assert!(!disabled.dof_active);
        assert_eq!(disabled.coc_radius_px, 0.0);
        assert_eq!(disabled.dof_mix, 0.0);
    }

    #[test]
    fn chain_sizes_are_power_of_two_downsamples() {
        assert_eq!(lens_chain_sizes(1920, 1080), [(960, 540), (480, 270), (240, 135), (120, 68), (60, 34)]);
    }

    #[test]
    fn golden_direction_rotates_without_growing() {
        let mut d = [1.0, 0.0];
        for _ in 0..20 {
            d = golden_turn(d);
            assert!(((d[0] * d[0] + d[1] * d[1]).sqrt() - 1.0).abs() < 1e-6, "rotation stays unit-length");
        }
        assert!(d[0] < 1.0, "direction advances around the disc");
        close(spiral_radius(0, 16, 8.0), (0.5f64 / 16.0).sqrt() * 8.0);
    }

    #[test]
    fn gather_weights_separate_foreground_and_background() {
        let (far, near) = gather_weights(4.0, 4.0, 2.0);
        assert!(far > 0.0);
        assert_eq!(near, 0.0, "positive CoC is background, not foreground");
        let (_, near) = gather_weights(0.0, -4.0, 2.0);
        assert!(near > 0.0);
        let (_, no_near) = gather_weights(0.0, -0.5, 2.0);
        assert_eq!(no_near, 0.0, "nearly sharp taps are not foreground bokeh");
        close(gather_near_alpha(16.0 / std::f64::consts::PI, 16), 1.0);
    }

    #[test]
    fn widest_preserves_sign() {
        assert_eq!(widest(2.0, -3.0), -3.0);
        assert_eq!(widest(-2.0, 3.0), 3.0);
        assert_eq!(widest(-4.0, 3.0), -4.0);
    }

    #[test]
    fn finishing_helpers_are_deterministic_and_sky_gated() {
        assert_eq!(star_intensity([0.5, 0.8], 1.7, 2.0, 1.0, 0.5), 0.0, "non-sky depth has no stars");
        let star = star_intensity([0.5, 0.8], 1.7, 2.0, 1.0, 1.0);
        assert_eq!(star, star_intensity([0.5, 0.8], 1.7, 2.0, 1.0, 1.0));
        assert!((0.0..=1.3).contains(&star));
        let center = vignette_factor([0.5, 0.5], 1.7, 0.55);
        let corner = vignette_factor([0.0, 0.0], 1.7, 0.55);
        assert!(center > corner, "vignette darkens corners");
        assert!((-0.5..=0.5).contains(&grain_scalar([0.2, 0.7], 3.0)));
    }
}
