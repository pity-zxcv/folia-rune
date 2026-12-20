//! Build and record 2D geometry — vendored `iced_graphics::geometry` +
//! `iced_wgpu::geometry` merged into the core's concrete types.

pub mod fill;
pub mod frame;
pub mod path;
pub mod stroke;

mod cache;
mod style;
mod text;

pub use cache::Cache;
pub use fill::Fill;
pub use frame::Frame;
pub use path::{Arc, Builder, Path};
pub use stroke::{LineCap, LineDash, LineJoin, Stroke};
pub use style::Style;
pub use text::Text;

pub use crate::gradient::{self, Gradient};

use crate::cache::{self as cache_layer, Cached};
use crate::image::Image;
use crate::mesh::Mesh;
use crate::text::Text as RecordedText;

use std::sync::Arc as StdArc;

/// A recorded piece of canvas geometry — meshes (lyon tessellation), images,
/// and text runs, either `Live` or backed by a [`Cache`](crate::canvas::Cache).
#[derive(Debug)]
pub enum Geometry {
    /// Freshly recorded geometry.
    Live {
        /// The tessellated meshes.
        meshes: Vec<Mesh>,
        /// The recorded images.
        images: Vec<Image>,
        /// The recorded text items.
        text: Vec<RecordedText>,
    },
    /// Cached geometry — semantically identical to `Live`, with shared buffers.
    Cached(GeometryCache),
}

/// The stored form of [`Geometry::Cached`].
///
/// Unlike iced_wgpu's `Cache` (which keeps cryoglyph glyph groups + mesh VBO
/// handles for its atlas/VBO renderers), this stores plain `Arc` batches — the
/// core rasterizer reads the recorded items directly and does its own
/// hash-keyed upload caching. `Cached` flattening is therefore trivial.
#[derive(Debug, Clone, Default)]
pub struct GeometryCache {
    /// The tessellated meshes.
    pub meshes: Option<StdArc<[Mesh]>>,
    /// The recorded images.
    pub images: Option<StdArc<[Image]>>,
    /// The recorded text items.
    pub text: StdArc<[RecordedText]>,
}

impl Cached for Geometry {
    type Cache = GeometryCache;

    fn load(cache: &Self::Cache) -> Self {
        Geometry::Cached(cache.clone())
    }

    fn cache(self, _group: cache_layer::Group, _previous: Option<Self::Cache>) -> Self::Cache {
        match self {
            Self::Live {
                meshes,
                images,
                text,
            } => GeometryCache {
                meshes: if meshes.is_empty() {
                    None
                } else {
                    Some(StdArc::from(meshes))
                },
                images: if images.is_empty() {
                    None
                } else {
                    Some(StdArc::from(images))
                },
                text: StdArc::from(text),
            },
            Self::Cached(cache) => cache,
        }
    }
}

impl Geometry {
    /// Flattens the [`Geometry`] into its recorded items — resolves
    /// [`Geometry::Cached`] into an equivalent `Live` view.
    ///
    /// `meshes`/`images`/`text` borrows from `self` where possible; `Cached`
    /// variants clone the shared `Arc` batches.
    pub fn flatten(&self) -> FlatGeometry<'_> {
        match self {
            Geometry::Live {
                meshes,
                images,
                text,
            } => FlatGeometry {
                meshes: Flattened::Borrowed(meshes),
                images: Flattened::Borrowed(images),
                text: Flattened::Borrowed(text),
            },
            Geometry::Cached(cache) => FlatGeometry {
                meshes: cache
                    .meshes
                    .as_ref()
                    .map_or(Flattened::Borrowed(&[]), |m| Flattened::Shared(m)),
                images: cache
                    .images
                    .as_ref()
                    .map_or(Flattened::Borrowed(&[]), |i| Flattened::Shared(i)),
                text: Flattened::Shared(&cache.text),
            },
        }
    }
}

/// A borrowed-or-shared batch of recorded items.
pub enum Flattened<'a, T> {
    /// Items borrowed from `Live` geometry.
    Borrowed(&'a [T]),
    /// Items shared from a `Cached` batch.
    Shared(&'a StdArc<[T]>),
}

impl<T> Flattened<'_, T> {
    /// Returns the items as a slice.
    pub fn as_slice(&self) -> &[T] {
        match self {
            Flattened::Borrowed(items) => items,
            Flattened::Shared(items) => items,
        }
    }
}

impl<T> std::ops::Deref for Flattened<'_, T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}

/// The flattened recorded items of a [`Geometry`].
pub struct FlatGeometry<'a> {
    /// The tessellated meshes.
    pub meshes: Flattened<'a, Mesh>,
    /// The recorded images.
    pub images: Flattened<'a, Image>,
    /// The recorded text items.
    pub text: Flattened<'a, RecordedText>,
}

