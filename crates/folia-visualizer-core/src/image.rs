//! Vendored `iced_graphics::image` — the recorded canvas image item.

use crate::core::{Rectangle, image, svg};

/// A raster or vector image recorded by a canvas [`Frame`](crate::Frame).
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq)]
pub enum Image {
    /// A raster image.
    Raster {
        image: image::Image,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    },

    /// A vector image.
    Vector {
        svg: svg::Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
    },
}

impl Image {
    /// Returns the bounds of the [`Image`].
    pub fn bounds(&self) -> Rectangle {
        match self {
            Image::Raster { image, bounds, .. } => bounds.rotate(image.rotation),
            Image::Vector { svg, bounds, .. } => bounds.rotate(svg.rotation),
        }
    }
}
