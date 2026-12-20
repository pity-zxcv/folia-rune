//! The cover-derived theme generator, ported line-for-line from Electron
//! `src/utils/builtinTheme/coverPaletteAnalysis.ts` and
//! `generateBuiltinDualTheme.ts` (+ the numeric design space in
//! `themeColorRanges.ts`). Randomness is injected exactly as upstream's
//! `random` parameter — the same sequence yields the same theme, which is how
//! the fixture verification pins the port against the original.
//!
//! Omitted cosmetic pieces: the theme name/description tables (text shown in
//! the theme picker only, no color impact) — the port emits fixed placeholder
//! names, documented divergence.

use crate::oklab::Oklch;
use crate::thememath::{
    Hsl, adjust_lightness_for_contrast_default, adjust_oklch_lightness_for_contrast_default, clamp01, contrast_ratio,
    hex_to_hsl, hex_to_oklch, hsl_to_hex, hue_distance, normalize_hue, oklab_distance_hex,
};

// --- coverPaletteAnalysis.ts ---

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarmonyScheme {
    Analogous,
    Complementary,
    Split,
    Triadic,
    Duotone,
    Monochrome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteTone {
    Ink,
    Tinted,
    Rich,
}

#[derive(Clone, Copy, Debug)]
pub struct CoverPalette {
    pub base_hue: f64,
    pub base_saturation: f64,
    pub base_lightness: f64,
    pub base_chroma: f64,
    pub accent_hue: f64,
    pub scheme: HarmonyScheme,
    pub tone: PaletteTone,
}

const MIN_SUPPORT_CHROMA: f64 = 0.035;
const MIN_SUPPORT_HUE_DISTANCE: f64 = 25.0;
const MAX_SUPPORT_HUE_DISTANCE: f64 = 160.0;
const MONOCHROME_SATURATION_CEILING: f64 = 0.18;
const DUOTONE_CHANCE: f64 = 0.8;

#[derive(Clone, Copy, Debug)]
struct CoverColor {
    h: f64,
    s: f64,
    l: f64,
    chroma: f64,
}

/// `getCoverColorScore`: vivid (OKLCH chroma) and mid-lightness carry the
/// cover's identity; near-black/white pixels only describe its background.
fn cover_color_score(color: CoverColor) -> f64 {
    color.chroma * (1.0 - (color.l - 0.5).abs() * 1.2).max(0.0)
}

fn pick_weighted<T: Copy>(random: &mut dyn FnMut() -> f64, entries: &[(T, f64)]) -> T {
    let total: f64 = entries.iter().map(|e| e.1).sum();
    let mut cursor = random() * total;
    for entry in entries {
        cursor -= entry.1;
        if cursor <= 0.0 {
            return entry.0;
        }
    }
    entries[entries.len() - 1].0
}

fn read_cover_color(color: &str) -> Option<CoverColor> {
    let hsl = hex_to_hsl(color)?;
    let oklch = hex_to_oklch(color)?;
    Some(CoverColor { h: hsl.h, s: hsl.s, l: hsl.l, chroma: oklch.c })
}

/// `pickBaseColor`: the first colour scoring above the noise floor leads; an
/// all-grey cover falls back to its first (highest-ranked) grey. No cover at
/// all picks a hue outright so a coverless song still varies run to run.
fn pick_base_color(parsed: &[CoverColor], random: &mut dyn FnMut() -> f64) -> CoverColor {
    if parsed.is_empty() {
        let hsl = Hsl { h: random() * 360.0, s: 0.35 + random() * 0.3, l: 0.5 };
        let chroma = hex_to_oklch(&hsl_to_hex(hsl)).map(|o| o.c).unwrap_or(0.1);
        return CoverColor { h: hsl.h, s: hsl.s, l: hsl.l, chroma };
    }
    *parsed.iter().find(|c| cover_color_score(**c) > 0.012).unwrap_or(&parsed[0])
}

fn pick_support_hue(parsed: &[CoverColor], base: CoverColor) -> Option<f64> {
    // Upstream compares object identity (`candidate === base`); the base is
    // always one of the parsed entries (or parsed is empty and there is no
    // support hue), so skipping the first exact-match index is the same cut.
    let base_index = parsed.iter().position(|c| c.h == base.h && c.s == base.s && c.l == base.l && c.chroma == base.chroma);
    parsed
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != base_index)
        .map(|(_, c)| c)
        .find(|candidate| {
            if candidate.chroma < MIN_SUPPORT_CHROMA {
                return false;
            }
            let distance = hue_distance(candidate.h, base.h);
            distance >= MIN_SUPPORT_HUE_DISTANCE && distance <= MAX_SUPPORT_HUE_DISTANCE
        })
        .map(|c| c.h)
}

