//! The collection cut-in info panel: Electron `GridView.tsx`
//! `showCutInPanel` overlay, ported constant by constant.
//!
//! ## Electron truth (audit: docs/migration/ELECTRON-AUDIT-collection.md)
//!
//! - position: `absolute left-6 top-24 w-80` — 24px left, 96px top, 320px
//!   wide; bottom edge at the player-bar-aware inset (`useSidePanelBottomPx`,
//!   passed in as `bottom_inset`);
//! - chrome: `rounded-3xl` (24px), `p-6` (24px padding), `backdrop-blur-2xl`
//!   glass panel, border at ink 12%, shadow `0 8px 32px rgba(0,0,0,0.2)`;
//! - entrance: `opacity 0→1, x −60→0, scale 0.95→1` over 0.35s easing
//!   `cubic-bezier(0.16, 1, 0.3, 1)` (framer-motion tween);
//! - content: cover `aspect-square rounded-2xl mb-4`; title `text-xl
//!   font-bold line-clamp-2`; counts line `text-[10px] opacity-40 mt-1.5`
//!   ("N songs • M plays"); description `text-xs opacity-65 leading-relaxed
//!   max-h-40` pre-wrap scroller; buttons area `mt-4 pt-4 border-t` with the
//!   inverted play-all pill (`background: text-primary, color: bg-color`).
//!
//! Documented gaps (data model not yet in app state): creator avatar row,
//! subscribe star, album artist links, daily-recommendation controls,
//! edit-mode rename input.

use std::time::Instant;

use rune::{Color, El, Shadow, TextStyle, col, el, row, text};

use crate::collection::cubic_bezier;

/// framer-motion `transition={{ duration: 0.35, ease: [0.16, 1, 0.3, 1] }}`.
pub const PANEL_MS: f32 = 0.35;
pub fn panel_easing(x: f32) -> f32 {
    cubic_bezier(0.16, 1.0, 0.3, 1.0, x)
}

/// The panel's entrance state at one instant: `(x_offset, scale, opacity)`
/// — x from −60 to 0, scale 0.95 to 1, opacity 0 to 1. `None` once the
/// entrance is spent.
pub fn panel_entrance(opened_at: Option<Instant>) -> (f32, f32, f32) {
    let Some(opened) = opened_at else { return (0.0, 1.0, 1.0) };
    let local = (opened.elapsed().as_secs_f32() / PANEL_MS).min(1.0);
    let eased = panel_easing(local);
    (-60.0 * (1.0 - eased), 0.95 + 0.05 * eased, eased)
}

/// The cut-in info panel overlay. `origin` is the top-left resting position
/// — production pins it at (24, 96) — and `viewport` bounds its height.
/// The data one panel shows — pulled off the collection state by the
/// caller (the `CollectionScreen` trait's `info_*` accessors).
pub struct InfoPanel<'a> {
    pub name: &'a str,
    pub cover: Option<&'a std::path::Path>,
    pub description: Option<&'a str>,
    pub track_count: Option<u64>,
    pub play_count: Option<u64>,
    pub bottom_inset: f32,
    pub actions: Vec<String>,
}

