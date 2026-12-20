//! Vendored `iced_graphics::geometry::cache` — `canvas::Cache` specialized to the
//! core's concrete [`Frame`]/[`Geometry`] (no renderer generics).

use crate::cache::{self, Cached};
use crate::core::{Rectangle, Size};
use crate::geometry::{Frame, Geometry, GeometryCache};

pub use crate::cache::Group;

/// A simple cache that stores generated geometry to avoid recomputation.
///
/// A [`Cache`] will not redraw its geometry unless the dimensions of its layer
/// change or it is explicitly cleared.
pub struct Cache {
    raw: crate::cache::Cache<Data>,
}

#[derive(Debug, Clone)]
struct Data {
    bounds: Rectangle,
    geometry: GeometryCache,
}

impl Cache {
    /// Creates a new empty [`Cache`].
    pub fn new() -> Self {
        Cache {
            raw: cache::Cache::new(),
        }
    }

    /// Creates a new empty [`Cache`] with the given [`Group`].
    ///
    /// Caches within the same group may reuse internal rendering storage.
    /// You should generally group caches that are likely to change together.
    pub fn with_group(group: Group) -> Self {
        Cache {
            raw: cache::Cache::with_group(group),
        }
    }

    /// Clears the [`Cache`], forcing a redraw the next time it is used.
    pub fn clear(&self) {
        self.raw.clear();
    }

    /// Draws geometry using the provided closure and stores it in the [`Cache`].
    ///
    /// The closure will only be called when
    /// - the size has changed since the previous draw call.
    /// - the [`Cache`] is empty or has been explicitly cleared.
    pub fn draw(&self, size: Size, draw_fn: impl FnOnce(&mut Frame)) -> Geometry {
        self.draw_with_bounds(Rectangle::with_size(size), draw_fn)
    }

    /// Draws geometry using the provided closure and stores it in the [`Cache`].
    ///
    /// Analogous to [`draw`](Self::draw), but takes a clipping [`Rectangle`]
    /// instead of a [`Size`].
    pub fn draw_with_bounds(
        &self,
        bounds: Rectangle,
        draw_fn: impl FnOnce(&mut Frame),
    ) -> Geometry {
        use std::ops::Deref;

        let state = self.raw.state();

        let previous = match state.borrow().deref() {
            cache::State::Empty { previous } => {
                previous.as_ref().map(|data| data.geometry.clone())
            }
            cache::State::Filled { current } => {
                if current.bounds == bounds {
                    return Cached::load(&current.geometry);
                }

                Some(current.geometry.clone())
            }
        };

        let mut frame = Frame::with_bounds(bounds);
        draw_fn(&mut frame);

        let geometry = frame.into_geometry().cache(self.raw.group(), previous);
        let result = Cached::load(&geometry);

        *state.borrow_mut() = cache::State::Filled {
            current: Data { bounds, geometry },
        };

        result
    }
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", &self.raw)
    }
}

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}
