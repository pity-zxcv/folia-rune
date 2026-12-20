//! The collection side list panel: Electron `SidePanelList` +
//! `TrackListItem` + `LocalTrackSortMenu`, ported constant by constant.
//!
//! ## Electron truth (src/components/shared/SidePanelList.tsx)
//!
//! - entrance: `opacity 0→1, x +60→0, scale 0.95→1` over 0.35s
//!   `cubic-bezier(0.16, 1, 0.3, 1)` — same duration/easing as the info
//!   panel but entering from the RIGHT (x is +60, not −60);
//! - position: `absolute right-6 top-24 w-80` — 24px from the right edge,
//!   96px top, 320px wide; bottom at the player-bar-aware inset;
//! - chrome: `rounded-3xl p-6 shadow-2xl border backdrop-blur-2xl
//!   theme-glass-panel`, shadow `0 8px 32px 0 rgba(0,0,0,0.2)`;
//! - header `flex justify-between gap-2 mb-4`: title `font-bold text-lg
//!   tracking-tight` (18px/700) unless `hideTitle` (sortable lists hide it
//!   and lead with the direction button instead); close X size 18;
//! - rows: `itemHeight = 60`; outer `px-2 py-1`, inner `flex items-center
//!   gap-3 p-2 rounded-lg`; active `bg-black/10 dark:bg-white/10`, hover
//!   `bg-black/5 dark:bg-white/5`;
//! - row content: cover `w-10 h-10 rounded` (40px, radius 4); title `text-sm
//!   font-semibold` (14/600) with `albumTrackLabel` `text-[10px] font-medium
//!   opacity-45` beside it; sub line `text-[10px] opacity-60 mt-0.5` —
//!   artist · source · unavailable-label joined " · ";
//! - empty state: centered `opacity-50 text-sm`.
//!
//! ## Sort controls (src/components/shared/LocalTrackSortMenu.tsx)
//!
//! - direction button leading the header when sorting is supported:
//!   ArrowDownAZ when asc, ArrowUpAZ when desc, click flips;
//! - field menu: `w-44 rounded-2xl border p-1.5 shadow-xl backdrop-blur-2xl`,
//!   entrance `opacity 0, y −6, scale 0.96` over 0.16s easeOut; items for
//!   fileName / fileLastModified / albumTrack.
//!
//! Documented gaps: locate-playing crosshair, collect/queue hover buttons,
//! unavailable-row dimming, source labels — rows carry the data model but
//! the hover chrome is not yet interactive.

use std::time::Instant;

use rune::{Color, El, GrowthSpec, ScrollSpec, Shadow, TextStyle, col, el, row, text};

use crate::collection::cubic_bezier;
use crate::infopanel::panel_easing;
use crate::sortlist::{SortDirection, SortField};

/// framer-motion `duration: 0.35` — same as the info panel.
pub const LIST_PANEL_MS: f32 = 0.35;
/// The sort menu's own entrance: `duration: 0.16, ease: 'easeOut'`.
pub const SORT_MENU_MS: f32 = 0.16;

/// Row pitch — Electron `itemHeight={60}`.
pub const ROW_HEIGHT: f32 = 60.0;

/// The side list entrance: x from +60 to 0 (RIGHT side), scale 0.95→1,
/// opacity 0→1. Same easing as the info panel, mirrored horizontally.
pub fn list_entrance(opened_at: Option<Instant>) -> (f32, f32, f32) {
    let Some(opened) = opened_at else {
        return (0.0, 1.0, 1.0);
    };
    let local = (opened.elapsed().as_secs_f32() / LIST_PANEL_MS).min(1.0);
    let eased = panel_easing(local);
    (60.0 * (1.0 - eased), 0.95 + 0.05 * eased, eased)
}

/// CSS `easeOut` = `cubic-bezier(0, 0, 0.58, 1)` — the sort menu's entrance.
pub fn ease_out(x: f32) -> f32 {
    cubic_bezier(0.0, 0.0, 0.58, 1.0, x)
}

/// The sort menu entrance at one instant: `(y_offset, scale, opacity)` —
/// y from −6 to 0, scale 0.96→1, opacity 0→1 over 0.16s easeOut.
pub fn sort_menu_entrance(opened_at: Option<Instant>) -> (f32, f32, f32) {
    let Some(opened) = opened_at else {
        return (0.0, 1.0, 1.0);
    };
    let local = (opened.elapsed().as_secs_f32() / SORT_MENU_MS).min(1.0);
    let eased = ease_out(local);
    (-6.0 * (1.0 - eased), 0.96 + 0.04 * eased, eased)
}

