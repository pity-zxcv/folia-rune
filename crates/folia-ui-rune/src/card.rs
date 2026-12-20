//! The collection card: production grid geometry, the scroll-driven distance
//! falloff, the entrance cascade, and the metadata text rows.
//!
//! Verbatim ports from production `folia-ui/src/grid/`:
//! - `hex.rs` cube math (flat-top spiral, O(1) `cube_at_index`),
//! - `collection.rs` `hex_transform` — scale/opacity falloff as the wall
//!   scrolls (`offset_x`/`offset_y` move the world under the viewport;
//!   distance from the viewport centre drives the transform),
//! - `transitions.rs` `fly_in`/`entrance_travel` — the deterministic radial
//!   entrance cascade,
//! - `home.rs` `fallback_color`/`cover_fit`,
//! - the card face: pad, radii, shadow, hairline, and the title/artist/footer
//!   text rows with their production sizes, alphas and positions.

use rune::{Color, El, Shadow, TextStyle, col, el, row, text};

use crate::cover::{CoverGridSpec, cover_cell};

// ---------------------------------------------------------------------------
// hex.rs — cube math (verbatim)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cube {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Cube {
    pub const ORIGIN: Self = Self { x: 0, y: 0, z: 0 };

    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    pub fn scale(self, factor: i32) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }
}

pub const HEX_DIRECTIONS: [Cube; 6] = [
    Cube::new(0, 1, -1),
    Cube::new(-1, 1, 0),
    Cube::new(-1, 0, 1),
    Cube::new(0, -1, 1),
    Cube::new(1, -1, 0),
    Cube::new(1, 0, -1),
];

/// Standard cube rounding: round all three axes, then repair the largest
/// rounding error.
pub fn round_cube(x: f64, y: f64, z: f64) -> Cube {
    let (mut rx, mut ry, mut rz) = (x.round() as i32, y.round() as i32, z.round() as i32);
    let (dx, dy, dz) = ((f64::from(rx) - x).abs(), (f64::from(ry) - y).abs(), (f64::from(rz) - z).abs());
    if dx > dy && dx > dz {
        rx = -ry - rz;
    } else if dy > dz {
        ry = -rx - rz;
    } else {
        rz = -rx - ry;
    }
    Cube::new(rx, ry, rz)
}

pub fn cube_center(cube: Cube, spacing_x: f64, spacing_y: f64) -> (f64, f64) {
    ((f64::from(cube.x) + f64::from(cube.z) / 2.0) * spacing_x, f64::from(cube.z) * spacing_y)
}

/// Stable assignment of item indexes to spiral positions, O(1).
///
/// Electron truth (`hexViewport.ts getHexCubicAtIndex`): a ring starts one
/// step PAST its corner cube — `stepsOnSide = ringOffset % radius + 1` — so
/// the corner itself is the LAST position of the ring (reached at the end
/// of side 5), never the first. The iced port dropped the `+1`, rotating
/// every ring by one slot; verified numerically against the Electron
/// implementation for indexes 0..20 (audit: REPORT.md).
pub fn cube_at_index(index: usize) -> Cube {
    if index == 0 {
        return Cube::ORIGIN;
    }
    let radius = ((index as f64 * 12.0 + 9.0).sqrt() - 3.0) / 6.0;
    let radius = radius.ceil().max(1.0) as i32;
    let first = 1 + 3 * radius as usize * (radius as usize - 1);
    let offset = index - first;
    let side = offset / radius as usize;
    let step = (offset % radius as usize) as i32 + 1;
    let mut cube = Cube::new(radius, -radius, 0);
    // A side boundary already includes every completed side of this ring.
    for direction in HEX_DIRECTIONS.iter().take(side) {
        cube = cube.add(direction.scale(radius));
    }
    cube.add(HEX_DIRECTIONS[side].scale(step))
}

// ---------------------------------------------------------------------------
// Scroll-driven transforms (collection.rs / transitions.rs verbatim)
// ---------------------------------------------------------------------------

