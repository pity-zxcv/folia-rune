//! Hex-space color math for theme generation, ported line-for-line from
//! Electron `src/utils/themeColorMath.ts` (+ the `parseColorChannels` hex/rgb
//! reader in `colorMix.ts` it depends on).

use crate::oklab::{Oklch, fit_oklch_to_srgb, oklab_distance, oklab_to_srgb, oklch_to_oklab, srgb_to_oklab, srgb_to_oklch};

pub const FALLBACK_THEME_COLOR: &str = "#4f7cff";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn clamp_channel(value: f64) -> f64 {
    value.round().clamp(0.0, 255.0)
}

pub fn normalize_hue(hue: f64) -> f64 {
    ((hue % 360.0) + 360.0) % 360.0
}

/// `parseColorChannels` (colorMix.ts): `#rgb`/`#rrggbb` hex and `rgb()/rgba()`.
/// Anything else fails to parse — upstream's 'passthrough' named colors never
/// occur in theme fields, so the port returns None for them.
pub fn parse_color_channels(value: &str) -> Option<Rgb> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        let parse = |s: &str| u32::from_str_radix(s, 16).ok();
        if hex.len() == 3 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            let b: Vec<char> = hex.chars().collect();
            return Some(Rgb {
                r: parse(&format!("{}{}", b[0], b[0]))? as f64,
                g: parse(&format!("{}{}", b[1], b[1]))? as f64,
                b: parse(&format!("{}{}", b[2], b[2]))? as f64,
            });
        }
        if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(Rgb {
                r: parse(&hex[0..2])? as f64,
                g: parse(&hex[2..4])? as f64,
                b: parse(&hex[4..6])? as f64,
            });
        }
        return None;
    }
    if value.starts_with("rgb(") || value.starts_with("rgba(") {
        let inner = value.strip_prefix("rgba(").or_else(|| value.strip_prefix("rgb("))?;
        let inner = inner.strip_suffix(')')?;
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() >= 3 {
            let r: f64 = parts[0].trim().parse().ok()?;
            let g: f64 = parts[1].trim().parse().ok()?;
            let b: f64 = parts[2].trim().parse().ok()?;
            if r.is_finite() && g.is_finite() && b.is_finite() {
                return Some(Rgb { r, g, b });
            }
        }
    }
    None
}

pub fn parse_theme_color(value: &str) -> Option<Rgb> {
    let channels = parse_color_channels(value)?;
    Some(Rgb { r: clamp_channel(channels.r), g: clamp_channel(channels.g), b: clamp_channel(channels.b) })
}

pub fn rgb_to_hex(rgb: Rgb) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        clamp_channel(rgb.r) as u32,
        clamp_channel(rgb.g) as u32,
        clamp_channel(rgb.b) as u32
    )
}

pub fn rgb_to_hsl(rgb: Rgb) -> Hsl {
    let red = clamp_channel(rgb.r) / 255.0;
    let green = clamp_channel(rgb.g) / 255.0;
    let blue = clamp_channel(rgb.b) / 255.0;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    let lightness = (max + min) / 2.0;
    if delta == 0.0 {
        return Hsl { h: 0.0, s: 0.0, l: lightness };
    }
    let saturation = delta / (1.0 - (2.0 * lightness - 1.0).abs());
    let hue = if max == red {
        ((green - blue) / delta) % 6.0
    } else if max == green {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    };
    Hsl { h: normalize_hue(hue * 60.0), s: clamp01(saturation), l: clamp01(lightness) }
}