fn pick_scheme(base_saturation: f64, support_hue: Option<f64>, random: &mut dyn FnMut() -> f64) -> HarmonyScheme {
    if support_hue.is_some() && random() < DUOTONE_CHANCE {
        return HarmonyScheme::Duotone;
    }
    pick_weighted(random, &[
        (HarmonyScheme::Analogous, 3.0),
        (HarmonyScheme::Complementary, 2.0),
        (HarmonyScheme::Split, 2.0),
        (HarmonyScheme::Triadic, 1.5),
        (HarmonyScheme::Monochrome, if base_saturation < MONOCHROME_SATURATION_CEILING { 2.5 } else { 0.0 }),
    ])
}

fn resolve_accent_hue(scheme: HarmonyScheme, base_hue: f64, support_hue: Option<f64>, random: &mut dyn FnMut() -> f64) -> f64 {
    let sign = if random() < 0.5 { -1.0 } else { 1.0 };
    match scheme {
        HarmonyScheme::Duotone => support_hue.unwrap_or(base_hue),
        HarmonyScheme::Analogous => base_hue + sign * (20.0 + random() * 15.0),
        HarmonyScheme::Complementary => base_hue + 150.0 + random() * 30.0,
        HarmonyScheme::Split => base_hue + if sign < 0.0 { 150.0 } else { 210.0 },
        HarmonyScheme::Triadic => base_hue + sign * 120.0,
        HarmonyScheme::Monochrome => base_hue,
    }
}

/// `analyzeCoverPalette`: raw cover swatches into the hue/tone contract.
pub fn analyze_cover_palette(cover_colors: &[String], random: &mut dyn FnMut() -> f64) -> CoverPalette {
    let parsed: Vec<CoverColor> = cover_colors.iter().filter_map(|c| read_cover_color(c)).collect();
    let base = pick_base_color(&parsed, random);
    let support_hue = pick_support_hue(&parsed, base);
    let scheme = pick_scheme(base.s, support_hue, random);
    let accent_jitter = if scheme == HarmonyScheme::Monochrome { 0.0 } else { (random() - 0.5) * 16.0 };

    CoverPalette {
        base_hue: normalize_hue(base.h),
        base_saturation: base.s,
        base_lightness: base.l,
        base_chroma: base.chroma,
        accent_hue: normalize_hue(resolve_accent_hue(scheme, base.h, support_hue, random) + accent_jitter),
        scheme,
        tone: pick_weighted(random, &[(PaletteTone::Ink, 3.0), (PaletteTone::Tinted, 4.0), (PaletteTone::Rich, 2.5)]),
    }
}

// --- themeColorRanges.ts ---

pub const PRIMARY_MIN_CONTRAST: f64 = 9.0;
pub const ACCENT_MIN_CONTRAST: f64 = 3.2;
pub const SECONDARY_MIN_CONTRAST: f64 = 4.5;
pub const MIN_BACKGROUND_SATURATION: f64 = 0.04;

type Range = [f64; 2];

struct BackgroundTone {
    dark_lightness: Range,
    dark_saturation: Range,
    light_lightness: Range,
    light_saturation: Range,
}

fn background_tone(tone: PaletteTone) -> BackgroundTone {
    match tone {
        PaletteTone::Ink => BackgroundTone {
            dark_lightness: [0.055, 0.085],
            dark_saturation: [0.10, 0.22],
            light_lightness: [0.940, 0.965],
            light_saturation: [0.05, 0.12],
        },
        PaletteTone::Tinted => BackgroundTone {
            dark_lightness: [0.075, 0.110],
            dark_saturation: [0.20, 0.36],
            light_lightness: [0.920, 0.950],
            light_saturation: [0.10, 0.20],
        },
        PaletteTone::Rich => BackgroundTone {
            dark_lightness: [0.095, 0.140],
            dark_saturation: [0.32, 0.50],
            light_lightness: [0.900, 0.935],
            light_saturation: [0.18, 0.30],
        },
    }
}

fn primary_ranges(dark: bool) -> (Range, Range) {
    if dark { ([0.10, 0.30], [0.90, 0.96]) } else { ([0.15, 0.40], [0.10, 0.20]) }
}

fn accent_oklch_ranges(dark: bool) -> (Range, Range) {
    if dark { ([0.74, 0.82], [0.07, 0.13]) } else { ([0.52, 0.60], [0.08, 0.15]) }
}

fn secondary_ranges(_dark: bool) -> (Range, Range) {
    // Both modes share the saturation band; lightness differs.
    ([0.15, 0.45], if _dark { [0.62, 0.76] } else { [0.32, 0.46] })
}

// --- generateBuiltinDualTheme.ts ---