/// World position of a card in the stable center-outward spiral.
pub fn grid_position(index: usize, layout: crate::cover::GridViewLayout) -> (f32, f32) {
    let cube = cube_at_index(index);
    let (x, y) = cube_center(cube, f64::from(layout.spacing_x), f64::from(layout.spacing_y));
    (x as f32, y as f32)
}

/// `HEX_CARD_MIN_SCALE_DEFAULT` / `HEX_CARD_MIN_OPACITY_DEFAULT`.
pub const HEX_CARD_MIN_SCALE_DEFAULT: f32 = 0.45;
pub const HEX_CARD_MIN_OPACITY_DEFAULT: f32 = 0.4;
/// `HEX_CARD_CENTER_SCALE`.
pub const HEX_CARD_CENTER_SCALE: f32 = 1.1;

/// The user-tunable end points of the hex-card distance falloff
/// (`minScale`/`minOpacity` in upstream `HexCardFrameOptions`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HexCardFalloff {
    pub min_scale: f32,
    pub min_opacity: f32,
}

impl Default for HexCardFalloff {
    fn default() -> Self {
        Self { min_scale: HEX_CARD_MIN_SCALE_DEFAULT, min_opacity: HEX_CARD_MIN_OPACITY_DEFAULT }
    }
}

/// Distance falloff used for scale and opacity on the hex wall: as the wall
/// scrolls, cards further from the viewport centre shrink and fade.
/// Returns `(scale, opacity, z-order)`.
///
/// Electron truth (`utils/hexCardFalloff.ts`): `progress = min(distance /
/// max(maxDistance, 1), 1)`, `scale = 1.1 − (1.1 − minScale)·progress`,
/// `opacity = 1 − (1 − minOpacity)·progress`, `zIndex = round(50 −
/// 49·progress)`.
pub fn hex_transform_with_falloff(distance: f32, max_distance: f32, falloff: HexCardFalloff) -> (f32, f32, i32) {
    let t = (distance / max_distance.max(1.0)).clamp(0.0, 1.0);
    (
        HEX_CARD_CENTER_SCALE - (HEX_CARD_CENTER_SCALE - falloff.min_scale) * t,
        1.0 - (1.0 - falloff.min_opacity) * t,
        (50.0 - 49.0 * t).round() as i32,
    )
}

/// The shipped-default falloff (`hexCardFalloff.ts` called without
/// `minScale`/`minOpacity` overrides).
pub fn hex_transform(distance: f32, max_distance: f32) -> (f32, f32, i32) {
    hex_transform_with_falloff(distance, max_distance, HexCardFalloff::default())
}

/// `entrance_travel`: the cascade fly-in distance cap.
pub fn entrance_travel(width: f32, height: f32) -> f32 {
    (width.min(height) * 0.32).min(260.0)
}

/// `transitions::seed` — the deterministic per-key jitter. Upstream hashes
/// UTF-16 code units (`charCodeAt`), which is what `encode_utf16` gives here;
/// for ASCII keys the two are the same.
pub fn seed(key: &str) -> f32 {
    let hash = key.encode_utf16().fold(0u32, |hash, unit| hash.wrapping_mul(31).wrapping_add(u32::from(unit)));
    (hash % 1000) as f32 / 1000.0
}

/// Deterministic radial cascade placement: x/y travel, no rotation, delay
/// capped at .32s. Returns `(dx, dy, delay_seconds)`.
pub fn fly_in(card: (f32, f32), origin: (f32, f32), spacing: f32, reach: f32, key: &str) -> (f32, f32, f32) {
    let dx = card.0 - origin.0;
    let dy = card.1 - origin.1;
    let distance = dx.hypot(dy);
    let (ux, uy) = if distance > 1.0 { (dx / distance, dy / distance) } else { (0.0, -1.0) };
    let normalized = (distance / (spacing * 14.0)).min(1.0);
    let eased = normalized * normalized * (3.0 - 2.0 * normalized);
    (ux * reach, uy * reach, (0.04 + eased * 0.34 + seed(key) * 0.04).min(0.32))
}

// ---------------------------------------------------------------------------
// Cover treatment helpers (home.rs verbatim)
// ---------------------------------------------------------------------------

