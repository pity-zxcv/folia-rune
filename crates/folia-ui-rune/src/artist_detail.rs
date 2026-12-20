//! Visible artist-detail surface: the grid suite's artist page assembly.
//!
//! Geometry and visibility rules are verbatim from Electron
//! `library/suites/grid/artist/ArtistGridView.tsx`; the card face follows
//! `shared/PolaroidCard.tsx`. Remote-cover resolution stays a host concern:
//! like the collection surface, pixels are read from the library cover cache
//! as local files while the item keeps upstream's URL identity.

use std::path::Path;

use rune::{Color, El, Shadow, TextStyle, col, el, text};

use crate::artist_grid::{ArtistGridItem, ArtistGridItemKind, build_artist_grid_coords};
use crate::cover::cover_cell;
use crate::cover::CoverGridSpec;
use crate::tokens_upstream::motion;

/// Upstream `HEX_CARD_CENTER_SCALE` as a double-precision constant.
pub const ARTIST_HEX_CARD_CENTER_SCALE: f64 = 1.1;

/// Upstream focus-commit throttle in the rAF loop.
pub const ARTIST_FOCUS_COMMIT_MS: u64 = 200;
/// Upstream wheel multiplier (`deltaScale = unit * 2.8`).
pub const ARTIST_WHEEL_MULTIPLIER: f64 = 2.8;
/// Upstream clip buffer (`+ 200`).
pub const ARTIST_CLIP_BUFFER: f64 = 200.0;

/// Upstream `clipRadius`: viewport half-diagonal + card half-diagonal + 200.
pub fn artist_clip_radius(viewport: (f64, f64), card_width: f64, card_height: f64) -> f64 {
    let viewport_radius = ((viewport.0 / 2.0).powi(2) + (viewport.1 / 2.0).powi(2)).sqrt();
    let card_radius = (card_width.powi(2) + card_height.powi(2)).sqrt() / 2.0;
    viewport_radius + card_radius + ARTIST_CLIP_BUFFER
}

/// Upstream `renderRadius`.
pub fn artist_render_radius(clip_radius: f64, spacing_x: f64, spacing_y: f64) -> f64 {
    clip_radius + spacing_x.max(spacing_y) * 1.5
}

/// Upstream `renderRing`.
pub fn artist_render_ring(render_radius: f64, spacing_x: f64, spacing_y: f64) -> i32 {
    (render_radius / spacing_x.min(spacing_y)).ceil() as i32 + 1
}

/// Upstream `dragBounds`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtistDragBounds {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

impl ArtistDragBounds {
    pub fn clamp(self, target: (f64, f64)) -> (f64, f64) {
        (target.0.clamp(self.left, self.right), target.1.clamp(self.top, self.bottom))
    }
}

/// Upstream `dragBounds` derivation: coordinates plus the viewport half-size
/// less two spacings, floored at zero.
pub fn artist_drag_bounds(
    coords: &[crate::artist_grid::ArtistGridCoord],
    viewport: (f64, f64),
    spacing_x: f64,
    spacing_y: f64,
) -> ArtistDragBounds {
    if coords.is_empty() {
        return ArtistDragBounds { left: 0.0, right: 0.0, top: 0.0, bottom: 0.0 };
    }
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for coord in coords {
        min_x = min_x.min(coord.base_x);
        max_x = max_x.max(coord.base_x);
        min_y = min_y.min(coord.base_y);
        max_y = max_y.max(coord.base_y);
    }
    let buffer_x = (viewport.0 / 2.0 - 2.0 * spacing_x).max(0.0);
    let buffer_y = (viewport.1 / 2.0 - 2.0 * spacing_y).max(0.0);
    ArtistDragBounds {
        left: -max_x - buffer_x,
        right: -min_x + buffer_x,
        top: -max_y - buffer_y,
        bottom: -min_y + buffer_y,
    }
}

/// Upstream wheel target. `delta_mode` uses DOM values (0 pixel, 1 line,
/// 2 page); rune normally delivers pixel-normalized deltas, so hosts pass 0
/// unless they still have a DOM-style mode.
pub fn artist_wheel_target(
    current: (f64, f64),
    delta: (f64, f64),
    delta_mode: u32,
    viewport_height: f64,
    bounds: ArtistDragBounds,
) -> (f64, f64) {
    let unit = match delta_mode {
        1 => 32.0,
        2 => viewport_height.max(1.0),
        _ => 1.0,
    } * ARTIST_WHEEL_MULTIPLIER;
    bounds.clamp((current.0 - delta.0 * unit, current.1 - delta.1 * unit))
}

/// One item's camera-relative frame in the upstream centralized rAF loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtistCardFrame {
    pub center_x: f64,
    pub center_y: f64,
    pub distance: f64,
    pub scale: f64,
    pub opacity: f64,
    pub z_index: i32,
    pub visible: bool,
    pub queue_opacity: f64,
    pub queue_enabled: bool,
    pub play_opacity: f64,
    pub play_scale: f64,
    pub play_enabled: bool,
}

