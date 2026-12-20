// Port of dioramaKeywordColor.ts — keyword follow-sing targets resolved by character range,
// then adapted just enough to separate from the lyric colour and remain legible against the
// scene. Ranges (not token text) are essential here: CJK lines split into one-character units,
// so text matching would dye a shared character outside the real keyword phrase.

use std::collections::HashMap;

use folia_core::{Rgb, WordColor, word_color_ranges};

use super::colors::{Lin, contrast_ratio, linear_to_srgb, srgb_to_linear};

/// The active line's sung opacity — keyword targets are judged on the pixel they become at
/// the sung instant, never on the unsung resting state they deliberately do not affect.
const ACTIVE_LINE_OPACITY: f32 = 0.92;
/// Legibility target for a keyword glyph against the scene.
const KEYWORD_MIN_BG_CONTRAST: f32 = 4.5;
/// Below this Manhattan RGB distance from the ordinary lyric colour a keyword reads as text.
const KEYWORD_MIN_PRIMARY_SEPARATION: f32 = 0.4;

pub fn rgb_to_linear(rgb: Rgb) -> Lin {
    [
        srgb_to_linear(f32::from(rgb.r) / 255.0),
        srgb_to_linear(f32::from(rgb.g) / 255.0),
        srgb_to_linear(f32::from(rgb.b) / 255.0),
    ]
}