/// CSS hsl(), used only for deterministic fallback art. `hue` is the track
/// id mod 360 in production.
pub fn fallback_color(hue: f32, daylight: bool, alpha: f32) -> Color {
    let saturation = 0.58f32;
    let lightness = if daylight { 0.42f32 } else { 0.32f32 };
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let h = (hue % 360.0) / 60.0;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = lightness - c / 2.0;
    Color { r: r + m, g: g + m, b: b + m, a: alpha }
}

/// `format_card_duration`: `m:ss`, non-finite input clamped to zero.
pub fn format_card_duration(seconds: f64) -> String {
    let total = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
    format!("{}:{:02}", total / 60, total % 60)
}

// ---------------------------------------------------------------------------
// The card element
// ---------------------------------------------------------------------------

/// The card face colours: production derives face/shadow alphas from the
/// paper's darkness and draws hairlines in the ink.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardColors {
    pub paper: Color,
    pub ink: Color,
}

impl CardColors {
    pub fn dark(&self) -> bool {
        self.paper.r + self.paper.g + self.paper.b < 1.5
    }

    /// The card face fill: near-black on dark paper, warm white on daylight.
    pub fn face(&self, opacity: f32) -> Color {
        if self.dark() { Color { r: 0.035, g: 0.035, b: 0.045, a: 0.95 } } else { Color { r: 0.96, g: 0.955, b: 0.94, a: 0.95 } }
    }

    /// Shadow alpha: 0.38 on dark paper, 0.16 on daylight.
    pub fn shadow_alpha(&self) -> f32 {
        if self.dark() { 0.38 } else { 0.16 }
    }
}

/// One track's card data.
pub struct CardTrack<'a> {
    pub id: i64,
    pub title: &'a str,
    pub artist: Option<&'a str>,
    pub album: Option<&'a str>,
    pub duration: f64,
}

/// Scale-derived card geometry — every measurement is the production formula
/// evaluated at the falloff scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardGeometry {
    pub scale: f32,
    pub opacity: f32,
}

impl CardGeometry {
    pub fn radius(&self) -> f32 {
        (12.0 * self.scale).max(3.0)
    }
    pub fn pad(&self) -> f32 {
        12.0 * self.scale
    }
    pub fn cover_radius(&self) -> f32 {
        (8.0 * self.scale).max(2.0)
    }
    pub fn title_size(&self) -> f32 {
        (14.0 * self.scale).max(8.0)
    }
    pub fn artist_size(&self) -> f32 {
        (11.0 * self.scale).max(7.0)
    }
    pub fn footer_size(&self) -> f32 {
        (9.0 * self.scale).max(6.0)
    }
    /// Shadow offset: (2s, 7s); the x component folds into `box_shadow`.
    pub fn shadow_offset(&self) -> (f32, f32) {
        (2.0 * self.scale, 7.0 * self.scale)
    }
}

