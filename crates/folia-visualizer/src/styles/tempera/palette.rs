// Original tempera/temperaPalette.ts: derives Tempera's block palette from the active theme
// side; mono mode collapses every derived step to a grayscale ink↔paper ladder so hue never
// leaks through. Colors are rgb triples throughout the port — the original's css-string
// parsing has no meaning here, and alpha-carrying entries fold the alpha into the tuple.
use folia_core::Rgb;

fn to_f32(color: Rgb) -> [f32; 3] {
    [f32::from(color.r) / 255.0, f32::from(color.g) / 255.0, f32::from(color.b) / 255.0]
}

fn to_rgb(color: [f32; 3]) -> Rgb {
    Rgb {
        r: (color[0] * 255.0).round().clamp(0.0, 255.0) as u8,
        g: (color[1] * 255.0).round().clamp(0.0, 255.0) as u8,
        b: (color[2] * 255.0).round().clamp(0.0, 255.0) as u8,
    }
}

fn luminance(color: Rgb) -> f64 {
    f64::from(color.r) * 0.2126 + f64::from(color.g) * 0.7152 + f64::from(color.b) * 0.0722
}

/// mixColors(a, b, t): t of b over a, matching the original's colorMix helper.
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let channel = |x: u8, y: u8| (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    Rgb { r: channel(a.r, b.r), g: channel(a.g, b.g), b: channel(a.b, b.b) }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub paper: Rgb,
    pub ink: Rgb,
    pub block_a: Rgb,
    pub block_b: Rgb,
    pub block_c: Rgb,
    pub accent: Rgb,
    /// The screentone line color with its alpha folded in.
    pub line: (Rgb, f64),
    pub shadow: (Rgb, f64),
    /// Monotonic paper → ink brightness ladder driving hatch density and graphic shading.
    pub tone1: Rgb,
    pub tone2: Rgb,
    pub tone3: Rgb,
    pub tone4: Rgb,
    /// Four-colour ramp for gradient mode, ordered paper → ink by luminance.
    pub gradient: Option<Vec<Rgb>>,
    /// Vivid four-colour ramp for the lyric itself in gradient mode; hue preserved, only a
    /// contrast floor against the paper enforced.
    pub text_gradient: Option<Vec<Rgb>>,
}

/// Fixed paper → ink mix positions; the screentone layer maps tone index to hatch density.
pub const TONE_STOPS: [f64; 4] = [0.12, 0.3, 0.52, 0.72];

// Collapses a color to its Rec.709 luminance so mono blocks stay a true grayscale ladder.
// The original's fallback covered unparseable css strings; Rgb input cannot fail to parse.
fn to_gray(color: Rgb, _fallback: Rgb) -> Rgb {
    let level = luminance(color).round().clamp(0.0, 255.0) as u8;
    Rgb { r: level, g: level, b: level }
}

const MIN_INK_CONTRAST: f64 = 96.0;

/// Guarantees the ink/paper pair actually contrasts: plenty of themes pair a pale primary
/// with a pale background, which leaves the lyric unreadable. When that happens the ink is
/// pushed to the opposite end of the paper and keeps only a whisper of the theme hue.
fn ensure_ink_contrast(paper: Rgb, ink: Rgb) -> Rgb {
    if (luminance(ink) - luminance(paper)).abs() >= MIN_INK_CONTRAST {
        return ink;
    }
    let target =
        if luminance(paper) < 128.0 { Rgb { r: 0xf4, g: 0xf4, b: 0xf2 } } else { Rgb { r: 0x14, g: 0x14, b: 0x14 } };
    let tinted = mix(target, ink, 0.14);
    if (luminance(tinted) - luminance(paper)).abs() >= MIN_INK_CONTRAST { tinted } else { target }
}

/// Rescales a tinted color back onto the untinted step's luminance, so adding hue never
/// reorders the tone ladder. Clipping a bright channel would break the match; then the
/// neutral step stands instead.
fn match_luminance(color: Rgb, target: Rgb) -> Rgb {
    let current = luminance(color);
    let wanted = luminance(target);
    if current <= 0.5 {
        return target;
    }
    let gain = wanted / current;
    let scaled = [0, 1, 2].map(|channel| {
        let value = f64::from(match channel {
            0 => color.r,
            1 => color.g,
            _ => color.b,
        }) * gain;
        value.min(255.0)
    });
    let rounded = Rgb { r: scaled[0].round() as u8, g: scaled[1].round() as u8, b: scaled[2].round() as u8 };
    if (luminance(rounded) - wanted).abs() > 1.5 { target } else { rounded }
}