fn between(random: &mut dyn FnMut() -> f64, range: Range) -> f64 {
    range[0] + random() * (range[1] - range[0])
}

/// `lerpHue`: interpolate along the shorter arc.
fn lerp_hue(from: f64, to: f64, amount: f64) -> f64 {
    let delta = ((to - from + 540.0) % 360.0) - 180.0;
    normalize_hue(from + delta * amount)
}

fn build_background_color(dark: bool, palette: &CoverPalette, random: &mut dyn FnMut() -> f64) -> String {
    let tone = background_tone(palette.tone);
    let lightness_range = if dark { tone.dark_lightness } else { tone.light_lightness };
    let saturation_range = if dark { tone.dark_saturation } else { tone.light_saturation };
    // A washed-out cover should not force a washed-out ground, but it should
    // still read calmer.
    let cover_weight = 0.55 + 0.45 * clamp01(palette.base_saturation / 0.7);
    hsl_to_hex(Hsl {
        h: palette.base_hue,
        s: MIN_BACKGROUND_SATURATION.max(between(random, saturation_range) * cover_weight),
        l: between(random, lightness_range),
    })
}

const VIVID_COVER_CHROMA: f64 = 0.2;
const AMBER_HUE: f64 = 70.0;
const GREEN_HUE: f64 = 150.0;
const YELLOW_SPLIT_HUE: f64 = 118.0;
const DARK_HUE_PULL: f64 = 0.75;
const MIN_ACCENT_SECONDARY_DISTANCE: f64 = 0.07;
const NEUTRAL_SECONDARY_SATURATION: f64 = 0.04;

/// Theme hues are HSL degrees; the accent is solved in OKLCH, so read the
/// hue's OKLCH angle off a fully saturated sample of it.
fn to_oklch_hue(hsl_hue: f64) -> f64 {
    hex_to_oklch(&hsl_to_hex(Hsl { h: hsl_hue, s: 0.9, l: 0.5 })).map(|o| o.h).unwrap_or(hsl_hue)
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let progress = clamp01((value - edge0) / (edge1 - edge0));
    progress * progress * (3.0 - 2.0 * progress)
}

/// `steerHueForDarkAccent`: yellow–chartreuse hues cannot go dark and stay
/// themselves; lean them to amber/green.
fn steer_hue_for_dark_accent(hue: f64) -> f64 {
    if hue < YELLOW_SPLIT_HUE {
        hue + (AMBER_HUE - hue) * DARK_HUE_PULL * smoothstep(78.0, 92.0, hue)
    } else {
        hue + (GREEN_HUE - hue) * DARK_HUE_PULL * (1.0 - smoothstep(134.0, 148.0, hue))
    }
}

fn build_accent_color(dark: bool, palette: &CoverPalette, background_color: &str, primary_color: &str, random: &mut dyn FnMut() -> f64) -> String {
    let (lightness_range, chroma_range) = accent_oklch_ranges(dark);
    let lightness = between(random, lightness_range);
    let vividness = clamp01(palette.base_chroma / VIVID_COVER_CHROMA);
    let chroma = (chroma_range[0] + (chroma_range[1] - chroma_range[0]) * vividness) * between(random, [0.9, 1.05]);

    let solve = |hsl_hue: f64| {
        let oklch_hue = to_oklch_hue(hsl_hue);
        adjust_oklch_lightness_for_contrast_default(
            Oklch { l: lightness, c: chroma, h: if !dark { steer_hue_for_dark_accent(oklch_hue) } else { oklch_hue } },
            background_color,
            ACCENT_MIN_CONTRAST,
        )
    };

    let accent = solve(palette.accent_hue);
    // A monochrome/analogous accent can land on top of the primary text color;
    // rotate it away.
    let collides = hue_distance(palette.accent_hue, palette.base_hue) < 15.0 && contrast_ratio(&accent, primary_color) < 1.3;
    if collides { solve(normalize_hue(palette.accent_hue + 40.0)) } else { accent }
}

#[derive(Clone, Debug)]
pub struct ModeTheme {
    pub background_color: String,
    pub primary_color: String,
    pub accent_color: String,
    pub secondary_color: String,
    /// Emotion word colors — upstream `Theme.wordColors`, shared across both
    /// modes (they describe the song, not the surface). Empty for generated
    /// themes: only the AI service and manual theme-park editing produce
    /// them upstream (buildBuiltinDualTheme leaves them empty).
    pub word_colors: Vec<folia_core::WordColor>,
    /// Lucide lyric icon names — upstream `Theme.lyricsIcons`, same shared
    /// semantics. Names are kept verbatim; icon rendering is a later surface.
    pub lyrics_icons: Vec<String>,
    /// The AI's reading of the song — upstream `Theme.description`.
    pub description: String,
}

