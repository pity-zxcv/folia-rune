//! The hex wall pan viewport: production `CollectionCanvas` geometry ported
//! to a rune container.
//!
//! ## Provenance
//!
//! Production (`folia-ui/src/grid/collection.rs`) is an iced canvas: cards at
//! `grid_position` pan under the viewport by `offset_x`/`offset_y`, scale and
//! fade by `hex_transform` distance falloff, centred on the viewport middle.
//! The port keeps every piece of that math:
//!
//! - card rect: `center = viewport/2 + grid_position + offsets`, size =
//!   card box × falloff scale — `card_rect` verbatim;
//! - visible-index bounding: the spiral never revisits an inner ring, so the
//!   render limit is `1 + 3·ring·(ring−1)` where the ring radius covers the
//!   viewport diagonal plus one pitch — `render_limit` verbatim;
//! - the skip rule: cards past `max_distance` at the opacity floor are not
//!   built at all.
//!
//! Pan input is the wheel handler (production pans on drag and wheel alike;
//! the drag leg wires through `on_drag` the same way and is left to the app).

use rune::{Color, El, el};
use rune::WheelHandler;

use crate::card::{HexCardFalloff, grid_position, hex_transform_with_falloff};
use crate::cover::grid_view_layout;

/// Production `card_rect`: the rectangle a card occupies at one index, given
/// viewport size and pan offsets. `(x, y, width, height)` in viewport points.
pub fn card_rect_with_falloff(index: usize, viewport: (f32, f32), offsets: (f32, f32), falloff: HexCardFalloff) -> (f32, f32, f32, f32) {
    let layout = grid_view_layout(viewport.0);
    let (x, y) = grid_position(index, layout);
    let scale = hex_transform_with_falloff((x + offsets.0).hypot(y + offsets.1), layout.max_distance, falloff).0;
    let width = layout.card_width * scale;
    let height = layout.card_height * scale;
    let center_x = viewport.0 / 2.0 + x + offsets.0;
    let center_y = viewport.1 / 2.0 + y + offsets.1;
    (center_x - width / 2.0, center_y - height / 2.0, width, height)
}

/// `card_rect` at the shipped-default falloff.
pub fn card_rect(index: usize, viewport: (f32, f32), offsets: (f32, f32)) -> (f32, f32, f32, f32) {
    card_rect_with_falloff(index, viewport, offsets, HexCardFalloff::default())
}

/// Production visible-index bounding: the spiral never revisits an inner
/// ring, so once the ring radius is beyond the viewport diagonal plus one
/// card pitch, later indexes cannot intersect the clip.
pub fn render_limit(count: usize, viewport: (f32, f32)) -> usize {
    let layout = grid_view_layout(viewport.0);
    let view_radius = viewport.0.hypot(viewport.1) / 2.0 + layout.spacing_x.max(layout.spacing_y);
    let ring = (view_radius / layout.spacing_x.min(layout.spacing_y).max(1.0)).ceil() as usize + 2;
    (1 + 3 * ring * ring.saturating_sub(1)).min(count)
}

/// Electron truth (`GridView.tsx`): the clipping radius centered on the
/// viewport middle — viewport corner radius + card corner radius + a 200px
/// fast-drag buffer. Cards whose center distance exceeds it are
/// `display: none` in production.
pub fn clip_radius(viewport: (f32, f32), layout: crate::cover::GridViewLayout) -> f32 {
    let viewport_radius = ((viewport.0 / 2.0).powi(2) + (viewport.1 / 2.0).powi(2)).sqrt();
    let card_radius = (layout.card_width.powi(2) + layout.card_height.powi(2)).sqrt() / 2.0;
    viewport_radius + card_radius + 200.0
}

/// Electron `computeHexCardFrame` visibility: center distance within
/// `clipRadius` AND center inside the viewport rect expanded by half the
/// (unscaled) card box plus the 96px visibility buffer
/// (`GRID_VIEW_CARD_VISIBILITY_BUFFER`). Cards outside are not built.
pub fn culled(index: usize, viewport: (f32, f32), offsets: (f32, f32)) -> bool {
    let layout = grid_view_layout(viewport.0);
    let (x, y) = grid_position(index, layout);
    let cx = x + offsets.0;
    let cy = y + offsets.1;
    let distance = cx.hypot(cy);
    if distance > clip_radius(viewport, layout) {
        return true;
    }
    const VISIBILITY_BUFFER: f32 = 96.0;
    cx.abs() > viewport.0 / 2.0 + layout.card_width / 2.0 + VISIBILITY_BUFFER
        || cy.abs() > viewport.1 / 2.0 + layout.card_height / 2.0 + VISIBILITY_BUFFER
}