/// Upstream rAF transform/opacity/LOD calculation for one coordinate.
pub fn artist_card_frame(
    base: (f64, f64),
    camera: (f64, f64),
    max_distance: f64,
    clip_radius: f64,
    lod_start: f64,
    lod_end: f64,
    min_card_scale: f64,
    min_card_opacity: f64,
) -> ArtistCardFrame {
    let center_x = base.0 + camera.0;
    let center_y = base.1 + camera.1;
    let distance = center_x.hypot(center_y);
    let t = (distance / max_distance).min(1.0);
    let scale = ARTIST_HEX_CARD_CENTER_SCALE - (ARTIST_HEX_CARD_CENTER_SCALE - min_card_scale) * t;
    let opacity = 1.0 - (1.0 - min_card_opacity) * t;
    let z_index = (50.0 - 49.0 * t).round() as i32;
    let (queue_opacity, queue_enabled) = if distance > lod_end {
        (0.0, false)
    } else if distance < lod_start {
        (1.0, true)
    } else {
        (1.0 - (distance - lod_start) / (lod_end - lod_start), true)
    };
    let (play_opacity, play_scale, play_enabled) = if distance < 40.0 {
        let pt = distance / 40.0;
        (1.0 - pt, 1.0 - 0.2 * pt, true)
    } else {
        (0.0, 0.8, false)
    };
    ArtistCardFrame {
        center_x,
        center_y,
        distance,
        scale,
        opacity,
        z_index,
        visible: distance <= clip_radius,
        queue_opacity,
        queue_enabled,
        play_opacity,
        play_scale,
        play_enabled,
    }
}

/// Upstream closest-index scan over active coordinates.
pub fn artist_closest_index(coords: &[crate::artist_grid::ArtistGridCoord], camera: (f64, f64), fallback: usize) -> usize {
    let mut closest = fallback;
    let mut min_dist_sq = f64::INFINITY;
    for coord in coords {
        let x = coord.base_x + camera.0;
        let y = coord.base_y + camera.1;
        let dist_sq = x * x + y * y;
        if dist_sq < min_dist_sq {
            min_dist_sq = dist_sq;
            closest = coord.index;
        }
    }
    closest
}