/// The built-in default preset pair — upstream services/baseThemes.ts
/// verbatim (Midnight Default zinc / Daylight Default stone). This is the
/// theme bgMode 'default' resolves to: never cover-derived.
/// The AI-source fallback pair — upstream themeSanitizer.ts
/// FALLBACK_AI_DUAL_THEME verbatim. bgMode 'ai' resolves to this while no
/// per-song theme has ever been applied.
pub fn fallback_ai_dual_theme() -> DualTheme {
    DualTheme {
        light: ModeTheme {
            background_color: "#ffffff".to_string(),
            primary_color: "#111827".to_string(),
            accent_color: "#2563eb".to_string(),
            secondary_color: "#475569".to_string(),
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: String::new(),
        },
        dark: ModeTheme {
            background_color: "#0f172a".to_string(),
            primary_color: "#f8fafc".to_string(),
            accent_color: "#7dd3fc".to_string(),
            secondary_color: "#cbd5e1".to_string(),
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: String::new(),
        },
    }
}

pub fn base_dual_theme() -> DualTheme {
    DualTheme {
        light: ModeTheme {
            background_color: "#f5f5f4".to_string(),
            primary_color: "#1c1917".to_string(),
            accent_color: "#ea580c".to_string(),
            secondary_color: "#44403c".to_string(),
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: String::new(),
        },
        dark: ModeTheme {
            background_color: "#09090b".to_string(),
            primary_color: "#f4f4f5".to_string(),
            accent_color: "#f4f4f5".to_string(),
            secondary_color: "#71717a".to_string(),
            word_colors: Vec::new(),
            lyrics_icons: Vec::new(),
            description: String::new(),
        },
    }
}

#[derive(Clone, Debug)]
pub struct DualTheme {
    pub light: ModeTheme,
    pub dark: ModeTheme,
}

fn build_mode_theme(dark: bool, palette: &CoverPalette, random: &mut dyn FnMut() -> f64) -> ModeTheme {
    let background_color = build_background_color(dark, palette, random);

    let (sat_range, light_range) = primary_ranges(dark);
    let primary_color = adjust_lightness_for_contrast_default(
        &hsl_to_hex(Hsl {
            h: palette.base_hue,
            s: between(random, sat_range),
            l: between(random, light_range),
        }),
        &background_color,
        PRIMARY_MIN_CONTRAST,
    );

    let accent_color = build_accent_color(dark, palette, &background_color, &primary_color, random);

    let (sec_sat, sec_light) = secondary_ranges(dark);
    let secondary_hue = lerp_hue(palette.base_hue, palette.accent_hue, 0.2 + random() * 0.4);
    let build_secondary = |saturation: f64, lightness: f64, random: &mut dyn FnMut() -> f64| {
        let _ = random;
        adjust_lightness_for_contrast_default(
            &hsl_to_hex(Hsl { h: secondary_hue, s: saturation, l: lightness }),
            &background_color,
            SECONDARY_MIN_CONTRAST,
        )
    };
    let secondary_lightness = between(random, sec_light);
    let mut secondary_color = build_secondary(between(random, sec_sat), secondary_lightness, random);

    // Muted cover / monochrome scheme: the secondary can meet the accent.
    // Drop to near-neutral first; if it still meets, also move it to the dark
    // end of its band.
    if oklab_distance_hex(&secondary_color, &accent_color) < MIN_ACCENT_SECONDARY_DISTANCE {
        secondary_color = build_secondary(NEUTRAL_SECONDARY_SATURATION, secondary_lightness, random);
        if oklab_distance_hex(&secondary_color, &accent_color) < MIN_ACCENT_SECONDARY_DISTANCE {
            secondary_color = build_secondary(NEUTRAL_SECONDARY_SATURATION, sec_light[0], random);
        }
    }

    ModeTheme {
        background_color,
        primary_color,
        accent_color,
        secondary_color,
        word_colors: Vec::new(),
        lyrics_icons: Vec::new(),
        description: String::new(),
    }
}

/// `generateBuiltinDualTheme`. The name/description pickers run even though
/// the strings are cosmetic: they consume randomness mid-stream upstream, and
/// skipping them would shift every later draw.
pub fn generate_builtin_dual_theme(cover_colors: &[String], random: &mut dyn FnMut() -> f64) -> DualTheme {
    let palette = analyze_cover_palette(cover_colors, random);
    let _names = crate::themenames::pick_builtin_theme_names(&palette, random);
    let _descriptions = crate::themenames::pick_builtin_theme_descriptions(&palette, random);
    DualTheme {
        light: build_mode_theme(false, &palette, random),
        dark: build_mode_theme(true, &palette, random),
    }
}
