//! Shared upstream-spec scroll bars for the port's scroll viewports.
//!
//! Upstream (`src/index.css` 82-152) skins every
//! scrollable element with an 8px custom bar: track `#18181b` (zinc-900), thumb
//! `#3f3f46` (zinc-700) with `border-radius: 4px`, hover `#52525b` (zinc-600),
//! plus a 6px overlay variant (`rgba(255,255,255,0.18)` thumb, 999px radius,
//! hover `0.3`) for visualizer overlays. The port had no scrollbar visuals at
//! all; this module is the cross-cutting asset that closes the gap.
//!
//! The default bar consumes layout width exactly as Chromium's does: the
//! viewport and the track sit side by side in a row, so content never runs
//! underneath the track. The thumb's geometry rides `Live` values fed by the
//! viewport's `on_scroll_offset`, so scrolling and dragging never rebuild the
//! view.

use rune::{col, el, row, Color, El, Live, ScrollPos, Tx};

// Channels are linear sRGB (rune's color space) — precomputed with
/// `srgb_decode` from the upstream gamma hex values.

/// Upstream `--scrollbar-track` `#18181b` (zinc-900).
pub const TRACK: Color = Color { r: 0.009134, g: 0.009134, b: 0.01096, a: 1.0 };
/// Upstream `--scrollbar-thumb` `#3f3f46` (zinc-700).
pub const THUMB: Color = Color { r: 0.049707, g: 0.049707, b: 0.061246, a: 1.0 };
/// Upstream `--scrollbar-thumb-hover` `#52525b` (zinc-600).
pub const THUMB_HOVER: Color = Color { r: 0.084376, g: 0.084376, b: 0.104616, a: 1.0 };
/// Upstream scrollbar width/height: 8px.
pub const WIDTH: f32 = 8.0;
/// Upstream thumb border-radius: 4px.
pub const RADIUS: f32 = 4.0;
/// Minimum thumb length — below this a thumb becomes ungrabbable.
const MIN_THUMB: f32 = 16.0;

/// Overlay variant (upstream `.visualizer-overlay-scrollbar`): 6px wide, no
/// track fill, thumb `rgba(255,255,255,0.18)` at 999px radius, hover `0.3`.
pub mod overlay {
    use rune::Color;
    pub const WIDTH: f32 = 6.0;
    pub const RADIUS: f32 = 999.0;
    pub const THUMB: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.18 };
    pub const THUMB_HOVER: Color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.3 };
}

fn thumb_len(viewport: f32, max: f32, track_h: f32) -> f32 {
    if max <= 0.0 || track_h <= 0.0 {
        return 0.0;
    }
    let content = viewport + max;
    (track_h * viewport / content).max(MIN_THUMB).min(track_h)
}

fn thumb_y(offset: f32, max: f32, track_h: f32, len: f32) -> f32 {
    if max <= 0.0 {
        return 0.0;
    }
    (offset / max) * (track_h - len)
}

/// Wraps a vertical scroll viewport with the upstream-spec scroll bar.
///
/// The viewport keeps its own height sizing (explicit, full, or the row's
/// cross-axis stretch when the wrapper is given a definite height).
/// `viewport` is the element carrying `.scroll(...)`; pass it WITHOUT width
/// sizing — the wrapper owns horizontal sizing (the viewport flexes beside the
/// track column). Apply the viewport's original outer sizing (grow, width,
/// height) to the wrapper element this returns: the row imposes none of its
/// own. `key` must be the viewport's scroll key, used to target
/// `Tx::scroll_to_y` and page scrolls from the bar.
///
/// Divergences noted for v1: the bar column is always present even when the
/// content fits (Chromium hides it — most of the port's lists virtually always
/// overflow), and a track press pages once instead of repeating while held.
pub fn with_scrollbar(viewport: El, key: &str) -> El {
    let (rect, geom, viewport) = instrumented(viewport, key, WIDTH);
    let track_col = track_column(key, &rect, &geom, TRACK, THUMB, THUMB_HOVER, WIDTH, RADIUS);
    row()
        .key(format!("{key}__scrollarea"))
        .child(viewport.grow(1.0).min_w(0.0))
        .child(track_col)
}

