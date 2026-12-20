// Original hanabi/overlay.ts: the frame decoration — a vermilion「花火」seal top-left, small
// vertical HANABI letters down the right edge, three spark-coloured dots plus a hairline
// bottom-left, a corner mark bottom-right. Static, small and faint, well clear of the edges
// (the kernel's lens distortion pushes the outer 5% off-screen).
use super::color::HanabiPalette;
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayPrim {
    Circle { x: f64, y: f64, radius: f64, color: u32, alpha: f64 },
    Ring { x: f64, y: f64, radius: f64, color: u32, width: f64, alpha: f64 },
    Line { x0: f64, y0: f64, x1: f64, y1: f64, color: u32, width: f64, alpha: f64 },
    Glyph { x: f64, y: f64, ch: char, size: f64, color: u32, alpha: f64 },
}
/// The overlay's layout for a frame size: everything positioned, nothing animated.
pub fn layout_hanabi_overlay(width: f64, height: f64, palette: &HanabiPalette) -> Vec<OverlayPrim> {
    let mut prims = Vec::new();
    let unit = width.min(height);
    let pad_x = (width * 0.07).max(unit * 0.06);
    let pad_y = (height * 0.08).max(unit * 0.06);
    let line = (unit / 640.0).max(1.2);
    let seal_color = palette.blocks.first().copied().unwrap_or(palette.accent);
    // The vermilion seal top-left: filled disc, thin outer ring, the two characters inside.
    let seal = unit * 0.024;
    let seal_x = pad_x + seal;
    let seal_y = pad_y + seal;
    prims.push(OverlayPrim::Circle { x: seal_x, y: seal_y, radius: seal, color: seal_color, alpha: 0.85 });
    prims.push(OverlayPrim::Ring {
        x: seal_x,
        y: seal_y,
        radius: seal * 1.28,
        color: seal_color,
        width: line,
        alpha: 0.5,
    });
    for (i, ch) in "花火".chars().enumerate() {
        prims.push(OverlayPrim::Glyph {
            x: seal_x,
            y: seal_y - seal * 0.33 + i as f64 * seal * 0.62,
            ch,
            size: seal * 0.62,
            color: palette.ink,
            alpha: 1.0,
        });
    }
    // The vertical HANABI down the right edge, with its stem line.
    let letter_size = unit * 0.017;
    for (i, ch) in "HANABI".chars().enumerate() {
        prims.push(OverlayPrim::Glyph {
            x: width - pad_x,
            y: pad_y + letter_size * (0.6 + i as f64 * 1.5),
            ch,
            size: letter_size,
            color: palette.paper,
            alpha: 0.55,
        });
    }
    let stem_top = pad_y + letter_size * (0.6 + 6.0 * 1.5);
    prims.push(OverlayPrim::Line {
        x0: width - pad_x,
        y0: stem_top,
        x1: width - pad_x,
        y1: stem_top + unit * 0.08,
        color: palette.paper,
        width: line,
        alpha: 0.35,
    });
    // Bottom-left: three spark-coloured dots and a hairline.
    let dot_y = height - pad_y;
    for (i, color) in palette.sparks.iter().take(3).enumerate() {
        prims.push(OverlayPrim::Circle {
            x: pad_x + i as f64 * unit * 0.018,
            y: dot_y,
            radius: unit * 0.0055,
            color: *color,
            alpha: 0.85,
        });
    }
    prims.push(OverlayPrim::Line {
        x0: pad_x + unit * 0.05,
        y0: dot_y,
        x1: pad_x + unit * 0.16,
        y1: dot_y,
        color: palette.paper,
        width: line,
        alpha: 0.35,
    });
    // The corner mark bottom-right.
    let arm = unit * 0.035;
    prims.push(OverlayPrim::Line {
        x0: width - pad_x - arm,
        y0: height - pad_y,
        x1: width - pad_x,
        y1: height - pad_y,
        color: palette.accent,
        width: line * 1.4,
        alpha: 0.6,
    });
    prims.push(OverlayPrim::Line {
        x0: width - pad_x,
        y0: height - pad_y,
        x1: width - pad_x,
        y1: height - pad_y - arm,
        color: palette.accent,
        width: line * 1.4,
        alpha: 0.6,
    });
    prims
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::types::PaletteRole;
    #[test]
    fn layout_has_seal_letters_dots_and_marks() {
        let palette = resolve_palette(PaletteRole::Kawaii, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid);
        let prims = layout_hanabi_overlay(1280.0, 720.0, &palette);
        let glyphs = prims.iter().filter(|p| matches!(p, OverlayPrim::Glyph { .. })).count();
        assert_eq!(glyphs, 2 + 6, "seal characters plus vertical HANABI");
        let lines = prims.iter().filter(|p| matches!(p, OverlayPrim::Line { .. })).count();
        assert_eq!(lines, 4, "stem, hairline and two corner arms");
    }
    #[test]
    fn everything_clears_the_edges() {
        let palette = resolve_palette(PaletteRole::Kawaii, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid);
        let prims = layout_hanabi_overlay(1280.0, 720.0, &palette);
        for prim in &prims {
            let (x, y) = match prim {
                OverlayPrim::Circle { x, y, .. } | OverlayPrim::Ring { x, y, .. } | OverlayPrim::Glyph { x, y, .. } => {
                    (*x, *y)
                }
                OverlayPrim::Line { x0, y0, .. } => (*x0, *y0),
            };
            assert!(x > 0.0 && x < 1280.0 && y > 0.0 && y < 720.0, "inside the frame");
        }
    }
}