/// The collection card element: face, production shadow, hairline, cover
/// square with fallback art under the decoded cover, and the metadata rows —
/// title in full ink, artist at 66%, the album/duration footer at 35%.
///
/// Layout mirrors production positions: cover at the pad inset, title 7s
/// under the cover, artist in the 20s-scale rhythm under the title, footer
/// pinned at the card bottom. rune's column layout reproduces these offsets
/// exactly because the card height is fixed by the caller.
///
/// `cache`/`scale_factor` wire the decode pipeline; without a cache the
/// fallback colour shows — production draws fallback first for the same
/// reason (the image layers over it when it arrives).
pub fn card(
    key: String,
    track: CardTrack<'_>,
    cover_path: Option<&std::path::Path>,
    width: f32,
    height: f32,
    geom: CardGeometry,
    colors: CardColors,
    focused: bool,
    cache: Option<&rune::ImageCache>,
    scale_factor: f32,
) -> El {
    let scale = geom.scale;
    let opacity = geom.opacity;
    let pad = geom.pad();
    let (sx, sy) = geom.shadow_offset();

    let cover_side = (width - pad * 2.0).max(1.0);
    let hue = (track.id.unsigned_abs() % 360) as f32;
    let daylight = !colors.dark();
    let fallback = fallback_color(hue, daylight, 0.96);

    // Cover square: fallback colour under the decoded art, exactly the
    // production layering (fallback fills first, the image draws over it).
    let mut cover = el().key("card_cover").w(cover_side).h(cover_side).radius(geom.cover_radius()).fill(fallback);
    if let (Some(cache), Some(path)) = (cache, cover_path) {
        let spec = CoverGridSpec { cell: cover_side, gap: 0.0, radius: geom.cover_radius() };
        cover = cover_cell("card_cover".to_owned(), Some(cache), path, spec, scale_factor).fill(fallback);
    }

    // Metadata rows mirror the upstream polaroid label: bold title, compact
    // artist credit, then a bottom row with album/duration at the left and
    // the circular play/queue actions at the right. The outer element already
    // carries the wall distance opacity, so these alpha values are upstream's
    // resting opacities rather than a second multiplication of the falloff.
    let title = text(track.title)
        .key("card_title")
        .font(TextStyle::new(geom.title_size() * 0.93, 700.0))
        .color(Color { a: 0.90, ..colors.ink });
    let mut rows = col()
        .key("card_rows")
        .w_full()
        .gap(0.0)
        .child(cover)
        .child(el().key("card_title_gap").h(13.0 * scale))
        .child(title);
    if let Some(artist) = track.artist.filter(|a| !a.is_empty()) {
        rows = rows
            .child(el().key("card_artist_gap").h(4.0 * scale))
            .child(
                text(artist)
                    .key("card_artist")
                    .font(TextStyle::new((10.0 * scale).max(7.0), 500.0))
                    .color(Color { a: 0.55, ..colors.ink }),
            );
    }
    let album = track.album.filter(|a| !a.is_empty()).unwrap_or("");
    let duration = format_card_duration(track.duration);
    let footer_text_size = geom.footer_size();
    let mut footer_left = col().key("card_footer_text").grow(1.0).min_w(0.0).gap((1.0 * scale).max(0.5));
    if !album.is_empty() {
        footer_left = footer_left.child(
            text(album)
                .key("card_album")
                .font(TextStyle::new(footer_text_size, 400.0))
                .color(Color { a: 0.35, ..colors.ink }),
        );
    }
    footer_left = footer_left.child(
        text(duration)
            .key("card_duration")
            .font(TextStyle::new(footer_text_size, 400.0))
            .color(Color { a: 0.35, ..colors.ink }),
    );

    let action_side = 36.0 * scale;
    let action_radius = action_side / 2.0;
    let action_fill = if colors.dark() {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 }
    } else {
        Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 }
    };
    let action_color = Color { a: 0.88, ..colors.ink };
    let mut actions = row().key("card_actions").gap(6.0 * scale).items_center();
    if focused {
        actions = actions.child(
            el()
                .key("card_action_play")
                .w(action_side)
                .h(action_side)
                .radius(action_radius)
                .fill(action_fill)
                .center()
                .child(text("▶").font(TextStyle::new((13.0 * scale).max(8.0), 600.0)).color(action_color)),
        );
    }
    actions = actions.child(
        el()
            .key("card_action_queue")
            .w(action_side)
            .h(action_side)
            .radius(action_radius)
            .fill(action_fill)
            .center()
            .child(text("+").font(TextStyle::new((17.0 * scale).max(10.0), 500.0)).color(action_color)),
    );
    rows = rows.child(el().key("card_footer_spring").grow(1.0)).child(
        row()
            .key("card_footer")
            .w_full()
            .items_end()
            .gap(8.0 * scale)
            .child(footer_left)
            .child(actions),
    );

    el()
        .key(key)
        .w(width)
        .h(height)
        .radius(geom.radius())
        .fill(colors.face(opacity))
        .box_shadow(Shadow {
            x: sx,
            y: sy,
            blur: 0.0,
            color: Color { r: 0.0, g: 0.0, b: 0.0, a: colors.shadow_alpha() },
            ..Shadow::default()
        })
        .border(scale.max(0.6), Color { a: if focused { 0.12 } else { 0.055 }, ..colors.ink })
        .padding(pad)
        .opacity(opacity)
        .child(rows)
}