/// [`with_scrollbar`] in the upstream overlay variant (visualizer overlay
/// scrollbars): 6px, no track fill, translucent white thumb. Does not consume
/// layout width — the bar floats over the viewport's end edge, and the
/// viewport keeps the caller's own sizing.
pub fn with_overlay_scrollbar(viewport: El, key: &str) -> El {
    let (rect, geom, viewport) = instrumented(viewport, key, overlay::WIDTH);
    let track_col = track_column(key, &rect, &geom, overlay::THUMB, overlay::THUMB, overlay::THUMB_HOVER, overlay::WIDTH, overlay::RADIUS);
    col()
        .key(format!("{key}__scrollarea"))
        .child(viewport)
        .child(
            el()
                .key(format!("{key}__sb_overlay"))
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w(overlay::WIDTH)
                .child(track_col),
        )
}

/// Attaches the scroll-position feed to the viewport: the thumb's rect in
/// `Live<[f32; 4]>` and the drag geometry `[track_h, scroll_max, offset]` in
/// `Live<[f32; 4]>`, both updated per scroll frame with no view rebuilds.
fn instrumented(viewport: El, key: &str, width: f32) -> (Live<[f32; 4]>, Live<[f32; 4]>, El) {
    let rect: Live<[f32; 4]> = Live::new([0.0, 0.0, WIDTH, 0.0]);
    let geom: Live<[f32; 4]> = Live::new([0.0, 0.0, 0.0, 0.0]);
    let feed = rect.clone();
    let feed_geom = geom.clone();
    let viewport = viewport.chain_scroll_offset(move |at: ScrollPos| {
        let track_h = at.drawn[1].max(at.viewport[1]);
        let len = thumb_len(at.viewport[1], at.max[1], track_h);
        let y = thumb_y(at.offset[1], at.max[1], track_h, len);
        feed.set([0.0, y, width, len]);
        feed_geom.set([track_h, at.max[1], at.offset[1], 0.0]);
    });
    let _ = key;
    (rect, geom, viewport)
}

fn track_column(key: &str, rect: &Live<[f32; 4]>, geom: &Live<[f32; 4]>, track: Color, thumb: Color, thumb_hover: Color, width: f32, radius: f32) -> El {
    let drag_key = key.to_string();
    let drag_geom = geom.clone();
    let drag_rect = rect.clone();
    let thumb_el = el()
        .key(format!("{key}__sb_thumb"))
        .absolute(0.0, 0.0)
        .w(width)
        .h(0.0)
        .radius(radius)
        .fill(thumb)
        .hover_fill(thumb_hover)
        .live_rect(rect)
        .on_drag_any(move |d, tx: &mut Tx| {
            if d.cancelled() {
                return;
            }
            match d.phase {
                rune::Phase::Down => {
                    // Grab: remember the exact scroll offset the drag started
                    // from (the feed carries it). The scroll-to-travel ratio is
                    // recomputed per Move because the thumb length (and so the
                    // travel range) follows the content.
                    d.data = drag_geom.get()[2];
                }
                rune::Phase::Move => {
                    let g = drag_geom.get();
                    let r = drag_rect.get();
                    let travel = (g[0] - r[3]).max(1.0);
                    if g[1] > 0.0 {
                        let ratio = g[1] / travel;
                        tx.scroll_to_y(drag_key.clone(), d.data + d.dy * ratio);
                        tx.live_only();
                    }
                }
                rune::Phase::Up => {}
            }
        });

    let page_key = key.to_string();
    let page_rect = rect.clone();
    col()
        .key(format!("{key}__sb_track"))
        .w(width)
        .h_full()
        .fill(track)
        .child(thumb_el)
        .on_drag_any(move |d, tx: &mut Tx| {
            if d.cancelled() || d.phase != rune::Phase::Down {
                return;
            }
            // A press on the track pages toward it: above the thumb pages up,
            // below pages down. Presses inside the thumb start the thumb's own
            // drag instead, so this only ever sees the bare track.
            let r = page_rect.get();
            let pages = if d.y < r[1] { -1 } else { 1 };
            tx.scroll_bar_page(page_key.clone(), pages);
        })
}