/// Upstream arrow-key candidate rule and nearest match.
pub fn artist_arrow_next(
    coords: &[crate::artist_grid::ArtistGridCoord],
    focused: usize,
    key: &str,
) -> Option<usize> {
    let current = coords.iter().find(|coord| coord.index == focused)?;
    let mut best = None;
    let mut min_dist = f64::INFINITY;
    for coord in coords {
        if coord.index == focused {
            continue;
        }
        let dx = coord.base_x - current.base_x;
        let dy = coord.base_y - current.base_y;
        let is_match = match key {
            "ArrowLeft" => dx < -50.0 && dy.abs() < 180.0,
            "ArrowRight" => dx > 50.0 && dy.abs() < 180.0,
            "ArrowUp" => dy < -50.0 && dx.abs() < 200.0,
            "ArrowDown" => dy > 50.0 && dx.abs() < 200.0,
            _ => false,
        };
        if is_match {
            let dist = dx * dx + dy * dy;
            if dist < min_dist {
                min_dist = dist;
                best = Some(coord.index);
            }
        }
    }
    best
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn optional_utf16_len(text: Option<&str>) -> usize {
    text.map_or(0, utf16_len)
}

/// Upstream `textLength` in `PolaroidCard` (JavaScript `.length`, therefore
/// UTF-16 units rather than Unicode scalar count).
pub fn polaroid_text_length(item: &ArtistGridItem) -> usize {
    let mut len = utf16_len(&item.name);
    len += optional_utf16_len(item.subtitle.as_deref());
    len += optional_utf16_len(item.description.as_deref());
    if item.kind == ArtistGridItemKind::Song {
        if let Some(track) = item.raw_track.as_ref() {
            len += track
                .get("album")
                .and_then(|album| album.get("name"))
                .and_then(serde_json::Value::as_str)
                .map_or(0, utf16_len);
        }
    }
    len
}

/// Upstream polaroid growth table.
pub fn polaroid_scale_factor(full_bleed_cover: bool, text_length: usize) -> f64 {
    if full_bleed_cover {
        1.0
    } else if text_length > 100 {
        1.18
    } else if text_length > 65 {
        1.12
    } else if text_length > 35 {
        1.06
    } else {
        1.0
    }
}

/// Upstream `dynamicWidth` / `dynamicHeight`.
pub fn polaroid_dimensions(card_width: f64, card_height: f64, item: &ArtistGridItem, full_bleed_cover: bool) -> (f64, f64) {
    let factor = polaroid_scale_factor(full_bleed_cover, polaroid_text_length(item));
    (card_width * factor, card_height * factor)
}

/// `polaroidCardParts.ts` `formatCardDuration` — milliseconds to `m:ss`.
pub fn format_polaroid_duration_ms(duration_ms: f64) -> String {
    let total = if duration_ms.is_finite() { duration_ms.max(0.0) } else { 0.0 };
    let minutes = (total / 60000.0).floor() as u64;
    let seconds = ((total % 60000.0) / 1000.0).floor() as u64;
    format!("{minutes}:{seconds:02}")
}

/// Localized strings and capability flags the surface paints. Text is owned
/// by the host because i18n is outside this crate.
#[derive(Debug, Clone, Default)]
pub struct ArtistDetailChrome {
    pub title: String,
    pub kind_label: String,
    pub popular_songs_label: String,
    pub artist_albums_label: String,
    pub no_description_label: String,
    pub songs_unit: String,
    pub albums_unit: String,
    pub track_count: Option<f64>,
    pub album_count: Option<f64>,
    pub loading_label: String,
    pub empty_label: String,
    pub retry_label: String,
    pub enqueue_scope_label: String,
    pub all_songs_label: String,
    pub show_enqueue_scope: bool,
    pub enqueue_scope_enabled: bool,
    pub show_open_all_songs: bool,
    pub open_all_songs_enabled: bool,
    pub show_loading_or_retry: bool,
    pub loading: bool,
    pub failed: bool,
    pub show_empty: bool,
}

impl ArtistDetailChrome {
    pub fn artist_albums_label(&self) -> &str {
        &self.artist_albums_label
    }
}

/// What the visible artist surface reads and mutates on host state.
pub trait ArtistDetailScreen {
    fn artist_detail_viewport(&self) -> (f32, f32);
    fn artist_detail_items(&self) -> &[ArtistGridItem];
    fn artist_detail_camera(&self) -> (f32, f32);
    fn artist_detail_focused(&self) -> usize;
    fn artist_detail_chrome(&self) -> ArtistDetailChrome;
    fn artist_detail_paper(&self) -> Color;
    fn artist_detail_ink(&self) -> Color;
    fn artist_detail_accent(&self) -> Color;
    fn artist_detail_daylight(&self) -> bool;
    fn artist_detail_square_cards(&self) -> bool { false }
    fn artist_detail_full_bleed_cover(&self) -> bool { false }
    fn artist_detail_min_card_scale(&self) -> f64 { 0.45 }
    fn artist_detail_min_card_opacity(&self) -> f64 { 0.4 }
    fn artist_detail_cover_path<'a>(&'a self, _item: &ArtistGridItem) -> Option<&'a Path> { None }
    fn artist_detail_image_cache(&self) -> Option<&rune::ImageCache> { None }
    fn artist_detail_window_scale(&self) -> f32 { 1.0 }

    /// Exact wheel target computed by the surface; the host owns springing or
    /// inertia because rune's gesture clock is host-side.
    fn artist_detail_wheel_to(&mut self, _target: (f64, f64), _tx: &mut rune::Tx) {}
    fn artist_detail_drag(&mut self, _phase: rune::el::Phase, _dx: f32, _dy: f32, _tx: &mut rune::Tx) {}
    fn artist_detail_center(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    fn artist_detail_activate(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    fn artist_detail_enqueue_song(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    fn artist_detail_back(&mut self, _tx: &mut rune::Tx) {}
    fn artist_detail_toggle_info(&mut self, _tx: &mut rune::Tx) {}
    fn artist_detail_retry_or_reload(&mut self, _tx: &mut rune::Tx) {}
    fn artist_detail_enqueue_scope(&mut self, _tx: &mut rune::Tx) {}
    fn artist_detail_open_all_songs(&mut self, _tx: &mut rune::Tx) {}
}

fn scaled_text(content: String, key: &'static str, size: f32, weight: f32, color: Color) -> El {
    text(content).key(key).font(TextStyle::new(size.max(1.0), weight)).color(color)
}

fn cover_or_placeholder(
    key: String,
    path: Option<&Path>,
    side: f32,
    radius: f32,
    daylight: bool,
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
) -> El {
    let placeholder = if daylight {
        Color { r: 0.82, g: 0.82, b: 0.85, a: 0.60 }
    } else {
        Color { r: 0.16, g: 0.16, b: 0.20, a: 0.60 }
    };
    let mut cell = el().key(key.clone()).w(side).h(side).radius(radius).fill(placeholder).clip_x().clip_y();
    if let Some(path) = path {
        cell = cell.child(cover_cell(key, cache, path, CoverGridSpec { cell: side, gap: 0.0, radius }, scale_factor));
    } else {
        cell = cell.center().child(text("◎").font(TextStyle::new((side * 0.24).min(48.0), 300.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.20 }));
    }
    cell
}

fn polaroid_face(
    item: &ArtistGridItem,
    width: f32,
    height: f32,
    frame: ArtistCardFrame,
    paper: Color,
    ink: Color,
    daylight: bool,
    focused: bool,
    cover_path: Option<&Path>,
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
    full_bleed: bool,
) -> El {
    let scale = frame.scale as f32;
    let opacity = frame.opacity as f32;
    let width = width * scale;
    let height = height * scale;
    let pad = 12.0 * scale;
    let outer_radius = 12.0 * scale;
    let cover_radius = 8.0 * scale;
    let face = Color { a: 0.95 * opacity, ..paper };
    let border_alpha = if focused { 0.32 } else { 0.05 };

    if full_bleed {
        let scrim_shade = if daylight { 1.0 } else { 0.0 };
        let mut content = el()
            .key("artist_polaroid_fullbleed")
            .w(width)
            .h(height)
            .radius(outer_radius)
            .fill(if daylight { Color { r: 0.88, g: 0.88, b: 0.90, a: opacity } } else { Color { r: 0.12, g: 0.12, b: 0.16, a: opacity } })
            .clip_x()
            .clip_y();
        if let Some(path) = cover_path {
            let cover_side = width.max(height);
            content = content.child(
                cover_cell(
                    "artist_fullbleed_cover".to_owned(),
                    cache,
                    path,
                    CoverGridSpec { cell: cover_side, gap: 0.0, radius: 0.0 },
                    scale_factor,
                )
                .absolute(-(cover_side - width) / 2.0, -(cover_side - height) / 2.0),
            );
        }
        content = content.child(
            el()
                .key("artist_fullbleed_scrim")
                .absolute(0.0, height * 0.26)
                .w(width)
                .h(height * 0.74)
                .fill(Color { r: scrim_shade, g: scrim_shade, b: scrim_shade, a: 0.55 * opacity }),
        );
        let mut copy = col().key("artist_fullbleed_copy").absolute(0.0, height - 96.0 * scale).w(width).px(12.0 * scale).gap(4.0 * scale);
        copy = copy.child(scaled_text(item.name.clone(), "artist_title", 14.0 * scale, 700.0, Color { a: opacity, ..ink }));
        if let Some(description) = item.description.as_ref().filter(|description| !description.is_empty()) {
            copy = copy.child(scaled_text(description.clone(), "artist_desc", 10.0 * scale, 500.0, Color { a: 0.70 * opacity, ..ink }));
        }
        if item.kind == ArtistGridItemKind::Song {
            if let Some(track) = item.raw_track.as_ref() {
                let album = track.get("album").and_then(|album| album.get("name")).and_then(serde_json::Value::as_str).unwrap_or("");
                let duration = format_polaroid_duration_ms(track.get("durationMs").and_then(serde_json::Value::as_f64).unwrap_or(0.0));
                copy = copy.child(scaled_text(album.to_owned(), "artist_album", 9.0 * scale, 400.0, Color { a: 0.55 * opacity, ..ink }));
                copy = copy.child(scaled_text(duration, "artist_duration", 9.0 * scale, 400.0, Color { a: 0.55 * opacity, ..ink }));
            }
        }
        return content
            .border(scale.max(0.5), Color { a: border_alpha * opacity, ..ink })
            .box_shadow(Shadow {
                x: 0.0,
                y: 10.0 * scale,
                blur: 15.0 * scale,
                color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 * opacity },
                ..Shadow::default()
            })
            .opacity(opacity)
            .child(copy);
    }

    let cover_side = (width - pad * 2.0).max(1.0);
    let mut rows = col()
        .key("artist_polaroid_rows")
        .w(width)
        .h(height)
        .padding(pad)
        .gap(0.0)
        .child(cover_or_placeholder(
            "artist_cover".to_owned(),
            cover_path,
            cover_side,
            cover_radius,
            daylight,
            cache,
            scale_factor,
        ))
        .child(el().key("artist_cover_gap").h(12.0 * scale));

    rows = rows.child(scaled_text(item.name.clone(), "artist_title", 14.0 * scale, 700.0, Color { a: 0.90 * opacity, ..ink }));
    if let Some(description) = item.description.as_ref().filter(|description| !description.is_empty()) {
        rows = rows
            .child(el().key("artist_desc_gap").h(4.0 * scale))
            .child(scaled_text(description.clone(), "artist_desc", 10.0 * scale, 500.0, Color { a: 0.55 * opacity, ..ink }));
    }
    rows = rows.child(el().key("artist_footer_spring").grow(1.0));

    if item.kind == ArtistGridItemKind::Song {
        if let Some(track) = item.raw_track.as_ref() {
            let album = track.get("album").and_then(|album| album.get("name")).and_then(serde_json::Value::as_str).unwrap_or("");
            let duration = format_polaroid_duration_ms(track.get("durationMs").and_then(serde_json::Value::as_f64).unwrap_or(0.0));
            rows = rows
                .child(scaled_text(album.to_owned(), "artist_album", 9.0 * scale, 400.0, Color { a: 0.35 * opacity, ..ink }))
                .child(scaled_text(duration, "artist_duration", 9.0 * scale, 400.0, Color { a: 0.35 * opacity, ..ink }));
        }
    }

    el()
        .key("artist_polaroid")
        .w(width)
        .h(height)
        .radius(outer_radius)
        .fill(face)
        .border(scale.max(0.5), Color { a: border_alpha * opacity, ..ink })
        .box_shadow(Shadow {
            x: 0.0,
            y: 10.0 * scale,
            blur: 15.0 * scale,
            color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 * opacity },
            ..Shadow::default()
        })
        .opacity(opacity)
        .child(rows)
}

fn bio_face(
    item: &ArtistGridItem,
    width: f32,
    height: f32,
    frame: ArtistCardFrame,
    paper: Color,
    ink: Color,
    daylight: bool,
    stats_line: &str,
    no_description: &str,
) -> El {
    let scale = frame.scale as f32;
    let opacity = frame.opacity as f32;
    let width = width * scale;
    let height = height * scale;
    let pad = 24.0 * scale;
    let fill = if daylight {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 0.60 * opacity }
    } else {
        Color { r: 0.09, g: 0.09, b: 0.11, a: 0.60 * opacity }
    };
    let border = if daylight {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 0.30 * opacity }
    } else {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 * opacity }
    };
    let description = item.description.as_deref().filter(|description| !description.is_empty()).unwrap_or(no_description);

    let mut content = col().key("artist_bio_rows").w(width).h(height).padding(pad).gap(0.0);
    content = content.child(scaled_text(item.name.clone(), "artist_bio_title", 30.0 * scale, 800.0, Color { a: opacity, ..ink }));
    if let Some(subtitle) = item.subtitle.as_ref().filter(|subtitle| !subtitle.is_empty()) {
        content = content
            .child(el().key("artist_bio_subtitle_gap").h(8.0 * scale))
            .child(scaled_text(subtitle.clone(), "artist_bio_subtitle", 12.0 * scale, 500.0, Color { a: 0.50 * opacity, ..ink }));
    }
    content = content
        .child(el().key("artist_bio_rule_gap").h(4.0 * scale))
        .child(
            el()
                .key("artist_bio_rule")
                .w(48.0 * scale)
                .h(2.0 * scale)
                .radius(1.0 * scale)
                .fill(Color { r: 0.20, g: 0.65, b: 0.90, a: 0.60 * opacity }),
        )
        .child(el().key("artist_bio_body_gap").h(12.0 * scale))
        .child(
            el()
                .key("artist_bio_body_clip")
                .w_full()
                .grow(1.0)
                .clip_x()
                .clip_y()
                .child(scaled_text(description.to_owned(), "artist_bio_body", 12.0 * scale, 400.0, Color { a: 0.65 * opacity, ..ink })),
        )
        .child(el().key("artist_bio_stats_gap").h(12.0 * scale))
        .child(
            el()
                .key("artist_bio_stats_rule")
                .w_full()
                .h(scale.max(0.5))
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 * opacity }),
        )
        .child(el().key("artist_bio_stats_top").h(12.0 * scale))
        .child(scaled_text(stats_line.to_owned(), "artist_bio_stats", 10.0 * scale, 600.0, Color { a: 0.40 * opacity, ..ink }));

    let _ = paper;
    el()
        .key("artist_bio")
        .w(width)
        .h(height)
        .radius(24.0 * scale)
        .fill(fill)
        .border(scale.max(0.5), border)
        .backdrop_blur(24.0)
        .box_shadow(Shadow {
            x: 0.0,
            y: 25.0 * scale,
            blur: 50.0 * scale,
            color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.25 * opacity },
            ..Shadow::default()
        })
        .opacity(opacity)
        .child(content)
}

