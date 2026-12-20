// Re-exports the host-independent glyph stack used by visualizer styles.

pub use folia_render_text::glyphs::*;
use std::sync::PoisonError;

/// Sets `text` on one line at `size` logical pixels.
pub fn shape(text: &str, size: f32, font: folia_render_text::Font) -> Shaped {
    folia_render_text::glyphs::shape(text, size, font)
}

/// Rasterizes `text` to a CPU coverage bitmap.
pub fn rasterize_text(text: &str, px: f32, font: folia_render_text::Font, pad_em: f32, band_em: f32) -> RasterText {
    folia_render_text::glyphs::rasterize_text(text, px, font, pad_em, band_em)
}

/// [`Glyphs::prepare`] against this crate's shared [`font_system`](folia_render_text::font::font_system).
pub fn prepare(
    glyphs: &mut Glyphs,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sprites: &[Sprite],
    screen: [f32; 2],
    scale: f32,
) {
    let mut fonts = folia_render_text::font::font_system().write().unwrap_or_else(PoisonError::into_inner);
    glyphs.prepare(&mut fonts, device, queue, sprites, screen, scale);
}
