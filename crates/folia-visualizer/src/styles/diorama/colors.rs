// Port of dioramaParticleMaterials.ts's colour adaptation — the WCAG contrast step that
// measures the PIXEL a point actually becomes (calm emission × layer alpha composited over
// the background in sRGB space), then binary-searches the smallest nudge toward whichever of
// white/black the scene contrasts with more. Certifying primary/accent/secondary
// individually certifies every point, because the shader's gradient blend is a convex mix in
// linear space and luminance is linear in RGB.

/// A linear-space RGB colour.
pub type Lin = [f32; 3];

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { c.powf(1.0 / 2.4) * 1.055 - 0.055 }
}

pub fn hex_to_linear(hex: u32) -> Lin {
    [
        srgb_to_linear(((hex >> 16) & 0xff) as f32 / 255.0),
        srgb_to_linear(((hex >> 8) & 0xff) as f32 / 255.0),
        srgb_to_linear((hex & 0xff) as f32 / 255.0),
    ]
}

/// WCAG relative luminance of a LINEAR colour — the spec's linearisation step is already
/// done, so no round-trip here (it would be the identity anyway).
fn relative_luminance(c: Lin) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

pub fn contrast_ratio(fg: Lin, bg: Lin) -> f32 {
    let fl = relative_luminance(fg);
    let bl = relative_luminance(bg);
    (fl.max(bl) + 0.05) / (fl.min(bl) + 0.05)
}

// What the point shader ACTUALLY puts on screen for a calm point: the 0.92 colour floor ×
// the 0.95 rest emission, composited at the near layer's rest alpha 0.72, with the blend
// running on sRGB-ENCODED values (the framebuffer's encoding), then read back as linear.
const CALM_EMISSION: f32 = 0.92 * 0.95;
const CONTRAST_LAYER_ALPHA: f32 = 0.72;

fn as_displayed(color: Lin, background: Lin) -> Lin {
    let mut out = [0.0f32; 3];
    for i in 0..3 {
        let src = linear_to_srgb(color[i] * CALM_EMISSION);
        let dst = linear_to_srgb(background[i]);
        let blended = src * CONTRAST_LAYER_ALPHA + dst * (1.0 - CONTRAST_LAYER_ALPHA);
        out[i] = srgb_to_linear(blended);
    }
    out
}

/// The contrast ratio of the PIXEL a point of this colour becomes — the number that
/// describes legibility, unlike the raw uniform ratio.
pub fn displayed_contrast_ratio(color: Lin, background: Lin) -> f32 {
    contrast_ratio(as_displayed(color, background), background)
}

fn lerp(a: Lin, b: Lin, t: f32) -> Lin {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// If a theme colour is already legible it is left alone; otherwise nudged toward whichever
/// of white/black the scene contrasts with more, by the SMALLEST amount clearing the target.
fn adapt(color: Lin, background: Lin, minimum: f32) -> Lin {
    if displayed_contrast_ratio(color, background) >= minimum {
        return color;
    }
    let light: Lin = [1.0, 1.0, 1.0];
    let dark: Lin = hex_to_linear(0x050505);
    // The direction is judged on the DISPLAYED pixel too — the composite pulls every
    // candidate 28% back toward the background, asymmetric between the directions.
    let target = if displayed_contrast_ratio(light, background) >= displayed_contrast_ratio(dark, background) {
        light
    } else {
        dark
    };
    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..10 {
        let amount = (low + high) * 0.5;
        let candidate = lerp(color, target, amount);
        if displayed_contrast_ratio(candidate, background) >= minimum {
            high = amount;
        } else {
            low = amount;
        }
    }
    lerp(color, target, high)
}

/// Higher targets than plain AA text: point clouds are small, so they need more separation
/// from the scene than a glyph does.
pub fn contrast_colors(primary: Lin, accent: Lin, secondary: Lin, background: Lin) -> (Lin, Lin, Lin) {
    (adapt(primary, background, 4.6), adapt(accent, background, 4.1), adapt(secondary, background, 4.6))
}

/// Frame-rate-independent colour chase — the theme damps rather than snapping on song or
/// theme change. Returns the new current colour.
pub fn damp_color(current: Lin, target: Lin, amount: f32) -> Lin {
    lerp(current, target, amount.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legible_colours_pass_through() {
        let white = hex_to_linear(0xffffff);
        let black = hex_to_linear(0x000000);
        let (p, _, _) = contrast_colors(white, white, white, black);
        assert_eq!(p, white, "already maximum contrast — untouched");
    }

    #[test]
    fn invisible_colours_are_corrected() {
        // A near-background colour must emerge legible.
        let bg = hex_to_linear(0x101418);
        let close = hex_to_linear(0x131a20);
        let (p, _, _) = contrast_colors(close, close, close, bg);
        assert!(displayed_contrast_ratio(p, bg) >= 4.5, "clears the target: {}", displayed_contrast_ratio(p, bg));
    }

    #[test]
    fn correction_direction_follows_the_scene() {
        let dark_bg = hex_to_linear(0x0a0a0a);
        let mid = hex_to_linear(0x111111);
        let (p, _, _) = contrast_colors(mid, mid, mid, dark_bg);
        // On a dark scene the correction lightens.
        assert!(relative_luminance(p) > relative_luminance(mid), "dark scene → brighter points");
    }

    #[test]
    fn displayed_ratio_accounts_for_alpha() {
        let bg = hex_to_linear(0x808080);
        let fg = hex_to_linear(0x909090);
        // Raw ratio vs displayed: the composite over the background must read closer.
        let raw = contrast_ratio(fg, bg);
        let shown = displayed_contrast_ratio(fg, bg);
        assert!(shown < raw, "the layer alpha pulls toward the background: {shown} vs {raw}");
    }
}
