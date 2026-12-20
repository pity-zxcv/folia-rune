// iced-free wgpu offscreen renderer core for the Folia visualizer.
//
// The module tree intentionally mirrors iced_graphics/iced_wgpu/iced_core's internal `crate::`
// paths (`crate::core`, `crate::geometry`, `crate::graphics::*`, `crate::text`, `crate::mesh`, ...)
// so the vendored recording layer needs no renames. `crate::core` re-exports the shared iced-free
// types from `folia-render-text` plus the canvas-domain event/image/svg types vendored here.

pub mod action;
pub mod cache;
pub mod canvas;
pub mod color;
pub mod core;
pub mod device;
pub mod geometry;
pub mod gradient;
pub mod graphics;
pub mod image;
pub mod mesh;
pub mod prepared;
pub mod primitive;
pub mod raster;
pub mod text;

pub use action::Action;
pub use cache::{Cache, Group};
pub use canvas::Program;
pub use geometry::{Fill, Frame, Geometry, Path, Stroke, Style, Text};
pub use primitive::{CorePipeline, CorePrimitive, PipelineStore, Viewport};
pub use raster::{SceneData, SceneGpu};