/// The four screentone steps. Hue tints only shift chroma: each tinted step is pulled back to
/// the neutral step's luminance so the paper → ink brightness order always holds.
fn build_tone_ladder(paper: Rgb, ink: Rgb, tint_a: Option<Rgb>, tint_b: Option<Rgb>) -> (Rgb, Rgb, Rgb, Rgb) {
    let step = |index: usize, tint: Option<Rgb>| {
        let base = mix(paper, ink, TONE_STOPS[index]);
        match tint {
            Some(tint) => match_luminance(mix(base, tint, 0.3), base),
            None => base,
        }
    };
    (step(0, tint_a), step(1, tint_b), step(2, tint_a), step(3, None))
}

/// The four-colour gradient ramp. Cover-art colours carry the hue, but each one is pulled
/// onto the paper → ink brightness ladder first: an unordered ramp would break both the
/// composition's tonal structure and the text inversion that reads it.
fn build_gradient_ramp(paper: Rgb, ink: Rgb, sources: &[Rgb]) -> Vec<Rgb> {
    let mut ranked: Vec<Rgb> = sources.to_vec();
    ranked.sort_by(|a, b| luminance(*a).partial_cmp(&luminance(*b)).unwrap_or(std::cmp::Ordering::Equal));
    if luminance(ink) < luminance(paper) {
        ranked.reverse();
    }
    TONE_STOPS
        .iter()
        .enumerate()
        .map(|(index, stop)| {
            let rung = mix(paper, ink, *stop);
            match ranked.get(index % ranked.len().max(1)) {
                Some(hue) if !ranked.is_empty() => match_luminance(mix(rung, *hue, 0.78), rung),
                _ => rung,
            }
        })
        .collect()
}

/// Keeps a cover colour recognisable while guaranteeing it reads against the paper: only
/// pushed away from the paper's luminance until it clears the floor.
fn enforce_readable(paper: Rgb, color: Rgb) -> Rgb {
    let paper_luminance = luminance(paper);
    if (luminance(color) - paper_luminance).abs() >= 88.0 {
        return color;
    }
    let away =
        if paper_luminance < 128.0 { Rgb { r: 0xff, g: 0xff, b: 0xff } } else { Rgb { r: 0x10, g: 0x10, b: 0x10 } };
    for step in 1..=5 {
        let pushed = mix(color, away, step as f64 * 0.16);
        if (luminance(pushed) - paper_luminance).abs() >= 88.0 {
            return pushed;
        }
    }
    mix(color, away, 0.8)
}

/// How much of the theme is mixed into each extracted cover colour: the cover stays dominant,
/// but a purely cover-derived ramp would drop the theme entirely.
const THEME_HUE_MIX: f64 = 0.32;

fn blend_cover_with_theme(cover: &[Rgb], theme_hues: &[Rgb]) -> Vec<Rgb> {
    cover
        .iter()
        .take(4)
        .enumerate()
        .map(|(index, color)| mix(*color, theme_hues[index % theme_hues.len()], THEME_HUE_MIX))
        .collect()
}

fn build_text_gradient(paper: Rgb, sources: &[Rgb]) -> Option<Vec<Rgb>> {
    if sources.is_empty() {
        return None;
    }
    Some((0..4).map(|index| enforce_readable(paper, sources[index % sources.len()])).collect())
}

/// The color mode tuning value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    Mono,
    Duo,
    Gradient,
}

