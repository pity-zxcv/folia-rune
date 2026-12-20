//! Facade re-exports mirroring `iced_graphics`' module surface —
//! vendored canvas code refers to `crate::graphics::{geometry, mesh, ...}`.

pub use crate::cache::{self, Cache, Cached, Group, State};
pub use crate::color;
pub use crate::geometry::{self, Fill, LineCap, LineDash, LineJoin, Path, Stroke, Style};
pub use crate::gradient::{self, Gradient};
pub use crate::image::Image;
pub use crate::mesh;
pub use crate::text::Text;