fn lerp(a: Lin, b: Lin, t: f32) -> Lin {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn separation_from_primary(color: Lin, primary: Lin) -> f32 {
    (color[0] - primary[0]).abs() + (color[1] - primary[1]).abs() + (color[2] - primary[2]).abs()
}

/// What a glyph of this colour becomes after the base material's alpha composite, with the
/// blend performed on sRGB-encoded framebuffer values as in the browser pipeline.
fn as_displayed_text(color: Lin, background: Lin) -> Lin {
    let mut out = [0.0; 3];
    for channel in 0..3 {
        let src = linear_to_srgb(color[channel]);
        let dst = linear_to_srgb(background[channel]);
        out[channel] = srgb_to_linear(src * ACTIVE_LINE_OPACITY + dst * (1.0 - ACTIVE_LINE_OPACITY));
    }
    out
}

/// Contrast of the displayed keyword pixel against the scene behind it.
pub fn keyword_displayed_contrast_ratio(color: Lin, background: Lin) -> f32 {
    contrast_ratio(as_displayed_text(color, background), background)
}

/// Smallest lerp toward `target` clearing `minimum`, or the full lerp when even that cannot.
fn nudge_until(color: Lin, target: Lin, minimum: f32, measure: impl Fn(Lin) -> f32) -> Lin {
    if measure(color) >= minimum {
        return color;
    }
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..10 {
        let amount = (low + high) * 0.5;
        if measure(lerp(color, target, amount)) >= minimum {
            high = amount;
        } else {
            low = amount;
        }
    }
    lerp(color, target, high)
}

/// Bring a theme keyword colour into the scene: separation first (toward the theme's own
/// accent), legibility second (toward the background's more contrasting pole), so legibility
/// has the final say exactly as in the original.
pub fn resolve_keyword_color(keyword: Lin, primary: Lin, accent: Lin, background: Lin) -> Lin {
    let separated = nudge_until(keyword, accent, KEYWORD_MIN_PRIMARY_SEPARATION, |candidate| {
        separation_from_primary(candidate, primary)
    });
    let light = [1.0, 1.0, 1.0];
    let dark = super::colors::hex_to_linear(0x050505);
    let pole =
        if keyword_displayed_contrast_ratio(light, background) >= keyword_displayed_contrast_ratio(dark, background) {
            light
        } else {
            dark
        };
    nudge_until(separated, pole, KEYWORD_MIN_BG_CONTRAST, |candidate| {
        keyword_displayed_contrast_ratio(candidate, background)
    })
}

/// Scene-ready keyword target colour for each unit of a line, keyed by unit index. Absent
/// means an ordinary unit; disabled or uncoloured lines produce an empty map, preserving the
/// style's original follow-sing target exactly.
pub fn resolve_keyword_unit_colors(
    line_text: &str,
    units: &[(usize, usize)],
    word_colors: &[WordColor],
    enabled: bool,
    primary: Lin,
    accent: Lin,
    background: Lin,
) -> HashMap<usize, Lin> {
    let mut resolved = HashMap::new();
    if !enabled || line_text.is_empty() || units.is_empty() || word_colors.is_empty() {
        return resolved;
    }
    let ranges = word_color_ranges(line_text, word_colors);
    if ranges.is_empty() {
        return resolved;
    }

    // resolveTokenColorMap's ordered pass: the range cursor persists across sorted units, so
    // one multi-unit phrase colours every overlapping unit and no earlier range is rechecked.
    let mut range_index = 0usize;
    let mut matched: HashMap<usize, Rgb> = HashMap::new();
    for (index, (start, end)) in units.iter().copied().enumerate() {
        while range_index < ranges.len() && ranges[range_index].range.end <= start {
            range_index += 1;
        }
        let Some(range) = ranges.get(range_index) else { break };
        if range.range.start < end && start < range.range.end {
            matched.insert(index, range.color);
        }
    }

    // Adapt once per distinct keyword colour, not once per unit — repeated characters of one
    // keyword share both the search and the exact resulting target.
    let mut adapted: HashMap<Rgb, Lin> = HashMap::new();
    for (index, color) in matched {
        let target = *adapted
            .entry(color)
            .or_insert_with(|| resolve_keyword_color(rgb_to_linear(color), primary, accent, background));
        resolved.insert(index, target);
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::WordColor;

    fn key(word: &str, color: &str) -> WordColor {
        WordColor { word: word.to_string(), color: color.to_string() }
    }

    #[test]
    fn cjk_ranges_do_not_bleed_into_shared_characters() {
        // 火 at byte 0..3 is part of the keyword 火事; the later 火 in 火車 is not.
        let text = "火事と火車";
        let units = [(0, 3), (3, 6), (6, 9), (9, 12), (12, 15)];
        let colors = resolve_keyword_unit_colors(
            text,
            &units,
            &[key("火事", "#ff0000")],
            true,
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        );
        assert!(colors.contains_key(&0), "first keyword character");
        assert!(colors.contains_key(&1), "second keyword character");
        assert!(!colors.contains_key(&3), "the shared 火 inside another word stays ordinary");
    }

    #[test]
    fn latin_matching_uses_whole_words() {
        let text = "hopelessly hopeful hope";
        // Units are byte ranges for the three words.
        let units = [(0, 10), (11, 18), (19, 23)];
        let colors = resolve_keyword_unit_colors(
            text,
            &units,
            &[key("hope", "#3366ff")],
            true,
            [1.0, 1.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
        );
        assert!(!colors.contains_key(&0), "no substring bleed");
        assert!(!colors.contains_key(&1), "no prefix bleed");
        assert!(colors.contains_key(&2), "the whole word matches");
    }

    #[test]
    fn legible_separated_keyword_passes_through() {
        let keyword = rgb_to_linear(Rgb::hex(0xff0000));
        let out = resolve_keyword_color(keyword, [1.0, 1.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(out, keyword, "a colour already doing both jobs is not bent");
    }

    #[test]
    fn primary_like_keyword_is_separated_toward_accent() {
        let primary = [1.0, 1.0, 1.0];
        let accent = [1.0, 0.0, 0.0];
        let out = resolve_keyword_color(primary, primary, accent, [0.0, 0.0, 0.0]);
        let separation = (out[0] - primary[0]).abs() + (out[1] - primary[1]).abs() + (out[2] - primary[2]).abs();
        assert!(separation >= KEYWORD_MIN_PRIMARY_SEPARATION * 0.98, "moved toward accent: {separation}");
        // separation = 2t toward red, so the 10-step binary search lands a hair under t = 0.2.
        assert!((out[1] - 0.8).abs() < 0.01 && (out[2] - 0.8).abs() < 0.01, "the original t=0.2 correction: {out:?}");
        assert_eq!(out[0], 1.0, "the red target channel is unchanged");
    }

    #[test]
    fn illegible_keyword_gains_displayed_contrast() {
        let background = super::super::colors::hex_to_linear(0x101418);
        let keyword = super::super::colors::hex_to_linear(0x131a20);
        let out = resolve_keyword_color(keyword, [0.9, 0.9, 0.9], [1.0, 0.2, 0.1], background);
        assert!(
            keyword_displayed_contrast_ratio(out, background) >= KEYWORD_MIN_BG_CONTRAST * 0.98,
            "displayed-pixel contrast clears the target: {}",
            keyword_displayed_contrast_ratio(out, background)
        );
    }

    #[test]
    fn repeated_colour_adapts_consistently_per_unit() {
        let text = "花花";
        let units = [(0, 3), (3, 6)];
        let colors = resolve_keyword_unit_colors(
            text,
            &units,
            &[key("花", "#ff0000")],
            true,
            [1.0, 1.0, 1.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        );
        assert_eq!(colors.get(&0), colors.get(&1), "one adapted target per distinct colour");
    }
}
