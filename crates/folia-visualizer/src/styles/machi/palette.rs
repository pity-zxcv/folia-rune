// Port of machi/engine/palette.ts — theme → the town's palette. The base (deep blue-grey
// night, warm amber lamps) is a fixed art direction; the theme only pushes it within limits:
// brand triad, screen text, LED, neon, vending machines and products use the theme colours,
// sky and warm light shift hue just a little. Pure functions, colours are `#rrggbb` exactly
// as in the original; the runtime interpolates them onto materials and lights.

use crate::color_math::{
    Hsl, adjust_lightness_for_contrast, get_contrast_ratio, get_hue_distance, get_relative_luminance, hex_to_hsl,
    hsl_to_hex, mix_hex_colors, normalize_hue,
};
use crate::seed_hash::hash_seed;

/// Above this background luminance the theme counts as light (ad screens go white-backed).
pub const MACHI_LIGHT_THEME_LUMINANCE: f64 = 0.4;
/// Minimum contrast of screen text against the screen base.
pub const MACHI_BOARD_MIN_CONTRAST: f64 = 4.5;
/// Below this saturation a colour counts as colourless (the default theme's accent is grey).
const CHROMATIC_SATURATION: f64 = 0.22;

/// Convenience store chain liveries picked by seed when the theme is achromatic.
const CLASSIC_BRAND_TRIADS: [[&str; 3]; 5] = [
    ["#f0781e", "#f4f1ea", "#1f9a52"],
    ["#2f6fd6", "#f4f1ea", "#58b8ea"],
    ["#1d9a63", "#f4f1ea", "#2d6cc0"],
    ["#e2402f", "#f4f1ea", "#f2b520"],
    ["#7a4fd0", "#f4f1ea", "#f07fae"],
];

const PRODUCT_FALLBACK: [&str; 8] =
    ["#e85d4a", "#f2c14e", "#4fa3d8", "#7ccf7a", "#f08cc0", "#f4f1ea", "#9b7be0", "#ff9d4d"];

/// The fixed art direction: the night's palette before the theme pushes it.
pub mod art {
    pub const SKY_TOP: &str = "#0e1524";
    pub const SKY_BOTTOM: &str = "#26324a";
    pub const ASPHALT: &str = "#2a303c";
    pub const ROAD_PAINT: &str = "#c9d1dc";
    pub const CONCRETE: &str = "#4b5363";
    pub const CURB: &str = "#5f6878";
    pub const PLINTH_TOP: &str = "#20242c";
    pub const PLINTH_MID: &str = "#3d3a36";
    pub const PLINTH_LOW: &str = "#2b2622";
    pub const PLINTH_TRIM: &str = "#15171c";
    pub const GLASS: &str = "#9cc3e6";
    pub const METAL: &str = "#8a94a1";
    pub const DARK_METAL: &str = "#383e49";
    pub const POLE: &str = "#979ca4";
    pub const RUBBER: &str = "#1c1f26";
    pub const WIRE: &str = "#11141a";
    pub const CAUTION: &str = "#e7b42e";
    pub const STOP_RED: &str = "#c7302b";
    pub const HEMI_SKY: &str = "#3a4b6c";
    pub const HEMI_GROUND: &str = "#141923";
    pub const MOON: &str = "#9cb3dc";
    pub const SKY_TOP_DUSK: &str = "#2c2f5c";
    pub const SKY_BOTTOM_DUSK: &str = "#e58a62";
    pub const HEMI_SKY_DUSK: &str = "#8b79a6";
    pub const HEMI_GROUND_DUSK: &str = "#30262a";
    pub const MOON_DUSK: &str = "#ffae78";
    pub const SKY_TOP_DAY: &str = "#4d8bd4";
    pub const SKY_BOTTOM_DAY: &str = "#cde4f2";
    pub const HEMI_SKY_DAY: &str = "#bcd6ee";
    pub const HEMI_GROUND_DAY: &str = "#5f5b52";
    pub const MOON_DAY: &str = "#fff0da";
    pub const INTERIOR_LIGHT: &str = "#ffc887";
    pub const STREET_LIGHT: &str = "#ffe4b8";
    pub const VENDING_LIGHT: &str = "#d4ebff";
    pub const GOLD: &str = "#ffc861";
}

