//! Vendored `iced_graphics::color` — vertex color packing.
//!
//! Folia builds iced with `web-colors`, so packing is a straight sRGB
//! passthrough (no linearization); the scene shader expects exactly that.

use crate::core::Color;

use bytemuck::{Pod, Zeroable};

/// A color packed as 4 floats representing RGBA channels.
#[derive(Debug, Clone, Copy, PartialEq, Zeroable, Pod)]
#[repr(C)]
pub struct Packed([f32; 4]);

impl Packed {
    /// Returns the internal components of the [`Packed`] color.
    pub fn components(self) -> [f32; 4] {
        self.0
    }
}

/// Whether the renderer performs gamma correction — `false` under `web-colors`.
pub const GAMMA_CORRECTION: bool = false;

/// Packs a [`Color`] (sRGB passthrough — `web-colors` build).
pub fn pack(color: impl Into<Color>) -> Packed {
    let color = color.into();
    Packed([color.r, color.g, color.b, color.a])
}