fn disc_button<S: ArtistDetailScreen + 'static>(
    key: &'static str,
    label: &'static str,
    x: f32,
    y: f32,
    ink: Color,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    el()
        .key(key)
        .absolute(x, y)
        .w(40.0)
        .h(40.0)
        .radius(20.0)
        .fill(Color { a: 0.12, ..ink })
        .border(1.0, Color { a: 0.10, ..ink })
        .center()
        .on_press(on_press)
        .child(text(label).font(TextStyle::new(20.0, 500.0)).color(Color { a: 0.70, ..ink }))
}

fn header_pill<S: ArtistDetailScreen + 'static>(
    key: &'static str,
    label: String,
    x: f32,
    enabled: bool,
    ink: Color,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    el()
        .key(key)
        .absolute(x, 24.0)
        .radius(999.0)
        .fill(Color { a: if enabled { 0.12 } else { 0.07 }, ..ink })
        .border(1.0, Color { a: 0.10, ..ink })
        .px(12.0)
        .py(8.0)
        .opacity(if enabled { 1.0 } else { 0.45 })
        .on_press(on_press)
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(ink))
}

/// The visible artist-detail surface. Camera math, clipping, LOD and card
/// scaling are upstream; browser-only spring animation and image crossfades
/// stay host responsibilities.
pub fn artist_detail_screen<S: ArtistDetailScreen + 'static>(key: &'static str, s: &S) -> El {
    let viewport = s.artist_detail_viewport();
    let vw = viewport.0.max(1.0);
    let vh = viewport.1.max(1.0);
    let items = s.artist_detail_items();
    let chrome = s.artist_detail_chrome();
    let paper = s.artist_detail_paper();
    let ink = s.artist_detail_ink();
    let accent = s.artist_detail_accent();
    let daylight = s.artist_detail_daylight();
    let camera = s.artist_detail_camera();
    let camera64 = (f64::from(camera.0), f64::from(camera.1));
    let focused = s.artist_detail_focused();
    let layout = crate::artist_grid::resolve_artist_grid_card_box(f64::from(vw));
    let layout = if s.artist_detail_square_cards() { layout.squared() } else { layout };
    let song_count = items.iter().filter(|item| item.kind == ArtistGridItemKind::Song).count();
    let album_count = items.iter().filter(|item| item.kind == ArtistGridItemKind::Album).count();
    let coords = build_artist_grid_coords(song_count, album_count, layout.spacing_x, layout.spacing_y);
    let clip_radius = artist_clip_radius((f64::from(vw), f64::from(vh)), layout.card_width, layout.card_height);
    let bounds = artist_drag_bounds(&coords, (f64::from(vw), f64::from(vh)), layout.spacing_x, layout.spacing_y);
    let cache = s.artist_detail_image_cache();
    let scale_factor = s.artist_detail_window_scale();

    let mut cards = Vec::new();
    for (item_index, item) in items.iter().enumerate() {
        let Some(coord) = coords.get(item_index) else { continue };
        let frame = artist_card_frame(
            (coord.base_x, coord.base_y),
            camera64,
            layout.max_distance,
            clip_radius,
            layout.lod_start,
            layout.lod_end,
            s.artist_detail_min_card_scale(),
            s.artist_detail_min_card_opacity(),
        );
        if !frame.visible {
            continue;
        }
        let index = coord.index;
        let (base_width, base_height) = match item.kind {
            ArtistGridItemKind::Avatar => (layout.avatar_size, layout.avatar_size),
            ArtistGridItemKind::Bio => (layout.bio_width, layout.bio_height),
            ArtistGridItemKind::Song | ArtistGridItemKind::Album => {
                polaroid_dimensions(layout.card_width, layout.card_height, item, s.artist_detail_full_bleed_cover())
            }
        };
        let scaled_width = (base_width * frame.scale) as f32;
        let scaled_height = (base_height * frame.scale) as f32;
        let center_x = vw / 2.0 + frame.center_x as f32;
        let center_y = vh / 2.0 + frame.center_y as f32;
        let rx = center_x - scaled_width / 2.0;
        let ry = center_y - scaled_height / 2.0;
        let cover_path = s.artist_detail_cover_path(item);
        let face = match item.kind {
            ArtistGridItemKind::Avatar => {
                let side = scaled_width;
                let mut avatar = el()
                    .key("artist_avatar_face")
                    .w(side)
                    .h(side)
                    .radius(side / 2.0)
                    .fill(Color { a: 0.20 * frame.opacity as f32, ..paper })
                    .border((4.0 * frame.scale as f32).max(0.5), Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 * frame.opacity as f32 })
                    .clip_x()
                    .clip_y()
                    .box_shadow(Shadow {
                        x: 0.0,
                        y: 25.0 * frame.scale as f32,
                        blur: 50.0 * frame.scale as f32,
                        color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.25 * frame.opacity as f32 },
                        ..Shadow::default()
                    })
                    .opacity(frame.opacity as f32);
                if let Some(path) = cover_path {
                    avatar = avatar.child(cover_cell(
                        "artist_avatar_cover".to_owned(),
                        cache,
                        path,
                        CoverGridSpec { cell: side, gap: 0.0, radius: side / 2.0 },
                        scale_factor,
                    ));
                } else {
                    avatar = avatar.center().child(text("◎").font(TextStyle::new(48.0 * frame.scale as f32, 300.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.20 }));
                }
                avatar
            }
            ArtistGridItemKind::Bio => {
                let stats = bio_stats_line(item, &chrome);
                bio_face(item, base_width as f32, base_height as f32, frame, paper, ink, daylight, &stats, &chrome.no_description_label)
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        if s.artist_detail_focused() == index {
                            s.artist_detail_toggle_info(tx);
                        } else {
                            s.artist_detail_center(index, tx);
                        }
                    })
            }
            ArtistGridItemKind::Song | ArtistGridItemKind::Album => {
                let mut face = polaroid_face(
                    item,
                    base_width as f32,
                    base_height as f32,
                    frame,
                    paper,
                    ink,
                    daylight,
                    focused == index,
                    cover_path,
                    cache,
                    scale_factor,
                    s.artist_detail_full_bleed_cover(),
                );
                if item.kind == ArtistGridItemKind::Song {
                    let action_scale = frame.scale as f32;
                    let gap = 6.0 * action_scale;
                    let inset = 12.0 * action_scale;
                    let queue_side = 36.0 * action_scale;
                    let play_side = 36.0 * action_scale * frame.play_scale as f32;
                    let queue_x = (scaled_width - inset - queue_side).max(0.0);
                    let queue_y = (scaled_height - inset - queue_side).max(0.0);
                    let play_x = (queue_x - gap - play_side).max(0.0);
                    let play_y = (scaled_height - inset - play_side).max(0.0);
                    if frame.play_opacity > 0.0 {
                        face = face.child(
                            el()
                                .key("artist_song_play")
                                .absolute(play_x, play_y)
                                .w(play_side)
                                .h(play_side)
                                .radius(play_side / 2.0)
                                .fill(Color { a: 0.16 * frame.play_opacity as f32, ..ink })
                                .center()
                                .opacity(frame.play_opacity as f32)
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| s.artist_detail_activate(index, tx))
                                .child(text("▶").font(TextStyle::new(13.0 * action_scale, 600.0)).color(ink)),
                        );
                    }
                    if frame.queue_opacity > 0.0 {
                        face = face.child(
                            el()
                                .key("artist_song_queue")
                                .absolute(queue_x, queue_y)
                                .w(queue_side)
                                .h(queue_side)
                                .radius(queue_side / 2.0)
                                .fill(Color { a: 0.16 * frame.queue_opacity as f32, ..ink })
                                .center()
                                .opacity(frame.queue_opacity as f32)
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| s.artist_detail_enqueue_song(index, tx))
                                .child(text("+").font(TextStyle::new(17.0 * action_scale, 500.0)).color(ink)),
                        );
                    }
                }
                face.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                    let is_album = items_kind_is_album(s, index);
                    if is_album && s.artist_detail_focused() == index {
                        s.artist_detail_activate(index, tx);
                    } else {
                        s.artist_detail_center(index, tx);
                    }
                })
            }
        };
        let paint_order = frame.z_index + if item.kind == ArtistGridItemKind::Bio { 5 } else { 0 };
        cards.push(face.absolute(rx, ry).paint_order(paint_order as i16));
    }

    let wall = el()
        .key("artist_detail_wall")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .on_wheel_handler(rune::WheelHandler::new(move |s: &mut S, event, tx| {
            let current = s.artist_detail_camera();
            let target = artist_wheel_target(
                (f64::from(current.0), f64::from(current.1)),
                (f64::from(event.dx), f64::from(event.dy)),
                0,
                f64::from(s.artist_detail_viewport().1),
                bounds,
            );
            s.artist_detail_wheel_to(target, tx);
            true
        }))
        .on_drag(|s: &mut S, drag: &mut rune::Drag, tx: &mut rune::Tx| {
            s.artist_detail_drag(drag.phase, drag.dx, drag.dy, tx);
        })
        .children(cards);

    let mut root = el().key(key).w_full().h_full().fill(paper).child(wall);

    if !items.is_empty() {
        let popular_x = vw / 2.0 + camera.0 - (layout.spacing_x * 2.55) as f32;
        let popular_y = vh / 2.0 + camera.1 - (layout.spacing_y * 0.42) as f32;
        let albums_x = vw / 2.0 + camera.0 + (layout.spacing_x * 0.45) as f32;
        let albums_y = vh / 2.0 + camera.1 + (layout.spacing_y * 0.52) as f32;
        root = root
            .child(
                el()
                    .key("artist_popular_label")
                    .absolute(popular_x, popular_y)
                    .opacity(0.06)
                    .paint_order(80)
                    .child(text(chrome.popular_songs_label.clone()).font(TextStyle::new(30.0, 800.0)).color(ink)),
            )
            .child(
                el()
                    .key("artist_albums_label")
                    .absolute(albums_x, albums_y)
                    .opacity(0.06)
                    .paint_order(80)
                    .child(text(chrome.artist_albums_label().to_owned()).font(TextStyle::new(30.0, 800.0)).color(ink)),
            );
    }

    root = root.child(disc_button::<S>("artist_back", "‹", 24.0, 24.0, ink, |s, tx| s.artist_detail_back(tx)));
    let mut action_x = 76.0;
    if chrome.show_enqueue_scope {
        root = root.child(header_pill::<S>("artist_enqueue_scope", chrome.enqueue_scope_label.clone(), action_x, chrome.enqueue_scope_enabled, ink, |s, tx| {
            if s.artist_detail_chrome().enqueue_scope_enabled {
                s.artist_detail_enqueue_scope(tx);
            }
        }));
        action_x += 150.0;
    }
    if chrome.show_open_all_songs {
        root = root.child(header_pill::<S>("artist_open_all_songs", chrome.all_songs_label.clone(), action_x, chrome.open_all_songs_enabled, ink, |s, tx| {
            if s.artist_detail_chrome().open_all_songs_enabled {
                s.artist_detail_open_all_songs(tx);
            }
        }));
    }

    root = root.child(
        el()
            .key("artist_title_pin")
            .absolute(0.0, 20.0)
            .w_full()
            .center()
            .child(
                col()
                    .key("artist_title_pill")
                    .radius(16.0)
                    .fill(Color { a: 0.20, ..paper })
                    .backdrop_blur(12.0)
                    .px(20.0)
                    .py(8.0)
                    .items_center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.artist_detail_toggle_info(tx))
                    .child(scaled_text(chrome.title.clone(), "artist_title", 18.0, 700.0, ink))
                    .child(scaled_text(chrome.kind_label.clone(), "artist_kind", 12.0, 400.0, Color { a: 0.50, ..ink })),
            ),
    );

    if chrome.show_loading_or_retry {
        let label = if chrome.failed { chrome.retry_label.clone() } else { chrome.loading_label.clone() };
        root = root.child(header_pill::<S>("artist_loading_retry", label, (vw - 96.0).max(0.0), chrome.failed, ink, |s, tx| {
            if s.artist_detail_chrome().failed {
                s.artist_detail_retry_or_reload(tx);
            }
        }));
    }

    if chrome.show_empty && items.is_empty() {
        root = root.child(
            el()
                .key("artist_empty")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .child(text(chrome.empty_label.clone()).font(TextStyle::new(14.0, 400.0)).color(Color { a: 0.40, ..ink })),
        );
    }

    let _ = accent;
    root
}