pub fn resolve_palette(theme: &folia_core::Theme, color_mode: ColorMode, cover_colors: &[Rgb]) -> Palette {
    if color_mode == ColorMode::Mono {
        let paper = to_gray(theme.background, Rgb { r: 0x11, g: 0x11, b: 0x11 });
        let mut ink = to_gray(theme.primary, Rgb { r: 0xf5, g: 0xf5, b: 0xf5 });
        // Guarantee legible contrast even when the themed ink is a mid-gray.
        if (luminance(ink) - luminance(paper)).abs() < 96.0 {
            ink = if luminance(paper) < 128.0 {
                Rgb { r: 0xf2, g: 0xf2, b: 0xf2 }
            } else {
                Rgb { r: 0x14, g: 0x14, b: 0x14 }
            };
        }
        let (tone1, tone2, tone3, tone4) = build_tone_ladder(paper, ink, None, None);
        return Palette {
            paper,
            ink,
            block_a: mix(paper, ink, 0.08),
            block_b: mix(paper, ink, 0.18),
            block_c: mix(paper, ink, 0.34),
            accent: mix(paper, ink, 0.85),
            line: (mix(paper, ink, 0.55), 0.55),
            shadow: (mix(paper, ink, 0.75), 0.35),
            tone1,
            tone2,
            tone3,
            tone4,
            gradient: None,
            text_gradient: None,
        };
    }
    let paper = theme.background;
    let ink = ensure_ink_contrast(paper, theme.primary);
    if color_mode == ColorMode::Gradient {
        // Cover colours carry the ramp, each tinted toward the theme so the user's palette is
        // still present; with no artwork yet the theme hues stand on their own.
        let theme_hues = [theme.accent, theme.secondary, theme.primary, ink];
        let hues = if cover_colors.len() >= 2 {
            blend_cover_with_theme(cover_colors, &theme_hues)
        } else {
            theme_hues.to_vec()
        };
        let ramp = build_gradient_ramp(paper, ink, &hues);
        return Palette {
            paper,
            ink,
            block_a: ramp[0],
            block_b: ramp[1],
            block_c: ramp[2],
            accent: theme.accent,
            line: (mix(paper, ink, 0.6), 0.5),
            shadow: (mix(paper, ink, 0.8), 0.32),
            tone1: ramp[0],
            tone2: ramp[1],
            tone3: ramp[2],
            tone4: ramp[3],
            text_gradient: build_text_gradient(paper, &hues),
            gradient: Some(ramp),
        };
    }
    let (tone1, tone2, tone3, tone4) = build_tone_ladder(paper, ink, Some(theme.accent), Some(theme.secondary));
    Palette {
        paper,
        ink,
        block_a: mix(paper, theme.accent, 0.55),
        block_b: mix(paper, theme.secondary, 0.6),
        block_c: mix(paper, ink, 0.78),
        accent: theme.accent,
        line: (mix(paper, ink, 0.6), 0.5),
        shadow: (mix(paper, ink, 0.8), 0.32),
        // duo keeps the same brightness ladder but tints the mid steps with the theme hues,
        // so a screentone composition reads identically in both color modes.
        tone1,
        tone2,
        tone3,
        tone4,
        gradient: None,
        text_gradient: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(hex: u32) -> Rgb {
        Rgb { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
    }

    #[test]
    fn ink_always_contrasts_the_paper() {
        // A pale-on-pale theme must still produce a readable ink.
        let paper = rgb(0xeeeeee);
        let ink = ensure_ink_contrast(paper, rgb(0xf0e0d8));
        assert!((luminance(ink) - luminance(paper)).abs() >= MIN_INK_CONTRAST, "contrast enforced");
    }

    #[test]
    fn tone_ladder_stays_brightness_ordered() {
        let paper = rgb(0x102030);
        let ink = rgb(0xf0e8d8);
        let (t1, t2, t3, t4) = build_tone_ladder(paper, ink, Some(rgb(0xff4444)), Some(rgb(0x44ff88)));
        let ladder: Vec<f64> = [t1, t2, t3, t4].iter().map(|tone| luminance(*tone)).collect();
        for pair in ladder.windows(2) {
            assert!(pair[1] > pair[0], "monotonic toward ink: {ladder:?}");
        }
    }

    #[test]
    fn gradient_ramp_orders_by_luminance() {
        let paper = rgb(0x141418);
        let ink = rgb(0xf4f0e8);
        let sources = vec![rgb(0x882222), rgb(0xddcc44), rgb(0x2244aa)];
        let ramp = build_gradient_ramp(paper, ink, &sources);
        assert_eq!(ramp.len(), 4);
        let ladder: Vec<f64> = ramp.iter().map(|rung| luminance(*rung)).collect();
        for pair in ladder.windows(2) {
            assert!(pair[1] >= pair[0] - 1.0, "ramp rises toward ink: {ladder:?}");
        }
    }

    #[test]
    fn mono_never_leaks_hue() {
        let mut theme = folia_core::Theme::MIDNIGHT;
        let palette = resolve_palette(&theme, ColorMode::Mono, &[]);
        for color in [palette.paper, palette.ink, palette.block_a, palette.block_c, palette.tone2] {
            assert_eq!(color.r, color.g, "grayscale: {color:?}");
            assert_eq!(color.g, color.b, "grayscale: {color:?}");
        }
        theme.background = rgb(0x202020);
        let duo = resolve_palette(&theme, ColorMode::Duo, &[]);
        assert!(duo.gradient.is_none(), "duo has no ramp");
    }

    #[test]
    fn text_gradient_reads_against_paper() {
        let paper = rgb(0xf0f0f0);
        let sources = vec![rgb(0xe8e8e8)]; // nearly paper-colored: must be pushed away
        let ramp = build_text_gradient(paper, &sources).expect("ramp");
        assert!((luminance(ramp[0]) - luminance(paper)).abs() >= 80.0, "readable: {}", luminance(ramp[0]));
    }
}
