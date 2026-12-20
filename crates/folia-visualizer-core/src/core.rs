//! The vendored `iced_core` subset consumed by the canvas/recording layer.
//!
//! Shared math/text types come from `folia_render_text` (the single vendored source);
//! canvas-domain types (mouse/touch/window/event/image/svg/gradient) are vendored here.

pub mod event;
pub mod gradient;
pub mod image;
pub mod mouse;
pub mod svg;
pub mod touch;
pub mod window;

/// Font enums — `iced_core::font` equivalent (vendored in `folia-render-text`).
pub mod font {
    pub use folia_render_text::font::{Family, Font, Stretch, Style, Weight};
}

/// Text enums + layout helpers (vendored in `folia-render-text`).
pub mod text {
    pub use folia_render_text::text::{
        Alignment, LineHeight, Paragraph, Shaping, Text, Wrapping,
    };
}

/// Time primitives — `std::time` stands in for `iced_core::time`.
pub mod time {
    pub use std::time::Instant;
}

pub mod alignment {
    pub use folia_render_text::geom::alignment::*;
}

pub mod border {
    pub use folia_render_text::geom::Radius;
}

pub use folia_render_text::Font;
pub use folia_render_text::geom::{
    Color, Degrees, Padding, Pixels, Point, Radians, Rectangle, Size, Transformation, Vector,
};
pub use image::Image;
pub use svg::Svg;

/// Bytes shared between handles — same role as `iced_core::Bytes`.
pub type Bytes = bytes::Bytes;

/// A runtime action that widgets can emit — see [`crate::action::Action`].
pub use crate::action::Action;
pub use event::{Event, Status};
pub use folia_render_text::Paragraph;
