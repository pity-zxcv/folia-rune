//! Vendored `iced_core::gradient` — only `ColorStop` (the widget `Gradient`/`angle`
//! surface is background styling, out of scope for the canvas core).

use crate::core::Color;

/// A [`ColorStop`] along a linear gradient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    /// Offset along the gradient vector.
    pub offset: f32,
    /// The color of this [`ColorStop`].
    pub color: Color,
}