pub fn info_panel(
    key: &'static str,
    data: &InfoPanel<'_>,
    ink: Color,
    paper: Color,
    opened_at: Option<Instant>,
    origin: (f32, f32),
    viewport: (f32, f32),
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
) -> El {
    let (dx, scale, opacity) = panel_entrance(opened_at);
    let width = 320.0 * scale;
    let pad = 24.0;
    let max_h = (viewport.1 - origin.1 - data.bottom_inset).max(120.0);

    // Cover: aspect-square at the panel content width, rounded 16, margin-bottom 16.
    let content_w = 320.0 - pad * 2.0;
    let cover_side = (content_w * scale).max(1.0);
    let mut cover = el()
        .key("info_cover")
        .w(cover_side)
        .h(cover_side)
        .radius(16.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 });
    if let (Some(cache), Some(path)) = (cache, data.cover) {
        let image = cache.file_scaled(path, cover_side, scale_factor.max(1.0));
        cover = cover.pixels(image.pixels());
    }

    // Title: text-xl (20px) bold, up to two lines.
    let title = text(data.name.to_owned())
        .key("info_title")
        .font(TextStyle::new(20.0, 700.0))
        .color(Color { a: opacity, ..ink });

    // Counts line: text-[10px] opacity-40 — "N songs • M plays".
    let mut counts_parts = Vec::new();
    if let Some(n) = data.track_count {
        counts_parts.push(format!("{n} songs"));
    }
    if let Some(n) = data.play_count {
        counts_parts.push(format!("{n} plays"));
    }
    let counts = text(counts_parts.join(" • "))
        .key("info_counts")
        .font(TextStyle::new(10.0, 400.0))
        .color(Color { a: opacity * 0.4, ..ink });

    let mut body = col()
        .key("info_body")
        .gap(6.0)
        .child(title)
        .child(el().key("info_counts_gap").h(1.0))
        .child(counts);

    // Description: text-xs opacity-65, pre-wrap, max-h-40 scroller.
    if let Some(description) = data.description.filter(|d| !d.is_empty()) {
        body = body.child(
            text(description.to_owned())
                .key("info_description")
                .font(TextStyle::new(12.0, 400.0))
                .color(Color { a: opacity * 0.65, ..ink }),
        );
    }

    if !data.actions.is_empty() {
        let line = el()
            .key("info_actions_rule")
            .w_full()
            .h(1.0)
            .fill(Color { a: opacity * 0.12, ..ink });
        let normal_fill = if paper.r + paper.g + paper.b < 1.5 {
            Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 * opacity }
        } else {
            Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 * opacity }
        };
        let mut actions_col = col().key("info_actions").gap(8.0).child(line);
        if let Some(play_label) = data.actions.first() {
            actions_col = actions_col.child(
                row()
                    .key("info_action_play_split")
                    .w_full()
                    .h(38.0)
                    .radius(999.0)
                    .fill(Color { a: opacity, ..ink })
                    .clip_x()
                    .child(
                        row()
                            .key("info_action_play_main")
                            .grow(1.0)
                            .h_full()
                            .center()
                            .gap(6.0)
                            .child(text("▶").font(TextStyle::new(12.0, 700.0)).color(Color { a: opacity, ..paper }))
                            .child(text(play_label.clone()).font(TextStyle::new(12.0, 700.0)).color(Color { a: opacity, ..paper })),
                    )
                    .child(el().key("info_action_shuffle_rule").w(1.0).h_full().fill(Color { a: opacity * 0.30, ..paper }))
                    .child(
                        el()
                            .key("info_action_shuffle")
                            .w(46.0)
                            .h_full()
                            .center()
                            .child(text("⤨").font(TextStyle::new(14.0, 500.0)).color(Color { a: opacity, ..paper })),
                    ),
            );
        }
        for (index, label) in data.actions.iter().enumerate().skip(1) {
            let icon = match index {
                1 => "☰+",
                2 => "▤",
                3 => "↻",
                _ => "＋",
            };
            actions_col = actions_col.child(
                row()
                    .key(format!("info_action_{index}").leak())
                    .w_full()
                    .h(34.0)
                    .radius(999.0)
                    .fill(normal_fill)
                    .center()
                    .gap(7.0)
                    .child(text(icon).font(TextStyle::new(12.0, 500.0)).color(Color { a: opacity * 0.82, ..ink }))
                    .child(text(label.clone()).font(TextStyle::new(12.0, 600.0)).color(Color { a: opacity * 0.88, ..ink })),
            );
        }
        body = body.child(actions_col);
    }

    el()
        .key(key)
        .absolute((origin.0 + dx).max(0.0), origin.1)
        .w(width)
        .max_h(max_h)
        .radius(24.0)
        .fill(Color { a: 0.72 * opacity, ..paper })
        .border(1.0, Color { a: 0.12 * opacity, ..ink })
        .box_shadow(Shadow {
            x: 0.0,
            y: 8.0,
            blur: 32.0,
            color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.2 * opacity },
            ..Shadow::default()
        })
        .padding(pad)
        .opacity(opacity)
        .child(
            col()
                .key("info_rows")
                .gap(16.0)
                .child(cover)
                .child(body),
        )
}
