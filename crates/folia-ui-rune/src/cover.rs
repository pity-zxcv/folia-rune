//! Cover art: decode/cache pipeline and the virtualized library grid.
//!
//! ## Provenance of the numbers
//!
//! - **Responsive card widths** are a verbatim port of production
//!   `resolveGridViewCardBox` (`folia-ui/src/grid/collection.rs`): 180/220/250/
//!   280 px cards at the <768/<1440/<2000/≥2000 px window breakpoints, gaps
//!   derived from the production spacing minus the card width.
//! - **Cover corner radius** is production's `(8.0 × scale).max(2.0)`
//!   (`grid/collection.rs` line 464); at unit scale that is 8 px.
//! - **The decode pipeline** is rune's `ImageCache` (content-addressed,
//!   decode off the UI thread, linear-light mipmaps, ICC-correct) with
//!   `file_scaled` at the cell size — covers decode once per (path, cell,
//!   scale) and every cell shares the handle. Production covers arrive as
//!   local files: the library cover cache downloads remote art ahead of
//!   display, so this module takes paths, not URLs.
//! - **Virtualization** is rune's `virtual_grid` (auto column count reflowing
//!   on resize, remount-fast-path scrolling) — the production library grid's
//!   5,000-cell virtualization requirement, machine-verified in the spike.

use std::path::PathBuf;

use rune::{Color, El, GrowthSpec, ScrollSpec, col, el};

/// Production `GridViewLayout` — the card box at one window width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridViewLayout {
    pub card_width: f32,
    pub card_height: f32,
    pub spacing_x: f32,
    pub spacing_y: f32,
    pub max_distance: f32,
}

/// `resolveGridViewCardBox`: narrow, desktop, large desktop and ultra desktop
/// breakpoints, verbatim from production `grid/collection.rs`.
pub fn grid_view_layout(width: f32) -> GridViewLayout {
    if width < 768.0 {
        GridViewLayout { card_width: 180.0, card_height: 280.0, spacing_x: 205.0, spacing_y: 270.0, max_distance: 420.0 }
    } else if width < 1440.0 {
        GridViewLayout { card_width: 220.0, card_height: 330.0, spacing_x: 250.0, spacing_y: 320.0, max_distance: 500.0 }
    } else if width < 2000.0 {
        GridViewLayout { card_width: 250.0, card_height: 375.0, spacing_x: 285.0, spacing_y: 365.0, max_distance: 580.0 }
    } else {
        GridViewLayout { card_width: 280.0, card_height: 420.0, spacing_x: 320.0, spacing_y: 410.0, max_distance: 660.0 }
    }
}

/// Cover grid geometry. `cell` is the square cover edge in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoverGridSpec {
    /// Square cover cell edge in points.
    pub cell: f32,
    /// Gap between cells in points (production: spacing − card width).
    pub gap: f32,
    /// Cover corner radius in points (production: 8 at unit scale).
    pub radius: f32,
}

impl CoverGridSpec {
    /// Spec at the production breakpoint for `window_width`: cover cells at
    /// the card width (the cover is the card's square art area), gaps from
    /// the production spacing.
    pub fn for_width(window_width: f32) -> Self {
        let layout = grid_view_layout(window_width);
        Self { cell: layout.card_width, gap: layout.spacing_x - layout.card_width, radius: 8.0 }
    }

    /// The small-cell dense grid (spike harness geometry: 96 px cells, 8 px
    /// gap) for walls of covers rather than library browsing.
    pub fn dense() -> Self {
        Self { cell: 96.0, gap: 8.0, radius: 8.0 }
    }

    /// Production cover radius at a window scale: `(8 × scale).max(2)`.
    pub fn radius_at(scale: f32) -> f32 {
        (8.0 * scale).max(2.0)
    }
}

/// What the grid needs from app state. Covers are local files — the library
/// cover cache's output. The image cache lives in state because it is built
/// from the `AppSpec::setup` waker.
pub trait CoverLibrary {
    /// The cover file paths in display order.
    fn covers(&self) -> &[PathBuf];
    /// The shared image cache, once `setup` has run.
    fn image_cache(&self) -> Option<&rune::ImageCache>;
    /// Device pixels per point of the window (for decode sizing).
    fn window_scale(&self) -> f32 {
        1.0
    }
}

/// One cover cell: rounded, placeholder-filled, the decoded cover painted
/// over it once `file_scaled` produces pixels. Decoding is asynchronous — the
/// placeholder shows until the worker decode lands, exactly like production's
/// lazy cover loading.
pub fn cover_cell(key: String, cache: Option<&rune::ImageCache>, path: &std::path::Path, spec: CoverGridSpec, scale: f32) -> El {
    let mut cell = el()
        .key(key)
        .w(spec.cell)
        .h(spec.cell)
        .radius(spec.radius)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 });
    if let Some(cache) = cache {
        let image = cache.file_scaled(path, spec.cell, scale.max(1.0));
        cell = cell.pixels(image.pixels());
    }
    cell
}

/// The virtualized cover grid: a vertical scrollport over a `virtual_grid`
/// of cover cells. `virtual_grid` derives the column count from the viewport
/// width and reflows on resize without re-keying cells; only viewport rows
/// plus overscan are built — the 5,000-cover library case the spike
/// machine-verified.
///
/// `count` is the cover count the caller's view just read from state — view
/// re-runs on every invalidation, so it is always current (the count is eager
/// because virtualization must size the scrollport before rows build).
pub fn cover_grid<S: CoverLibrary + 'static>(key: &'static str, spec: CoverGridSpec, count: usize) -> El {
    crate::scrollbar::with_scrollbar(
        col().key(key).h_full().scroll(ScrollSpec::default()).child(
        col()
            .key("cover_grid_rows")
            .w_full()
            .growth(GrowthSpec::default())
            .gap(spec.gap)
            .virtual_grid(
                count,
                (spec.cell, spec.cell),
                move |s: &S, index| match s.covers().get(index) {
                    Some(path) => path.to_string_lossy().into_owned().into(),
                    None => format!("cover_cell_{index}").into(),
                },
                move |s: &S, index| {
                    let scale = s.window_scale();
                    match s.covers().get(index) {
                        Some(path) => {
                            let path = path.clone();
                            cover_cell_owned(format!("cover_cell_{index}"), s.image_cache(), &path, spec, scale)
                        }
                        None => el().w(spec.cell).h(spec.cell),
                    }
                },
            ),
        ),
    key,
    )
    .w_full()
    .h_full()
}

fn cover_cell_owned(key: String, cache: Option<&rune::ImageCache>, path: &std::path::Path, spec: CoverGridSpec, scale: f32) -> El {
    cover_cell(key, cache, path, spec, scale)
}
