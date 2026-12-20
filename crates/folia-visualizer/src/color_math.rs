// Port of folia-major src/utils/themeColorMath.ts — the hex/HSL colour algebra the visualizer
// styles share. All colours are `#rrggbb` strings, matching the theme fields both sides.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsl {
    pub h: f64,
    pub s: f64,
    pub l: f64,
}

pub fn clamp01(value: f64) -> f64 {
    value.max(0.0).min(1.0)
}

pub fn normalize_hue(hue: f64) -> f64 {
    ((hue % 360.0) + 360.0) % 360.0
}

/// Parse `#rrggbb` or `#rgb` (the theme fields' two legal shapes). None on anything else.
pub fn parse_theme_color(value: &str) -> Option<Rgb> {
    let hex = value.strip_prefix('#')?;
    let expand = |pair: &str| u8::from_str_radix(pair, 16).ok().map(|v| v as f64);
    match hex.len() {
        6 => Some(Rgb { r: expand(&hex[0..2])?, g: expand(&hex[2..4])?, b: expand(&hex[4..6])? }),
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? as f64;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? as f64;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? as f64;
            Some(Rgb { r: r * 17.0, g: g * 17.0, b: b * 17.0 })
        }
        _ => None,
    }
}

pub fn rgb_to_hex(rgb: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.r.round() as u8, rgb.g.round() as u8, rgb.b.round() as u8)
}

pub fn rgb_to_hsl(rgb: Rgb) -> Hsl {
    let red = rgb.r.clamp(0.0, 255.0).round() / 255.0;
    let green = rgb.g.clamp(0.0, 255.0).round() / 255.0;
    let blue = rgb.b.clamp(0.0, 255.0).round() / 255.0;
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
    let secondary = chroma * (1.0 - (((hue / 60.0) % 2.0) - 1.0).abs());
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
        r: ((r + offset) * 255.0).round().clamp(0.0, 255.0),
        g: ((g + offset) * 255.0).round().clamp(0.0, 255.0),
        b: ((b + offset) * 255.0).round().clamp(0.0, 255.0),
    }
}

pub fn hex_to_hsl(color: &str) -> Option<Hsl> {
    parse_theme_color(color).map(rgb_to_hsl)
}

pub fn hsl_to_hex(hsl: Hsl) -> String {
    rgb_to_hex(hsl_to_rgb(hsl))
}

/// Linear RGB blend staying in hex space — theme color fields only accept hex.
pub fn mix_hex_colors(from: &str, to: &str, amount: f64) -> String {
    let start = parse_theme_color(from);
    let end = parse_theme_color(to);
    let (Some(start), Some(end)) = (start, end) else {
        return end.or(start).map(rgb_to_hex).unwrap_or_else(|| "#888888".to_string());
    };
    let ratio = clamp01(amount);
    rgb_to_hex(Rgb {
        r: start.r + (end.r - start.r) * ratio,
        g: start.g + (end.g - start.g) * ratio,
        b: start.b + (end.b - start.b) * ratio,
    })
}

/// WCAG relative luminance of a hex colour.
pub fn get_relative_luminance(color: &str) -> f64 {
    let Some(parsed) = parse_theme_color(color) else { return 0.0 };
    let transform = |channel: f64| {
        let normalized = channel / 255.0;
        if normalized <= 0.03928 { normalized / 12.92 } else { ((normalized + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * transform(parsed.r) + 0.7152 * transform(parsed.g) + 0.0722 * transform(parsed.b)
}

pub fn get_contrast_ratio(foreground: &str, background: &str) -> f64 {
    let luminance_a = get_relative_luminance(foreground);
    let luminance_b = get_relative_luminance(background);
    let (lighter, darker) =
        if luminance_a > luminance_b { (luminance_a, luminance_b) } else { (luminance_b, luminance_a) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Shortest distance between two hues in degrees.
pub fn get_hue_distance(a: f64, b: f64) -> f64 {
    let distance = (normalize_hue(a) - normalize_hue(b)).abs();
    distance.min(360.0 - distance)
}

/// Walk the colour's lightness away from the background until the contrast floor is met,
/// keeping hue and saturation. Returns the best-contrast candidate when unreachable.
pub fn adjust_lightness_for_contrast(
    color: &str,
    background: &str,
    min_ratio: f64,
    step: f64,
    max_steps: u32,
) -> String {
    let Some(hsl) = hex_to_hsl(color) else { return color.to_string() };
    let direction = if get_relative_luminance(background) > 0.35 { -1.0 } else { 1.0 };
    let mut best_color = hsl_to_hex(hsl);
    let mut best_ratio = get_contrast_ratio(&best_color, background);
    for index in 0..=max_steps {
        let lightness = clamp01(hsl.l + direction * step * index as f64);
        let candidate = hsl_to_hex(Hsl { l: lightness, ..hsl });
        let ratio = get_contrast_ratio(&candidate, background);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrips_through_hsl() {
        for hex in ["#f0781e", "#0e1524", "#f4f1ea", "#123456", "#abcdef"] {
            let hsl = hex_to_hsl(hex).unwrap();
            assert_eq!(hsl_to_hex(hsl), hex, "roundtrip for {hex}");
        }
    }

    #[test]
    fn luminance_and_contrast_anchor() {
        assert_eq!(get_relative_luminance("#ffffff"), 1.0);
        assert_eq!(get_relative_luminance("#000000"), 0.0);
        assert!((get_contrast_ratio("#000000", "#ffffff") - 21.0).abs() < 1e-6);
    }

    #[test]
    fn hue_distance_wraps() {
        assert!((get_hue_distance(10.0, 350.0) - 20.0).abs() < 1e-9);
        assert!((get_hue_distance(100.0, 200.0) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn adjust_lightness_reaches_contrast_floor() {
        // Dark grey on black must brighten until it reads.
        let adjusted = adjust_lightness_for_contrast("#333333", "#000000", 4.5, 0.02, 50);
        assert!(get_contrast_ratio(&adjusted, "#000000") >= 4.5, "floor met: {adjusted}");
        // Light grey on white must darken.
        let dark = adjust_lightness_for_contrast("#cccccc", "#ffffff", 4.5, 0.02, 50);
        assert!(get_contrast_ratio(&dark, "#ffffff") >= 4.5);
    }

    #[test]
    fn mix_is_linear_in_rgb() {
        assert_eq!(mix_hex_colors("#000000", "#ffffff", 0.5), "#808080");
    }

    #[test]
    fn rgb_to_hsl_rounds_all_channels_like_upstream() {
        // Upstream themeColorMath.ts:44-46 runs clampChannel (Math.round(clamp(0, 255))) on r, g, b.
        let a = rgb_to_hsl(Rgb { r: 100.4, g: 100.4, b: 100.4 });
        let b = rgb_to_hsl(Rgb { r: 100.0, g: 100.0, b: 100.0 });
        assert_eq!(a.h, b.h);
        assert_eq!(a.s, b.s);
        assert_eq!(a.l, b.l);
        assert_eq!(a.s, 0.0, "identical rounded channels must stay achromatic");
    }
}
