// iced-free text stack for Folia: vendored Font/geometry types, cosmic-text shaping, the glyph sprite
// atlas, and the interface typeface setup. Shared by folia-render (iced app) and folia-visualizer-core
// (offscreen renderer).

pub mod font;
pub mod geom;
pub mod glyphs;
pub mod text;
pub mod text_run;
pub mod typeface;

pub use cosmic_text;

pub use font::{Font, font_system, to_attributes};
pub use geom::{
    Color, Degrees, Padding, Pixels, Point, Radians, Rectangle, Size, Transformation, Vector,
};
pub use text::{Alignment, LineHeight, Paragraph, Shaping, Text, Wrapping};
