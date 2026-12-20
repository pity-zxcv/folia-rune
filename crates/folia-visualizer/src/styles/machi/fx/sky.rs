// Port of machi/engine/sky.ts — the scene background gradient's tiny data contract. The
// original paints a 4×256 canvas with a vertical two-stop gradient and uses it as the scene
// background. There is no GPU shader here; the extracted logic is the texture size, color
// conversion, stop ordering and interpolation space.

use super::math::{Color, color_to_hex_string, linear_to_srgb_channel, mix_color};

pub const SKY_TEXTURE_WIDTH: u32 = 4;
pub const SKY_TEXTURE_HEIGHT: u32 = 256;

/// The canvas paint request: top at y=0, bottom at y=256. `top_hex`/`bottom_hex` are the exact
/// strings handed to canvas after THREE.Color's linear→sRGB `getHexString()` conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkyPaint {
    pub width: u32,
    pub height: u32,
    pub top_hex: String,
    pub bottom_hex: String,
}

pub fn sky_paint(top_linear: Color, bottom_linear: Color) -> SkyPaint {
    SkyPaint {
        width: SKY_TEXTURE_WIDTH,
        height: SKY_TEXTURE_HEIGHT,
        top_hex: color_to_hex_string(top_linear),
        bottom_hex: color_to_hex_string(bottom_linear),
    }
}

/// Convert a linear working-space color into the normalized sRGB channels the canvas gradient
/// interpolates. This is intentionally not converted back to linear: canvas gradients are
/// specified and interpolated as sRGB byte colors in the original.
pub fn linear_to_canvas_srgb(color: Color) -> Color {
    [
        linear_to_srgb_channel(color[0]).clamp(0.0, 1.0),
        linear_to_srgb_channel(color[1]).clamp(0.0, 1.0),
        linear_to_srgb_channel(color[2]).clamp(0.0, 1.0),
    ]
}

/// Continuous vertical gradient color at `t` (0 at the texture's top edge, 1 at its bottom
/// edge). The original delegates rasterization to the canvas implementation, so the port keeps
/// the continuous function rather than guessing a pixel-center quantization rule.
pub fn sky_gradient_at(top_srgb: Color, bottom_srgb: Color, t: f64) -> Color {
    mix_color(top_srgb, bottom_srgb, t.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_is_narrow_and_vertical() {
        let paint = sky_paint([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        assert_eq!((paint.width, paint.height), (4, 256));
        assert_eq!(paint.top_hex, "000000");
        assert_eq!(paint.bottom_hex, "ffffff");
    }

    #[test]
    fn hex_stops_encode_linear_colors_to_srgb() {
        // 0.5 linear is about 188 sRGB (0xbc), not 128.
        let paint = sky_paint([0.5, 0.5, 0.5], [0.0, 0.0, 0.0]);
        assert_eq!(paint.top_hex, "bcbcbc");
        assert_eq!(paint.bottom_hex, "000000");
    }

    #[test]
    fn gradient_interpolates_in_canvas_srgb_space() {
        let middle = sky_gradient_at([0.0, 0.0, 0.0], [1.0, 0.5, 0.25], 0.5);
        assert_eq!(middle, [0.5, 0.25, 0.125]);
        assert_eq!(sky_gradient_at([0.2, 0.4, 0.6], [1.0, 1.0, 1.0], -1.0), [0.2, 0.4, 0.6]);
        assert_eq!(sky_gradient_at([0.2, 0.4, 0.6], [1.0, 1.0, 1.0], 2.0), [1.0, 1.0, 1.0]);
    }
}