pub fn hsl_to_rgb(hsl: Hsl) -> Rgb {
    let hue = normalize_hue(hsl.h);
    let saturation = clamp01(hsl.s);
    let lightness = clamp01(hsl.l);
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let secondary = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let offset = lightness - chroma / 2.0;
    let sector = (hue / 60.0).floor() as i32 % 6;
    let (r, g, b) = match sector {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    Rgb {
        r: clamp_channel((r + offset) * 255.0),
        g: clamp_channel((g + offset) * 255.0),
        b: clamp_channel((b + offset) * 255.0),
    }
}

pub fn hex_to_hsl(color: &str) -> Option<Hsl> {
    parse_theme_color(color).map(rgb_to_hsl)
}

pub fn hsl_to_hex(hsl: Hsl) -> String {
    rgb_to_hex(hsl_to_rgb(hsl))
}

/// `mixHexColors`: linear RGB blend in hex space.
pub fn mix_hex_colors(from: &str, to: &str, amount: f64) -> String {
    let start = parse_theme_color(from);
    let end = parse_theme_color(to);
    let (Some(start), Some(end)) = (start, end) else {
        return rgb_to_hex(
            end.or(start)
                .or_else(|| parse_theme_color(FALLBACK_THEME_COLOR))
                .unwrap_or(Rgb { r: 0.0, g: 0.0, b: 0.0 }),
        );
    };
    let ratio = clamp01(amount);
    rgb_to_hex(Rgb {
        r: start.r + (end.r - start.r) * ratio,
        g: start.g + (end.g - start.g) * ratio,
        b: start.b + (end.b - start.b) * ratio,
    })
}

pub fn relative_luminance(color: &str) -> f64 {
    let Some(parsed) = parse_theme_color(color) else { return 0.0 };
    let transform = |channel: f64| {
        let normalized = channel / 255.0;
        if normalized <= 0.03928 { normalized / 12.92 } else { ((normalized + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * transform(parsed.r) + 0.7152 * transform(parsed.g) + 0.0722 * transform(parsed.b)
}

pub fn contrast_ratio(foreground: &str, background: &str) -> f64 {
    let a = relative_luminance(foreground);
    let b = relative_luminance(background);
    let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

pub fn hue_distance(a: f64, b: f64) -> f64 {
    let distance = (normalize_hue(a) - normalize_hue(b)).abs();
    distance.min(360.0 - distance)
}

/// `adjustLightnessForContrast`: walk lightness away from the background until
/// the contrast floor is met; best candidate when unreachable.
pub fn adjust_lightness_for_contrast(color: &str, background: &str, min_ratio: f64, step: f64, max_steps: u32) -> String {
    let Some(hsl) = hex_to_hsl(color) else { return color.to_owned() };
    let direction = if relative_luminance(background) > 0.35 { -1.0 } else { 1.0 };
    let mut best_color = hsl_to_hex(hsl);
    let mut best_ratio = contrast_ratio(&best_color, background);
    for index in 0..=max_steps {
        let lightness = clamp01(hsl.l + direction * step * index as f64);
        let candidate = hsl_to_hex(Hsl { l: lightness, ..hsl });
        let ratio = contrast_ratio(&candidate, background);
        if ratio > best_ratio {
            best_ratio = ratio;
            best_color = candidate.clone();
        }
        if ratio >= min_ratio {
            return candidate;
        }
        if index > 0 && (lightness == 0.0 || lightness == 1.0) {
            break;
        }
    }
    best_color
}

pub fn hex_to_oklch(color: &str) -> Option<Oklch> {
    let parsed = parse_theme_color(color)?;
    Some(srgb_to_oklch(parsed.r, parsed.g, parsed.b))
}

/// Perceptual distance (ΔE in OKLab) between two theme colours; infinite when
/// one does not parse.
pub fn oklab_distance_hex(from: &str, to: &str) -> f64 {
    match (parse_theme_color(from), parse_theme_color(to)) {
        (Some(a), Some(b)) => oklab_distance(srgb_to_oklab(a.r, a.g, a.b), srgb_to_oklab(b.r, b.g, b.b)),
        _ => f64::INFINITY,
    }
}

/// Hex for an OKLCH colour; chroma sRGB cannot show is lowered, hue and
/// lightness kept.
pub fn oklch_to_hex(color: Oklch) -> String {
    let fitted = fit_oklch_to_srgb(color);
    let [r, g, b] = oklab_to_srgb(oklch_to_oklab(fitted));
    rgb_to_hex(Rgb { r, g, b })
}

/// `adjustOklchLightnessForContrast`: the OKLCH counterpart — perceptual
/// lightness walks away from the background, chroma re-fitted every step.
pub fn adjust_oklch_lightness_for_contrast(color: Oklch, background: &str, min_ratio: f64, step: f64, max_steps: u32) -> String {
    let direction = if relative_luminance(background) > 0.35 { -1.0 } else { 1.0 };
    let mut best_color = oklch_to_hex(color);
    let mut best_ratio = contrast_ratio(&best_color, background);
    for index in 0..=max_steps {
        let lightness = clamp01(color.l + direction * step * index as f64);
        let candidate = oklch_to_hex(Oklch { l: lightness, ..color });
        let ratio = contrast_ratio(&candidate, background);
        if ratio > best_ratio {
            best_ratio = ratio;
            best_color = candidate.clone();
        }
        if ratio >= min_ratio {
            return candidate;
        }
        if index > 0 && (lightness == 0.0 || lightness == 1.0) {
            break;
        }
    }
    best_color
}

/// Upstream call sites use the default step/maxSteps — expose them exactly.
pub fn adjust_lightness_for_contrast_default(color: &str, background: &str, min_ratio: f64) -> String {
    adjust_lightness_for_contrast(color, background, min_ratio, 0.02, 50)
}

pub fn adjust_oklch_lightness_for_contrast_default(color: Oklch, background: &str, min_ratio: f64) -> String {
    adjust_oklch_lightness_for_contrast(color, background, min_ratio, 0.01, 100)
}

// ---- themeEditorPalette.ts ----
// Shared swatch helpers for the theme editors: hex input normalization and the
// recommended-colors strip (cover palette first, then the theme's own eight).

/// 12 at most (RECOMMENDED_COLOR_LIMIT).
pub const RECOMMENDED_COLOR_LIMIT: usize = 12;

fn is_hex_digit(c: char) -> bool {
    c.is_ascii_hexdigit()
}

/// `normalizePaletteColor` verbatim: `#rgb` or `#rrggbb` only, case-insensitive,
/// output lowercase with the short form expanded.
pub fn normalize_palette_color(color: &str) -> Option<String> {
    let trimmed = color.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.chars().all(is_hex_digit) {
        return None;
    }
    let lower = hex.to_lowercase();
    match lower.len() {
        3 => Some(format!("#{}", lower.chars().map(|c| format!("{c}{c}")).collect::<String>())),
        6 => Some(format!("#{lower}")),
        _ => None,
    }
}

/// `collectThemeColors` order verbatim: light bg/primary/accent/secondary then dark.
pub fn collect_theme_colors(theme: &serde_json::Value) -> Vec<String> {
    let mut colors = Vec::new();
    for mode in ["light", "dark"] {
        for key in ["backgroundColor", "primaryColor", "accentColor", "secondaryColor"] {
            if let Some(color) = theme.get(mode).and_then(|m| m.get(key)).and_then(serde_json::Value::as_str) {
                colors.push(color.to_owned());
            }
        }
    }
    colors
}

/// `buildRecommendedColors` verbatim: cover colors first so the artwork's own
/// palette stays reachable in one click; dedupe after normalization, cap at 12.
pub fn build_recommended_colors(theme: &serde_json::Value, cover_colors: &[String]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for color in cover_colors.iter().cloned().chain(collect_theme_colors(theme)) {
        let Some(normalized) = normalize_palette_color(&color) else { continue };
        if seen.insert(normalized.clone()) {
            out.push(normalized);
        }
    }
    out.truncate(RECOMMENDED_COLOR_LIMIT);
    out
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    #[test]
    fn normalize_hex() {
        assert_eq!(normalize_palette_color("#ABC").as_deref(), Some("#aabbcc"));
        assert_eq!(normalize_palette_color("  #a1B2c3 ").as_deref(), Some("#a1b2c3"));
        assert_eq!(normalize_palette_color("#abcd"), None, "four digits rejected");
        assert_eq!(normalize_palette_color("red"), None);
        assert_eq!(normalize_palette_color("#ggg"), None);
        assert_eq!(normalize_palette_color(""), None);
    }

    #[test]
    fn recommended_cover_first_deduped_capped() {
        let theme = serde_json::json!({
            "light": {"backgroundColor": "#ffffff", "primaryColor": "#111111", "accentColor": "#AABBCC", "secondaryColor": "#dddddd"},
            "dark": {"backgroundColor": "#000000", "primaryColor": "#eeeeee", "accentColor": "#aabbcc", "secondaryColor": "#333333"},
        });
        let colors = build_recommended_colors(&theme, &["#FF0000".to_owned(), "#abc".to_owned()]);
        // cover first; #abc expands to #aabbcc which dedupes against the theme accents.
        assert_eq!(colors[0], "#ff0000");
        assert_eq!(colors[1], "#aabbcc");
        assert_eq!(colors.iter().filter(|c| *c == "#aabbcc").count(), 1);
        assert!(colors.len() <= 12);
        assert!(colors.contains(&"#ffffff".to_owned()));
    }
}