fn clamp_range(value: f64, min: f64, max: f64) -> f64 {
    value.min(max).max(min)
}

fn hsl_of(color: Option<&str>, fallback: &str) -> Hsl {
    color.and_then(hex_to_hsl).unwrap_or_else(|| hex_to_hsl(fallback).unwrap())
}

/// A chromatic theme colour: only saturated enough ones count.
fn is_chromatic(color: Option<&str>) -> bool {
    color.and_then(hex_to_hsl).map(|hsl| hsl.s >= CHROMATIC_SATURATION && hsl.l > 0.08 && hsl.l < 0.94).unwrap_or(false)
}

/// Signage colour: pushed vivid enough, lightness in the band a sign can read at.
pub fn vivid(color: &str, min_saturation: f64, min_lightness: f64, max_lightness: f64) -> String {
    let hsl = hsl_of(Some(color), art::GOLD);
    hsl_to_hex(Hsl { h: hsl.h, s: hsl.s.max(min_saturation), l: clamp_range(hsl.l, min_lightness, max_lightness) })
}

/// Pull base's hue toward `toward` by amount (0..1 along the shortest direction),
/// saturation and lightness untouched.
fn pull_hue(base: &str, toward: &str, amount: f64) -> String {
    let Some(from) = hex_to_hsl(base) else { return base.to_string() };
    let Some(to) = hex_to_hsl(toward) else { return base.to_string() };
    if amount <= 0.0 {
        return base.to_string();
    }
    let distance = get_hue_distance(from.h, to.h);
    let forward = if normalize_hue(from.h + distance) == normalize_hue(to.h) { 1.0 } else { -1.0 };
    hsl_to_hex(Hsl { h: normalize_hue(from.h + forward * distance * amount), s: from.s, l: from.l })
}

/// Dark anchors (sky, asphalt): shift hue toward the theme background by at most 25% —
/// the more chromatic the background, the more the shift. Lightness untouched.
fn tint_dark(base: &str, theme_background: &str) -> String {
    let Some(background) = hex_to_hsl(theme_background) else { return base.to_string() };
    if background.s < 0.08 {
        return base.to_string();
    }
    pull_hue(base, theme_background, (background.s * 0.45).min(0.25))
}

/// Upstream seedIndex interpolates the raw seed (`string | number`) into the hash key.
pub fn seed_index(seed: &str, salt: &str, length: usize) -> usize {
    (hash_seed(&format!("{seed}:{salt}")) as usize) % length
}

/// The shared palette. Everything keyed like the original so scene resolvers read the same.
pub struct MachiPalette {
    pub sky_top: String,
    pub sky_bottom: String,
    pub fog: String,
    pub hemi_sky: String,
    pub hemi_ground: String,
    pub moon: String,
    pub sky_top_dusk: String,
    pub sky_bottom_dusk: String,
    pub hemi_sky_dusk: String,
    pub hemi_ground_dusk: String,
    pub moon_dusk: String,
    pub sky_top_day: String,
    pub sky_bottom_day: String,
    pub hemi_sky_day: String,
    pub hemi_ground_day: String,
    pub moon_day: String,
    pub asphalt: String,
    pub road_paint: String,
    pub concrete: String,
    pub curb: String,
    pub plinth_top: String,
    pub plinth_mid: String,
    pub plinth_low: String,
    pub plinth_trim: String,
    pub glass: String,
    pub metal: String,
    pub dark_metal: String,
    pub pole: String,
    pub rubber: String,
    pub wire: String,
    pub caution: String,
    pub stop_red: String,
    pub interior_light: String,
    pub street_light: String,
    pub vending_light: String,
    pub brand: [String; 3],
    pub sign_base: String,
    pub sign_text: String,
    pub board_base: String,
    pub board_unlit: String,
    pub board_lit: String,
    pub board_is_light: bool,
    pub led: String,
    pub neon: String,
    pub vending_body: String,
    pub vending_accent: String,
    pub products: Vec<String>,
}