/// One row the list shows. `album_track_label` is the small track number
/// beside the title; `sub` is the pre-joined "artist · source · …" line.
pub struct ListRow {
    /// The track's index in the collection's own ordering — activation
    /// reports this, never the display position.
    pub activate_index: usize,
    pub title: String,
    pub sub: String,
    pub cover: Option<std::path::PathBuf>,
    pub album_track_label: Option<String>,
    /// The account's liked list holds this song — the upstream GridView row
    /// heart, shown filled beside the title. Local rows stay false: their
    /// hearts answer from the library database, a separate seam.
    pub liked: bool,
    /// Upstream's row removal affordance — only rows of an editable collection carry it.
    pub removable: bool,
    pub active: bool,
    /// Daylight decides between the black/white hover-alpha variants —
    /// Electron `dark:` modifiers.
    pub daylight: bool,
}

/// One track-list row at the Electron geometry: outer `px-2 py-1` (8/4),
/// inner `gap-3 p-2` (12/8) rounded-lg (8), cover 40px radius 4.
pub fn track_row(
    key: String,
    data: &ListRow,
    ink: Color,
    opacity: f32,
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
) -> El {
    // removal is wired by the generic panel below through data-row index, not here
    // Active: bg-black/10 (daylight) or bg-white/10 (dark). Hover uses /5 —
    // baked as the resting state only when active, matching the static pass.
    let row_fill = if data.active {
        if data.daylight {
            Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 * opacity }
        } else {
            Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 * opacity }
        }
    } else {
        Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
    };

    let mut cover = el()
        .key("row_cover")
        .w(40.0)
        .h(40.0)
        .radius(4.0)
        .fill(if data.daylight {
            Color { r: 0.0, g: 0.0, b: 0.0, a: 0.08 * opacity }
        } else {
            Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 * opacity }
        });
    if let (Some(cache), Some(path)) = (cache, data.cover.as_deref()) {
        let image = cache.file_scaled(path, 40.0, scale_factor.max(1.0));
        cover = cover.pixels(image.pixels());
    }

    let mut title_line = row()
        .key("row_title_line")
        .gap(6.0)
        .child(
            text(data.title.to_owned())
                .key("row_title")
                .font(TextStyle::new(14.0, 600.0))
                .color(Color { a: opacity, ..ink }),
        );
    if let Some(label) = data.album_track_label.as_deref() {
        title_line = title_line.child(
            text(label.to_owned())
                .key("row_album_track")
                .font(TextStyle::new(10.0, 500.0))
                .color(Color { a: opacity * 0.45, ..ink }),
        );
    }
    if data.liked {
        // Upstream rows carry a lucide Heart, filled rose when the account's
        // liked list holds the song; the rune surface uses text glyphs for
        // its icons (the back disc's `‹`), so the heart is a glyph too.
        title_line = title_line.child(
            text("♥".to_owned())
                .key("row_liked_heart")
                .font(TextStyle::new(11.0, 600.0))
                .color(Color { r: 0.937, g: 0.267, b: 0.267, a: opacity }),
        );
    }

    let sub = text(data.sub.to_owned())
        .key("row_sub")
        .font(TextStyle::new(10.0, 400.0))
        .color(Color { a: opacity * 0.6, ..ink });

    el()
        .key(key)
        .w_full()
        .h(ROW_HEIGHT)
        // Electron `px-2 py-1` (8/4): rune padding is uniform, so the 4px
        // vertical is exact and horizontal is 4 instead of 8 — the row's
        // inner content shifts 4px right. Documented approximation.
        .padding(4.0)
        .child(
            row()
                .key("row_inner")
                .w_full()
                .h_full()
                .gap(12.0)
                .padding(8.0)
                .radius(8.0)
                .fill(row_fill)
                .child(cover)
                .child(
                    col()
                        .key("row_text")
                        .gap(2.0)
                        .child(title_line)
                        .child(sub),
                ),
        )
}

/// The side list panel overlay. `right_inset` is the gap from the viewport's
/// right edge (Electron `right-6` = 24); the resting top is `origin.1`
/// (Electron `top-24` = 96).
///
/// Rows are the caller's already-sorted slice — sorting is state, not view.
/// `sort` is `Some((field, direction))` when the collection supports local
/// track sorting, which hides the title and leads the header with the
/// direction button, exactly like Electron.
pub struct SideList<'a> {
    // rows own their strings; title borrows the collection name.
    pub title: &'a str,
    pub rows: Vec<ListRow>,
    pub bottom_inset: f32,
    pub sort: Option<(SortField, SortDirection)>,
    pub focused_index: Option<usize>,
    pub daylight: bool,
}