fn items_kind_is_album<S: ArtistDetailScreen>(s: &S, index: usize) -> bool {
    s.artist_detail_items().get(index).is_some_and(|item| item.kind == ArtistGridItemKind::Album)
}

fn js_number_label(value: f64) -> String {
    folia_core::js_string(Some(&serde_json::json!(value)))
}

/// Upstream biography footer: truthy counts joined as `N songs • N albums`.
pub fn artist_bio_stats_line(track_count: Option<f64>, album_count: Option<f64>, songs_unit: &str, albums_unit: &str) -> String {
    let truthy = |value: Option<f64>| value.is_some_and(|value| value != 0.0 && !value.is_nan());
    let mut parts = Vec::new();
    if truthy(track_count) {
        parts.push(format!("{} {}", js_number_label(track_count.unwrap_or(0.0)), songs_unit));
    }
    if truthy(album_count) {
        parts.push(format!("{} {}", js_number_label(album_count.unwrap_or(0.0)), albums_unit));
    }
    parts.join(" • ")
}

fn bio_stats_line(_item: &ArtistGridItem, chrome: &ArtistDetailChrome) -> String {
    artist_bio_stats_line(chrome.track_count, chrome.album_count, &chrome.songs_unit, &chrome.albums_unit)
}

/// Upstream wheel camera spring (`stiffness: 560, damping: 48, mass: 0.65`).
pub const ARTIST_WHEEL_SPRING_STIFFNESS: f64 = motion::GRID_WHEEL_SPRING_STIFFNESS;
pub const ARTIST_WHEEL_SPRING_DAMPING: f64 = motion::GRID_WHEEL_SPRING_DAMPING;
pub const ARTIST_WHEEL_SPRING_MASS: f64 = motion::GRID_WHEEL_SPRING_MASS;
/// Upstream focus-centering spring (`stiffness: 220, damping: 28`, default mass 1).
pub const ARTIST_CENTER_SPRING_STIFFNESS: f64 = motion::GRID_CENTER_SPRING_STIFFNESS;
pub const ARTIST_CENTER_SPRING_DAMPING: f64 = motion::GRID_CENTER_SPRING_DAMPING;
pub const ARTIST_CENTER_SPRING_MASS: f64 = motion::GRID_CENTER_SPRING_MASS;