/// What the palette needs from the theme, already hex-shaped (the Rust Theme keeps Rgb
/// structs; the caller converts once). `word_colors` is the chromatic keyword pool.
pub struct PaletteTheme {
    pub background: String,
    pub primary: String,
    pub accent: String,
    pub secondary: String,
    pub word_colors: Vec<String>,
}

impl PaletteTheme {
    pub fn from_theme(theme: &folia_core::Theme) -> Self {
        let hex = |rgb: folia_core::Rgb| format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b);
        PaletteTheme {
            background: hex(theme.background),
            primary: hex(theme.primary),
            accent: hex(theme.accent),
            secondary: hex(theme.secondary),
            word_colors: theme.word_colors.iter().map(|entry| entry.color.clone()).collect(),
        }
    }
}

/// Chromatic candidates in priority order: accent, keyword colours, primary, secondary.
fn chromatic_candidates(theme: &PaletteTheme) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |color: &str| {
        if is_chromatic(Some(color)) {
            out.push(color.to_string());
        }
    };
    push(&theme.accent);
    for color in &theme.word_colors {
        push(color);
    }
    push(&theme.primary);
    push(&theme.secondary);
    out
}

/// The chain-store triad: with theme colours the first and third stripes are vivid theme
/// colours (rotating the first by 150° when there's no second distinct hue), white in the
/// middle; achromatic themes pick a classic livery by seed.
fn resolve_brand(theme: &PaletteTheme, seed: &str) -> [String; 3] {
    let candidates = chromatic_candidates(theme);
    if candidates.is_empty() {
        let triad = CLASSIC_BRAND_TRIADS[seed_index(seed, "brand", CLASSIC_BRAND_TRIADS.len())];
        return [triad[0].to_string(), triad[1].to_string(), triad[2].to_string()];
    }
    let first = vivid(&candidates[0], 0.58, 0.42, 0.62);
    let first_hue = hex_to_hsl(&first).unwrap().h;
    let second = candidates[1..].iter().find(|color| get_hue_distance(hex_to_hsl(color).unwrap().h, first_hue) >= 40.0);
    let third = second
        .map(|color| vivid(color, 0.58, 0.42, 0.62))
        .unwrap_or_else(|| hsl_to_hex(Hsl { h: normalize_hue(first_hue + 150.0), ..hex_to_hsl(&first).unwrap() }));
    [first, "#f4f1ea".to_string(), third]
}

/// The ad screen text: on a dark screen a glowing accent (gold when achromatic); on the
/// light screen the theme colour darkened to contrast.
fn resolve_board(theme: &PaletteTheme, brand: &[String; 3], is_light: bool) -> (String, String, String) {
    let accent_owned;
    let accent = if is_chromatic(Some(&theme.accent)) {
        theme.accent.as_str()
    } else {
        accent_owned = brand[0].clone();
        accent_owned.as_str()
    };
    if is_light {
        let base = "#f3eee4".to_string();
        let lit =
            adjust_lightness_for_contrast(&vivid(accent, 0.62, 0.3, 0.46), &base, MACHI_BOARD_MIN_CONTRAST, 0.02, 50);
        return (base, "#9aa0ab".to_string(), lit);
    }
    let base = mix_hex_colors("#0f1420", &vivid(accent, 0.58, 0.42, 0.62), 0.12);
    let glow = if is_chromatic(Some(&theme.accent)) || is_chromatic(Some(&brand[0])) {
        vivid(accent, 0.62, 0.64, 0.74)
    } else {
        art::GOLD.to_string()
    };
    let lit = adjust_lightness_for_contrast(&glow, &base, MACHI_BOARD_MIN_CONTRAST, 0.02, 50);
    (base, "#6c7384".to_string(), lit)
}

