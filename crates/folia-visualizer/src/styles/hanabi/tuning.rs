// Original hanabi/hanabiTuning.ts: tuning normalisation and runtime classification — stored,
// imported and dragged values all pass through normalize to fill fields and clamp ranges; the
// runtime splits "read live every frame" from "baked into the scene, changing it rebuilds".
// Quality-tier numbers live here too (pure, shared by runtime and tests). Also mg/glow.ts's
// bloom parameters and hanabiSceneEntry.ts's spin direction, both small and pure.

use super::color::ColorMode;
use crate::seed_hash::hash_seed;

/// Screen density counts at most 2×: fireworks are thousands of tiny sprites and full
/// resolution on a 3× screen only buys more expensive fill.
const MAX_BASE_RESOLUTION: f64 = 2.0;

/// Hanabi's own pixel density (what a render scale of 1 multiplies); the glyph atlas
/// supersampling divides the render scale by it.
pub fn base_resolution(device_pixel_ratio: f64) -> f64 {
    device_pixel_ratio.max(1.0).min(MAX_BASE_RESOLUTION)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderQuality {
    Full,
    Balanced,
    Low,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HanabiTuning {
    pub color_mode: ColorMode,
    pub spark_amount: f64,
    pub ornament_amount: f64,
    pub text_motion: f64,
    pub block_opacity: f64,
    pub rise_speed: f64,
    pub spin: f64,
    pub ambient: f64,
    pub glow: f64,
    pub bloom: f64,
    pub chorus_bloom: f64,
    pub launches: bool,
    pub overlay_frame: bool,
    pub text_only: bool,
    pub sky: f64,
    pub collage: f64,
    pub render_quality: RenderQuality,
}

pub const DEFAULT_TUNING: HanabiTuning = HanabiTuning {
    color_mode: ColorMode::Mixed,
    spark_amount: 1.0,
    ornament_amount: 1.0,
    text_motion: 1.0,
    block_opacity: 1.0,
    rise_speed: 1.0,
    spin: 1.0,
    ambient: 1.0,
    glow: 1.0,
    bloom: 0.8,
    chorus_bloom: 1.3,
    launches: true,
    overlay_frame: true,
    text_only: false,
    sky: 0.85,
    collage: 1.0,
    render_quality: RenderQuality::Full,
};

fn within(value: f64, fallback: f64, low: f64, high: f64) -> f64 {
    if value.is_finite() { value.clamp(low, high) } else { fallback }
}

/// Any stored value → a complete, legal tuning. `Partial` fields default, out-of-range clamps.
pub fn normalize_tuning(raw: Option<HanabiTuning>) -> HanabiTuning {
    let input = raw.unwrap_or(DEFAULT_TUNING);
    let d = DEFAULT_TUNING;
    HanabiTuning {
        color_mode: input.color_mode,
        spark_amount: within(input.spark_amount, d.spark_amount, 0.0, 2.0),
        ornament_amount: within(input.ornament_amount, d.ornament_amount, 0.0, 2.0),
        text_motion: within(input.text_motion, d.text_motion, 0.0, 2.0),
        block_opacity: within(input.block_opacity, d.block_opacity, 0.0, 1.0),
        rise_speed: within(input.rise_speed, d.rise_speed, 0.0, 2.0),
        spin: within(input.spin, d.spin, 0.0, 2.0),
        ambient: within(input.ambient, d.ambient, 0.0, 2.0),
        glow: within(input.glow, d.glow, 0.0, 2.0),
        bloom: within(input.bloom, d.bloom, 0.0, 2.0),
        chorus_bloom: within(input.chorus_bloom, d.chorus_bloom, 0.0, 2.0),
        launches: input.launches,
        overlay_frame: input.overlay_frame,
        text_only: input.text_only,
        sky: within(input.sky, d.sky, 0.0, 1.0),
        collage: within(input.collage, d.collage, 0.0, 2.0),
        render_quality: input.render_quality,
    }
}

/// Read live every frame, changing them doesn't rebuild the scene (sky alpha, screen bloom,
/// the overlay frame toggle).
pub fn is_live_key_sky_or_bloom() -> bool {
    true
}

/// Whether any scene-baked field changed between two tunings (→ debounce-rebuild scene and
/// credits). Live fields: sky, overlayFrame, bloom, chorusBloom (and render, which the shell
/// pushes separately).
pub fn requires_scene_rebuild(previous: &HanabiTuning, next: &HanabiTuning) -> bool {
    previous.color_mode != next.color_mode
        || within(previous.spark_amount, 0.0, 0.0, 2.0) != within(next.spark_amount, 0.0, 0.0, 2.0)
        || previous.ornament_amount != next.ornament_amount
        || previous.text_motion != next.text_motion
        || previous.block_opacity != next.block_opacity
        || previous.rise_speed != next.rise_speed
        || previous.spin != next.spin
        || previous.ambient != next.ambient
        || previous.glow != next.glow
        || previous.launches != next.launches
        || previous.text_only != next.text_only
        || previous.collage != next.collage
        || previous.render_quality != next.render_quality
}

/// Whether the overlay frame needs repainting.
pub fn overlay_changed(previous: &HanabiTuning, next: &HanabiTuning) -> bool {
    previous.overlay_frame != next.overlay_frame
        || previous.color_mode != next.color_mode
        || previous.text_only != next.text_only
}

// ─── Quality tiers ───────────────────────────────────────────────────────
// Only the most expensive, most softness-tolerant piece scales down: the per-shot fireworks
// glow (an offscreen pass plus a whole downsample chain). Fireworks are soft light anyway, so
// a reduced resolution is nearly invisible; text, blocks, collage and the screen bloom still
// composite at full resolution and lyrics stay crisp.

#[derive(Debug, Clone, Copy)]
pub struct QualityProfile {
    /// Fireworks-glow resolution scale per axis; pixel count is its square.
    pub glow_scale: f64,
    /// Ambient particle count multiplier (stars, embers, distant shells).
    pub ambient_scale: f64,
}

pub fn quality_profile(quality: RenderQuality) -> QualityProfile {
    match quality {
        RenderQuality::Full => QualityProfile { glow_scale: 1.0, ambient_scale: 1.0 },
        RenderQuality::Balanced => QualityProfile { glow_scale: 0.7, ambient_scale: 1.0 },
        RenderQuality::Low => QualityProfile { glow_scale: 0.5, ambient_scale: 0.6 },
    }
}

/// The fireworks glow's filter resolution: the render resolution at full quality, reduced by
/// the scale otherwise. (The original snaps to the pixi texture pool's power-of-two buckets;
/// wgpu allocates exactly, so no snapping is needed — the scale applies directly.)
pub fn glow_resolution(render_resolution: f64, quality: RenderQuality) -> f64 {
    render_resolution * quality_profile(quality).glow_scale
}

/// Input reduced by 2^k means the bloom drops k fewer levels: the smallest mip's texel (which
/// decides the glow width) then matches full quality.
pub fn glow_level_drop(render_resolution: f64, glow_res: f64) -> u32 {
    if glow_res > 0.0 && glow_res < render_resolution {
        (render_resolution / glow_res).log2().round().max(0.0) as u32
    } else {
        0
    }
}

// ─── mg/glow.ts: the fireworks bloom parameters ──────────────────────────
// "Hot core + wide halo": shared dual-filter bloom tuned for fireworks.

pub const GLOW_STRENGTH: f64 = 1.1;
pub const GLOW_THRESHOLD: f64 = 0.2;
pub const GLOW_KNEE: f64 = 0.25;
pub const GLOW_LEVELS: u32 = 5;
pub const GLOW_SPREAD: f64 = 0.85;
pub const GLOW_TINT: [f32; 3] = [1.0, 0.96, 0.9];
/// Padding so the halo can bleed out of the fireworks layer's bounds (logical pixels).
pub const GLOW_PADDING: f64 = 48.0;

/// The glow strength at a tuning amount (0..2).
pub fn glow_strength(amount: f64) -> f64 {
    GLOW_STRENGTH * amount.max(0.0)
}

/// Levels at a quality tier: full quality runs all 5, reduced drops the computed levels.
pub fn glow_levels(level_drop: u32) -> u32 {
    GLOW_LEVELS.saturating_sub(level_drop).max(1)
}

// ─── hanabiSceneEntry.ts: the whole-song spin direction ──────────────────

/// The song's spin direction from the program seed: every paragraph starts turning this way
/// and paragraph transitions turn toward it too.
pub fn spin_direction(program_seed: &str) -> f64 {
    if hash_seed(&format!("{program_seed}:spin-direction")) % 2 == 0 { 1.0 } else { -1.0 }
}

/// Blur below this strength detaches the filter (an unused attached filter still costs a
/// full-screen offscreen pass).
pub const BLUR_EPSILON: f64 = 0.3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_clamps_ranges() {
        let mut raw = DEFAULT_TUNING;
        raw.spark_amount = 5.0;
        raw.block_opacity = -1.0;
        raw.sky = 2.0;
        let tuned = normalize_tuning(Some(raw));
        assert_eq!(tuned.spark_amount, 2.0);
        assert_eq!(tuned.block_opacity, 0.0);
        assert_eq!(tuned.sky, 1.0);
    }

    #[test]
    fn live_keys_dont_rebuild() {
        let mut next = DEFAULT_TUNING;
        next.sky = 0.4;
        next.bloom = 0.2;
        next.overlay_frame = false;
        assert!(!requires_scene_rebuild(&DEFAULT_TUNING, &next), "sky/bloom/frame are live");
        assert!(overlay_changed(&DEFAULT_TUNING, &next), "but the overlay repaints");
    }

    #[test]
    fn baked_keys_rebuild() {
        let mut next = DEFAULT_TUNING;
        next.spin = 0.5;
        assert!(requires_scene_rebuild(&DEFAULT_TUNING, &next));
    }

    #[test]
    fn level_drop_matches_quality() {
        let render = 2.0;
        let low = glow_resolution(render, RenderQuality::Low);
        assert!((low - 1.0).abs() < 1e-9);
        assert_eq!(glow_level_drop(render, low), 1, "half resolution drops one level");
        assert_eq!(glow_level_drop(render, render), 0, "full resolution drops none");
    }

    #[test]
    fn spin_direction_deterministic() {
        assert_eq!(spin_direction("seed-a"), spin_direction("seed-a"));
        // Both directions occur across seeds.
        let dirs: Vec<f64> = (0..10).map(|i| spin_direction(&format!("s{i}"))).collect();
        assert!(dirs.contains(&1.0) && dirs.contains(&-1.0), "both directions occur");
    }

    #[test]
    fn glow_params() {
        assert!((glow_strength(1.0) - 1.1).abs() < 1e-9);
        assert_eq!(glow_levels(0), 5);
        assert_eq!(glow_levels(3), 2);
        assert_eq!(glow_levels(9), 1, "never zero levels");
    }
}

// ─── The settings manifest ───────────────────────────────────────────────
// The iced settings panel generates from this; storage key matches the original's
// hanabi_tuning so a listener's settings carry over.

use crate::tuning::{Choice, Group, Item, Manifest};

const COLOR_MODES_MANIFEST: &[Choice] = &[
    Choice { value: "theme", label_key: "options.hanabiColorModeTheme", requires: None },
    Choice { value: "vivid", label_key: "options.hanabiColorModeVivid", requires: None },
    Choice { value: "mixed", label_key: "options.hanabiColorModeMixed", requires: None },
];

const ITEMS: &[Item] = &[
    Item::Select {
        key: "colorMode",
        label_key: "options.hanabiColorMode",
        hint_key: None,
        options: COLOR_MODES_MANIFEST,
        default: "mixed",
    },
    Item::Select {
        key: "renderQuality",
        label_key: "options.hanabiRenderQuality",
        hint_key: None,
        options: &[
            Choice { value: "full", label_key: "options.hanabiRenderQualityFull", requires: None },
            Choice { value: "balanced", label_key: "options.hanabiRenderQualityBalanced", requires: None },
            Choice { value: "low", label_key: "options.hanabiRenderQualityLow", requires: None },
        ],
        default: "full",
    },
    Item::Slider {
        key: "sparkAmount",
        label_key: "options.hanabiSparkAmount",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "ornamentAmount",
        label_key: "options.hanabiOrnamentAmount",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "textMotion",
        label_key: "options.hanabiTextMotion",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "blockOpacity",
        label_key: "options.hanabiBlockOpacity",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "riseSpeed",
        label_key: "options.hanabiRiseSpeed",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "spin",
        label_key: "options.hanabiSpin",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "ambient",
        label_key: "options.hanabiAmbient",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "glow",
        label_key: "options.hanabiGlow",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
    Item::Slider {
        key: "bloom",
        label_key: "options.hanabiBloom",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 0.8,
    },
    Item::Slider {
        key: "chorusBloom",
        label_key: "options.hanabiChorusBloom",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.3,
    },
    Item::Switch { key: "launches", label_key: "options.hanabiLaunches", hint_key: None, default: true },
    Item::Switch { key: "overlayFrame", label_key: "options.hanabiOverlayFrame", hint_key: None, default: true },
    Item::Switch { key: "textOnly", label_key: "options.hanabiTextOnly", hint_key: None, default: false },
    Item::Slider {
        key: "sky",
        label_key: "options.hanabiSky",
        hint_key: None,
        min: 0.0,
        max: 1.0,
        step: 0.05,
        default: 0.85,
    },
    Item::Slider {
        key: "collage",
        label_key: "options.hanabiCollage",
        hint_key: None,
        min: 0.0,
        max: 2.0,
        step: 0.05,
        default: 1.0,
    },
];

const GROUPS: &[Group] =
    &[Group { id: "vis-hanabi", title_key: "options.hanabiSettings", foot_key: None, items: ITEMS }];

pub fn manifest() -> Manifest {
    let mut manifest = Manifest::plain("hanabi_tuning", &[], GROUPS);
    manifest.reset_key = Some("notifications.hanabiReset");
    manifest
}

/// The screen-bloom pyramid settings for one frame, quality-scaled. `strength` zero skips
/// the pyramid entirely; lower quality tiers halve the glow resolution and drop levels so
/// the halo width stays visually constant (see hanabiScreenBloom.ts's reduction math).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloomPreset {
    pub strength: f32,
    pub threshold: f32,
    pub knee: f32,
    pub levels: u32,
    pub spread: f32,
}

impl Default for BloomPreset {
    fn default() -> Self {
        BloomPreset { strength: 1.1, threshold: 0.2, knee: 0.25, levels: 5, spread: 0.85 }
    }
}

impl BloomPreset {
    /// strength 1.1 × amount, chorus bloom deepening during choruses (v1: flat amount —
    /// the chorus envelope rides the program's lift curve, documented follow-up).
    pub fn of(amount: f64, quality: RenderQuality) -> Self {
        // Upstream createHanabiGlow: strength is ONLY amount-scaled (never by quality),
        // and levels = max(1, 5 - levelDrop) where the drop is log2 of the resolution
        // reduction. With exact wgpu allocation the drop derives from the glow scale:
        // balanced 0.7 -> round(log2(1/0.7)) = 1, low 0.5 -> round(log2(2)) = 1.
        let mut preset = BloomPreset::default();
        preset.strength = (1.1 * amount) as f32;
        let scale = quality_profile(quality).glow_scale;
        let drop = if scale < 1.0 { (1.0_f64 / scale).log2().round().max(0.0) as u32 } else { 0 };
        preset.levels = preset.levels.saturating_sub(drop).max(1);
        preset
    }
}
