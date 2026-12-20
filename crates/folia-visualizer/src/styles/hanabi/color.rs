// Original hanabi/color.ts: the fireworks palette — preset PaletteRoles (Japanese-PV flat
// saturated colours, firework colours against the night sky) x theme colours x colorMode.
// Glyph colours over blocks pick by luminance, and blocks push their lightness until the
// contrast suffices. Colours are 0xRRGGBB integers as in the original.

use super::types::PaletteRole;

pub type Rgb = [f64; 3];

pub fn rgb_of_hex(hex: u32) -> Rgb {
    [((hex >> 16) & 255) as f64 / 255.0, ((hex >> 8) & 255) as f64 / 255.0, (hex & 255) as f64 / 255.0]
}

pub fn hex_of_rgb(rgb: Rgb) -> u32 {
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(rgb[0]) << 16) | (c(rgb[1]) << 8) | c(rgb[2])
}

// ─── HSL ───────────────────────────────────────────────────────────────

fn to_hsl([r, g, b]: Rgb) -> [f64; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-12 {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if (max - r).abs() < 1e-12 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-12 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

fn to_rgb([h, s, l]: [f64; 3]) -> Rgb {
    if s.abs() < 1e-12 {
        return [l, l, l];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let x = if t < 0.0 {
            t + 1.0
        } else if t > 1.0 {
            t - 1.0
        } else {
            t
        };
        if x < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * x;
        }
        if x < 1.0 / 2.0 {
            return q;
        }
        if x < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - x) * 6.0;
        }
        p
    };
    [channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0)]
}

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Rotate hue the short way toward target by amount.
fn mix_hue(from: f64, to: f64, amount: f64) -> f64 {
    let mut delta = to - from;
    if delta > 0.5 {
        delta -= 1.0;
    }
    if delta < -0.5 {
        delta += 1.0;
    }
    (from + delta * amount + 1.0) % 1.0
}

/// Push toward firework colour: saturation at least `sat`, lightness inside [minL, maxL].
fn vivid(hex: u32, sat: f64, min_l: f64, max_l: f64) -> u32 {
    let [h, s, l] = to_hsl(rgb_of_hex(hex));
    // Greys (no hue) stay grey, only lifting lightness.
    let saturation = if s < 0.05 { s } else { s.max(sat) };
    hex_of_rgb(to_rgb([h, saturation, l.clamp(min_l, max_l)]))
}

// ─── Contrast ───────────────────────────────────────────────────────────