/// Product colours: keyword colours and the brand first, classic candy colours fill to 8.
fn resolve_products(theme: &PaletteTheme, brand: &[String; 3], seed: &str) -> Vec<String> {
    let keyword_colors: Vec<String> = theme
        .word_colors
        .iter()
        .filter(|color| is_chromatic(Some(color)))
        .map(|color| vivid(color, 0.45, 0.45, 0.7))
        .collect();
    let mut pool: Vec<String> = keyword_colors.clone();
    pool.push(brand[0].clone());
    pool.push(brand[2].clone());
    pool.extend(PRODUCT_FALLBACK.iter().map(|c| c.to_string()));
    let offset = seed_index(seed, "products", PRODUCT_FALLBACK.len());
    (0..8)
        .map(|index| {
            if index < keyword_colors.len() + 2 {
                pool[index].clone()
            } else {
                pool[keyword_colors.len() + 2 + ((index + offset) % PRODUCT_FALLBACK.len())].clone()
            }
        })
        .collect()
}

/// Theme → the town's palette. Same theme, seed and scene always resolve identically.
pub fn resolve_palette(theme: &PaletteTheme, seed: &str) -> MachiPalette {
    let background = theme.background.as_str();
    let is_light = get_relative_luminance(background) > MACHI_LIGHT_THEME_LUMINANCE;
    let brand = resolve_brand(theme, seed);
    let (board_base, board_unlit, board_lit) = resolve_board(theme, &brand, is_light);
    let accent = if is_chromatic(Some(&theme.accent)) { theme.accent.clone() } else { brand[0].clone() };
    let sky_top = tint_dark(art::SKY_TOP, background);
    let sky_bottom = tint_dark(art::SKY_BOTTOM, background);
    // Warm light: pulled a little toward the accent, but stays warm and stays bright.
    let interior_hsl =
        hex_to_hsl(&mix_hex_colors(art::INTERIOR_LIGHT, &vivid(&accent, 0.58, 0.42, 0.62), 0.16)).unwrap();
    let interior_light = hsl_to_hex(Hsl { l: interior_hsl.l.max(0.72), ..interior_hsl });
    let sign_text =
        if get_contrast_ratio("#1b1f27", &brand[1]) >= MACHI_BOARD_MIN_CONTRAST { "#1b1f27" } else { "#ffffff" }
            .to_string();
    let vending_hsl = hex_to_hsl(&brand[2]).unwrap();

    MachiPalette {
        fog: sky_bottom.clone(),
        sky_top,
        sky_bottom,
        hemi_sky: tint_dark(art::HEMI_SKY, background),
        hemi_ground: art::HEMI_GROUND.to_string(),
        moon: art::MOON.to_string(),
        sky_top_dusk: tint_dark(art::SKY_TOP_DUSK, background),
        sky_bottom_dusk: art::SKY_BOTTOM_DUSK.to_string(),
        hemi_sky_dusk: art::HEMI_SKY_DUSK.to_string(),
        hemi_ground_dusk: art::HEMI_GROUND_DUSK.to_string(),
        moon_dusk: art::MOON_DUSK.to_string(),
        sky_top_day: tint_dark(art::SKY_TOP_DAY, background),
        sky_bottom_day: art::SKY_BOTTOM_DAY.to_string(),
        hemi_sky_day: art::HEMI_SKY_DAY.to_string(),
        hemi_ground_day: art::HEMI_GROUND_DAY.to_string(),
        moon_day: art::MOON_DAY.to_string(),
        asphalt: tint_dark(art::ASPHALT, background),
        road_paint: art::ROAD_PAINT.to_string(),
        concrete: tint_dark(art::CONCRETE, background),
        curb: art::CURB.to_string(),
        plinth_top: art::PLINTH_TOP.to_string(),
        plinth_mid: art::PLINTH_MID.to_string(),
        plinth_low: art::PLINTH_LOW.to_string(),
        plinth_trim: art::PLINTH_TRIM.to_string(),
        glass: art::GLASS.to_string(),
        metal: art::METAL.to_string(),
        dark_metal: art::DARK_METAL.to_string(),
        pole: art::POLE.to_string(),
        rubber: art::RUBBER.to_string(),
        wire: art::WIRE.to_string(),
        caution: art::CAUTION.to_string(),
        stop_red: art::STOP_RED.to_string(),
        interior_light,
        street_light: art::STREET_LIGHT.to_string(),
        vending_light: art::VENDING_LIGHT.to_string(),
        sign_base: brand[1].clone(),
        sign_text,
        board_base,
        board_unlit,
        board_lit,
        board_is_light: is_light,
        led: vivid(&accent, 0.85, 0.58, 0.66),
        neon: vivid(&accent, 0.75, 0.6, 0.7),
        vending_body: hsl_to_hex(Hsl { s: vending_hsl.s.min(0.62).max(0.35), l: 0.42, ..vending_hsl }),
        vending_accent: vivid(&brand[0], 0.6, 0.48, 0.6),
        products: resolve_products(theme, &brand, seed),
        brand,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey_theme() -> PaletteTheme {
        PaletteTheme {
            background: "#09090b".to_string(),
            primary: "#f4f4f5".to_string(),
            accent: "#f4f4f5".to_string(),
            secondary: "#71717a".to_string(),
            word_colors: vec![],
        }
    }

    #[test]
    fn achromatic_theme_picks_a_classic_livery_by_seed() {
        let palette = resolve_palette(&grey_theme(), "42");
        // The brand middle stripe is always the off-white.
        assert_eq!(palette.brand[1], "#f4f1ea");
        // Deterministic per seed.
        assert_eq!(resolve_palette(&grey_theme(), "42").brand, palette.brand);
        // Seeds diverge across the liveries.
        let picks: std::collections::HashSet<String> =
            (0..12).map(|seed| resolve_palette(&grey_theme(), &seed.to_string()).brand[0].clone()).collect();
        assert!(picks.len() >= 2, "seeds spread across liveries");
    }

    #[test]
    fn chromatic_theme_drives_the_brand() {
        let theme = PaletteTheme {
            background: "#0a0a12".to_string(),
            primary: "#f4f4f5".to_string(),
            accent: "#ff6600".to_string(),
            secondary: "#71717a".to_string(),
            word_colors: vec![],
        };
        let palette = resolve_palette(&theme, "1");
        // The first stripe is the vivid accent.
        let first_hue = hex_to_hsl(&palette.brand[0]).unwrap().h;
        let accent_hue = hex_to_hsl("#ff6600").unwrap().h;
        assert!(get_hue_distance(first_hue, accent_hue) < 12.0, "brand follows accent");
        // LED/neon are vivid accent derivatives.
        assert!(get_hue_distance(hex_to_hsl(&palette.led).unwrap().h, accent_hue) < 12.0);
    }

    #[test]
    fn dark_screen_text_meets_the_contrast_floor() {
        let palette = resolve_palette(&grey_theme(), "7");
        assert!(get_contrast_ratio(&palette.board_lit, &palette.board_base) >= MACHI_BOARD_MIN_CONTRAST - 0.01);
    }

    #[test]
    fn light_theme_flips_the_board_to_white() {
        let mut theme = grey_theme();
        theme.background = "#f5f5f4".to_string();
        theme.accent = "#ea580c".to_string();
        let palette = resolve_palette(&theme, "3");
        assert!(palette.board_is_light);
        assert_eq!(palette.board_base, "#f3eee4");
        assert!(get_contrast_ratio(&palette.board_lit, &palette.board_base) >= MACHI_BOARD_MIN_CONTRAST - 0.01);
    }

    #[test]
    fn products_fill_to_eight() {
        let palette = resolve_palette(&grey_theme(), "5");
        assert_eq!(palette.products.len(), 8);
    }
}