/// Drag-pan scratch: rune's `Drag` carries cumulative `dx`/`dy` since the
/// press, so incremental panning needs the last-seen values kept across
/// move events. Embed in app state; feed every drag event through it.
///
/// Production pans the wall by the pointer delta one-to-one (`offset_x`/
/// `offset_y` move with the drag), which is what `wall_pan` receives.
#[derive(Debug, Default, Clone, Copy)]
pub struct DragPan {
    last: Option<(f32, f32)>,
}

impl DragPan {
    /// The incremental delta of one drag event, or `None` when the gesture
    /// is not a move. Down resets the baseline; Up clears it.
    pub fn update(&mut self, phase: rune::Phase, dx: f32, dy: f32) -> Option<(f32, f32)> {
        match phase {
            rune::Phase::Down => {
                self.last = Some((dx, dy));
                None
            }
            rune::Phase::Move => {
                let last = self.last.get_or_insert((dx, dy));
                let step = (dx - last.0, dy - last.1);
                *last = (dx, dy);
                Some(step)
            }
            rune::Phase::Up => {
                self.last = None;
                None
            }
        }
    }
}

/// What the wall needs from app state. Pan offsets are world-space points:
/// positive offsets move the world right/down under the viewport, matching
/// production `offset_x`/`offset_y` sign conventions.
pub trait HexWall {
    fn wall_offsets(&self) -> (f32, f32);
    /// The grid-view settings' user-tunable falloff end points
    /// (`gridViewMinCardScale`/`gridViewMinCardOpacity` upstream). The
    /// default keeps the shipped falloff for tests and simple hosts.
    fn hex_card_falloff(&self) -> HexCardFalloff {
        HexCardFalloff::default()
    }
    /// Apply a pan delta — production adds the drag/wheel delta to the
    /// offsets. Wheel events carry content-space dx/dy already.
    fn wall_pan(&mut self, dx: f32, dy: f32);
    /// Raw drag events for the pan leg. The default implementation routes
    /// them through a [`DragPan`]-style incremental conversion — implement
    /// with the scratch embedded in your state:
    ///
    /// ```ignore
    /// fn wall_drag(&mut self, phase: rune::Phase, dx: f32, dy: f32) {
    ///     if let Some((sx, sy)) = self.drag_pan.update(phase, dx, dy) {
    ///         self.wall_pan(sx, sy);
    ///     }
    /// }
    /// ```
    fn wall_drag(&mut self, _phase: rune::Phase, _dx: f32, _dy: f32) {}
}

/// The hex wall viewport: a clipped full-size container with the visible
/// cards absolutely placed at production positions, wheel-panned. `viewport`
/// is the viewport size in points — callers track their window size (the
/// shell knows it; production reads canvas bounds the same way).
///
/// `build_card(index, width, height, scale, opacity)` builds one card at the
/// falloff-derived size — use [`crate::card::card`] with
/// `CardGeometry { scale, opacity }`. `falloff` is the grid-view settings'
/// `minScale`/`minOpacity` pair; callers with a state object pass
/// `state.hex_card_falloff()`.
pub fn hex_wall<S: HexWall + 'static>(
    key: &'static str,
    count: usize,
    viewport: (f32, f32),
    offsets: (f32, f32),
    falloff: HexCardFalloff,
    build_card: impl Fn(usize, f32, f32, f32, f32) -> El,
) -> El {
    let layout = grid_view_layout(viewport.0);
    let limit = render_limit(count, viewport);
    let mut cards = Vec::new();
    for index in 0..limit {
        if culled(index, viewport, offsets) {
            continue;
        }
        let (x, y) = grid_position(index, layout);
        let distance = (x + offsets.0).hypot(y + offsets.1);
        let (scale, opacity, z) = hex_transform_with_falloff(distance, layout.max_distance, falloff);
        let (rx, ry, width, height) = card_rect_with_falloff(index, viewport, offsets, falloff);
        cards.push(
            build_card(index, width, height, scale, opacity)
                .absolute(rx, ry)
                .paint_order(z as i16),
        );
    }
    el()
        .key(key)
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .on_wheel_handler(WheelHandler::new(|s: &mut S, event, _tx| {
            s.wall_pan(event.dx, event.dy);
            true
        }))
        // The drag leg: production pans one-to-one with the pointer. Scratch
        // lives in the state's own `DragPan` because rune's cumulative dx/dy
        // needs a baseline — the state's `wall_drag` implementation decides
        // (typically `drag_pan.update(...)` then `wall_pan`).
        .on_drag(|s: &mut S, drag: &mut rune::Drag, _tx| {
            s.wall_drag(drag.phase, drag.dx, drag.dy);
        })
        .children(cards)
}

/// Fill in the paper behind the wall — production fills the canvas bounds
/// with the paper colour before any card.
pub fn hex_wall_surface(key: &'static str, paper: Color) -> El {
    el().key(key).w_full().h_full().fill(paper)
}