fn linear(v: f64) -> f64 {
    if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

pub fn relative_luminance(hex: u32) -> f64 {
    let [r, g, b] = rgb_of_hex(hex);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

pub fn contrast_ratio(a: u32, b: u32) -> f64 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Dark ink over blocks: deep plum-purple, softer than pure black, the same colour as the
/// collage pieces' text.
pub const DARK_INK: u32 = 0x2b1f3d;
pub const LIGHT_INK: u32 = 0xffffff;
/// Minimum contrast between a block and its glyph colour.
pub const MIN_BLOCK_CONTRAST: f64 = 3.2;

/// Push the block's lightness away from the ink until the contrast suffices (at most to the end).
fn separate(block: u32, ink: u32) -> u32 {
    if contrast_ratio(block, ink) >= MIN_BLOCK_CONTRAST {
        return block;
    }
    let [h, s, l] = to_hsl(rgb_of_hex(block));
    let darker = relative_luminance(ink) > 0.5;
    for step in 1..=20 {
        let next =
            hex_of_rgb(to_rgb([h, s, clamp01(if darker { l - step as f64 * 0.04 } else { l + step as f64 * 0.04 })]));
        if contrast_ratio(next, ink) >= MIN_BLOCK_CONTRAST {
            return next;
        }
    }
    if darker { 0x000000 } else { 0xffffff }
}

/// Push color's lightness away from `against` (hue/saturation fixed) until contrast reaches
/// min; try both directions, first to suffice wins. Falls back to the better of black/white.
pub fn ensure_contrast(color: u32, against: u32, min: f64) -> u32 {
    if contrast_ratio(color, against) >= min {
        return color;
    }
    let [h, s, l] = to_hsl(rgb_of_hex(color));
    // Bright ground tries darkening first, dark ground brightening.
    let directions: [f64; 2] = if relative_luminance(against) > 0.18 { [-1.0, 1.0] } else { [1.0, -1.0] };
    for step in 1..=25 {
        for direction in directions {
            let next = hex_of_rgb(to_rgb([h, s, clamp01(l + direction * step as f64 * 0.04)]));
            if contrast_ratio(next, against) >= min {
                return next;
            }
        }
    }
    if contrast_ratio(0x000000, against) >= contrast_ratio(0xffffff, against) { 0x000000 } else { 0xffffff }
}

/// Minimum contrast of the sung colour; flash and flip-back are momentary, so lower.
pub const MIN_SUNG_CONTRAST: f64 = 3.0;
pub const MIN_FLASH_CONTRAST: f64 = 2.0;

/// The ground behind glyphs without a block: paper is the contrasting end against the
/// background, the backdrop is the other end (dark night sky / light background).
pub fn hanabi_backdrop_of(palette: &HanabiPalette) -> u32 {
    if relative_luminance(palette.paper) > 0.5 { 0x0b0d24 } else { 0xf3efe9 }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HanabiPalette {
    pub ink: u32,
    pub paper: u32,
    /// Block colours, cycled by index — roles carry 2..3.
    pub blocks: Vec<u32>,
    /// Spark colours — roles carry 3..5.
    pub sparks: Vec<u32>,
    pub accent: u32,
    pub glow: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct GlyphColors {
    /// The usual glyph colour (block ink / paper white, or the keyword colour).
    pub ink: u32,
    /// The sung-to colour (sing: color), also the underline's colour.
    pub sung: u32,
    /// The flash colour (sing: flash).
    pub flash: u32,
    /// The flip entrance's backside colour.
    pub back: u32,
}

/// A glyph's several colours, all chosen against the block behind it (`under`, or the
/// backdrop without one): the usual colour pushed to sufficient contrast; the sung colour is
/// the first of accent/sparks/glow both contrasted against the block and distinct from the
/// usual colour, else the accent pushed apart. Under "mixed" theming the first block and the
/// accent both come from the theme accent — without this, sung glyphs would turn invisible.
pub fn resolve_glyph_colors(palette: &HanabiPalette, base: u32, under: u32) -> GlyphColors {
    let ink = ensure_contrast(base, under, MIN_SUNG_CONTRAST);
    let mut candidates = vec![palette.accent];
    candidates.extend_from_slice(&palette.sparks);
    candidates.push(palette.glow);
    let sung = candidates
        .iter()
        .copied()
        .find(|color| contrast_ratio(*color, under) >= MIN_SUNG_CONTRAST && contrast_ratio(*color, ink) >= 1.3)
        .unwrap_or_else(|| ensure_contrast(palette.accent, under, MIN_SUNG_CONTRAST));
    GlyphColors {
        ink,
        sung,
        flash: ensure_contrast(palette.glow, under, MIN_FLASH_CONTRAST),
        back: ensure_contrast(palette.sparks.first().copied().unwrap_or(palette.accent), under, MIN_FLASH_CONTRAST),
    }
}

// ─── The vivid role palettes ────────────────────────────────────────────

#[derive(Debug, Clone)]
struct RoleColors {
    blocks: Vec<u32>,
    sparks: Vec<u32>,
    accent: u32,
    glow: u32,
}

fn role_colors(role: PaletteRole) -> RoleColors {
    match role {
        // Night sky: navy, peach-red, violet blocks; gold, pink, aqua sparks.
        PaletteRole::Night => RoleColors {
            blocks: vec![0x1d2b7a, 0xd62f74, 0x5b3cc4],
            sparks: vec![0xffd166, 0xff6fa5, 0x7bdff2, 0xffffff, 0xb79cff],
            accent: 0xffd166,
            glow: 0xffe3a3,
        },
        // Festival: vermilion, lapis, persimmon.
        PaletteRole::Festival => RoleColors {
            blocks: vec![0xe60033, 0x1e50a2, 0xd9480f],
            sparks: vec![0xffcc1a, 0xff3355, 0x3cc8ff, 0x6dff9a, 0xffffff],
            accent: 0xffc400,
            glow: 0xffa24a,
        },
        // Pastel: sakura pink, sky blue, lemon.
        PaletteRole::Pastel => RoleColors {
            blocks: vec![0xff9ec0, 0x8fd8ff, 0xfff08a],
            sparks: vec![0xffc4e1, 0xa8e8ff, 0xfff5b0, 0xd4bfff],
            accent: 0xff7fb2,
            glow: 0xfff0f6,
        },
        // Mono: paper white and greys, ink glyphs, sparks warm white.
        PaletteRole::Mono => RoleColors {
            blocks: vec![0xf4f1ea, 0xc9c3b3],
            sparks: vec![0xffffff, 0xe8e2d0, 0xfff3d6],
            accent: 0xffffff,
            glow: 0xfff7e6,
        },
        // Gold: yamabuki and pale gold, a golden crown.
        PaletteRole::Gold => RoleColors {
            blocks: vec![0xf2b01e, 0xffd970, 0xfff1c9],
            sparks: vec![0xffd36e, 0xffae3b, 0xfff1c1, 0xff8a3d],
            accent: 0xffc94a,
            glow: 0xffcf70,
        },
        // Neon: magenta, cyan, violet.
        PaletteRole::Neon => RoleColors {
            blocks: vec![0xff2bd6, 0x00e5ff, 0x7a2cff],
            sparks: vec![0xff2bd6, 0x00f0ff, 0xb8ff1f, 0xffffff, 0x8f6bff],
            accent: 0x00f0ff,
            glow: 0xff6bf0,
        },
        // Sakura: peach pink and white.
        PaletteRole::Sakura => RoleColors {
            blocks: vec![0xff5f9e, 0xfff4f8, 0xffb8d2],
            sparks: vec![0xffb7d5, 0xffffff, 0xff6fae, 0xffe0ec],
            accent: 0xff4f93,
            glow: 0xffd6e8,
        },
        // Kawaii: bubblegum pink, sky blue, lemon yellow blocks with pastel sparks.
        PaletteRole::Kawaii => RoleColors {
            blocks: vec![0xff7eb6, 0x7fd8ff, 0xffe066],
            sparks: vec![0xffb3d9, 0xa0f0ff, 0xfff3a0, 0xd9b8ff, 0xffffff],
            accent: 0xff5fa2,
            glow: 0xffd1e8,
        },
        // Ocean: ultramarine, turquoise, white.
        PaletteRole::Ocean => RoleColors {
            blocks: vec![0x0a5cff, 0x00c2b8, 0xeaf6ff],
            sparks: vec![0x5ce1ff, 0x2bffd5, 0xffffff, 0x4d86ff],
            accent: 0x5ce1ff,
            glow: 0xa8f0ff,
        },
    }
}

/// Theme colours into the same structure: blocks use primary/accent/secondary, sparks their
/// brightened saturated versions. Takes pre-parsed 0xRRGGBB theme colours.
fn theme_colors(primary: u32, accent: u32, secondary: u32) -> RoleColors {
    let spark = |hex: u32| vivid(hex, 0.6, 0.58, 0.8);
    RoleColors {
        blocks: vec![vivid(accent, 0.55, 0.3, 0.7), vivid(primary, 0.45, 0.25, 0.75), vivid(secondary, 0.5, 0.3, 0.7)],
        sparks: vec![spark(accent), spark(primary), spark(secondary), 0xffffff],
        accent: spark(accent),
        glow: vivid(accent, 0.5, 0.75, 0.88),
    }
}

/// Theme accents under this saturation (grey, black-and-white themes) don't enter blocks or
/// sparks: grey blocks can't hold the picture and vanish on light grounds.
const MIX_MIN_SATURATION: f64 = 0.2;

/// mixed: vivid hues rotate 40% toward the theme accent; the first block uses the theme
/// accent directly (grey accents keep the preset's own colours).
fn mix_colors(role: RoleColors, theme_accent: u32, primary: u32, secondary: u32) -> RoleColors {
    let target = to_hsl(rgb_of_hex(theme_accent));
    if target[1] < MIX_MIN_SATURATION {
        return role;
    }
    let themed = theme_colors(primary, theme_accent, secondary);
    let lean = |hex: u32| {
        let [h, s, l] = to_hsl(rgb_of_hex(hex));
        if s < 0.05 {
            return hex;
        }
        hex_of_rgb(to_rgb([mix_hue(h, target[0], 0.4), s, l]))
    };
    RoleColors {
        blocks: [themed.blocks[0]].into_iter().chain(role.blocks[1..].iter().map(|hex| lean(*hex))).collect(),
        sparks: [themed.sparks[0]].into_iter().chain(role.sparks[1..].iter().map(|hex| lean(*hex))).collect(),
        accent: themed.accent,
        glow: lean(role.glow),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// The preset role colours as they are.
    Vivid,
    /// Everything derived from the theme.
    Theme,
    /// Role hues leaning toward the theme accent.
    Mixed,
}

/// One shot's palette. paper contrasts with the background (paper white on dark, ink on
/// light); ink picks whichever of the two has the better worst-case contrast against all
/// blocks, then blocks failing the contrast push lighter/darker.
#[allow(clippy::too_many_arguments)]
pub fn resolve_palette(
    role: PaletteRole,
    primary: u32,
    accent: u32,
    secondary: u32,
    background: u32,
    color_mode: ColorMode,
) -> HanabiPalette {
    let base = role_colors(role);
    let colors = match color_mode {
        ColorMode::Theme => theme_colors(primary, accent, secondary),
        ColorMode::Mixed => mix_colors(base, accent, primary, secondary),
        ColorMode::Vivid => base,
    };
    let paper = if relative_luminance(background) > 0.4 { DARK_INK } else { LIGHT_INK };
    let worst = |ink: u32| colors.blocks.iter().map(|block| contrast_ratio(*block, ink)).fold(f64::INFINITY, f64::min);
    let ink = if worst(DARK_INK) >= worst(LIGHT_INK) { DARK_INK } else { LIGHT_INK };
    HanabiPalette {
        ink,
        paper,
        blocks: colors.blocks.iter().map(|block| separate(*block, ink)).collect(),
        sparks: colors.sparks.clone(),
        accent: colors.accent,
        glow: colors.glow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_orders_black_white() {
        assert!(relative_luminance(0xffffff) > 0.9);
        assert!(relative_luminance(0x000000) < 0.01);
    }

    #[test]
    fn contrast_black_white_is_21() {
        let ratio = contrast_ratio(0x000000, 0xffffff);
        assert!((ratio - 21.0).abs() < 0.1, "wcag: {ratio}");
    }

    #[test]
    fn ensure_contrast_reaches_the_target() {
        // Same colour on itself has contrast 1 — must be pushed apart.
        let fixed = ensure_contrast(0x808080, 0x808080, 3.0);
        assert!(contrast_ratio(fixed, 0x808080) >= 3.0, "pushed: {fixed:x}");
    }

    #[test]
    fn palette_blocks_contrast_their_ink() {
        let palette = resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid);
        for block in palette.blocks {
            assert!(
                contrast_ratio(block, palette.ink) >= MIN_BLOCK_CONTRAST - 0.01,
                "block {block:x} vs ink {:x}: {}",
                palette.ink,
                contrast_ratio(block, palette.ink)
            );
        }
    }

    #[test]
    fn sung_colour_differs_from_ink_under_mixed() {
        // The original's motivating case: mixed mode where accent == first block colour.
        let palette = resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Mixed);
        let under = palette.blocks[0];
        let colors = resolve_glyph_colors(&palette, palette.ink, under);
        assert!(contrast_ratio(colors.sung, under) >= MIN_SUNG_CONTRAST - 0.01, "sung visible over the block");
        assert!(contrast_ratio(colors.sung, colors.ink) >= 1.3 - 0.01, "sung distinct from ink");
    }

    #[test]
    fn backdrop_is_the_dark_end_for_light_paper() {
        let palette = resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid);
        assert_eq!(hanabi_backdrop_of(&palette), 0x0b0d24, "night sky behind block-less glyphs");
    }

    #[test]
    fn grey_theme_keeps_preset_under_mixed() {
        let vivid_palette =
            resolve_palette(PaletteRole::Festival, 0x888888, 0x808080, 0x888888, 0x000000, ColorMode::Vivid);
        let mixed = resolve_palette(PaletteRole::Festival, 0x888888, 0x808080, 0x888888, 0x000000, ColorMode::Mixed);
        assert_eq!(vivid_palette.sparks, mixed.sparks, "grey accents keep preset sparks");
    }
}
