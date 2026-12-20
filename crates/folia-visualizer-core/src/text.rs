//! Vendored `iced_graphics::text` — the recorded canvas text item.
//!
//! Only the `Cached` variant exists: `Paragraph`/`Editor`/`Raw` are produced by widget
//! renderers, never by `Frame::fill_text`. Text is rasterized by the scene rasterizer
//! through `folia-render-text`'s glyph sprites (same source `Text` fields).

use crate::core::text::{Alignment, Shaping};
use crate::core::{Color, Font, Pixels, Rectangle, alignment};

/// A text item recorded by a canvas [`Frame`](crate::Frame).
#[derive(Debug, Clone, PartialEq)]
pub enum Text {
    /// A paragraph of cached text — the only variant `Frame::fill_text` emits.
    Cached {
        /// The contents of the text.
        content: String,
        /// The bounds of the text.
        bounds: Rectangle,
        /// The color of the text.
        color: Color,
        /// The size of the text in logical pixels.
        size: Pixels,
        /// The line height of the text (absolute pixels).
        line_height: Pixels,
        /// The font of the text.
        font: Font,
        /// The horizontal alignment of the text.
        align_x: Alignment,
        /// The vertical alignment of the text.
        align_y: alignment::Vertical,
        /// The shaping strategy of the text.
        shaping: Shaping,
        /// The clip bounds of the text.
        clip_bounds: Rectangle,
    },
}

impl Text {
    /// Returns the visible bounds of the [`Text`].
    pub fn visible_bounds(&self) -> Option<Rectangle> {
        match self {
            Text::Cached {
                bounds, clip_bounds, ..
            } => bounds.intersection(clip_bounds),
        }
    }
}

/// Re-exported shared text infrastructure used by [`crate::geometry::Text::draw_with`]
/// and the glyph rasterizer: the core `font_system` + `Paragraph` + helpers.
pub use folia_render_text::font_system;
pub use folia_render_text::text::{Paragraph, measure};