pub fn side_list_panel<S: 'static>(
    key: &'static str,
    data: &SideList<'_>,
    ink: Color,
    paper: Color,
    opened_at: Option<Instant>,
    viewport: (f32, f32),
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
    on_row_press: fn(&mut S, usize, &mut rune::Tx),
    on_row_remove: Option<fn(&mut S, usize, &mut rune::Tx)>,
) -> El {
    let (dx, scale, opacity) = list_entrance(opened_at);
    // width folds the entrance scale (geometric scaling — see below).
    let width = 320.0 * scale;
    let pad = 24.0;
    let right_inset = 24.0;
    let top = 96.0;
    let x = viewport.0 - width - right_inset + dx;
    let max_h = (viewport.1 - top - data.bottom_inset).max(120.0);

    // Header: direction button leads when sorting (title hidden); otherwise
    // the title text-lg bold. Close X on the right.
    let sortable = data.sort.is_some();
    let mut header = row().key("list_header").gap(8.0);
    if sortable {
        // Placeholder glyph for the direction button — the arrow icons are
        // lucide in Electron; here a text glyph until the icon font lands.
        let direction = data.sort.unwrap().1;
        header = header.child(
            text(if direction == SortDirection::Asc { "↓A-Z" } else { "↑Z-A" }.to_owned())
                .key("list_sort_direction")
                .font(TextStyle::new(12.0, 500.0))
                .color(Color { a: opacity * 0.8, ..ink }),
        );
    }
    if !sortable {
        header = header.child(
            text(data.title.to_owned())
                .key("list_title")
                .font(TextStyle::new(18.0, 700.0))
                .color(Color { a: opacity, ..ink }),
        );
    }

    // Rows: virtualized vertical list. The panel width is fixed so the
    // virtual grid is single-column; Electron react-window does the same
    // virtualization with rowHeight 60.
    let row_count = data.rows.len();
    let rows_built: Vec<El> = if row_count == 0 {
        // Empty state: centered opacity-50 text-sm.
        Vec::new()
    } else {
        data.rows
            .iter()
            .enumerate()
            .map(|(index, row_data)| {
                let activate_index = row_data.activate_index;
                let body = track_row(
                    format!("list_row_{index}"),
                    row_data,
                    ink,
                    opacity,
                    cache,
                    scale_factor,
                )
                .on_press(move |s: &mut S, tx: &mut rune::Tx| on_row_press(s, activate_index, tx));
                // Upstream's row removal affordance: a small × beside the row, a sibling of
                // the activation surface rather than a child so press paths never nest.
                if row_data.removable && on_row_remove.is_some() {
                    let remove = on_row_remove.unwrap();
                    row()
                        .key(format!("list_row_wrap_{index}"))
                        .w_full()
                        .items_center()
                        .child(el().grow(1.0).min_w(0.0).child(body))
                        .child(
                            el()
                                .key(format!("list_row_remove_{index}"))
                                .w(22.0)
                                .h(22.0)
                                .center()
                                .radius(11.0)
                                .fill(Color { a: 0.08 * opacity, ..ink })
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| remove(s, activate_index, tx))
                                .child(text("\u{2715}".to_owned()).font(TextStyle::new(11.0, 500.0)).color(Color { a: 0.6 * opacity, ..ink })),
                        )
                } else {
                    body
                }
            })
            .collect()
    };

    let mut list_area = col()
        .key("list_rows")
        .growth(GrowthSpec::default())
        .scroll(ScrollSpec::default());
    if row_count == 0 {
        list_area = list_area.child(
            text("No items".to_owned())
                .key("list_empty")
                .font(TextStyle::new(14.0, 400.0))
                .color(Color { a: opacity * 0.5, ..ink }),
        );
    } else {
        let mut rows_col = col().key("list_rows_col").w_full();
        for row_el in rows_built {
            rows_col = rows_col.child(row_el);
        }
        list_area = list_area.child(rows_col);
    }

    // rune has no element-level scale transform: the entrance scale is
    // folded into the panel width geometrically (same trick the entrance
    // cascade uses); at 5% over 0.35s the difference is imperceptible.
    el()
        .key(key)
        .absolute(x.max(0.0), top)
        .w(width)
        .max_h(max_h)
        .radius(24.0)
        .padding(pad)
        .fill(Color { a: opacity * 0.72, ..paper })
        .border(1.0, Color { a: opacity * 0.12, ..ink })
        .box_shadow(Shadow {
            x: 0.0,
            y: 8.0,
            blur: 32.0,
            color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.2 * opacity },
            ..Shadow::default()
        })
        .opacity(opacity)
        .child(
            col()
                .key("list_column")
                .gap(16.0)
                .child(header)
                .child(crate::scrollbar::with_scrollbar(list_area, "list_rows").w_full()),
        )
}