/// Upstream focus-commit throttle: `None` means commit now, otherwise the
/// timeout delay in milliseconds. A newer frame first cancels the older timer;
/// that cancellation is host scheduling, not grid semantics.
pub fn artist_focus_commit_delay(now_ms: f64, last_commit_ms: f64) -> Option<f64> {
    let elapsed = now_ms - last_commit_ms;
    (elapsed < ARTIST_FOCUS_COMMIT_MS as f64).then_some(ARTIST_FOCUS_COMMIT_MS as f64 - elapsed)
}

/// Upstream `collectionMorphEntranceTravel`.
pub fn artist_morph_entrance_travel(viewport_width: f64, viewport_height: f64) -> f64 {
    (viewport_width.min(viewport_height) * 0.32).min(260.0)
}

/// Upstream `collectionMorphSeed`: UTF-16 code units, unsigned 32-bit
/// arithmetic, modulo 1000. Rust strings are UTF-8, so encode to UTF-16 first.
pub fn artist_morph_seed(key: &str) -> f64 {
    let hash = key.encode_utf16().fold(0u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(u32::from(unit)));
    (hash % 1000) as f64 / 1000.0
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArtistMorphFlyIn {
    pub x: f64,
    pub y: f64,
    pub rotate: f64,
    pub delay: f64,
}

/// Upstream `collectionMorphFlyIn` verbatim.
pub fn artist_morph_fly_in(card: (f64, f64), origin: (f64, f64), spacing: f64, reach: f64, seed: f64) -> ArtistMorphFlyIn {
    let dx = card.0 - origin.0;
    let dy = card.1 - origin.1;
    let distance = dx.hypot(dy);
    let (direction_x, direction_y) = if distance > 1.0 { (dx / distance, dy / distance) } else { (0.0, -1.0) };
    let normalized = (distance / (spacing * 14.0)).min(1.0);
    let eased = normalized * normalized * (3.0 - 2.0 * normalized);
    ArtistMorphFlyIn {
        x: direction_x * reach,
        y: direction_y * reach,
        rotate: 0.0,
        delay: (0.04 + eased * 0.34 + seed * 0.04).min(0.32),
    }
}

/// Whether one card uses the morph cascade instead of the ordinary short fade.
pub fn artist_uses_morph_fly_in(has_entrance_plan: bool, index: usize, card_on_screen: bool) -> bool {
    has_entrance_plan && index >= 2 && card_on_screen
}

/// Upstream `drawnIndexes`: before the viewport effect lands, only the round
/// picture is drawn so the flight has a landing place.
pub fn artist_drawn_indexes(rendered_indexes: &[usize]) -> Vec<usize> {
    if rendered_indexes.is_empty() { vec![0] } else { rendered_indexes.to_vec() }
}

/// Upstream `isLandingPlace`: a page come back to becomes the landing place
/// only after its artist has been read; a fresh page is one from the start.
pub fn artist_is_landing_place(is_come_back_to: bool, has_artist: bool) -> bool {
    !is_come_back_to || has_artist
}

/// Upstream artist-picture precedence after URL sizing is done by the host.
/// `opened_morph_cover` is present only when the opening plan is a morph and
/// the page is not one come back to.
pub fn resolve_artist_picture<'a>(
    artist_cover: Option<&'a str>,
    entry_cover: Option<&'a str>,
    has_artist: bool,
    is_come_back_to: bool,
    opened_morph_cover: Option<&'a str>,
) -> Option<&'a str> {
    if has_artist {
        artist_cover.or(entry_cover)
    } else if !is_come_back_to {
        opened_morph_cover.or(entry_cover)
    } else {
        entry_cover
    }
}
