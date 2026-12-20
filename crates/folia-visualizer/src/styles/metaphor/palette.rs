//! The palette (`metaphorPalette.ts`): theme → paper, ink, accent and halftone as 0..1 sRGB.
//! Paper is the theme background, ink the primary color (swapped when the picture is flipped);
//! the halftone uses the secondary color pulled toward ink when it vanishes into the paper.

use folia_core::{Rgb, Theme};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub paper: [f32; 3],
    pub ink: [f32; 3],
    pub accent: [f32; 3],
    pub tone: [f32; 3],
}

const FALLBACK: Palette =
    Palette { paper: [0.06, 0.06, 0.07], ink: [0.95, 0.94, 0.9], accent: [0.9, 0.3, 0.2], tone: [0.5, 0.5, 0.52] };

/// Rust's `Rgb` is always a valid color (the original's fallback covered unparseable strings),
/// so conversion is direct; the fallback constants only document the original's defaults.
fn read(color: Rgb, _fallback: [f32; 3]) -> [f32; 3] {
    [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]
}

fn luma(color: [f32; 3]) -> f32 {
    0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]
}

fn mix(from: [f32; 3], to: [f32; 3], amount: f32) -> [f32; 3] {
    [from[0] + (to[0] - from[0]) * amount, from[1] + (to[1] - from[1]) * amount, from[2] + (to[2] - from[2]) * amount]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Pull toward ink until the color stands `min` away from the paper (at most seventy percent).
fn away_from_paper(color: [f32; 3], paper: [f32; 3], ink: [f32; 3], min: f32) -> [f32; 3] {
    let mut out = color;
    let mut amount = 0.2;
    while distance(out, paper) < min && amount <= 0.7 {
        out = mix(color, ink, amount);
        amount += 0.1;
    }
    out
}

/// A keyword's own color, pulled off the paper when they would merge.
pub fn keyword_color(color: Rgb, palette: &Palette) -> [f32; 3] {
    away_from_paper(
        [color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0],
        palette.paper,
        palette.ink,
        0.25,
    )
}

pub fn resolve_palette(theme: &Theme, flip: bool) -> Palette {
    let mut paper = read(theme.background, FALLBACK.paper);
    let mut ink = read(theme.primary, FALLBACK.ink);
    // A theme whose primary color merges into its background: ink becomes the paper's opposite.
    if (luma(ink) - luma(paper)).abs() < 0.18 {
        ink = if luma(paper) > 0.5 { [0.08, 0.08, 0.09] } else { [0.95, 0.94, 0.9] };
    }
    if flip {
        std::mem::swap(&mut paper, &mut ink);
    }
    let tone = away_from_paper(read(theme.secondary, FALLBACK.tone), paper, ink, 0.22);
    let mut accent = away_from_paper(read(theme.accent, FALLBACK.accent), paper, ink, 0.25);
    // Accent identical to ink (the default theme): metaballs over glyphs would smear into them,
    // so it becomes a gray between paper and ink.
    if distance(accent, ink) < 0.25 {
        accent = mix(paper, ink, 0.42);
    }
    Palette { paper, ink, accent, tone }
}
