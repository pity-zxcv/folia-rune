//! GPU compositing for the album wall: mosaic squares and duotone shards as
//! rune pixel surfaces.
//!
//! ## Provenance
//!
//! Production (`album_wall.rs` + the iced wall renderer) bakes the duotone
//! and the dot screen into pixel buffers once, then draws them clipped per
//! tile. rune needs no bake-time blend-mode compromise either — but the bake
//! is kept verbatim so pixels match production exactly (see [`crate::wall`]).
//! The compositing maps onto rune primitives:
//!
//! - the zoomed shard cover is a child element at the `shard_placement` rect
//!   (negative offsets reaching outside the tile), clipped by the tile —
//!   rune's `pixels` scales the square image into the placement rect, which
//!   is exactly the production draw since both are square;
//! - the dot screen is `pixels_tile` at `DOTS_SIDE` — the baked 240 px tile
//!   repeats across the tile, reproducing the 6 px `radial-gradient` overlay;
//! - the mosaic is the cover drawn at the `mosaic_square` rect per block.

use rune::{Color, El, Pixels, el};
use rune::Pixels as RunePixels;

use crate::tokens_upstream::motion;
use crate::wall::{DOTS_SIDE, Dim, Rect, dots_pixels, duotone, mosaic_square, shard_placement};

/// Bake a cover into its shard duotone, ready for upload.
/// `rgba` is the square cover at `side`×`side`; accent/block are the theme
/// colours production multiplies/lightens by.
pub fn bake_duotone(rgba: &[u8], side: u32, accent: Color, block: Color) -> RunePixels {
    RunePixels::from_rgba(side, side, duotone(rgba, accent, block))
}

/// Bake the dot screen once per app — share the `Pixels` across every shard.
pub fn bake_dots() -> RunePixels {
    RunePixels::from_rgba(DOTS_SIDE, DOTS_SIDE, dots_pixels())
}

/// One mosaic block: the square cover centred on the block at the production
/// `mosaic_square` placement. `cover` is the decoded square cover pixels.
pub fn mosaic_tile(key: String, cover: &Pixels, column: i64, row: i64, block: Dim, pitch: Dim) -> El {
    let rect = mosaic_square(column, row, block, pitch);
    el()
        .key(key)
        .w(block.width)
        .h(block.height)
        .clip_x()
        .clip_y()
        .child(el().key("mosaic_cover").absolute(rect.x, rect.y).w(rect.width).h(rect.height).pixels(cover))
}

/// One shard tile: the duotone cover zoomed 2–3.5× at the seed-picked spot,
/// the dot screen laid over it, everything clipped to the tile's rounded
/// corners. `cover` is the baked duotone ([`bake_duotone`]), `dots` the
/// shared baked screen ([`bake_dots`]).
pub fn shard_tile(key: String, cover: &Pixels, dots: &Pixels, spots: &[(f32, f32)], seed: &str, tile: Dim, radius: f32) -> El {
    let rect: Rect = shard_placement(spots, seed, tile);
    el()
        .key(key)
        .w(tile.width)
        .h(tile.height)
        .radius(radius)
        .clip_rounded(radius)
        .child(el().key("shard_cover").absolute(rect.x, rect.y).w(rect.width).h(rect.height).pixels(cover))
        .child(el().key("shard_dots").absolute(0.0, 0.0).w(tile.width).h(tile.height).pixels_tile(dots, [DOTS_SIDE as f32, DOTS_SIDE as f32]))
}

/// The wall beside an album poster (`has-album-wall`): production lays one
/// cover across each block or shards per song. This container positions the
/// tiles absolutely at their pitch — the caller decides mosaic vs shard per
/// tile from [`crate::wall::assign`].
pub fn wall_column(key: &'static str, tiles: Vec<El>) -> El {
    el().key(key).w_full().h_full().clip_x().clip_y().children(tiles)
}

// ==================== pure cores (fixture-verified port) ====================

// Bravais suite — pure cores ported from upstream
// `src/library/suites/bravais/` (bravaisConstants.ts, bravaisTilt.ts,
// bravaisAnchor.ts, bravaisSeamTarget.ts, bravaisHomeKeys.ts). Fixture-
// verified against the upstream TypeScript executed under vitest.

/// BRAVAIS_METRICS — same 128/8 grid as lattice.
pub const BRAVAIS_CELL_SIZE: f32 = 128.0;
pub const BRAVAIS_GAP: f32 = 8.0;

pub const BRAVAIS_SEAM_FULL_WIDTH: f32 = 300.0;
pub const BRAVAIS_SEAM_HOME_WIDTH: f32 = 120.0;
pub const BRAVAIS_SEAM_SPINE_WIDTH: f32 = 64.0;
pub const BRAVAIS_SEAM_ROW_FULL_HEIGHT: f32 = 212.0;
pub const BRAVAIS_SEAM_ROW_HOME_HEIGHT: f32 = 72.0;
pub const BRAVAIS_SEAM_ROW_SPINE_HEIGHT: f32 = 52.0;
pub const BRAVAIS_SEAM_POSTER_MIN_WIDTH: f32 = 520.0;
pub const BRAVAIS_SEAM_POSTER_MAX_WIDTH: f32 = 680.0;
pub const BRAVAIS_SEAM_POSTER_VIEWPORT_RATIO: f32 = 0.46;

/// BRAVAIS_TILT_DEG — negative = counter-clockwise.
pub const BRAVAIS_TILT_HOME: f32 = 0.0;
pub const BRAVAIS_TILT_COLLECTION: f32 = -4.0;
pub const BRAVAIS_TILT_POSTER: f32 = -10.0;

pub const BRAVAIS_TILT_IN_DELAY_S: f32 = 0.12;
pub const BRAVAIS_TILT_IN_S: f32 = 0.95;
pub const BRAVAIS_TILT_OUT_S: f32 = 0.5;
/// ease-in-out both ends — cubic-bezier(0.45, 0, 0.2, 1).
pub const BRAVAIS_TILT_EASE: [f32; 4] = [0.45, 0.0, 0.2, 1.0];

pub const BRAVAIS_NARROW_VIEWPORT_PX: f32 = 900.0;
pub const BRAVAIS_OVERSCAN: f32 = 420.0;
/// lattice lotTables LOT_COLS/ROWS — used by the explore shape geometry.
pub const EXPLORE_LOT_COLS: i32 = 12;
pub const EXPLORE_LOT_ROWS: i32 = 8;
pub const BRAVAIS_CULL_EDGE_MARGIN: f32 = 160.0;

/// getBravaisScale — same camera zoom ladder as lattice PosterWall.
pub fn bravais_scale(viewport_width: f32) -> f32 {
    if viewport_width < 640.0 {
        0.52
    } else if viewport_width < 1100.0 {
        0.64
    } else {
        0.76
    }
}

pub const BRAVAIS_SEAM_TWEEN_S: f32 = 0.36;
pub const BRAVAIS_CAMERA_TWEEN_S: f32 = 0.42;

/// Upstream WALL_REFLOW_SPRING progress curve (wallReflowMotion.ts): a
/// mass-1 spring, stiffness 300, damping 34 — damping ratio ~0.98, nearly
/// critically damped, no overshoot. Returns the normalized progress (0..1)
/// `t` seconds into the reflow; the duration scales with displacement
/// upstream because the spring settles when the remainder dips under half
/// a world unit — the normalized curve itself is displacement-independent.
pub fn bravais_reflow_spring(t: f64) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let omega = motion::WALL_REFLOW_SPRING_STIFFNESS.sqrt();
    let zeta = motion::WALL_REFLOW_SPRING_DAMPING / (2.0 * omega * motion::WALL_REFLOW_SPRING_MASS.sqrt());
    let wd = omega * (1.0 - zeta * zeta).sqrt();
    let env = (-zeta * omega * t).exp();
    let progress = 1.0 - env * ((wd * t).cos() + (zeta * omega / wd) * (wd * t).sin());
    progress.clamp(0.0, 1.0)
}

/// The spring's settle time for a displacement: when the remaining
/// fraction times the displacement drops under half a world unit
/// (upstream framer rest delta), with a floor for tiny distances.
pub fn bravais_reflow_settle_s(distance: f64) -> f64 {
    let span = distance.abs().max(1.0);
    let mut t = 0.0_f64;
    while t < 1.5 {
        if (1.0 - bravais_reflow_spring(t)) * span <= 0.5 {
            break;
        }
        t += 0.004;
    }
    t.max(0.05)
}
pub const BRAVAIS_SEAM_FLIP_OUT_MS: f32 = 160.0;
pub const BRAVAIS_SEAM_FLIP_IN_MS: f32 = 240.0;
pub const BRAVAIS_TILE_FLIP_OUT_MS: f32 = 150.0;
pub const BRAVAIS_TILE_FLIP_IN_MS: f32 = 210.0;
pub const BRAVAIS_REDUCED_FADE_MS: f32 = 180.0;

// ---- bravaisSeamTarget.ts ----

pub const BRAVAIS_PANEL_MAX_WIDTH: f32 = 420.0;
pub const BRAVAIS_PANEL_VIEWPORT_MARGIN: f32 = 52.0;
const BRAVAIS_PANEL_MIN_WIDTH: f32 = 160.0;

/// resolvePanelWidth — min(420, viewport − 52), floored at 160.
pub fn resolve_panel_width(viewport_width: f32) -> f32 {
    BRAVAIS_PANEL_MIN_WIDTH.max(BRAVAIS_PANEL_MAX_WIDTH.min(viewport_width - BRAVAIS_PANEL_VIEWPORT_MARGIN))
}

/// resolvePosterWidth — 46% of the viewport, clamped 520–680, rounded.
pub fn resolve_poster_width(viewport_width: f32) -> f32 {
    BRAVAIS_SEAM_POSTER_MIN_WIDTH
        .max(BRAVAIS_SEAM_POSTER_MAX_WIDTH.min(viewport_width * BRAVAIS_SEAM_POSTER_VIEWPORT_RATIO))
        .round()
}

/// BravaisSeamContentVariant — which content set the seam draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeamContentVariant {
    None,
    Home,
    HomeWide,
    HomeSpine,
    Full,
    Spine,
    Panel,
    Form,
    Search,
    Poster,
}

/// ROW_VARIANTS — content that opens horizontally when the strip-across
/// setting is on; panel/form/poster always open vertically.
fn is_row_variant(variant: SeamContentVariant) -> bool {
    matches!(
        variant,
        SeamContentVariant::Home
            | SeamContentVariant::HomeSpine
            | SeamContentVariant::Full
            | SeamContentVariant::Spine
            | SeamContentVariant::Search
    )
}

/// resolveSeamAxis — 'x' vertical seam (wall splits left/right), 'y'
/// horizontal (wall splits top/bottom); none has no axis.
pub fn resolve_seam_axis(variant: SeamContentVariant, horizontal: bool) -> Option<char> {
    if variant == SeamContentVariant::None {
        return None;
    }
    Some(if horizontal && is_row_variant(variant) { 'y' } else { 'x' })
}


// ---- bravaisSeamTarget.ts ----
// What the seam should open to right now: width and content set. Priority
// verbatim: form > panel (except while hidden) > search (home, except while
// hidden) > filter's temporary expansion > poster (full level only) > the
// level the user picked. The user's level itself is never rewritten.

pub const BRAVAIS_SEAM_HOME_WIDE_WIDTH: f32 = 272.0;
pub const BRAVAIS_SEAM_HOME_WIDE_MIN_VIEWPORT_PX: f32 = 1100.0;

/// usesWideHomeSeam — the home strip renders as the two-column wide strip at
/// this viewport (spine-back + directory page). Horizontal seams have no
/// wide version.
pub fn uses_wide_home_seam(viewport_width: f32) -> bool {
    viewport_width >= BRAVAIS_SEAM_HOME_WIDE_MIN_VIEWPORT_PX
}

/// resolveEffectiveSeamLevel — the filter box, the panel and the form all
/// demand the full seam.
pub fn resolve_effective_seam_level(input: &BravaisSeamTargetInput) -> SeamLevel {
    if input.form_open || input.filter_open || (input.panel_open && input.level != SeamLevel::Hidden) {
        SeamLevel::Full
    } else {
        input.level
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisSeamTargetInput {
    pub surface: LayerSurface,
    pub level: SeamLevel,
    pub viewport_width: f32,
    pub form_open: bool,
    pub panel_open: bool,
    pub filter_open: bool,
    pub search_open: bool,
    /// This layer may draw a poster (artist/album page, infinite tiling).
    pub poster: bool,
    /// The seam opens horizontally at this viewport (settings + width).
    pub horizontal: bool,
}

impl BravaisSeamTargetInput {
    pub fn new(surface: LayerSurface, level: SeamLevel, viewport_width: f32) -> Self {
        BravaisSeamTargetInput {
            surface,
            level,
            viewport_width,
            form_open: false,
            panel_open: false,
            filter_open: false,
            search_open: false,
            poster: false,
            horizontal: false,
        }
    }
}

/// resolveSeamTarget — opening width and content variant, verbatim.
pub fn resolve_seam_target(input: &BravaisSeamTargetInput) -> (f32, SeamContentVariant) {
    let row = input.horizontal;
    if input.surface != LayerSurface::Home && input.form_open {
        return (BRAVAIS_SEAM_FULL_WIDTH, SeamContentVariant::Form);
    }
    if input.panel_open && input.level != SeamLevel::Hidden {
        return (resolve_panel_width(input.viewport_width), SeamContentVariant::Panel);
    }
    if input.surface == LayerSurface::Home && input.search_open && input.level != SeamLevel::Hidden {
        let width = if row { BRAVAIS_SEAM_ROW_FULL_HEIGHT } else { BRAVAIS_SEAM_FULL_WIDTH };
        return (width, SeamContentVariant::Search);
    }
    let level = resolve_effective_seam_level(input);
    // The poster only on the user's own full level: the filter expansion,
    // the panel and the form all return to the plain seam.
    if input.poster && input.level == SeamLevel::Full && !input.filter_open {
        return (resolve_poster_width(input.viewport_width), SeamContentVariant::Poster);
    }
    let variant = resolve_seam_variant(input.surface, level);
    if variant == SeamVariant::Home && !row && uses_wide_home_seam(input.viewport_width) {
        return (BRAVAIS_SEAM_HOME_WIDE_WIDTH, SeamContentVariant::HomeWide);
    }
    let axis = if row { 'y' } else { 'x' };
    (resolve_seam_open_width(input.surface, level, axis), seam_variant_to_content(variant))
}

/// The base SeamVariant as a content variant (identity except the name).
pub fn seam_variant_to_content(variant: SeamVariant) -> SeamContentVariant {
    match variant {
        SeamVariant::Home => SeamContentVariant::Home,
        SeamVariant::HomeSpine => SeamContentVariant::HomeSpine,
        SeamVariant::Full => SeamContentVariant::Full,
        SeamVariant::Spine => SeamContentVariant::Spine,
        SeamVariant::None => SeamContentVariant::None,
    }
}

/// resolveVariantWidth — the layout width of a content set. The flip does
/// not re-layout: the outgoing content keeps its old width until 90deg.
pub fn resolve_variant_width(variant: SeamContentVariant, viewport_width: f32, axis: Option<char>) -> f32 {
    match variant {
        SeamContentVariant::Search => {
            if axis == Some('y') { BRAVAIS_SEAM_ROW_FULL_HEIGHT } else { BRAVAIS_SEAM_FULL_WIDTH }
        }
        SeamContentVariant::Form => BRAVAIS_SEAM_FULL_WIDTH,
        SeamContentVariant::HomeWide => BRAVAIS_SEAM_HOME_WIDE_WIDTH,
        SeamContentVariant::Panel => resolve_panel_width(viewport_width),
        SeamContentVariant::Poster => resolve_poster_width(viewport_width),
        other => {
            let base = match other {
                SeamContentVariant::Home => SeamVariant::Home,
                SeamContentVariant::HomeSpine => SeamVariant::HomeSpine,
                SeamContentVariant::Full => SeamVariant::Full,
                SeamContentVariant::Spine => SeamVariant::Spine,
                SeamContentVariant::None => SeamVariant::None,
                _ => SeamVariant::None,
            };
            seam_variant_width(base, axis.unwrap_or('x'))
        }
    }
}

/// The seam content's rotateY in radians `elapsed_ms` after the flip start
/// (CSS sign sense, matching `El::rotate_y`) — useBravaisSeam: out 0 → +90°
/// over BRAVAIS_SEAM_FLIP_OUT_MS ease-in, swaps edge-on, lands −90° → 0 over
/// BRAVAIS_SEAM_FLIP_IN_MS cubic-bezier(.2,.7,.25,1). None once the flip
/// has settled — the caller clears its clock then.
pub fn seam_flip_angle(elapsed_ms: f64) -> Option<f64> {
    const QUARTER: f64 = std::f64::consts::FRAC_PI_2;
    let out_ms = BRAVAIS_SEAM_FLIP_OUT_MS as f64;
    let in_ms = BRAVAIS_SEAM_FLIP_IN_MS as f64;
    if elapsed_ms < 0.0 {
        return Some(0.0);
    }
    if elapsed_ms < out_ms {
        let t = (elapsed_ms / out_ms).clamp(0.0, 1.0);
        // CSS ease-in ≈ cubic-bezier(0.42, 0, 1, 1).
        Some(QUARTER * crate::collection::framer_cubic_bezier(0.42, 0.0, 1.0, 1.0, t))
    } else if elapsed_ms < out_ms + in_ms {
        let t = ((elapsed_ms - out_ms) / in_ms).clamp(0.0, 1.0);
        let [x1, y1, x2, y2] = BRAVAIS_SEAM_FLIP_IN_EASING_BEZIER;
        Some(QUARTER * (crate::collection::framer_cubic_bezier(x1, y1, x2, y2, t) - 1.0))
    } else {
        None
    }
}

/// resolveSeamContentIdentity — whether the seam content flips wholesale.
/// Keyed by layer key, except the online group's tabs collapse into one
/// identity (a second-level switch, not a layer change).
pub fn resolve_seam_content_identity(layer_key: &str, surface: LayerSurface) -> String {
    const HOME_LAYER_PREFIX: &str = "home:";
    if surface != LayerSurface::Home || !layer_key.starts_with(HOME_LAYER_PREFIX) {
        return layer_key.to_string();
    }
    let tab = &layer_key[HOME_LAYER_PREFIX.len()..];
    if is_online_home_tab(tab) {
        format!("{}online", HOME_LAYER_PREFIX)
    } else {
        layer_key.to_string()
    }
}

/// core/home/homeSources.ts: ONLINE_TABS.
pub const ONLINE_HOME_TABS: [&str; 4] = ["playlist", "radio", "albums", "explore"];

pub fn is_online_home_tab(tab: &str) -> bool {
    ONLINE_HOME_TABS.contains(&tab)
}

/// homeGroupOfTab — which first-level group a tab belongs to.
pub fn home_group_of_tab(tab: &str) -> &'static str {
    match tab {
        "folia" => "folia",
        "local" => "local",
        "navidrome" => "navidrome",
        _ => "online",
    }
}

// ---- bravaisTilt.ts ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TiltPage {
    Home,
    Collection,
    Poster,
}

/// resolveBravaisTiltPage — which page-kind a seam content variant tilts as;
/// panel/form/search/collapsed do not tilt.
pub fn resolve_bravais_tilt_page(variant: SeamContentVariant) -> Option<TiltPage> {
    match variant {
        SeamContentVariant::Poster => Some(TiltPage::Poster),
        SeamContentVariant::Home | SeamContentVariant::HomeWide | SeamContentVariant::HomeSpine => Some(TiltPage::Home),
        SeamContentVariant::Full | SeamContentVariant::Spine => Some(TiltPage::Collection),
        _ => None,
    }
}

pub struct BravaisTiltInput {
    pub variant: SeamContentVariant,
    pub open_width: f32,
    /// target axis: Some('x')/Some('y')/None.
    pub target_axis: Option<char>,
    pub rendered_axis: Option<char>,
    pub finite: bool,
    pub reduced_motion: bool,
    pub collection_tilt: bool,
}

/// resolveBravaisTiltDeg — tilts only while a VERTICAL seam stands open;
/// pivot is the seam's right edge. Table parameterised for tests.
pub fn resolve_bravais_tilt_deg(input: &BravaisTiltInput, table: (f32, f32, f32)) -> f32 {
    if input.reduced_motion
        || input.finite
        || input.open_width <= 0.0
        || input.target_axis != Some('x')
        || input.rendered_axis == Some('y')
    {
        return 0.0;
    }
    let Some(page) = resolve_bravais_tilt_page(input.variant) else {
        return 0.0;
    };
    if page == TiltPage::Collection && !input.collection_tilt {
        return 0.0;
    }
    match page {
        TiltPage::Home => table.0,
        TiltPage::Collection => table.1,
        TiltPage::Poster => table.2,
    }
}

/// The production table — BRAVAIS_TILT_DEG.
pub const BRAVAIS_TILT_TABLE: (f32, f32, f32) = (BRAVAIS_TILT_HOME, BRAVAIS_TILT_COLLECTION, BRAVAIS_TILT_POSTER);

// ---- bravaisAnchor.ts ----

/// BravaisAnchor — a vertical seam opens on a block boundary (world x), a
/// horizontal one on a block row boundary (world y); at most one is set.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BravaisAnchor {
    pub x: Option<f64>,
    pub y: Option<f64>,
}

pub const NO_ANCHOR: BravaisAnchor = BravaisAnchor { x: None, y: None };

pub fn column_anchor(x: Option<f64>) -> BravaisAnchor {
    match x {
        Some(x) => BravaisAnchor { x: Some(x), y: None },
        None => NO_ANCHOR,
    }
}

pub fn row_anchor(y: Option<f64>) -> BravaisAnchor {
    match y {
        Some(y) => BravaisAnchor { x: None, y: Some(y) },
        None => NO_ANCHOR,
    }
}

/// anchorAxis — 'y' if the anchor is a row, 'x' if a column, else none.
pub fn anchor_axis(anchor: &BravaisAnchor) -> Option<char> {
    if anchor.y.is_some() {
        return Some('y');
    }
    if anchor.x.is_some() {
        return Some('x');
    }
    None
}

pub fn is_same_anchor(first: &BravaisAnchor, second: &BravaisAnchor) -> bool {
    first.x == second.x && first.y == second.y
}

/// seamPointOf — the world point "where the seam is": vertical seam takes
/// anchor x + camera y, horizontal takes camera x + anchor y, no seam is the
/// camera itself.
pub fn seam_point_of(anchor_x: Option<f64>, anchor_y: Option<f64>, center: (f64, f64)) -> (f64, f64) {
    (anchor_x.unwrap_or(center.0), anchor_y.unwrap_or(center.1))
}

// ---- bravaisHomeKeys.ts ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum BravaisHomeKeyAction {
    CycleTab { delta: i32 },
    OpenSearch,
    BatchToggle,
    BatchSelectAll,
    BatchPlay { enqueue: bool },
    BatchRemove,
}

pub struct BravaisKeyInput<'a> {
    pub key: &'a str,
    pub shift_key: bool,
    pub alt_key: bool,
    pub ctrl_key: bool,
    pub meta_key: bool,
    pub repeat: bool,
}

/// resolveBravaisHomeKey — repeat/alt always ignored; F6/shift-F6 cycle
/// tabs; ctrl+enter batch-plays; ctrl+A select-all; `/` opens the seam's
/// global search; Insert/Delete batch-toggle/remove.
pub fn resolve_bravais_home_key(input: &BravaisKeyInput) -> Option<BravaisHomeKeyAction> {
    if input.repeat || input.alt_key {
        return None;
    }
    let command = input.ctrl_key || input.meta_key;
    if input.key == "F6" && !command {
        return Some(BravaisHomeKeyAction::CycleTab {
            delta: if input.shift_key { -1 } else { 1 },
        });
    }
    if command {
        if input.key == "Enter" {
            return Some(BravaisHomeKeyAction::BatchPlay {
                enqueue: input.shift_key,
            });
        }
        if !input.shift_key && (input.key == "a" || input.key == "A") {
            return Some(BravaisHomeKeyAction::BatchSelectAll);
        }
        return None;
    }
    if input.key == "/" {
        return Some(BravaisHomeKeyAction::OpenSearch);
    }
    if input.shift_key {
        return None;
    }
    if input.key == "Insert" {
        return Some(BravaisHomeKeyAction::BatchToggle);
    }
    if input.key == "Delete" {
        return Some(BravaisHomeKeyAction::BatchRemove);
    }
    None
}

// ---- bravaisSeamLevel.ts ----

/// BravaisSeamLevel — global across layers (collapsing survives navigation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeamLevel {
    Full,
    Spine,
    Hidden,
}

/// BravaisSeamVariant — which content set renders: home strip / home spine /
/// full strip / spine / nothing (hidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeamVariant {
    Home,
    HomeSpine,
    Full,
    Spine,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SeamLevelState {
    pub level: SeamLevel,
    /// The level the floating button restores to.
    pub restore_level: SeamLevel,
}

pub fn is_narrow_viewport(width: f32) -> bool {
    width < BRAVAIS_NARROW_VIEWPORT_PX
}

pub fn default_seam_level(viewport_width: f32) -> SeamLevel {
    if is_narrow_viewport(viewport_width) { SeamLevel::Spine } else { SeamLevel::Full }
}

/// applySeamLevel — hiding remembers the current level; any other level
/// becomes the restore target.
pub fn apply_seam_level(state: SeamLevelState, next: SeamLevel) -> SeamLevelState {
    if next == state.level {
        return state;
    }
    if next == SeamLevel::Hidden {
        return SeamLevelState {
            level: SeamLevel::Hidden,
            restore_level: if state.level == SeamLevel::Hidden { state.restore_level } else { state.level },
        };
    }
    SeamLevelState { level: next, restore_level: next }
}

/// restoreSeamLevel — the floating button.
pub fn restore_seam_level(state: SeamLevelState) -> SeamLevelState {
    if state.level == SeamLevel::Hidden {
        apply_seam_level(state, state.restore_level)
    } else {
        state
    }
}

/// resolveSeamLevelOnResize — crossing the narrow threshold resets non-hidden
/// levels to the new width's default (the hidden restore target follows).
pub fn resolve_seam_level_on_resize(state: SeamLevelState, previous_width: f32, next_width: f32) -> SeamLevelState {
    if is_narrow_viewport(previous_width) == is_narrow_viewport(next_width) {
        return state;
    }
    let fallback = default_seam_level(next_width);
    if state.level == SeamLevel::Hidden {
        SeamLevelState { level: SeamLevel::Hidden, restore_level: fallback }
    } else {
        SeamLevelState { level: fallback, restore_level: fallback }
    }
}

/// BravaisLayerSurface — home vs collection layers open different widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerSurface {
    Home,
    Collection,
}

/// resolveSeamOpenWidth — screen px per layer+level+axis (row height when
/// the seam runs horizontally).
pub fn resolve_seam_open_width(surface: LayerSurface, level: SeamLevel, axis: char) -> f32 {
    if level == SeamLevel::Hidden {
        return 0.0;
    }
    if level == SeamLevel::Spine {
        return if axis == 'y' { BRAVAIS_SEAM_ROW_SPINE_HEIGHT } else { BRAVAIS_SEAM_SPINE_WIDTH };
    }
    if axis == 'y' {
        return if surface == LayerSurface::Home { BRAVAIS_SEAM_ROW_HOME_HEIGHT } else { BRAVAIS_SEAM_ROW_FULL_HEIGHT };
    }
    if surface == LayerSurface::Home { BRAVAIS_SEAM_HOME_WIDTH } else { BRAVAIS_SEAM_FULL_WIDTH }
}

pub fn resolve_seam_variant(surface: LayerSurface, level: SeamLevel) -> SeamVariant {
    if level == SeamLevel::Hidden {
        return SeamVariant::None;
    }
    if surface == LayerSurface::Home {
        return if level == SeamLevel::Spine { SeamVariant::HomeSpine } else { SeamVariant::Home };
    }
    if level == SeamLevel::Spine { SeamVariant::Spine } else { SeamVariant::Full }
}

/// seamVariantWidth — the width a variant lays out with; a flip keeps the
/// old width until 90 degrees.
pub fn seam_variant_width(variant: SeamVariant, axis: char) -> f32 {
    match variant {
        SeamVariant::Home => if axis == 'y' { BRAVAIS_SEAM_ROW_HOME_HEIGHT } else { BRAVAIS_SEAM_HOME_WIDTH },
        SeamVariant::Full => if axis == 'y' { BRAVAIS_SEAM_ROW_FULL_HEIGHT } else { BRAVAIS_SEAM_FULL_WIDTH },
        SeamVariant::HomeSpine | SeamVariant::Spine => if axis == 'y' { BRAVAIS_SEAM_ROW_SPINE_HEIGHT } else { BRAVAIS_SEAM_SPINE_WIDTH },
        SeamVariant::None => 0.0,
    }
}

// ---- bravaisFrame.ts ----
// Every frame's geometry written to the surface: the two wall halves'
// transforms, the seam's screen position/width, content opacity, edge tab,
// tilt pivot. Depends on the shared wall engine (wall_fixed.rs, ported in
// the lattice epic). CSS transform strings (withTilt/seamTransforms) are
// DOM-only encodings — the port consumes the numeric geometry directly,
// same adaptation as the morph flight keyframes.

use crate::lattice_wall::Metrics;
use crate::wall_fixed::{self, WallView};

pub fn bravais_metrics() -> Metrics {
    Metrics { cell_size: BRAVAIS_CELL_SIZE as f64, gap: BRAVAIS_GAP as f64 }
}

pub struct BravaisFrameInput {
    pub center: (f64, f64),
    pub view: WallView,
    /// Seam anchor world x; None when no layer is open.
    pub anchor_x: Option<f64>,
    /// Horizontal seam anchor (block row boundary world y); at most one of
    /// anchor_x/anchor_y is set.
    pub anchor_y: Option<f64>,
    /// Current (animating) target open width, screen px.
    pub open_width: f64,
    /// Layout width of the content currently rendered in the seam.
    pub content_width: f64,
    pub hidden: bool,
    pub poster: bool,
    pub tilt_deg: f64,
    pub lift_y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BravaisFrame {
    pub left: (f64, f64),
    pub right: (f64, f64),
    pub scale: f64,
    /// axis 'x' vertical (x = centre line screen x), 'y' horizontal;
    /// width is the opening (the row strip's height).
    pub seam_axis: char,
    pub seam_x: f64,
    pub seam_y: f64,
    pub seam_width: f64,
    pub seam_visible: bool,
    pub content_opacity: f64,
    pub tab_visible: bool,
    /// true = left, false = right (upstream side enum).
    pub tab_side_left: bool,
    pub tilt_deg: f64,
    pub tilt_pivot_x: f64,
    pub tilt_pivot_y: f64,
}

/// contentOpacityFor — prototype's (open/layout − .35) / .65.
fn content_opacity_for(width: f64, content_width: f64) -> f64 {
    ((width / content_width.max(1.0) - 0.35) / 0.65).max(0.0).min(1.0)
}

pub fn compute_bravais_frame(input: &BravaisFrameInput) -> BravaisFrame {
    let camera = wall_fixed::camera_from_view_center(input.center, &input.view);
    if input.anchor_x.is_none() && input.anchor_y.is_some() {
        let (screen_y, width, collapsed, _before) = wall_fixed::get_seam_geometry_y(
            input.anchor_y.unwrap(), input.center.1, input.open_width, &input.view, None,
        );
        let offsets = wall_fixed::get_seam_split_offsets(width, input.view.scale, bravais_metrics());
        return BravaisFrame {
            left: (camera.0, camera.1 + offsets.0),
            right: (camera.0, camera.1 + offsets.1),
            scale: input.view.scale,
            seam_axis: 'y',
            seam_x: input.view.width / 2.0,
            seam_y: screen_y,
            seam_width: width,
            seam_visible: width >= 1.0,
            content_opacity: content_opacity_for(width, input.content_width.max(1.0)),
            tab_visible: input.hidden || collapsed,
            tab_side_left: true,
            tilt_deg: 0.0,
            tilt_pivot_x: 0.0,
            tilt_pivot_y: 0.0,
        };
    }
    if input.anchor_x.is_none() {
        return BravaisFrame {
            left: (camera.0, camera.1),
            right: (camera.0, camera.1),
            scale: input.view.scale,
            seam_axis: 'x',
            seam_x: input.view.width / 2.0,
            seam_y: input.view.height / 2.0,
            seam_width: 0.0,
            seam_visible: false,
            content_opacity: 0.0,
            tab_visible: false,
            tab_side_left: true,
            tilt_deg: 0.0,
            tilt_pivot_x: 0.0,
            tilt_pivot_y: 0.0,
        };
    }
    let (screen_x, width, collapsed, before) = wall_fixed::get_seam_geometry(
        input.anchor_x.unwrap(), input.center.0, input.open_width, &input.view, Some(seam_edge_for(input.poster)),
    );
    let offsets = wall_fixed::get_seam_split_offsets(width, input.view.scale, bravais_metrics());
    let layout_width = input.content_width.max(1.0);
    BravaisFrame {
        left: (camera.0 + offsets.0, camera.1 + input.lift_y),
        right: (camera.0 + offsets.1, camera.1 + input.lift_y),
        scale: input.view.scale,
        seam_axis: 'x',
        seam_x: screen_x,
        seam_y: input.view.height / 2.0,
        seam_width: width,
        seam_visible: width >= 1.0,
        content_opacity: content_opacity_for(width, layout_width),
        tab_visible: input.hidden || collapsed,
        tab_side_left: before,
        // Tilt pivots on the seam's right edge at half viewport height.
        tilt_deg: input.tilt_deg,
        tilt_pivot_x: screen_x + width / 2.0,
        tilt_pivot_y: input.view.height / 2.0,
    }
}

/// wallHintSpan — the empty-wall hint's horizontal span: the wider side of
/// the seam (right on a tie); the whole viewport when the seam is off.
pub fn wall_hint_span(frame: &BravaisFrame, view_width: f64) -> (f64, f64) {
    if !frame.seam_visible || frame.seam_axis != 'x' {
        return (0.0, view_width);
    }
    let seam_left = (frame.seam_x - frame.seam_width / 2.0).max(0.0).min(view_width);
    let seam_right = (frame.seam_x + frame.seam_width / 2.0).max(0.0).min(view_width);
    let right_room = view_width - seam_right;
    if right_room >= seam_left {
        (seam_right, right_room)
    } else {
        (0.0, seam_left)
    }
}

/// wallHintRowSpan — the vertical span for horizontal seams.
pub fn wall_hint_row_span(frame: &BravaisFrame, view_height: f64) -> (f64, f64) {
    if !frame.seam_visible || frame.seam_axis != 'y' {
        return (0.0, view_height);
    }
    let seam_top = (frame.seam_y - frame.seam_width / 2.0).max(0.0).min(view_height);
    let seam_bottom = (frame.seam_y + frame.seam_width / 2.0).max(0.0).min(view_height);
    let below = view_height - seam_bottom;
    if below >= seam_top {
        (seam_bottom, below)
    } else {
        (0.0, seam_top)
    }
}

/// seamEdgeFor — posters hug the edge (margin 0); everything else uses the
/// wall's edge margin.
pub fn seam_edge_for(poster: bool) -> f64 {
    if poster { 0.0 } else { wall_fixed::SEAM_EDGE_MARGIN }
}

/// planPosterOpening — the poster camera: the opening boundary lands at
/// screen width/2 so the seam's left edge hugs the viewport's left.
pub fn plan_poster_opening(center: (f64, f64), view: &WallView, width: f64, prefer_x: Option<f64>) -> (f64, (f64, f64)) {
    let offset = (width / 2.0 - wall_fixed::get_view_line_x(view)) / view.scale;
    let anchor_x = prefer_x.unwrap_or_else(|| wall_fixed::nearest_seam_boundary_x(center.0 + offset, bravais_metrics(), None));
    (anchor_x, (anchor_x - offset, center.1))
}

pub const SAFE_MARGIN_PX: f64 = 14.0;

/// posterSafeArea — scale/offsetY that keep the poster's corners inside the
/// screen when the layer tilts. Binary search over the scale, 24 steps.
pub fn poster_safe_area(width: f64, height: f64, deg: f64) -> (f64, f64) {
    if deg.abs() < 0.01 || width <= 0.0 || height <= 0.0 {
        return (1.0, 0.0);
    }
    let radians = deg * std::f64::consts::PI / 180.0;
    let cos = radians.cos();
    let sin = radians.sin();
    let half = height / 2.0;
    let range_for = |scale: f64| -> (f64, f64) {
        let mut low = f64::NEG_INFINITY;
        let mut high = f64::INFINITY;
        // min <= constant + coefficient*t <= max
        let mut bound = |coefficient: f64, constant: f64, min: f64, max: f64, low: &mut f64, high: &mut f64| {
            if coefficient.abs() < 1e-9 {
                if constant < min || constant > max {
                    *low = f64::INFINITY;
                }
                return;
            }
            let a = (min - constant) / coefficient;
            let b = (max - constant) / coefficient;
            *low = low.max(a.min(b));
            *high = high.min(a.max(b));
        };
        for rx in [-scale * width, 0.0] {
            for extra in [0.0, scale * height] {
                let base = extra - half;
                bound(-sin, width + rx * cos - base * sin, SAFE_MARGIN_PX, f64::INFINITY, &mut low, &mut high);
                bound(cos, half + rx * sin + base * cos, SAFE_MARGIN_PX, height - SAFE_MARGIN_PX, &mut low, &mut high);
            }
        }
        (low, high)
    };
    let mut lo = 0.5f64;
    let mut hi = 1.0f64;
    let (l1, h1) = range_for(1.0);
    if l1 <= h1 {
        lo = 1.0;
    } else {
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            let (low, high) = range_for(mid);
            if low <= high {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    let (low, high) = range_for(lo);
    let centred = (1.0 - lo) * height / 2.0;
    let offset_y = if low.is_finite() { centred.max(low).min(high) } else { centred };
    (lo, offset_y)
}

/// rotateAround — same direction as CSS rotate (y down, positive =
/// clockwise).
pub fn rotate_around(x: f64, y: f64, pivot_x: f64, pivot_y: f64, deg: f64) -> (f64, f64) {
    let radians = deg * std::f64::consts::PI / 180.0;
    let cos = radians.cos();
    let sin = radians.sin();
    let dx = x - pivot_x;
    let dy = y - pivot_y;
    (pivot_x + dx * cos - dy * sin, pivot_y + dx * sin + dy * cos)
}

/// liftForPivotShift — the pad when the pivot shifts horizontally.
pub fn lift_for_pivot_shift(shift: f64, deg: f64) -> f64 {
    shift * (deg * std::f64::consts::PI / 180.0).sin()
}

/// tiltPivotX — the pivot's screen x now; None when not tilting or no
/// vertical seam.
pub fn tilt_pivot_x(input: &BravaisFrameInput) -> Option<f64> {
    if input.tilt_deg.abs() < 0.001 || input.anchor_x.is_none() || input.anchor_y.is_some() {
        return None;
    }
    Some(compute_bravais_frame(input).tilt_pivot_x)
}

/// reanchorLift — the liftY pad when the anchor changes while tilted.
pub fn reanchor_lift(input: &BravaisFrameInput, next_anchor_x: Option<f64>) -> f64 {
    let before = tilt_pivot_x(input);
    let mut after_input_copy = BravaisFrameInput {
        center: input.center,
        view: input.view,
        anchor_x: next_anchor_x,
        anchor_y: input.anchor_y,
        open_width: input.open_width,
        content_width: input.content_width,
        hidden: input.hidden,
        poster: input.poster,
        tilt_deg: input.tilt_deg,
        lift_y: input.lift_y,
    };
    let after = tilt_pivot_x(&after_input_copy);
    match (before, after) {
        (Some(b), Some(a)) => lift_for_pivot_shift(a - b, input.tilt_deg),
        _ => 0.0,
    }
}

/// tiltEdgeRoom — how much extra room a tilted seam needs from the viewport
/// edges: half-height times |sin|.
pub fn tilt_edge_room(view_height: f64, deg: f64) -> f64 {
    if deg.abs() < 0.001 {
        0.0
    } else {
        (view_height / 2.0) * (deg * std::f64::consts::PI / 180.0).sin().abs()
    }
}

/// seamPlanEdge — edge margin when planning an opening; extra room only if
/// the viewport can fit opening + both rooms.
pub fn seam_plan_edge(view_width: f64, view_height: f64, open_width: f64, tilt_deg: f64, edge: f64) -> f64 {
    let room = tilt_edge_room(view_height, tilt_deg);
    if view_width >= open_width + 2.0 * (edge + room) {
        edge + room
    } else {
        edge
    }
}

/// seamTiltInsets — top/bottom insets the seam content needs when tilted.
pub fn seam_tilt_insets(width: f64, height: f64, deg: f64) -> (f64, f64) {
    if deg.abs() < 0.001 || width <= 0.0 || height <= 0.0 {
        return (0.0, 0.0);
    }
    let radians = deg * std::f64::consts::PI / 180.0;
    let cos = radians.cos();
    let sin = radians.sin();
    let half = height / 2.0;
    let lift = (-width * sin).min(0.0);
    let drop = (-width * sin).max(0.0);
    (
        (half - (half + lift) / cos).max(0.0),
        (half - (half - drop) / cos).max(0.0),
    )
}

/// getTiltReach — the viewport's bounding box in un-tilted screen coords,
/// as per-side offsets (positive = outward).
pub fn get_tilt_reach(view_width: f64, view_height: f64, tilt_deg: f64, pivot_x: f64, pivot_y: f64) -> (f64, f64, f64, f64) {
    if tilt_deg.abs() < 0.001 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let corners = [(0.0, 0.0), (view_width, 0.0), (0.0, view_height), (view_width, view_height)];
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in corners {
        let (rx, ry) = rotate_around(x, y, pivot_x, pivot_y, -tilt_deg);
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }
    (-min_x, max_x - view_width, -min_y, max_y - view_height)
}

// ---- bravaisFiniteWall.ts ----
// The finite wall of the dual mode: strict rank, no repetition, planned
// once per anchor position / capacity / reserved-window count.

use crate::wall_fixed::{plan_finite_wall, get_ranked_content_bounds, get_finite_camera_range, WallSlot};

#[derive(Debug, Clone)]
pub struct BravaisFiniteState {
    /// The seam anchor world x and camera y at planning time (rank origin).
    pub origin: (f64, f64),
    pub axis: char,
    pub capacity: usize,
    pub reserved_per_block: i32,
    pub order: Vec<WallSlot>,
    pub rank_of_slot: std::collections::HashMap<String, usize>,
}

/// planBravaisFinite — count is the layer's FULL item count (pre-filter);
/// the world covers at least the current viewport.
pub fn plan_bravais_finite(
    count: usize,
    anchor_x: Option<f64>,
    anchor_y: Option<f64>,
    center: (f64, f64),
    view: &WallView,
    reserved_per_block: i32,
) -> BravaisFiniteState {
    let origin = (anchor_x.unwrap_or(center.0), anchor_y.unwrap_or(center.1));
    let plan = plan_finite_wall(count, reserved_per_block, bravais_metrics(), view, origin, None, Some(center));
    let axis = if anchor_y.is_some() { 'y' } else { 'x' };
    BravaisFiniteState {
        origin,
        axis,
        capacity: plan.3,
        reserved_per_block,
        order: plan.4,
        rank_of_slot: plan.5,
    }
}

/// canReuseFinitePlan — reuse unless the seam moved block boundaries, the
/// count exceeds capacity, or the window count changed.
pub fn can_reuse_finite_plan(
    previous: Option<&BravaisFiniteState>,
    anchor_x: Option<f64>,
    anchor_y: Option<f64>,
    count: usize,
    reserved_per_block: i32,
) -> bool {
    let Some(previous) = previous else { return false };
    let anchor_matches = if anchor_y.is_some() {
        previous.axis == 'y' && Some(previous.origin.1) == anchor_y
    } else {
        previous.axis == 'x' && anchor_x.is_some() && Some(previous.origin.0) == anchor_x
    };
    anchor_matches && previous.reserved_per_block == reserved_per_block && count <= previous.capacity
}

/// resolveFiniteRank — the slot's rank in the finite wall; None = wallpaper.
pub fn resolve_finite_rank(finite: &BravaisFiniteState, slot_key: &str) -> Option<usize> {
    finite.rank_of_slot.get(slot_key).copied()
}

/// resolveFiniteCameraRange — content bounds minus the screen span on
/// either side of the seam; locks to the anchor when it fits.
pub fn resolve_finite_camera_range(
    finite: &BravaisFiniteState,
    item_count: usize,
    view: &WallView,
    seam_width: f64,
    seam: Option<(char, (f64, f64))>,
) -> crate::wall_fixed::CameraRange {
    let (axis, anchor) = seam.unwrap_or((finite.axis, finite.origin));
    let seam_axis = if axis == 'y' { crate::wall_fixed::SeamAxis::Y } else { crate::wall_fixed::SeamAxis::X };
    get_finite_camera_range(
        get_ranked_content_bounds(&finite.order, item_count),
        anchor,
        view,
        seam_width,
        seam_axis,
        crate::wall_fixed::FINITE_CAMERA_PAD,
    )
}

/// rubberBand — drag elasticity; absolute mapping, no error accumulation.
pub fn rubber_band(value: f64, min: f64, max: f64, resistance: f64) -> f64 {
    if value < min {
        return min - (min - value) * resistance;
    }
    if value > max {
        return max + (value - max) * resistance;
    }
    value
}

/// Upstream default resistance 0.35.
pub fn rubber_band_default(value: f64, min: f64, max: f64) -> f64 {
    rubber_band(value, min, max, 0.35)
}

// ---- bravaisCrumbs.ts ----

pub const BRAVAIS_CRUMB_VISIBLE_LAYERS: usize = 1;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum BravaisCrumb {
    Root { label: String, depth: i32 },
    Layer { label: String, depth: i32 },
    More { hidden: Vec<(String, i32)> },
    Current { label: String, closes_panel: bool },
    Panel { label: String },
}

pub struct BravaisCrumbsInput {
    pub root_label: String,
    pub depth: i32,
    /// The navigation trail projection — (key, name) per layer.
    pub trail: Option<Vec<(String, String)>>,
    pub layer_key: String,
    pub current_label: String,
    pub panel_label: Option<String>,
    pub expanded: bool,
}

/// trailMatches — the trail describes exactly this layer (top is it, length
/// matches depth).
fn trail_matches(trail: &Option<Vec<(String, String)>>, depth: i32, layer_key: &str) -> bool {
    match trail {
        Some(trail) => trail.len() as i32 == depth && depth > 0 && trail[(depth - 1) as usize].0 == layer_key,
        None => false,
    }
}

/// buildBravaisCrumbs — root › middle layers (folded past 1) › current (›
/// panel).
pub fn build_bravais_crumbs(input: &BravaisCrumbsInput) -> Vec<BravaisCrumb> {
    let mut crumbs = vec![BravaisCrumb::Root { label: input.root_label.clone(), depth: 0 }];
    if trail_matches(&input.trail, input.depth, &input.layer_key) {
        let trail = input.trail.as_ref().unwrap();
        let middle: Vec<(String, i32)> = trail[..(input.depth - 1) as usize]
            .iter()
            .enumerate()
            .map(|(index, crumb)| (crumb.1.clone(), index as i32 + 1))
            .collect();
        let folded = !input.expanded && middle.len() > BRAVAIS_CRUMB_VISIBLE_LAYERS;
        let hidden: Vec<(String, i32)> = if folded {
            middle[..middle.len() - BRAVAIS_CRUMB_VISIBLE_LAYERS].to_vec()
        } else {
            Vec::new()
        };
        if !hidden.is_empty() {
            crumbs.push(BravaisCrumb::More { hidden: hidden.clone() });
        }
        for (label, depth) in middle[hidden.len()..].iter() {
            crumbs.push(BravaisCrumb::Layer { label: label.clone(), depth: *depth });
        }
    } else if input.depth > 1 {
        crumbs.push(BravaisCrumb::More { hidden: Vec::new() });
    }
    crumbs.push(BravaisCrumb::Current {
        label: input.current_label.clone(),
        closes_panel: input.panel_label.is_some(),
    });
    if let Some(panel) = &input.panel_label {
        crumbs.push(BravaisCrumb::Panel { label: panel.clone() });
    }
    crumbs
}

// ---- libraryWallLook.ts + bravaisLook.ts ----
// The see-through preference rules: three look tiers, per-block window
// counts, which slots are content/frame/window, face identity for flips.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WallLook {
    Solid,
    Partial,
    Clear,
}

pub const LIBRARY_WALL_LOOKS: [WallLook; 3] = [WallLook::Solid, WallLook::Partial, WallLook::Clear];
pub const DEFAULT_LIBRARY_WALL_LOOK: WallLook = WallLook::Solid;
pub const LIBRARY_WALL_SLOTS_PER_BLOCK: i32 = 12;
pub const MIN_LIBRARY_WALL_WINDOWS_PER_BLOCK: i32 = 1;
pub const MAX_LIBRARY_WALL_WINDOWS_PER_BLOCK: i32 = 6;
pub const DEFAULT_LIBRARY_WALL_WINDOWS_PER_BLOCK: i32 = 3;

pub fn is_library_wall_look(value: &str) -> bool {
    matches!(value, "solid" | "partial" | "clear")
}

pub fn normalize_library_wall_look(value: &str) -> WallLook {
    match value {
        "partial" => WallLook::Partial,
        "clear" => WallLook::Clear,
        _ => DEFAULT_LIBRARY_WALL_LOOK,
    }
}

/// clampLibraryWallWindowsPerBlock — numbers/numeric strings round+clamp;
/// non-numeric/NaN fall to default 3. Out-of-range clamps, not defaults.
pub fn clamp_library_wall_windows_per_block(value: Option<f64>) -> i32 {
    let Some(numeric) = value else { return DEFAULT_LIBRARY_WALL_WINDOWS_PER_BLOCK };
    if !numeric.is_finite() {
        return DEFAULT_LIBRARY_WALL_WINDOWS_PER_BLOCK;
    }
    (numeric.round() as i32).clamp(MIN_LIBRARY_WALL_WINDOWS_PER_BLOCK, MAX_LIBRARY_WALL_WINDOWS_PER_BLOCK)
}

/// libraryWallWindowSharePercent — k/12 rounded: 1→8, 3→25, 6→50.
pub fn library_wall_window_share_percent(windows_per_block: i32) -> i32 {
    ((clamp_library_wall_windows_per_block(Some(windows_per_block as f64)) as f64 / LIBRARY_WALL_SLOTS_PER_BLOCK as f64) * 100.0).round() as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BravaisWallLook {
    pub look: WallLook,
    pub windows_per_block: i32,
}

pub const SOLID_WALL_LOOK: BravaisWallLook = BravaisWallLook { look: WallLook::Solid, windows_per_block: 0 };

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TileKind {
    Content,
    Wall,
    Window,
    Heading,
}

/// resolveReservedPerBlock — only the partial tier has structural windows.
pub fn resolve_reserved_per_block(wall_look: BravaisWallLook) -> i32 {
    if wall_look.look == WallLook::Partial {
        crate::wall_fixed::clamp_reserved_per_block(wall_look.windows_per_block as f64)
    } else {
        0
    }
}

/// resolveEmptySlotKind — reserved slots are always windows; finite-wall
/// leftovers are windows in see-through tiers; infinite-wall unloaded slots
/// are solid frames so the wall doesn't turn transparent while loading.
pub fn resolve_empty_slot_kind(look: WallLook, reserved: bool, layer_mode_finite: bool) -> TileKind {
    if reserved {
        return TileKind::Window;
    }
    if look != WallLook::Solid && layer_mode_finite {
        TileKind::Window
    } else {
        TileKind::Wall
    }
}

/// isSeeThroughFace — clear tier: content tiles show only the title (also a
/// window); the focused card draws its cover as usual.
pub fn is_see_through_face(look: WallLook, kind: TileKind, expanded: bool) -> bool {
    look == WallLook::Clear && kind == TileKind::Content && !expanded
}

/// isPlateHole — the tile needs a hole in the plate.
pub fn is_plate_hole(kind: TileKind, see_through: bool) -> bool {
    kind == TileKind::Window || see_through
}

/// bravaisFaceKey — flip-state identity: wall is None, window is "window",
/// see-through content prefixes the item key with ~.
pub fn bravais_face_key(item_key: Option<&str>, kind: TileKind, see_through: bool) -> Option<String> {
    if kind == TileKind::Window {
        return Some("window".to_string());
    }
    if kind == TileKind::Wall || item_key.is_none() {
        return None;
    }
    let key = item_key.unwrap();
    Some(if see_through { format!("~{key}") } else { key.to_string() })
}

/// resolveStartSlotKey — the start slot cannot be a window: when it becomes
/// one, swap to the nearest non-window slot in the same block.
pub fn resolve_start_slot_key(start_slot_key: Option<&str>, reserved_per_block: i32) -> Option<String> {
    let key = start_slot_key?;
    // upstream: 
    // — an unparseable key round-trips unchanged, as does any key when there
    // are no reserved windows.
    let Some(address) = crate::wall_fixed::parse_wall_slot_key(key) else {
        return Some(key.to_string());
    };
    if reserved_per_block <= 0 {
        return Some(key.to_string());
    }
    let mask = crate::wall_fixed::get_block_reserved_mask(address.0, address.1, reserved_per_block);
    if !mask[address.2] {
        return Some(key.to_string());
    }
    let slots = crate::wall_fixed::get_block_slots(address.0, address.1, bravais_metrics());
    let origin = slots.get(address.2);
    let mut best: Option<String> = None;
    let mut best_distance = f64::INFINITY;
    if let Some(origin) = origin {
        for slot in &slots {
            if mask[slot.slot_index] {
                continue;
            }
            let distance = (slot.center_x - origin.center_x).powi(2) + (slot.center_y - origin.center_y).powi(2);
            if distance < best_distance {
                best_distance = distance;
                best = Some(slot.key.clone());
            }
        }
    }
    best
}

/// occludesPlayerFor — only solid look with a non-clear seam fully covers
/// the player page.
pub fn occludes_player_for(look: WallLook, seam_clear: bool) -> bool {
    look == WallLook::Solid && !seam_clear
}

/// opensBackdropFor — anywhere the player page shows through.
pub fn opens_backdrop_for(look: WallLook, seam_clear: bool) -> bool {
    look != WallLook::Solid || seam_clear
}

/// backdropReportFor — lyrics/blur reported to the host only when the
/// backdrop opens.
pub fn backdrop_report_for(look: WallLook, seam_clear: bool, lyrics: bool, blur: bool) -> (bool, bool) {
    let open = opens_backdrop_for(look, seam_clear);
    (open && lyrics, open && blur)
}

/// nextWallLook — solid → partial → clear → solid.
pub fn next_wall_look(look: WallLook) -> WallLook {
    let index = LIBRARY_WALL_LOOKS.iter().position(|l| *l == look).unwrap_or(0);
    LIBRARY_WALL_LOOKS.get((index + 1) % LIBRARY_WALL_LOOKS.len()).copied().unwrap_or(DEFAULT_LIBRARY_WALL_LOOK)
}

/// stepWindowsPerBlock — only in partial and away from the boundary.
pub fn step_windows_per_block(wall_look: BravaisWallLook, delta: i32) -> Option<i32> {
    if wall_look.look != WallLook::Partial {
        return None;
    }
    let next = wall_look.windows_per_block + delta;
    if next < MIN_LIBRARY_WALL_WINDOWS_PER_BLOCK || next > MAX_LIBRARY_WALL_WINDOWS_PER_BLOCK {
        return None;
    }
    Some(next)
}

// ---- bravaisKeyboardModel.ts / bravaisBack.ts / bravaisShift.ts /
// ---- bravaisRemoval.ts / bravaisMotion.ts ----

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum BravaisKeyAction {
    Move { direction: String },
    Enter,
    Enqueue,
    OpenAlbum,
    OpenArtist,
    Escape,
    First,
    Last,
    Page { direction: i32 },
    Tab { backwards: bool },
}

/// resolveBravaisKey — only non-printable keys; ctrl/meta combinations pass
/// through except the listed ones; Esc ladder handles one level at a time.
pub fn resolve_bravais_key(input: &BravaisKeyInput) -> Option<BravaisKeyAction> {
    if input.ctrl_key || input.meta_key {
        return None;
    }
    if input.key == "Enter" {
        if input.repeat {
            return None;
        }
        if input.alt_key {
            return Some(if input.shift_key { BravaisKeyAction::OpenArtist } else { BravaisKeyAction::OpenAlbum });
        }
        return Some(if input.shift_key { BravaisKeyAction::Enqueue } else { BravaisKeyAction::Enter });
    }
    if input.alt_key {
        return None;
    }
    if input.key == "Escape" {
        return if input.repeat { None } else { Some(BravaisKeyAction::Escape) };
    }
    if input.key == "Tab" {
        return Some(BravaisKeyAction::Tab { backwards: input.shift_key });
    }
    if input.shift_key {
        return None;
    }
    let direction = match input.key {
        "ArrowUp" => Some("up"),
        "ArrowDown" => Some("down"),
        "ArrowLeft" => Some("left"),
        "ArrowRight" => Some("right"),
        _ => None,
    };
    if let Some(direction) = direction {
        return Some(BravaisKeyAction::Move { direction: direction.to_string() });
    }
    if input.key == "Home" {
        return Some(BravaisKeyAction::First);
    }
    if input.key == "End" {
        return Some(BravaisKeyAction::Last);
    }
    if input.key == "PageDown" {
        return Some(BravaisKeyAction::Page { direction: 1 });
    }
    if input.key == "PageUp" {
        return Some(BravaisKeyAction::Page { direction: -1 });
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EscapeStep {
    Form,
    FocusCard,
    KeyboardFocus,
    Panel,
    View,
    Query,
    Back,
}

pub struct EscapeStepInput {
    pub has_form: bool,
    pub has_focus_card: bool,
    pub has_keyboard_focus: bool,
    pub has_panel: bool,
    pub has_view_mode: bool,
    pub has_query: bool,
    pub can_go_back: bool,
}

/// resolveEscapeStep — the ladder: form → focus card → keyboard focus →
/// panel → view → query → back.
pub fn resolve_escape_step(input: &EscapeStepInput) -> Option<EscapeStep> {
    if input.has_form {
        return Some(EscapeStep::Form);
    }
    if input.has_focus_card {
        return Some(EscapeStep::FocusCard);
    }
    if input.has_keyboard_focus {
        return Some(EscapeStep::KeyboardFocus);
    }
    if input.has_panel {
        return Some(EscapeStep::Panel);
    }
    if input.has_view_mode {
        return Some(EscapeStep::View);
    }
    if input.has_query {
        return Some(EscapeStep::Query);
    }
    if input.can_go_back {
        return Some(EscapeStep::Back);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TypingKey {
    Char,
    Ime,
}

/// resolveBravaisTypingKey — type-to-filter: printable characters without
/// modifiers are filter input; Process/Unidentified is an IME start; Space
/// and reserved keys are not.
pub fn resolve_bravais_typing_key(input: &BravaisKeyInput, reserved: &[&str]) -> Option<TypingKey> {
    if input.alt_key || input.ctrl_key || input.meta_key {
        return None;
    }
    if input.key == "Process" || input.key == "Unidentified" {
        return Some(TypingKey::Ime);
    }
    // JS spread-of-string length counts code points, not bytes.
    if input.key.chars().count() != 1 || input.key == " " || reserved.contains(&input.key) {
        return None;
    }
    Some(TypingKey::Char)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackStep {
    Panel,
    Form,
    Layer,
    Player,
}

/// resolveBravaisBackStep — what the hidden back button does now.
pub fn resolve_bravais_back_step(has_panel: bool, has_form: bool, can_leave_layer: bool, has_player: bool) -> Option<BackStep> {
    if has_panel {
        return Some(BackStep::Panel);
    }
    if has_form {
        return Some(BackStep::Form);
    }
    if can_leave_layer {
        return Some(BackStep::Layer);
    }
    if has_player {
        Some(BackStep::Player)
    } else {
        None
    }
}

// ---- bravaisShift.ts ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShiftKind {
    Push,
    Back,
    Replace,
    Enter,
    Exit,
}

/// isSourceOrigin — collections opened from search/player have no home
/// wall beneath.
pub fn is_source_origin(origin: Option<&str>) -> bool {
    matches!(origin, Some("search") | Some("player"))
}

/// resolveShiftKind — depth change to shift kind.
pub fn resolve_shift_kind(from_depth: i32, to_depth: i32, from_origin: Option<&str>, to_origin: Option<&str>) -> ShiftKind {
    if to_depth > from_depth {
        return if from_depth == 0 && is_source_origin(to_origin) { ShiftKind::Enter } else { ShiftKind::Push };
    }
    if to_depth < from_depth {
        return if to_depth == 0 && is_source_origin(from_origin) { ShiftKind::Exit } else { ShiftKind::Back };
    }
    ShiftKind::Replace
}

/// layerMatchesNavigation — the store's layer is exactly the current
/// navigation layer; without a trail, depth > 0 never matches.
pub fn layer_matches_navigation(layer_surface_home: bool, layer_key: &str, depth: i32, trail: Option<&[(String, String)]>) -> bool {
    if depth == 0 {
        return layer_surface_home;
    }
    if layer_surface_home {
        return false;
    }
    match trail {
        Some(trail) => trail.get((depth - 1) as usize).map(|crumb| crumb.0.as_str()) == Some(layer_key),
        None => false,
    }
}

// ---- bravaisRemoval.ts ----

pub const MAX_REMOVED_ENTRIES: usize = 4;

/// detectRemovedEntries — whether an update is a removal: 1..MAX entries
/// vanished, additions no more than removals, kept relative order
/// unchanged. Returns the vanished keys.
pub fn detect_removed_entries(before: &[String], after: &[String]) -> Option<std::collections::HashSet<String>> {
    if before.is_empty() {
        return None;
    }
    let after_keys: std::collections::HashSet<&String> = after.iter().collect();
    let before_keys: std::collections::HashSet<&String> = before.iter().collect();
    let removed: std::collections::HashSet<String> = before.iter().filter(|k| !after_keys.contains(k)).cloned().collect();
    if removed.is_empty() || removed.len() > MAX_REMOVED_ENTRIES {
        return None;
    }
    let added = after.iter().filter(|k| !before_keys.contains(k)).count();
    if added > removed.len() {
        return None;
    }
    let kept: Vec<&String> = before.iter().filter(|k| after_keys.contains(k)).collect();
    let kept_after: Vec<&String> = after.iter().filter(|k| before_keys.contains(k)).collect();
    if kept.len() != kept_after.len() || kept.iter().zip(kept_after.iter()).any(|(a, b)| a != b) {
        return None;
    }
    Some(removed)
}


/// diffDisplays — what each rendered slot shows before and after, for
/// planFlip. Compares faces: opening/closing windows and see-through
/// changes count as changes too. Slots come from the host (it knows what
/// is rendered); the shape-aware explore variant is a documented gap.
pub fn diff_displays(
    before: Option<&BravaisDisplay>,
    after: &BravaisDisplay,
    slots: &[crate::wall_fixed::WallSlot],
) -> Vec<(crate::wall_fixed::WallSlot, Option<String>, Option<String>)> {
    slots.iter().map(|slot| {
        let from = before.and_then(|d| resolve_slot_face_key(d, slot.column, slot.row, slot.slot_index));
        let to = resolve_slot_face_key(after, slot.column, slot.row, slot.slot_index);
        (slot.clone(), from, to)
    }).collect()
}

/// pointOrigin — the flip origin for a push (the clicked tile) or the seam
/// point (back, tab switch, data arrival).
pub fn point_origin(point: (f64, f64)) -> crate::wall_motion::FlipOrigin {
    crate::wall_motion::FlipOrigin::Point { x: point.0, y: point.1 }
}

/// maskRemovedEntries — the first removal pass: still the old frame, only
/// the vanished entries flip to bare wall.
pub fn mask_removed_entries(display: &BravaisDisplay, removed: &std::collections::HashSet<String>) -> BravaisDisplay {
    let mut masked = display.clone();
    masked.hidden_keys = removed.iter().cloned().collect();
    masked
}

/// findDisplayItemSlot — the slot nearest `near` showing this item key on
/// the current display: the rank slot on a finite wall, the nearest
/// infinite copy otherwise. None when the item is not on this layer, or is
/// filtered out / mid-removal. The explore-shape reverse lookup is a
/// documented structural gap (the port's display model is block-shaped).
pub fn find_display_item_slot(
    display: &BravaisDisplay,
    item_key: &str,
    near: (f64, f64),
) -> Option<crate::wall_fixed::WallSlot> {
    if display.hidden_keys.iter().any(|hidden| hidden == item_key) {
        return None;
    }
    let index = display.item_keys.iter().position(|key| key == item_key)?;
    if let Some(finite) = &display.finite {
        return finite.order.get(index).cloned();
    }
    find_infinite_item_slot(
        index,
        layer_period_count(display.item_keys.len(), display.period_count),
        display.wrap_offset as i64,
        near,
        display.reserved_per_block as i32,
    )
}


// ---- bravaisStageStore.ts / bravaisUiStore.ts / bravaisPlayingCard.ts ----
// The zustand shells and storage IO are host concerns; these are the pure
// decisions they wrap.

/// takeBravaisPendingOrigin — consume the pending start tile. It is always
/// cleared; it only counts when the layer that recorded it is exactly the
/// layer displayed before the change.
pub fn take_bravais_pending_origin(
    pending: Option<BravaisPendingOrigin>,
    from_layer_key: Option<&str>,
) -> Option<BravaisPendingOrigin> {
    let origin = pending?;
    if Some(origin.from_layer_key.as_str()) == from_layer_key {
        Some(origin)
    } else {
        None
    }
}

/// takeBravaisRemovalOrigin — consume the removal flip origin: always
/// cleared, only this layer's record counts; answers the slot key.
pub fn take_bravais_removal_origin(
    removal: Option<BravaisRemovalOrigin>,
    layer_key: &str,
) -> Option<String> {
    let origin = removal?;
    if origin.layer_key == layer_key {
        Some(origin.slot_key)
    } else {
        None
    }
}

// ---- bravaisMotion.ts ----

/// resolveBravaisReducedTransitions — reduced when either lattice or
/// collectionMorph is reduced.
pub fn resolve_bravais_reduced_transitions(lattice_reduced: bool, morph_reduced: bool) -> bool {
    lattice_reduced || morph_reduced
}

// ---- bravaisCoverFlight.ts ----
// The artist-page <-> album-page cover flight. DOM probing/rAF is the
// upstream encoding; the port consumes the pure math: quad interpolation,
// easing, shadow mixing, cover draw-size resolution, and the source/park
// matching logic.

pub const COVER_FLIGHT_MS: f64 = 640.0;
pub const COVER_BACK_FLIGHT_MS: f64 = 560.0;
pub const COVER_SOURCE_TTL_MS: f64 = 1500.0;
pub const COVER_BACK_WAIT_MS: f64 = 900.0;
pub const COVER_FLIGHT_BASE_PX: f64 = 512.0;

/// BravaisQuad — an element on screen: centre, width/height in its own
/// (scaled) coordinate system, angle in radians.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Quad {
    pub cx: f64,
    pub cy: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
}

/// The measurement math of measureQuad: three corner probes (origin,
/// right-edge, bottom-edge) → centre/width/height/angle. None when either
/// extent is under 1px.
pub fn quad_from_probes(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> Option<Quad> {
    let width = (b.0 - a.0).hypot(b.1 - a.1);
    let height = (c.0 - a.0).hypot(c.1 - a.1);
    if width < 1.0 || height < 1.0 {
        return None;
    }
    Some(Quad {
        cx: (b.0 + c.0) / 2.0,
        cy: (b.1 + c.1) / 2.0,
        width,
        height,
        angle: (b.1 - a.1).atan2(b.0 - a.0),
    })
}

/// lerpQuad — angles take the shortest way around.
pub fn lerp_quad(from: &Quad, to: &Quad, t: f64) -> Quad {
    let mut turn = to.angle - from.angle;
    while turn > std::f64::consts::PI {
        turn -= std::f64::consts::PI * 2.0;
    }
    while turn < -std::f64::consts::PI {
        turn += std::f64::consts::PI * 2.0;
    }
    let mix = |a: f64, b: f64| a + (b - a) * t;
    Quad {
        cx: mix(from.cx, to.cx),
        cy: mix(from.cy, to.cy),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
        angle: from.angle + turn * t,
    }
}

/// easeInOut — cubic.
pub fn cover_flight_ease(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// The draw-time shadow state at progress t (upstream draw()): lift is
/// sin(pi t); hard shadow offset interpolates; colour flips at t=0.5 with
/// alpha falling to 0 at the midpoint; soft shadow grows with the lift.
/// Returns (hard_offset, use_to_color, hard_alpha_pct, soft_dx, soft_dy,
/// soft_blur, soft_alpha, scale_lift).
pub fn flight_shadow_at(t: f64, from_offset: f64, to_offset: f64) -> (f64, bool, f64, f64, f64, f64, f64, f64) {
    let lift = (std::f64::consts::PI * t).sin();
    let hard = from_offset + (to_offset - from_offset) * t;
    let use_to_color = t >= 0.5;
    let alpha = ((if t < 0.5 { 1.0 - t * 2.0 } else { t * 2.0 - 1.0 }) * 100.0).round();
    (
        hard,
        use_to_color,
        alpha,
        lift * 10.0,
        lift * 16.0,
        lift * 30.0,
        lift * 0.4,
        1.0 + lift * 0.05,
    )
}

/// drawnCoverSize — background-size first layer → the size the cover draws
/// at inside a panel (square assumption). Returns (w, h).
pub fn drawn_cover_size(size: &str, width: f64, height: f64) -> (f64, f64) {
    let first = size.split(',').next().unwrap_or("").trim();
    let mut tokens = first.split_whitespace();
    let a = tokens.next().unwrap_or("auto");
    let b = tokens.next().unwrap_or("auto");
    if a == "cover" {
        return (width, height);
    }
    if a == "contain" {
        let side = width.min(height);
        return (side, side);
    }
    let length = |token: &str, of: f64| -> Option<f64> {
        if let Some(pct) = token.strip_suffix('%') {
            return pct.parse::<f64>().ok().map(|p| of * p / 100.0);
        }
        if let Some(px) = token.strip_suffix("px") {
            return px.parse::<f64>().ok();
        }
        None
    };
    let w = length(a, width);
    let h = length(b, height);
    match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w),
        (None, Some(h)) => (h, h),
        (None, None) => (width, height),
    }
}

/// coverOffset — one background-position component → distance from the
/// panel edge (free = remaining space).
pub fn cover_offset(token: Option<&str>, free: f64) -> f64 {
    let Some(token) = token else { return free / 2.0 };
    if token.is_empty() || token == "center" {
        return free / 2.0;
    }
    if token == "left" || token == "top" {
        return 0.0;
    }
    if token == "right" || token == "bottom" {
        return free;
    }
    if let Some(pct) = token.strip_suffix('%') {
        if let Ok(p) = pct.parse::<f64>() {
            return free * p / 100.0;
        }
    }
    token.parse::<f64>().unwrap_or(0.0)
}

/// tileCoverQuad — the pure part: given the tile quad (measured), the face
/// layout rect within the tile (pre-transform), the cover draw size, the
/// position offsets and the focus-pop factors, where the cover actually
/// draws on screen.
pub fn tile_cover_quad_math(
    quad: &Quad,
    tile_w: f64,
    tile_h: f64,
    face_x: f64,
    face_y: f64,
    face_w: f64,
    face_h: f64,
    cover_w: f64,
    cover_h: f64,
    offset_x: f64,
    offset_y: f64,
    pop_x: f64,
    pop_y: f64,
) -> Quad {
    // The face scales about its own centre: the cover centre's distance
    // from the face centre scales along.
    let face_cx = face_x + face_w / 2.0;
    let face_cy = face_y + face_h / 2.0;
    let cx = face_cx + (offset_x + cover_w / 2.0 - face_w / 2.0) * pop_x;
    let cy = face_cy + (offset_y + cover_h / 2.0 - face_h / 2.0) * pop_y;
    let scale = if tile_w != 0.0 { quad.width / tile_w } else { 1.0 };
    let dx = (cx - tile_w / 2.0) * scale;
    let dy = (cy - tile_h / 2.0) * scale;
    let cos = quad.angle.cos();
    let sin = quad.angle.sin();
    Quad {
        cx: quad.cx + dx * cos - dy * sin,
        cy: quad.cy + dx * sin + dy * cos,
        width: cover_w * pop_x * scale,
        height: cover_h * pop_y * scale,
        angle: quad.angle,
    }
}

/// The outbound source note: TTL + cover identity matching of
/// takeCoverFlightSource. Returns whether a noted source may be taken.
pub fn cover_source_takable(noted_at_ms: f64, now_ms: f64, noted_identity: &str, target_identity: &str, reduced_motion: bool) -> bool {
    if reduced_motion {
        return false;
    }
    if now_ms - noted_at_ms > COVER_SOURCE_TTL_MS {
        return false;
    }
    noted_identity == target_identity
}

// ---- bravaisWallShape.ts (blocks shape only) ----
// Wall shapes: how the block field cuts into slots. The explore shape
// (lattice exploreLayout lots) serves the online explore tab — OUT OF
// SCOPE for the port (online explore surface is excluded); the blocks
// shape covers collections, artist pages and the home card tabs, which is
// the port's whole bravais scope.

/// BRAVAIS_BLOCK_SHAPE semantics: block size, slot lookup, focused-block
/// growth, start-key resolution. Functions rather than a vtable struct —
/// the port has exactly one shape.
pub fn blocks_shape_block_size() -> (f64, f64) {
    crate::wall_fixed::get_block_size(bravais_metrics())
}

pub fn blocks_shape_slots(column: i32, row: i32) -> Vec<crate::wall_fixed::WallSlot> {
    crate::wall_fixed::get_block_slots(column, row, bravais_metrics())
}

pub fn blocks_shape_slot_at(column: i32, row: i32, slot_index: usize) -> Option<crate::wall_fixed::WallSlot> {
    crate::wall_fixed::get_wall_slot(column, row, slot_index, bravais_metrics())
}

/// grownBlock — the focused-block reflow (slot indices unchanged).
pub fn blocks_shape_grown_block(column: i32, row: i32, slot_index: usize) -> Option<Vec<crate::wall_fixed::WallSlot>> {
    crate::wall_fixed::layout_focused_block(column, row, slot_index, bravais_metrics())
}

/// startKeyAt — the nearest slot in the block containing the point;
/// falls back to slot 0 of that block.
pub fn blocks_shape_start_key_at(point: (f64, f64)) -> String {
    let size = blocks_shape_block_size();
    let column = (point.0 / size.0).floor() as i32;
    let row = (point.1 / size.1).floor() as i32;
    let slots = blocks_shape_slots(column, row);
    let mut best: Option<&crate::wall_fixed::WallSlot> = None;
    let mut best_distance = f64::INFINITY;
    for slot in &slots {
        let distance = (slot.center_x - point.0).powi(2) + (slot.center_y - point.1).powi(2);
        if distance < best_distance {
            best_distance = distance;
            best = Some(slot);
        }
    }
    best.map(|slot| slot.key.clone())
        .unwrap_or_else(|| crate::wall_fixed::wall_slot_key(column, row, 0))
}

// ---- bravaisItemSlots.ts ----
// Reverse lookup: which wall slot an item shows at, in constant time
// (no culling-range scan) — infinite walls use the period rules of
// wall/startTile in reverse.

fn mod_positive(value: i64, size: i64) -> i64 {
    ((value % size) + size) % size
}

/// nthContentSlot — the slot index of the within-th non-reserved slot.
fn nth_content_slot(column: i32, row: i32, within: usize, reserved_per_block: i32) -> Option<usize> {
    if reserved_per_block <= 0 {
        return Some(within);
    }
    let mask = crate::wall_fixed::get_block_reserved_mask(column, row, reserved_per_block);
    let mut seen = 0usize;
    for (index, reserved) in mask.iter().enumerate() {
        if *reserved {
            continue;
        }
        if seen == within {
            return Some(index);
        }
        seen += 1;
    }
    None
}

/// nearestCopy — the slot holding the given period position in the copy
/// nearest to the point.
fn nearest_copy(
    position: usize,
    blocks_per_row: i64,
    block_rows: i64,
    per_block: usize,
    near: (f64, f64),
    reserved_per_block: i32,
) -> Option<crate::wall_fixed::WallSlot> {
    let block = crate::wall_fixed::get_block_size(bravais_metrics());
    let block_index = (position / per_block) as i64;
    let within = position % per_block;
    let base_column = block_index % blocks_per_row;
    let base_row = block_index / blocks_per_row;
    let column_cycle = ((near.0 / block.0 - base_column as f64 - 0.5) / blocks_per_row as f64).round() as i64;
    let row_cycle = ((near.1 / block.1 - base_row as f64 - 0.5) / block_rows as f64).round() as i64;
    let mut best: Option<crate::wall_fixed::WallSlot> = None;
    let mut best_distance = f64::INFINITY;
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let column = (base_column + (column_cycle + dx) * blocks_per_row) as i32;
            let row = (base_row + (row_cycle + dy) * block_rows) as i32;
            let Some(slot_index) = nth_content_slot(column, row, within, reserved_per_block) else { continue };
            let Some(slot) = crate::wall_fixed::get_wall_slot(column, row, slot_index, bravais_metrics()) else { continue };
            let distance = (slot.center_x - near.0).powi(2) + (slot.center_y - near.1).powi(2);
            if distance < best_distance {
                best_distance = distance;
                best = Some(slot);
            }
        }
    }
    best
}

/// findInfiniteItemSlot — the nearest copy of the item index on the infinite
/// wall; an item may appear more than once per period (the period pads to
/// whole blocks), all are candidates.
pub fn find_infinite_item_slot(
    index: usize,
    period_count: usize,
    wrap_offset: i64,
    near: (f64, f64),
    reserved_per_block: i32,
) -> Option<crate::wall_fixed::WallSlot> {
    if period_count == 0 || index >= period_count {
        return None;
    }
    let period = crate::wall_motion::get_wrap_period(period_count, reserved_per_block);
    let total = period.blocks_per_row as usize * period.block_rows as usize * period.per_block;
    let raw = mod_positive(index as i64 - wrap_offset, period_count as i64) as usize;
    let mut best: Option<crate::wall_fixed::WallSlot> = None;
    let mut best_distance = f64::INFINITY;
    let mut position = raw;
    while position < total {
        if let Some(slot) = nearest_copy(position, period.blocks_per_row as i64, period.block_rows as i64, period.per_block, near, reserved_per_block) {
            let distance = (slot.center_x - near.0).powi(2) + (slot.center_y - near.1).powi(2);
            if distance < best_distance {
                best_distance = distance;
                best = Some(slot);
            }
        }
        position += period_count;
    }
    best
}

// ---- bravaisNavigation.ts ----
// Directional movement on the bravais wall: candidates are content slots
// in surrounding blocks, scored by wall/pickAdjacentRect, expanding rings
// up to three out (prototype).

/// findAdjacentSlot — blocks shape only (the port's single shape).
pub fn find_adjacent_slot(
    from: &crate::wall_fixed::WallSlot,
    direction: crate::lattice_wall::Direction,
    drawn: &dyn Fn(&crate::wall_fixed::WallSlot) -> crate::lattice_wall::Rect,
    has_content: &dyn Fn(&crate::wall_fixed::WallSlot) -> bool,
    shape: &crate::bravais_wall_shape::BravaisWallShape,
) -> Option<crate::wall_fixed::WallSlot> {
    let source = drawn(from);
    for radius in 1..=3i32 {
        let mut candidates: Vec<(crate::wall_fixed::WallSlot, crate::lattice_wall::Rect)> = Vec::new();
        for row in (from.row - radius)..=(from.row + radius) {
            for column in (from.column - radius)..=(from.column + radius) {
                for slot in shape.block_slots(column, row) {
                    if slot.key == from.key || !has_content(&slot) {
                        continue;
                    }
                    let rect = drawn(&slot);
                    candidates.push((slot, rect));
                }
            }
        }
        if let Some(next) = crate::lattice_wall::pick_adjacent_rect(source, &candidates, direction, bravais_metrics()) {
            return Some(next);
        }
    }
    None
}

// ---- bravaisPlayingCard.ts ----

pub const BRAVAIS_PLAYING_CARD_STORAGE_KEY: &str = "folia_bravais_playing_card:v1";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlayingCard {
    pub layer_key: String,
    pub entry_key: String,
}

/// parseBravaisPlayingCard — any broken field means no card. Upstream JSON
/// keys are camelCase.
pub fn parse_bravais_playing_card(raw: &str) -> Option<PlayingCard> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let layer_key = value.get("layerKey")?.as_str()?;
    let entry_key = value.get("entryKey")?.as_str()?;
    if layer_key.is_empty() || entry_key.is_empty() {
        return None;
    }
    Some(PlayingCard {
        layer_key: layer_key.to_string(),
        entry_key: entry_key.to_string(),
    })
}

pub fn serialize_bravais_playing_card(card: &PlayingCard) -> String {
    serde_json::json!({ "layerKey": card.layer_key, "entryKey": card.entry_key }).to_string()
}

// ---- bravaisHelp.ts ----
// The help rows are a data table; the probes are verified by the upstream
// unit test against the key rules (already fixture-verified here). Port
// the row identities + key labels.

pub struct HelpRow {
    pub id: &'static str,
    pub label_key: &'static str,
    pub kbd: &'static str,
}

pub const BRAVAIS_HELP_ROWS: &[HelpRow] = &[
    HelpRow { id: "filter", label_key: "libraryBravais.helpFilter", kbd: "A–Z" },
    HelpRow { id: "search", label_key: "libraryBravais.helpSearch", kbd: "/" },
    HelpRow { id: "move", label_key: "libraryBravais.helpMove", kbd: "↑ ↓ ← →" },
    HelpRow { id: "open", label_key: "libraryBravais.helpOpen", kbd: "Enter" },
    HelpRow { id: "play", label_key: "libraryBravais.helpPlay", kbd: "Enter" },
    HelpRow { id: "enqueue", label_key: "libraryBravais.helpEnqueue", kbd: "Shift + Enter" },
    HelpRow { id: "back", label_key: "libraryBravais.helpBack", kbd: "ESC" },
    HelpRow { id: "seam", label_key: "libraryBravais.helpSeam", kbd: "Tab" },
    HelpRow { id: "tabs", label_key: "libraryBravais.helpTabs", kbd: "F6" },
    HelpRow { id: "locate", label_key: "libraryBravais.helpLocate", kbd: ": + C" },
    HelpRow { id: "shuffle", label_key: "libraryBravais.helpShuffle", kbd: ": + R" },
    // lattice / commands use the platform primary modifier at render time.
    HelpRow { id: "lattice", label_key: "libraryBravais.helpLattice", kbd: "mod + B" },
    HelpRow { id: "commands", label_key: "libraryBravais.helpCommands", kbd: "mod + K" },
];

// ---- bravaisWallWave.ts ----
// The whole-wall wave: exit by reverse-diagonal (further from the
// viewport corner leaves first), then entrance by diagonal. Pure plan.

pub const WALL_WAVE_LIFT: f64 = 90.0;
pub const WALL_WAVE_STAGGER_MS_PER_CELL: f64 = 30.0;
pub const WALL_WAVE_MAX_DELAY_MS: f64 = 340.0;
pub const WALL_WAVE_OUT_MS: f64 = 280.0;
pub const WALL_WAVE_IN_MS: f64 = 420.0;
pub const WALL_WAVE_EXIT_TOTAL_MS: f64 = WALL_WAVE_MAX_DELAY_MS + WALL_WAVE_OUT_MS;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaveStep {
    pub key: String,
    pub to: Option<String>,
    pub out_delay: i64,
    pub in_delay: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WallWavePlan {
    pub steps: Vec<WaveStep>,
    pub swaps: Vec<(String, Option<String>)>,
    pub duration_ms: i64,
}

/// getWaveStagger — diagonal distance from the viewport corner, in cells.
pub fn get_wave_stagger(rect_x: f64, rect_y: f64, corner_left: f64, corner_top: f64) -> f64 {
    let steps = (rect_x - corner_left).max(0.0) + (rect_y - corner_top).max(0.0);
    WALL_WAVE_MAX_DELAY_MS.min((steps / crate::lattice_wall::get_pitch(bravais_metrics())) * WALL_WAVE_STAGGER_MS_PER_CELL)
}

/// One flip change input (the port's structural copy of FlipSlotChange).
#[derive(Clone)]
pub struct WaveChange {
    pub key: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// planWallWave — only slots whose content changed participate; out of the
/// visible range or beyond the cap swap immediately.
pub fn plan_wall_wave(
    changes: &[WaveChange],
    viewport: crate::lattice_wall::Bounds,
    visible: crate::lattice_wall::Bounds,
    max_tiles: usize,
) -> WallWavePlan {
    let mut candidates: Vec<(&WaveChange, f64)> = Vec::new();
    let mut swaps: Vec<(String, Option<String>)> = Vec::new();
    for change in changes {
        if change.from == change.to {
            continue;
        }
        let rect = crate::lattice_wall::Bounds {
            left: change.x,
            right: change.x + change.width,
            top: change.y,
            bottom: change.y + change.height,
        };
        if !crate::lattice_wall::overlaps(rect, visible) {
            swaps.push((change.key.clone(), change.to.clone()));
            continue;
        }
        candidates.push((change, get_wave_stagger(change.x, change.y, viewport.left, viewport.top)));
    }
    candidates.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut steps: Vec<WaveStep> = Vec::new();
    for (index, (change, stagger)) in candidates.iter().enumerate() {
        if index >= max_tiles {
            swaps.push((change.key.clone(), change.to.clone()));
            continue;
        }
        steps.push(WaveStep {
            key: change.key.clone(),
            to: change.to.clone(),
            out_delay: (WALL_WAVE_MAX_DELAY_MS - stagger).round() as i64,
            in_delay: (WALL_WAVE_EXIT_TOTAL_MS + stagger).round() as i64,
        });
    }
    let duration_ms = steps.iter().map(|step| step.in_delay + WALL_WAVE_IN_MS as i64).max().unwrap_or(0);
    WallWavePlan { steps, swaps, duration_ms }
}

// ---- bravaisLayoutMemory.ts ----

pub const BRAVAIS_LAYOUT_STORAGE_PREFIX: &str = "folia_bravais_layout:v1:";

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayoutRecord {
    pub center: Option<(f64, f64)>,
    pub anchor_x: Option<f64>,
    pub anchor_y: Option<f64>,
    pub start_slot_key: Option<String>,
    pub focus_slot_key: Option<String>,
    /// blocks/explore at write time; the port only has blocks.
    pub shape_kind: Option<String>,
}

/// parseBravaisLayoutRecord — any broken field means absent (a dirty record
/// must not throw the camera to infinity). Upstream JSON is camelCase with
/// anchorY optional.
pub fn parse_bravais_layout_record(raw: &str) -> Option<LayoutRecord> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    if !value.is_object() {
        return None;
    }
    // upstream: a broken center is treated as absent, NOT as a broken
    // record — only invalid JSON / a non-object rejects the whole record.
    let center = match value.get("center") {
        Some(serde_json::Value::Object(center)) => {
            match (center.get("x").and_then(|v| v.as_f64()), center.get("y").and_then(|v| v.as_f64())) {
                (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some((x, y)),
                _ => None,
            }
        }
        _ => None,
    };
    let finite = |v: Option<&serde_json::Value>| -> Option<f64> {
        v.and_then(|v| v.as_f64()).filter(|n| n.is_finite())
    };
    let string_or = |v: Option<&serde_json::Value>| -> Option<String> {
        v.and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string())
    };
    Some(LayoutRecord {
        center,
        anchor_x: finite(value.get("anchorX")),
        anchor_y: finite(value.get("anchorY")),
        start_slot_key: string_or(value.get("startSlotKey")),
        focus_slot_key: string_or(value.get("focusSlotKey")),
        shape_kind: if value.get("shapeKind").and_then(|v| v.as_str()) == Some("explore") {
            Some("explore".to_string())
        } else {
            None
        },
    })
}

/// fitBravaisLayoutToShape — simplified: the port has only the blocks
/// shape, so the anchor snaps to the nearest block boundary and a
/// matching kind keeps everything; a foreign (explore) record loses the
/// focus key and reseats the start by block centre, same rule.
pub fn fit_bravais_layout_to_shape(record: &LayoutRecord) -> LayoutRecord {
    let anchor_x = record.anchor_x.map(|x| crate::wall_fixed::nearest_seam_boundary_x(x, bravais_metrics(), None));
    let anchor_y = record.anchor_y.map(|y| crate::wall_fixed::nearest_seam_boundary_y(y, bravais_metrics(), None));
    let kind = record.shape_kind.as_deref().unwrap_or("blocks");
    if kind == "blocks" {
        return LayoutRecord { shape_kind: Some(kind.to_string()), anchor_x, anchor_y, ..record.clone() };
    }
    // explore record onto blocks: the start moves to the block centre's
    // start key, the focus key is dropped.
    let start_slot_key = record.start_slot_key.as_ref().and_then(|key| {
        crate::wall_fixed::parse_wall_slot_key(key).map(|(column, row, _)| {
            // upstream EXPLORE_BLOCK_SIZE: LOT_COLS/ROWS x pitch + cell/2.
            let pitch = crate::lattice_wall::get_pitch(bravais_metrics());
            let explore_w = EXPLORE_LOT_COLS as f64 * pitch + BRAVAIS_CELL_SIZE as f64 / 2.0;
            let explore_h = EXPLORE_LOT_ROWS as f64 * pitch + BRAVAIS_CELL_SIZE as f64 / 2.0;
            blocks_shape_start_key_at(((column as f64 + 0.5) * explore_w, (row as f64 + 0.5) * explore_h))
        })
    });
    LayoutRecord {
        shape_kind: Some("blocks".to_string()),
        anchor_x,
        anchor_y,
        start_slot_key,
        focus_slot_key: None,
        center: record.center,
    }
}

// ---- bravaisTiltReveal.ts ----
// Camera reveal while the layer is tilted: measure the tile's screen
// bounding box as actually drawn (frame offsets + rotation) and solve the
// minimal camera move that makes it fully visible — preferring the range
// where the seam stays fully open.

pub struct TiltedRevealInput {
    pub rect: (f64, f64, f64, f64),
    pub frame: BravaisFrameInput,
    pub seam_width: f64,
    pub pad: f64,
    pub bottom_inset: f64,
}

const REVEAL_ITERATIONS: usize = 8;
const REVEAL_TOLERANCE_PX: f64 = 0.5;

/// tiltedScreenBox — the world rect's screen bounding box as drawn.
pub fn tilted_screen_box(rect: (f64, f64, f64, f64), frame: &BravaisFrameInput) -> (f64, f64, f64, f64) {
    let drawn = compute_bravais_frame(frame);
    let half = if frame.anchor_x.is_some() && rect.0 + rect.2 / 2.0 < frame.anchor_x.unwrap() {
        drawn.left
    } else {
        drawn.right
    };
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in [
        (rect.0, rect.1),
        (rect.0 + rect.2, rect.1),
        (rect.0, rect.1 + rect.3),
        (rect.0 + rect.2, rect.1 + rect.3),
    ] {
        let corner = rotate_around(x * drawn.scale + half.0, y * drawn.scale + half.1, drawn.tilt_pivot_x, drawn.tilt_pivot_y, drawn.tilt_deg);
        min_x = min_x.min(corner.0);
        max_x = max_x.max(corner.0);
        min_y = min_y.min(corner.1);
        max_y = max_y.max(corner.1);
    }
    (min_x, max_x, min_y, max_y)
}

/// shiftInto — how much to move [start,end] to land in [low,high];
/// centred when larger than the interval.
fn shift_into(start: f64, end: f64, low: f64, high: f64) -> f64 {
    if end - start > high - low {
        return (low + high) / 2.0 - (start + end) / 2.0;
    }
    if start < low {
        return low - start;
    }
    if end > high {
        return high - end;
    }
    0.0
}

fn solve_tilted(input: &TiltedRevealInput, center: (f64, f64), lock_x: bool) -> ((f64, f64), bool) {
    let view = &input.frame.view;
    let cos = ((input.frame.tilt_deg) * std::f64::consts::PI / 180.0).cos();
    let mut current = center;
    let mut fits = false;
    for _ in 0..REVEAL_ITERATIONS {
        let frame_at = BravaisFrameInput { center: current, ..copy_frame_input(&input.frame) };
        let (left, right, top, bottom) = tilted_screen_box(input.rect, &frame_at);
        let needed_x = shift_into(left, right, input.pad, view.width - input.pad);
        let shift_x = if lock_x { 0.0 } else { needed_x };
        let shift_y = shift_into(top, bottom, input.pad, view.height - input.bottom_inset);
        fits = needed_x.abs() < REVEAL_TOLERANCE_PX && shift_y.abs() < REVEAL_TOLERANCE_PX;
        if shift_x.abs() < REVEAL_TOLERANCE_PX && shift_y.abs() < REVEAL_TOLERANCE_PX {
            break;
        }
        current = (
            current.0 - shift_x / view.scale,
            current.1 - shift_y / (view.scale * cos.max(0.1)),
        );
    }
    (current, fits)
}

fn copy_frame_input(input: &BravaisFrameInput) -> BravaisFrameInput {
    BravaisFrameInput {
        center: input.center,
        view: input.view,
        anchor_x: input.anchor_x,
        anchor_y: input.anchor_y,
        open_width: input.open_width,
        content_width: input.content_width,
        hidden: input.hidden,
        poster: input.poster,
        tilt_deg: input.tilt_deg,
        lift_y: input.lift_y,
    }
}

/// resolveTiltedRevealCenter — minimal move from frame.center; already
/// visible returns unchanged.
pub fn resolve_tilted_reveal_center(input: &TiltedRevealInput) -> (f64, f64) {
    let (free, _) = solve_tilted(input, input.frame.center, false);
    let Some(anchor_x) = input.frame.anchor_x else { return free };
    // The camera range where the seam stays fully open.
    let view = &input.frame.view;
    let line_x = wall_fixed::get_view_line_x(view);
    let need = input.seam_width / 2.0
        + seam_plan_edge(
            view.width,
            view.height,
            input.seam_width,
            if input.frame.poster { 0.0 } else { input.frame.tilt_deg },
            seam_edge_for(input.frame.poster),
        );
    let open_low = anchor_x - (view.width - need - line_x) / view.scale;
    let open_high = anchor_x + (line_x - need) / view.scale;
    let open_x = open_high.min(open_low.max(free.0));
    if (open_x - free.0).abs() < REVEAL_TOLERANCE_PX / view.scale {
        return free;
    }
    let (open_center, fits) = solve_tilted(input, (open_x, free.1), true);
    if fits {
        open_center
    } else {
        free
    }
}

// ---- bravaisCollectionStatus.ts ----

/// resolveWallPeriodCount — during background paging the infinite wall's
/// period counts the upstream total: loaded items keep their positions,
/// missing ones are wallpaper; after syncing ends it falls back to the
/// item count and the wall aligns once.
pub fn resolve_wall_period_count(item_count: usize, total_count: Option<f64>, sync_active: bool) -> usize {
    if !sync_active {
        return item_count;
    }
    match total_count {
        Some(total) if total.is_finite() => item_count.max(total.floor() as usize),
        _ => item_count,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusTone {
    Error,
    Loading,
    NoMatch,
    Empty,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StatusProjection {
    pub tone: Option<StatusTone>,
    /// retry / clear-filter / none.
    pub action: Option<String>,
    pub sync_state: Option<String>,
    pub loading: bool,
}

/// projectCollectionStatus — which kind of status, structurally (labels
/// are injected at the surface).
pub fn project_collection_status_kind(
    status_loading: bool,
    has_error: bool,
    error_not_public: bool,
    item_count: usize,
    match_count: usize,
    is_filter_active: bool,
    sync_status: &str,
) -> StatusProjection {
    let loading = status_loading && item_count == 0 && !has_error;
    let (tone, action) = if has_error && !is_filter_active {
        (
            Some(StatusTone::Error),
            Some("retry".to_string()),
        )
    } else if loading {
        (Some(StatusTone::Loading), None)
    } else if is_filter_active && match_count == 0 {
        (Some(StatusTone::NoMatch), Some("clear-filter".to_string()))
    } else if item_count == 0 && !status_loading {
        (Some(StatusTone::Empty), None)
    } else {
        (None, None)
    };
    let sync_state = match sync_status {
        "syncing" => Some("syncing".to_string()),
        "interrupted" => Some("interrupted".to_string()),
        _ => None,
    };
    StatusProjection { tone, action, sync_state, loading }
}

/// describeMutationResult — mutation outcome to the seam's bottom hint;
/// ok and busy say nothing.
pub fn describe_mutation_result_kind(
    ok: bool,
    reason: Option<&str>,
    has_message: bool,
    is_daily_removal: bool,
) -> Option<(&'static str, &'static str)> {
    if ok || reason == Some("busy") {
        return None;
    }
    match reason {
        Some("limit-reached") => Some(("limit-reached", "info")),
        Some("stale") => Some(("stale", "info")),
        Some("unsupported") => Some(("unsupported", "info")),
        _ => {
            if is_daily_removal {
                Some(("dislike-failed", "error"))
            } else if has_message {
                Some(("failed-with-message", "error"))
            } else {
                Some(("failed", "error"))
            }
        }
    }
}

// ---- bravaisDisplay.ts ----
// The display model: which layer is on the wall and which item each slot
// shows. Items are carried by key (the surface resolves payloads by index);
// explore shapes are out of scope — the blocks shape covers the port's
// library.

/// One flip step on a single tile: swap to `to` at 90 degrees (null = bare
/// wall); `wave` marks the whole-wall out/in pass.
#[derive(Debug, Clone)]
pub struct BravaisFlipStep {
    pub token: u32,
    pub to: Option<String>,
    pub delay: f64,
    pub direction: i32,
    pub wave_in_delay: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShiftKindTag {
    Push,
    Back,
    Replace,
    First,
}

#[derive(Debug, Clone)]
pub struct BravaisShift {
    pub kind: ShiftKindTag,
    pub seq: u32,
}

/// B11 whole-wall entrance: tiles land staggered by diagonal distance from
/// the viewport corner; `until` is a performance.now timestamp.
#[derive(Debug, Clone)]
pub struct BravaisEntrance {
    pub token: u32,
    pub corner: (f64, f64),
    pub started_at: f64,
    pub until: f64,
    pub reduced: bool,
    pub mounts_only: bool,
}

#[derive(Debug, Clone)]
pub struct BravaisDisplay {
    /// Item keys in layer order; payload resolution is the surface's.
    pub item_keys: Vec<String>,
    pub layer_mode_finite: bool,
    /// The upstream total while paging, so the wall period covers positions
    /// not yet loaded (wallpaper).
    pub period_count: usize,
    pub start_slot_key: Option<String>,
    pub wrap_offset: usize,
    pub flips: Vec<(String, BravaisFlipStep)>,
    pub flip_token: u32,
    pub finite: Option<BravaisFiniteState>,
    pub hidden_keys: Vec<String>,
    pub look: WallLook,
    pub reserved_per_block: usize,
    pub entrance: Option<BravaisEntrance>,
    pub shift: Option<BravaisShift>,
}

/// layerPeriodCount — the wall period counts the upstream total while
/// paging.
pub fn layer_period_count(item_count: usize, period_count: usize) -> usize {
    item_count.max(period_count)
}

/// resolveWrapOffset — the start slot's wrap offset; recomputed when the
/// item count changes.
pub fn resolve_wrap_offset(start_slot_key: Option<&str>, item_count: usize, reserved_per_block: usize) -> usize {
    let address = start_slot_key.and_then(crate::wall_fixed::parse_wall_slot_key);
    crate::wall_motion::get_start_wrap_offset(
        address.map(|(column, row, slot_index)| crate::wall_motion::SlotAddress { column, row, slot_index: slot_index as usize }),
        item_count,
        reserved_per_block as i32,
    )
}

/// createBravaisDisplay — blocks shape only; structural windows only open
/// on blocks.
pub fn create_bravais_display(
    item_keys: Vec<String>,
    layer_mode_finite: bool,
    period_count: usize,
    start_slot_key: Option<String>,
    wall_look: BravaisWallLook,
) -> BravaisDisplay {
    let reserved_per_block = resolve_reserved_per_block(wall_look) as usize;
    let start = resolve_start_slot_key(start_slot_key.as_deref(), reserved_per_block as i32);
    let total = layer_period_count(item_keys.len(), period_count);
    BravaisDisplay {
        item_keys,
        layer_mode_finite,
        period_count,
        start_slot_key: start.clone(),
        wrap_offset: resolve_wrap_offset(start.as_deref(), total, reserved_per_block),
        flips: Vec::new(),
        flip_token: 0,
        finite: None,
        hidden_keys: Vec::new(),
        look: wall_look.look,
        reserved_per_block,
        entrance: None,
        shift: None,
    }
}

/// isDisplayedWallLook — is this look already the displayed one.
pub fn is_displayed_wall_look(display: &BravaisDisplay, wall_look: BravaisWallLook) -> bool {
    display.look == wall_look.look && display.reserved_per_block == resolve_reserved_per_block(wall_look) as usize
}

/// resolveSlotItem index — the item index a slot shows, or None for wall.
/// Finite tiling resolves by rank; infinite by the wrap sequence. Hidden
/// keys (remove-entry first pass) read as wall.
pub fn resolve_slot_item_index(display: &BravaisDisplay, column: i32, row: i32, slot_index: usize) -> Option<usize> {
    if display.item_keys.is_empty() {
        return None;
    }
    let index = if let Some(finite) = &display.finite {
        resolve_finite_rank(finite, &wall_fixed::wall_slot_key(column, row, slot_index))?
    } else {
        crate::wall_motion::get_infinite_slot_item(
            crate::wall_motion::SlotAddress { column, row, slot_index },
            layer_period_count(display.item_keys.len(), display.period_count),
            display.wrap_offset,
            display.reserved_per_block as i32,
        )?
    };
    let key = display.item_keys.get(index)?;
    if display.hidden_keys.iter().any(|hidden| hidden == key) {
        return None;
    }
    Some(index)
}

/// resolveSlotFace — a slot's content index and tile kind (see-through
/// look decides window vs bare frame for empty slots).
pub fn resolve_slot_face(display: &BravaisDisplay, column: i32, row: i32, slot_index: usize) -> (Option<usize>, TileKind) {
    if let Some(index) = resolve_slot_item_index(display, column, row, slot_index) {
        return (Some(index), TileKind::Content);
    }
    let reserved = display.reserved_per_block > 0
        && crate::wall_fixed::get_block_reserved_mask(column, row, display.reserved_per_block as i32).get(slot_index).copied().unwrap_or(false);
    (None, resolve_empty_slot_kind(display.look, reserved, display.layer_mode_finite))
}

/// resolveSlotFaceKey — the face identity for flip comparison (the
/// focused card is collapsed first, so it is not part of the face).
pub fn resolve_slot_face_key(display: &BravaisDisplay, column: i32, row: i32, slot_index: usize) -> Option<String> {
    let (item, kind) = resolve_slot_face(display, column, row, slot_index);
    let item_key = item.map(|index| display.item_keys.get(index).cloned()).flatten();
    let see_through = is_see_through_face(display.look, kind, false);
    bravais_face_key(item_key.as_deref(), kind, see_through)
}

/// toFlipSteps — a flip plan to per-tile steps.
pub fn to_flip_steps(token: u32, plan: &crate::wall_motion::FlipPlan) -> Vec<(String, BravaisFlipStep)> {
    plan.flips
        .iter()
        .map(|step| {
            (
                step.key.clone(),
                BravaisFlipStep {
                    token,
                    to: step.to.clone(),
                    delay: step.delay,
                    direction: step.direction,
                    wave_in_delay: None,
                },
            )
        })
        .collect()
}

/// toWaveSteps — a whole-wall wave plan to per-tile steps (out at delay,
/// back at inDelay).
pub fn to_wave_steps(token: u32, plan: &WallWavePlan) -> Vec<(String, BravaisFlipStep)> {
    plan.steps
        .iter()
        .map(|step| {
            (
                step.key.clone(),
                BravaisFlipStep {
                    token,
                    to: step.to.clone(),
                    delay: step.out_delay as f64,
                    direction: 1,
                    wave_in_delay: Some(step.in_delay as f64),
                },
            )
        })
        .collect()
}

/// findNearestSlot — closest slot to a world point, among accepted ones.
pub fn find_nearest_slot(slots: &[crate::wall_fixed::WallSlot], point: (f64, f64)) -> Option<crate::wall_fixed::WallSlot> {
    let mut best: Option<crate::wall_fixed::WallSlot> = None;
    let mut best_distance = f64::INFINITY;
    for slot in slots {
        let distance = (slot.center_x - point.0).powi(2) + (slot.center_y - point.1).powi(2);
        if distance < best_distance {
            best_distance = distance;
            best = Some(slot.clone());
        }
    }
    best
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileTransition {
    None,
    Flip,
    Fade,
    Swap,
}

/// resolveTileTransition — how one tile moves from what it shows to what
/// it should show.
pub fn resolve_tile_transition(
    shown_key: Option<&str>,
    target_key: Option<&str>,
    step: Option<&BravaisFlipStep>,
    reduced_motion: bool,
) -> TileTransition {
    if shown_key == target_key {
        return TileTransition::None;
    }
    if let Some(step) = step {
        if step.to.as_deref() == target_key {
            return if reduced_motion { TileTransition::Fade } else { TileTransition::Flip };
        }
    }
    TileTransition::Swap
}

/// findItemSlotNear — the closest slot showing an item, searched within
/// `radius` blocks of a world point (the prototype's locateNowPlaying);
/// None when the item is not on the layer or too far.
pub fn find_item_slot_near(
    display: &BravaisDisplay,
    item_key: &str,
    point: (f64, f64),
    radius: i32,
) -> Option<crate::wall_fixed::WallSlot> {
    let size = blocks_shape_block_size();
    let column = (point.0 / size.0).floor() as i32;
    let row = (point.1 / size.1).floor() as i32;
    let mut candidates = Vec::new();
    for y in (row - radius)..=(row + radius) {
        for x in (column - radius)..=(column + radius) {
            for slot in blocks_shape_slots(x, y) {
                if resolve_slot_item_index(display, slot.column, slot.row, slot.slot_index as usize)
                    .and_then(|index| display.item_keys.get(index))
                    .is_some_and(|key| key == item_key)
                {
                    candidates.push(slot);
                }
            }
        }
    }
    find_nearest_slot(&candidates, point)
}

/// resolveFocusReflow — the grown block's slots when a card expands
/// (blocks shape only — explore lots are out of scope).
pub fn resolve_focus_reflow(expanded_slot_key: Option<&str>) -> Vec<(String, crate::wall_fixed::WallSlot)> {
    let Some((column, row, slot_index)) = expanded_slot_key.and_then(crate::wall_fixed::parse_wall_slot_key) else {
        return Vec::new();
    };
    match blocks_shape_grown_block(column, row, slot_index) {
        Some(slots) => slots.into_iter().map(|slot| (slot.key.clone(), slot)).collect(),
        None => Vec::new(),
    }
}

// ---- bravaisPosterComposition.ts ----
// Seeded poster compositions — same artist/album draws the same poster
// every time; the renderer holds zero randomness. Coordinates are
// percentages of poster width/height.

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PosterShape {
    Polygon { points: Vec<(f64, f64)> },
    Circle { cx: f64, cy: f64 },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PosterScrap {
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub deg: f64,
    pub opacity: f64,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PosterComposition {
    pub shape: PosterShape,
    pub ghost: (f64, f64),
    pub through: Vec<(f64, f64)>,
    pub scraps: Vec<PosterScrap>,
    pub hatch_side: String,
    pub hatch_y: f64,
    pub dots: (f64, f64),
}

/// hashPosterSeed — FNV-1a.
pub fn hash_poster_seed(seed: &str) -> u32 {
    // upstream iterates UTF-16 code units (charCodeAt).
    let mut hash: u32 = 2166136261;
    for unit in seed.encode_utf16() {
        hash = (hash ^ (unit as u32)).wrapping_mul(16777619);
    }
    hash
}

/// mulberry32 — the same stream wall/blockReservedSlots uses.
pub fn create_poster_random(seed: u32) -> impl FnMut() -> f64 {
    let mut state = seed as i32;
    move || {
        state = state.wrapping_add(0x6d2b79f5);
        let mut value = state;
        value = ((value ^ ((value as u32 >> 15) as i32)).wrapping_mul(value | 1)) as i32;
        value ^= value.wrapping_add((value ^ ((value as u32 >> 7) as i32)).wrapping_mul(value | 61));
        ((value ^ ((value as u32 >> 14) as i32)) as u32) as f64 / 4294967296.0
    }
}

fn poster_shapes() -> [PosterShape; 4] {
    [
        PosterShape::Polygon { points: vec![(18.0, 0.0), (100.0, 0.0), (100.0, 58.0), (46.0, 74.0)] },
        // upstream: the tall downward triangle looked too much like a meme
        // template; replaced with a full-width slab with a slanted bottom.
        PosterShape::Polygon { points: vec![(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 66.0)] },
        PosterShape::Polygon { points: vec![(44.0, 0.0), (100.0, 0.0), (100.0, 66.0), (58.0, 76.0)] },
        PosterShape::Circle { cx: 64.0, cy: 30.0 },
    ]
}

const SCRAP_SPOTS: [(f64, f64); 4] = [(-2.0, 30.0), (4.0, 20.0), (30.0, 24.0), (16.0, 40.0)];
const SCRAP_MIN_GAP: f64 = 10.0;
pub const BRAVAIS_POSTER_SCRAP_COUNT: usize = 2;

pub fn resolve_poster_composition(seed: &str) -> PosterComposition {
    let mut random = create_poster_random(hash_poster_seed(seed));
    macro_rules! between {
        ($min:expr, $max:expr) => {
            $min + ($max - $min) * random()
        };
    }
    let shapes = poster_shapes();
    let base = shapes[(random() * shapes.len() as f64).floor() as usize].clone();
    let mirror = random() < 0.4;
    let flip = |x: f64| if mirror { 100.0 - x } else { x };
    let shape = match base {
        PosterShape::Polygon { points } => PosterShape::Polygon { points: points.into_iter().map(|(x, y)| (flip(x), y)).collect() },
        PosterShape::Circle { cx, cy } => PosterShape::Circle { cx: flip(cx), cy },
    };
    let ghost_sign = if random() < 0.5 { -1.0 } else { 1.0 };
    let mut spots: Vec<(f64, f64)> = SCRAP_SPOTS.to_vec();
    let mut scraps: Vec<PosterScrap> = Vec::new();
    for rank in 0..BRAVAIS_POSTER_SCRAP_COUNT {
        let candidates: Vec<(f64, f64)> = spots
            .iter()
            .copied()
            .filter(|spot| scraps.iter().all(|other: &PosterScrap| (other.y - spot.1).abs() >= SCRAP_MIN_GAP))
            .collect();
        let spot = candidates[(random() * candidates.len() as f64).floor() as usize];
        spots.retain(|s| *s != spot);
        scraps.push(PosterScrap {
            x: spot.0,
            y: spot.1,
            size: [8.0, 5.0][rank] * between!(0.85, 1.15),
            deg: between!(-9.0, 9.0),
            opacity: [0.8, 0.55][rank],
        });
    }
    // upstream object-literal evaluation order: y, then the deg range,
    // then the sign random — per through line.
    let y1 = between!(8.0, 18.0);
    let deg1_scale = between!(2.0, 7.0);
    let deg1 = deg1_scale * if random() < 0.5 { -1.0 } else { 1.0 };
    let y2 = between!(78.0, 88.0);
    let deg2_scale = between!(3.0, 8.0);
    let deg2 = deg2_scale * if random() < 0.5 { -1.0 } else { 1.0 };
    PosterComposition {
        shape,
        ghost: (16.0 * ghost_sign * if mirror { -1.0 } else { 1.0 }, 16.0),
        through: vec![(y1, deg1), (y2, deg2)],
        scraps,
        hatch_side: if mirror { "right".to_string() } else { "left".to_string() },
        hatch_y: between!(11.0, 16.0),
        dots: (between!(30.0, 56.0), between!(7.0, 11.0)),
    }
}

pub const BRAVAIS_POSTER_SHAPE_RISE: f64 = 100.0;

/// risePosterPoints — polygon vertices on the top edge extend along their
/// side edges to y = -rise, so the bleeding strip shows the same shape.
pub fn rise_poster_points(points: &[(f64, f64)], rise: f64) -> Vec<(f64, f64)> {
    points
        .iter()
        .enumerate()
        .map(|(index, &(x, y))| {
            if y != 0.0 {
                return (x, y);
            }
            let previous = points[(index + points.len() - 1) % points.len()];
            let next = points[(index + 1) % points.len()];
            let side = if previous.1 != 0.0 {
                Some(previous)
            } else if next.1 != 0.0 {
                Some(next)
            } else {
                None
            };
            match side {
                None => (x, -rise),
                Some(side) => (x + ((x - side.0) / side.1) * rise, -rise),
            }
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AlbumComposition {
    pub cover_deg: f64,
    pub tape: (f64, f64),
    pub divider: (f64, f64),
    pub underline: f64,
    pub hero: (f64, f64, f64),
    pub ghost_side: String,
}

pub fn resolve_album_composition(seed: &str) -> AlbumComposition {
    let mut random = create_poster_random(hash_poster_seed(&format!("album:{seed}")));
    macro_rules! between {
        ($min:expr, $max:expr) => {
            $min + ($max - $min) * random()
        };
    }
    // upstream evaluates high/low/leftHigh BEFORE the returned literal.
    let high = between!(44.0, 50.0);
    let low = between!(56.0, 62.0);
    let left_high = random() < 0.5;
    let cover_deg_base = between!(2.5, 6.0);
    let cover_deg = cover_deg_base * if random() < 0.5 { -1.0 } else { 1.0 };
    let tape = (between!(28.0, 58.0), between!(-5.0, 5.0));
    let divider = if left_high { (high, low) } else { (low, high) };
    let underline = between!(38.0, 62.0);
    let hero = (between!(0.04, 0.12), between!(0.12, 0.22), between!(2.0, 7.0) * if random() < 0.5 { -1.0 } else { 1.0 });
    let ghost_side = if random() < 0.5 { "left" } else { "right" };
    AlbumComposition {
        cover_deg,
        tape,
        divider,
        underline,
        hero,
        ghost_side: ghost_side.to_string(),
    }
}

// ---- bravaisArtistTone.ts ----
// The duotone portrait's light end, sampled from the avatar: the average
// colour, lifted to the same hue at hsl(h 62% 66%). The sampling cache and
// queue are image-loading machinery; the pure tone math is ported here.

pub const ARTIST_TONE_SAMPLE_COVER_PX: u32 = 256;
/// Below this chroma the photo counts as colourless (black-and-white) and
/// the tile falls back to the theme accent.
pub const ARTIST_TONE_MIN_CHROMA: f64 = 0.04;

/// averagePixelColor — skips half-transparent pixels; None when no usable
/// pixels.
pub fn average_pixel_color(pixels: &[u8]) -> Option<(f64, f64, f64)> {
    let mut r = 0.0;
    let mut g = 0.0;
    let mut b = 0.0;
    let mut count = 0.0;
    for chunk in pixels.chunks_exact(4) {
        if chunk[3] < 128 {
            continue;
        }
        r += chunk[0] as f64;
        g += chunk[1] as f64;
        b += chunk[2] as f64;
        count += 1.0;
    }
    if count > 0.0 {
        Some((r / count, g / count, b / count))
    } else {
        None
    }
}

/// resolveArtistToneLight — same hue at 62%/66%, or None when nearly
/// colourless. Returns (hue_degrees, 62.0, 66.0) — the surface formats it.
pub fn resolve_artist_tone_light(average: (f64, f64, f64)) -> Option<(f64, f64, f64)> {
    let chroma = (average.0.max(average.1).max(average.2) - average.0.min(average.1).min(average.2)) / 255.0;
    if !(chroma >= ARTIST_TONE_MIN_CHROMA) {
        return None;
    }
    // thememath Rgb channels are 0-255 f64 (rgbToHsl divides by 255).
    let hsl = crate::thememath::rgb_to_hsl(crate::thememath::Rgb {
        r: average.0,
        g: average.1,
        b: average.2,
    });
    Some((hsl.h.round(), 62.0, 66.0))
}

// ---- bravaisBlockPlate.ts ----
// See-through solid backing plates, one per mounted 12x8 block: a solid
// evenodd path, the outer frame minus the block's window holes.

pub const PLATE_BLEED: f64 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlateRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlateHole {
    pub key: String,
    pub rect: PlateRect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlateBlock {
    pub key: String,
    pub column: i32,
    pub row: i32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub d: String,
    pub holes: Vec<PlateHole>,
}

/// getBlockRect — a block's world rect (width includes its trailing gap).
pub fn get_block_rect(column: i32, row: i32) -> PlateRect {
    let size = blocks_shape_block_size();
    PlateRect {
        x: column as f64 * size.0,
        y: row as f64 * size.1,
        width: size.0,
        height: size.1,
    }
}

/// isLeftOfAnchor — a block is left of the seam anchor (seams open on
/// block boundaries; blocks never straddle the anchor).
pub fn is_left_of_anchor(column: i32, anchor_x: Option<f64>) -> bool {
    anchor_x.is_some() && get_block_rect(column, 0).x < anchor_x.unwrap()
}

/// isAboveAnchor — horizontal-seam counterpart.
pub fn is_above_anchor(row: i32, anchor_y: Option<f64>) -> bool {
    anchor_y.is_some() && get_block_rect(0, row).y < anchor_y.unwrap()
}

/// getPlateFrame — bleeds PLATE_BLEED left/up into the previous block's
/// trailing gap; the first column right of the seam spreads a whole gap
/// to the seam's right edge, the column left of it stops at the seam's
/// left edge.
pub fn get_plate_frame(column: i32, row: i32, anchor_x: Option<f64>, anchor_y: Option<f64>) -> PlateRect {
    let metrics = bravais_metrics();
    let size = blocks_shape_block_size();
    let block = get_block_rect(column, row);
    let is_anchor = |boundary: i32| {
        anchor_x.is_some()
            && (crate::wall_fixed::get_seam_boundary_x(boundary, metrics, Some(size.0)) - anchor_x.unwrap()).abs() < 1e-6
    };
    let is_row_anchor = |boundary: i32| {
        anchor_y.is_some()
            && (crate::wall_fixed::get_seam_boundary_y(boundary, metrics, Some(size.1)) - anchor_y.unwrap()).abs() < 1e-6
    };
    let x = if is_anchor(column) { anchor_x.unwrap() - metrics.gap / 2.0 } else { block.x - PLATE_BLEED };
    let right = if is_anchor(column + 1) { anchor_x.unwrap() + metrics.gap / 2.0 } else { block.x + block.width };
    let y = if is_row_anchor(row) { anchor_y.unwrap() - metrics.gap / 2.0 } else { block.y - PLATE_BLEED };
    let bottom = if is_row_anchor(row + 1) { anchor_y.unwrap() + metrics.gap / 2.0 } else { block.y + block.height };
    PlateRect { x, y, width: right - x, height: bottom - y }
}

/// collectBlockHoles — the slots to cut out (the expanded card draws its
/// cover and does not count as a hole).
pub fn collect_block_holes(
    column: i32,
    row: i32,
    display: &BravaisDisplay,
    expanded_slot_key: Option<&str>,
    reflow: &[(String, PlateRect)],
) -> Vec<PlateHole> {
    let mut holes = Vec::new();
    for slot in blocks_shape_slots(column, row) {
        let (_, kind) = resolve_slot_face(display, slot.column, slot.row, slot.slot_index as usize);
        let see_through = is_see_through_face(display.look, kind, Some(slot.key.as_str()) == expanded_slot_key);
        if !is_plate_hole(kind, see_through) {
            continue;
        }
        let rect = reflow
            .iter()
            .find(|(key, _)| key == &slot.key)
            .map(|(_, rect)| *rect)
            .unwrap_or(PlateRect { x: slot.x, y: slot.y, width: slot.width, height: slot.height });
        holes.push(PlateHole { key: slot.key.clone(), rect });
    }
    holes
}

fn plate_round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn rects_overlap(a: &PlateRect, b: &PlateRect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// disjointRects — overlapping rects into non-overlapping ones covering
/// the same area (coordinate-compressed grid, horizontal bands merged
/// downward). Returns the input unchanged when nothing overlaps.
pub fn disjoint_rects(rects: &[PlateRect]) -> Vec<PlateRect> {
    let any_overlap = rects.iter().enumerate().any(|(index, rect)| {
        rects[index + 1..].iter().any(|other| rects_overlap(rect, other))
    });
    if !any_overlap {
        return rects.to_vec();
    }
    let mut xs: Vec<f64> = rects.iter().flat_map(|r| [r.x, r.x + r.width]).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    xs.dedup();
    let mut ys: Vec<f64> = rects.iter().flat_map(|r| [r.y, r.y + r.height]).collect();
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup();
    let covered = |x0: f64, x1: f64, y0: f64, y1: f64| {
        rects.iter().any(|rect| rect.x <= x0 && rect.x + rect.width >= x1 && rect.y <= y0 && rect.y + rect.height >= y1)
    };
    let mut out: Vec<PlateRect> = Vec::new();
    // the previous band's segments keyed by `left|right`, extended
    // downward when the next band repeats them exactly
    let mut open: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in 0..ys.len().saturating_sub(1) {
        let y0 = ys[row];
        let y1 = ys[row + 1];
        let mut next: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut start: Option<f64> = None;
        for column in 0..xs.len() {
            let inside = column + 1 < xs.len() && covered(xs[column], xs[column + 1], y0, y1);
            if inside && start.is_none() {
                start = Some(xs[column]);
            }
            if !inside && start.is_some() {
                let start_x = start.unwrap();
                let end = xs[column];
                let key = format!("{}|{}", start_x, end);
                let extended = open.get(&key).copied().filter(|&index| {
                    out[index].y + out[index].height == y0
                });
                if let Some(index) = extended {
                    out[index].height = y1 - out[index].y;
                    next.insert(key, index);
                } else {
                    out.push(PlateRect { x: start_x, y: y0, width: end - start_x, height: y1 - y0 });
                    next.insert(key, out.len() - 1);
                }
                start = None;
            }
        }
        open = next;
    }
    out
}

/// buildPlatePath — the frame as one rect plus one per hole, evenodd.
/// Holes are clipped to the frame; overlapping holes are made disjoint
/// first (evenodd would refill the overlap).
pub fn build_plate_path(frame: PlateRect, holes: &[PlateRect]) -> String {
    let mut d = format!(
        "M0 0h{}v{}h{}Z",
        plate_round(frame.width),
        plate_round(frame.height),
        plate_round(-frame.width)
    );
    let right = frame.x + frame.width;
    let bottom = frame.y + frame.height;
    let mut clipped = Vec::new();
    for hole in holes {
        let left = frame.x.max(hole.x);
        let top = frame.y.max(hole.y);
        let width = right.min(hole.x + hole.width) - left;
        let height = bottom.min(hole.y + hole.height) - top;
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        clipped.push(PlateRect { x: left, y: top, width, height });
    }
    for hole in disjoint_rects(&clipped) {
        d += &format!(
            "M{} {}h{}v{}h{}Z",
            plate_round(hole.x - frame.x),
            plate_round(hole.y - frame.y),
            plate_round(hole.width),
            plate_round(hole.height),
            plate_round(-hole.width)
        );
    }
    d
}

/// buildPlateBlock — one block's plate (frame, path, holes).
pub fn build_plate_block(
    column: i32,
    row: i32,
    display: &BravaisDisplay,
    expanded_slot_key: Option<&str>,
    reflow: &[(String, PlateRect)],
    anchor_x: Option<f64>,
    anchor_y: Option<f64>,
) -> PlateBlock {
    let frame = get_plate_frame(column, row, anchor_x, anchor_y);
    let holes = collect_block_holes(column, row, display, expanded_slot_key, reflow);
    let hole_rects: Vec<PlateRect> = holes.iter().map(|h| h.rect).collect();
    let d = build_plate_path(frame, &hole_rects);
    PlateBlock {
        key: format!("{},{}", column, row),
        column,
        row,
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
        d,
        holes,
    }
}

/// isSamePlateBlock — same drawing (path and frame identical).
pub fn is_same_plate_block(a: &PlateBlock, b: &PlateBlock) -> bool {
    a.d == b.d && a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
}

// ---------------------------------------------------------------------------
// colorMix.ts + temperaPalette.ts + bravaisPosterPalette.ts (string-exact port)
// ---------------------------------------------------------------------------

/// RGB channels parsed from `#rgb`, `#rrggbb`, `rgb(...)`, or `rgba(...)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorChannels {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ParsedColor {
    Channels(ColorChannels),
    Fallback,
    Passthrough,
}

const FALLBACK_RGB: ColorChannels = ColorChannels { r: 255.0, g: 255.0, b: 255.0 };

fn js_round(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

fn format_js_alpha(alpha: f64) -> String {
    let clamped = alpha.clamp(0.0, 1.0);
    let clean = if clamped == 0.0 { 0.0 } else { clamped };
    format!("{clean}")
}

fn format_rgba(channels: ColorChannels, alpha: f64) -> String {
    format!(
        "rgba({}, {}, {}, {})",
        js_round(channels.r.clamp(0.0, 255.0)),
        js_round(channels.g.clamp(0.0, 255.0)),
        js_round(channels.b.clamp(0.0, 255.0)),
        format_js_alpha(alpha),
    )
}

fn parse_js_float_prefix(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(v) = s.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    // JS Number.parseFloat parses the longest leading float prefix.
    let bytes = s.as_bytes();
    let mut end = bytes.len();
    while end > 0 {
        if let Ok(v) = s[..end].parse::<f64>() {
            return v.is_finite().then_some(v);
        }
        end -= 1;
    }
    None
}

fn read_color(normalized: &str) -> ParsedColor {
    if normalized.is_empty() {
        return ParsedColor::Fallback;
    }

    if let Some(hex) = normalized.strip_prefix('#') {
        if hex.len() == 3 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let b = hex.as_bytes();
            let dup = |c: u8| -> Option<f64> {
                let s = [c, c];
                let s = std::str::from_utf8(&s).ok()?;
                u8::from_str_radix(s, 16).ok().map(f64::from)
            };
            if let (Some(r), Some(g), Some(b)) = (dup(b[0]), dup(b[1]), dup(b[2])) {
                return ParsedColor::Channels(ColorChannels { r, g, b });
            }
        }
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let pair = |slice: &str| u8::from_str_radix(slice, 16).ok().map(f64::from);
            if let (Some(r), Some(g), Some(b)) = (pair(&hex[0..2]), pair(&hex[2..4]), pair(&hex[4..6])) {
                return ParsedColor::Channels(ColorChannels { r, g, b });
            }
        }
        return ParsedColor::Fallback;
    }

    let inner = normalized
        .strip_prefix("rgba(")
        .or_else(|| normalized.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|inner| !inner.is_empty() && !inner.contains(')'));

    if let Some(inner) = inner {
        let mut parts = inner.split(',');
        let r = parts.next().and_then(parse_js_float_prefix);
        let g = parts.next().and_then(parse_js_float_prefix);
        let b = parts.next().and_then(parse_js_float_prefix);
        if let (Some(r), Some(g), Some(b)) = (r, g, b) {
            return ParsedColor::Channels(ColorChannels { r, g, b });
        }
        return ParsedColor::Fallback;
    }

    ParsedColor::Passthrough
}

/// `colorMix.ts`: `parseColorChannels`.
pub fn parse_color_channels(color: &str) -> Option<ColorChannels> {
    match read_color(color.trim()) {
        ParsedColor::Channels(c) => Some(c),
        ParsedColor::Fallback | ParsedColor::Passthrough => None,
    }
}

/// `colorMix.ts`: `colorWithAlpha`.
pub fn color_with_alpha(color: &str, alpha: f64) -> String {
    let normalized_alpha = alpha.clamp(0.0, 1.0);
    let normalized = color.trim();
    match read_color(normalized) {
        ParsedColor::Passthrough => normalized.to_string(),
        ParsedColor::Fallback => format_rgba(FALLBACK_RGB, normalized_alpha),
        ParsedColor::Channels(c) => format_rgba(c, normalized_alpha),
    }
}

/// `colorMix.ts`: `mixColors`.
pub fn mix_colors(from: &str, to: &str, amount: f64, alpha: f64) -> String {
    let normalized_amount = amount.clamp(0.0, 1.0);
    let from_parsed = read_color(from.trim());
    let to_parsed = read_color(to.trim());

    let (ParsedColor::Channels(f), ParsedColor::Channels(t)) = (from_parsed, to_parsed) else {
        return color_with_alpha(if normalized_amount >= 0.5 { to } else { from }, alpha);
    };

    let mix = |a: f64, b: f64| a + (b - a) * normalized_amount;
    format!(
        "rgba({}, {}, {}, {})",
        js_round(mix(f.r, t.r)),
        js_round(mix(f.g, t.g)),
        js_round(mix(f.b, t.b)),
        format_js_alpha(alpha),
    )
}

/// `temperaPalette.ts`: `TEMPERA_TONE_STOPS`.
pub const TEMPERA_TONE_STOPS: [f64; 4] = [0.12, 0.3, 0.52, 0.72];
const TEMPERA_MIN_INK_CONTRAST: f64 = 96.0;
const TEMPERA_THEME_HUE_MIX: f64 = 0.32;

/// `temperaPalette.ts`: `TemperaTuning['colorMode']`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemperaColorMode {
    Mono,
    Duo,
    Gradient,
}

/// Minimal theme fields read by `resolveTemperaPalette`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemperaThemeInput {
    pub background_color: String,
    pub primary_color: String,
    pub accent_color: String,
    pub secondary_color: String,
}

/// `temperaPalette.ts`: `TemperaPalette` (string-exact CSS colors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemperaPalette {
    pub paper: String,
    pub ink: String,
    pub block_a: String,
    pub block_b: String,
    pub block_c: String,
    pub accent: String,
    pub line: String,
    pub shadow: String,
    pub tone1: String,
    pub tone2: String,
    pub tone3: String,
    pub tone4: String,
    pub gradient: Option<Vec<String>>,
    pub text_gradient: Option<Vec<String>>,
}

fn tempera_luminance_of(color: &str) -> f64 {
    let Some(c) = parse_color_channels(color) else {
        return 128.0;
    };
    c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722
}

fn tempera_to_gray(color: &str, fallback: &str) -> String {
    let Some(c) = parse_color_channels(color) else {
        return fallback.to_string();
    };
    let lum = js_round(c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722);
    format!("rgb({lum}, {lum}, {lum})")
}

fn tempera_gray_level(color: &str) -> f64 {
    parse_color_channels(color).map(|c| c.r).unwrap_or(128.0)
}

fn ensure_ink_contrast(paper: &str, ink: &str) -> String {
    if (tempera_luminance_of(ink) - tempera_luminance_of(paper)).abs() >= TEMPERA_MIN_INK_CONTRAST {
        return ink.to_string();
    }
    let target = if tempera_luminance_of(paper) < 128.0 { "#f4f4f2" } else { "#141414" };
    let tinted = mix_colors(target, ink, 0.14, 1.0);
    if (tempera_luminance_of(&tinted) - tempera_luminance_of(paper)).abs() >= TEMPERA_MIN_INK_CONTRAST {
        tinted
    } else {
        target.to_string()
    }
}

fn match_luminance(color: &str, target: &str) -> String {
    let Some(channels) = parse_color_channels(color) else {
        return target.to_string();
    };
    let current = tempera_luminance_of(color);
    let wanted = tempera_luminance_of(target);
    if current <= 0.5 {
        return target.to_string();
    }
    let gain = wanted / current;
    let r = js_round((channels.r * gain).min(255.0));
    let g = js_round((channels.g * gain).min(255.0));
    let b = js_round((channels.b * gain).min(255.0));
    let candidate = format!("rgb({r}, {g}, {b})");
    if (tempera_luminance_of(&candidate) - wanted).abs() > 1.5 {
        return target.to_string();
    }
    candidate
}

fn build_tone_ladder(paper: &str, ink: &str, tint_a: Option<&str>, tint_b: Option<&str>) -> [String; 4] {
    let step = |index: usize, tint: Option<&str>| -> String {
        let base = mix_colors(paper, ink, TEMPERA_TONE_STOPS[index], 1.0);
        match tint {
            Some(t) => match_luminance(&mix_colors(&base, t, 0.3, 1.0), &base),
            None => base,
        }
    };
    [
        step(0, tint_a),
        step(1, tint_b),
        step(2, tint_a),
        step(3, None),
    ]
}

fn build_gradient_ramp(paper: &str, ink: &str, sources: &[String]) -> Vec<String> {
    let mut ranked: Vec<String> = sources
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    ranked.sort_by(|a, b| tempera_luminance_of(a).total_cmp(&tempera_luminance_of(b)));
    let toward_ink = tempera_luminance_of(ink) < tempera_luminance_of(paper);
    if toward_ink {
        ranked.reverse();
    }
    TEMPERA_TONE_STOPS
        .iter()
        .enumerate()
        .map(|(index, &stop)| {
            let rung = mix_colors(paper, ink, stop, 1.0);
            let hue = if ranked.is_empty() {
                None
            } else {
                Some(&ranked[index % ranked.len()])
            };
            match hue {
                Some(h) => match_luminance(&mix_colors(&rung, h, 0.78, 1.0), &rung),
                None => rung,
            }
        })
        .collect()
}

fn enforce_readable(paper: &str, color: &str) -> String {
    let paper_lum = tempera_luminance_of(paper);
    if (tempera_luminance_of(color) - paper_lum).abs() >= 88.0 {
        return color.to_string();
    }
    let away = if paper_lum < 128.0 { "#ffffff" } else { "#101010" };
    for step in 1..=5 {
        let pushed = mix_colors(color, away, (step as f64) * 0.16, 1.0);
        if (tempera_luminance_of(&pushed) - paper_lum).abs() >= 88.0 {
            return pushed;
        }
    }
    mix_colors(color, away, 0.8, 1.0)
}

fn blend_cover_with_theme(cover: &[String], theme_hues: &[String]) -> Vec<String> {
    cover
        .iter()
        .take(4)
        .enumerate()
        .map(|(index, color)| {
            mix_colors(
                color,
                &theme_hues[index % theme_hues.len()],
                TEMPERA_THEME_HUE_MIX,
                1.0,
            )
        })
        .collect()
}

fn build_text_gradient(paper: &str, sources: &[String]) -> Option<Vec<String>> {
    let usable: Vec<String> = sources
        .iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    if usable.is_empty() {
        return None;
    }
    Some(
        (0..4)
            .map(|index| enforce_readable(paper, &usable[index % usable.len()]))
            .collect(),
    )
}

/// `temperaPalette.ts`: `resolveTemperaPalette` (string-exact).
pub fn resolve_tempera_palette(
    theme: &TemperaThemeInput,
    color_mode: TemperaColorMode,
    cover_colors: &[String],
) -> TemperaPalette {
    if color_mode == TemperaColorMode::Mono {
        let paper = tempera_to_gray(&theme.background_color, "#111111");
        let mut ink = tempera_to_gray(&theme.primary_color, "#f5f5f5");
        if (tempera_gray_level(&ink) - tempera_gray_level(&paper)).abs() < 96.0 {
            ink = if tempera_gray_level(&paper) < 128.0 {
                "#f2f2f2".to_string()
            } else {
                "#141414".to_string()
            };
        }
        let [tone1, tone2, tone3, tone4] = build_tone_ladder(&paper, &ink, None, None);
        return TemperaPalette {
            block_a: mix_colors(&paper, &ink, 0.08, 1.0),
            block_b: mix_colors(&paper, &ink, 0.18, 1.0),
            block_c: mix_colors(&paper, &ink, 0.34, 1.0),
            accent: mix_colors(&paper, &ink, 0.85, 1.0),
            line: color_with_alpha(&mix_colors(&paper, &ink, 0.55, 1.0), 0.55),
            shadow: color_with_alpha(&mix_colors(&paper, &ink, 0.75, 1.0), 0.35),
            paper,
            ink,
            tone1,
            tone2,
            tone3,
            tone4,
            gradient: None,
            text_gradient: None,
        };
    }

    let paper = theme.background_color.clone();
    let ink = ensure_ink_contrast(&paper, &theme.primary_color);

    if color_mode == TemperaColorMode::Gradient {
        let theme_hues = vec![
            theme.accent_color.clone(),
            theme.secondary_color.clone(),
            theme.primary_color.clone(),
            ink.clone(),
        ];
        let hues = if cover_colors.len() >= 2 {
            blend_cover_with_theme(cover_colors, &theme_hues)
        } else {
            theme_hues
        };
        let ramp = build_gradient_ramp(&paper, &ink, &hues);
        let text_gradient = build_text_gradient(&paper, &hues);
        return TemperaPalette {
            block_a: ramp[0].clone(),
            block_b: ramp[1].clone(),
            block_c: ramp[2].clone(),
            accent: theme.accent_color.clone(),
            line: color_with_alpha(&mix_colors(&paper, &ink, 0.6, 1.0), 0.5),
            shadow: color_with_alpha(&mix_colors(&paper, &ink, 0.8, 1.0), 0.32),
            tone1: ramp[0].clone(),
            tone2: ramp[1].clone(),
            tone3: ramp[2].clone(),
            tone4: ramp[3].clone(),
            paper,
            ink,
            gradient: Some(ramp),
            text_gradient,
        };
    }

    let [tone1, tone2, tone3, tone4] = build_tone_ladder(
        &paper,
        &ink,
        Some(&theme.accent_color),
        Some(&theme.secondary_color),
    );
    TemperaPalette {
        block_a: mix_colors(&paper, &theme.accent_color, 0.55, 1.0),
        block_b: mix_colors(&paper, &theme.secondary_color, 0.6, 1.0),
        block_c: mix_colors(&paper, &ink, 0.78, 1.0),
        accent: theme.accent_color.clone(),
        line: color_with_alpha(&mix_colors(&paper, &ink, 0.6, 1.0), 0.5),
        shadow: color_with_alpha(&mix_colors(&paper, &ink, 0.8, 1.0), 0.32),
        paper,
        ink,
        tone1,
        tone2,
        tone3,
        tone4,
        gradient: None,
        text_gradient: None,
    }
}

const POSTER_SOURCE_COVER_COUNT: usize = 3;
const POSTER_PAPER: &str = "#2b2b2e";
const POSTER_INK: &str = "#f4f4f4";
const ALBUM_PAPER: &str = "#efe9dc";
const ALBUM_INK: &str = "#141210";

/// Item descriptor for `resolve_poster_palette_sources`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PosterSourceItem {
    pub kind: String,
    pub cover_url: Option<String>,
}

/// `bravaisPosterPalette.ts`: `resolvePosterPaletteSources`.
pub fn resolve_poster_palette_sources(items: &[PosterSourceItem]) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut add = |url: Option<&str>| {
        if let Some(u) = url
            && !u.is_empty()
            && !urls.iter().any(|existing| existing == u)
            && urls.len() < POSTER_SOURCE_COVER_COUNT
        {
            urls.push(u.to_string());
        }
    };
    for item in items {
        if item.kind == "track" {
            add(item.cover_url.as_deref());
        }
    }
    for item in items {
        if item.kind == "album" {
            add(item.cover_url.as_deref());
        }
    }
    urls
}

/// `bravaisPosterPalette.ts`: `interleavePosterColors`.
pub fn interleave_poster_colors(per_cover: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    for rank in 0..2 {
        for colors in per_cover {
            if let Some(c) = colors.get(rank)
                && !c.is_empty()
            {
                out.push(c.clone());
            }
        }
    }
    out
}

/// `bravaisPosterPalette.ts`: `BravaisPosterPalette`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisPosterPalette {
    pub ground: String,
    pub ground_deep: String,
    pub edge: String,
    pub shape: String,
    pub ghost: String,
    pub extrude: [String; 4],
    pub scrap: String,
    pub wall_tint: String,
}

fn poster_theme(colors: &[String]) -> TemperaThemeInput {
    TemperaThemeInput {
        background_color: POSTER_PAPER.to_string(),
        primary_color: POSTER_INK.to_string(),
        accent_color: colors[0].clone(),
        secondary_color: colors.get(1).cloned().unwrap_or_else(|| colors[0].clone()),
    }
}

/// `bravaisPosterPalette.ts`: `resolveBravaisPosterPalette`.
pub fn resolve_bravais_poster_palette(colors: &[String]) -> Option<BravaisPosterPalette> {
    if colors.len() < 2 {
        return None;
    }
    let palette = resolve_tempera_palette(&poster_theme(colors), TemperaColorMode::Gradient, colors);
    let paper = &palette.paper;
    let tone1 = &palette.tone1;
    let tone2 = &palette.tone2;
    let tone3 = &palette.tone3;
    Some(BravaisPosterPalette {
        ground: tone2.clone(),
        ground_deep: mix_colors(tone1, tone2, 0.4, 1.0),
        edge: mix_colors(paper, tone1, 0.5, 1.0),
        shape: mix_colors(paper, tone1, 0.3, 1.0),
        ghost: tone1.clone(),
        extrude: [
            tone3.clone(),
            mix_colors(tone2, tone3, 0.5, 1.0),
            tone2.clone(),
            tone1.clone(),
        ],
        scrap: tone3.clone(),
        wall_tint: tone3.clone(),
    })
}

/// `bravaisPosterPalette.ts`: `BravaisAlbumPalette`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisAlbumPalette {
    pub paper: String,
    pub ink: String,
    pub block: String,
    pub block_deep: String,
    pub title: String,
    pub extrude: [String; 4],
    pub accent: String,
}

fn album_channels_of(color: &str) -> ColorChannels {
    parse_color_channels(color).unwrap_or(ColorChannels { r: 128.0, g: 128.0, b: 128.0 })
}

fn album_luminance_of(color: &str) -> f64 {
    let c = album_channels_of(color);
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn album_saturation_of(color: &str) -> f64 {
    let c = album_channels_of(color);
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    if max == 0.0 { 0.0 } else { (max - min) / max }
}

/// `bravaisPosterPalette.ts`: `resolveBravaisAlbumPalette`.
pub fn resolve_bravais_album_palette(colors: &[String]) -> Option<BravaisAlbumPalette> {
    if colors.len() < 2 {
        return None;
    }
    let mut theme = poster_theme(colors);
    theme.background_color = ALBUM_PAPER.to_string();
    theme.primary_color = ALBUM_INK.to_string();
    let palette = resolve_tempera_palette(&theme, TemperaColorMode::Gradient, colors);
    let tones = [
        palette.tone1.clone(),
        palette.tone2.clone(),
        palette.tone3.clone(),
        palette.tone4.clone(),
    ];
    let mut sorted_tones = tones.to_vec();
    sorted_tones.sort_by(|a, b| album_luminance_of(a).total_cmp(&album_luminance_of(b)));
    let darkest = sorted_tones[0].clone();
    let block = mix_colors(&darkest, ALBUM_INK, 0.25, 1.0);
    let block_ch = album_channels_of(&block);
    let distance_to_block = |color: &str| -> f64 {
        let a = album_channels_of(color);
        let dr = a.r - block_ch.r;
        let dg = a.g - block_ch.g;
        let db = a.b - block_ch.b;
        (dr * dr + dg * dg + db * db).sqrt() / 441.0
    };
    let mut candidates: Vec<(String, f64)> = tones
        .iter()
        .filter(|tone| **tone != darkest)
        .chain(colors.iter())
        .map(|color| (color.clone(), album_saturation_of(color) * distance_to_block(color)))
        .collect();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let accent = candidates
        .first()
        .map(|(color, _)| color.clone())
        .unwrap_or_else(|| palette.accent.clone());
    let title = mix_colors(ALBUM_PAPER, &accent, 0.12, 1.0);
    Some(BravaisAlbumPalette {
        paper: mix_colors(ALBUM_PAPER, &tones[0], 0.06, 1.0),
        ink: ALBUM_INK.to_string(),
        block_deep: mix_colors(&block, ALBUM_INK, 0.45, 1.0),
        extrude: [
            mix_colors(&title, &block, 0.25, 1.0),
            mix_colors(&title, &block, 0.45, 1.0),
            mix_colors(&title, &block, 0.65, 1.0),
            mix_colors(&block, ALBUM_INK, 0.3, 1.0),
        ],
        block,
        title,
        accent,
    })
}

// ---------------------------------------------------------------------------
// bravaisTileForm.ts + bravaisProjection.ts + bravaisArtistModel.ts +
// bravaisAlbumWall.ts + bravaisAlbumModel.ts
// ---------------------------------------------------------------------------

/// `bravaisLayer.ts`: `BravaisItemKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BravaisItemKind {
    Track,
    Album,
    Playlist,
    Artist,
    Folder,
    Tag,
    Feed,
}

impl BravaisItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Playlist => "playlist",
            Self::Artist => "artist",
            Self::Folder => "folder",
            Self::Tag => "tag",
            Self::Feed => "feed",
        }
    }
}

/// `bravaisTileForm.ts`: `BravaisTileForm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisTileForm {
    Poster,
    Stack,
    Portrait,
}

impl BravaisTileForm {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::Stack => "stack",
            Self::Portrait => "portrait",
        }
    }
}

/// `bravaisTileForm.ts`: `resolveBravaisTileForm`.
pub fn resolve_bravais_tile_form(kind: BravaisItemKind, direct: bool) -> BravaisTileForm {
    match kind {
        BravaisItemKind::Artist => BravaisTileForm::Portrait,
        BravaisItemKind::Album
        | BravaisItemKind::Playlist
        | BravaisItemKind::Folder
        | BravaisItemKind::Tag => BravaisTileForm::Stack,
        BravaisItemKind::Feed => {
            if direct {
                BravaisTileForm::Poster
            } else {
                BravaisTileForm::Stack
            }
        }
        BravaisItemKind::Track => BravaisTileForm::Poster,
    }
}

/// `bravaisTileForm.ts`: `resolveCollectionTrackCount`.
pub fn resolve_collection_track_count(
    form: BravaisTileForm,
    track_count: Option<f64>,
) -> Option<u64> {
    if form != BravaisTileForm::Stack {
        return None;
    }
    let count = track_count?;
    if !count.is_finite() || count <= 0.0 {
        return None;
    }
    Some(count.floor() as u64)
}

/// `bravaisTileForm.ts`: `formatCollectionBadge`.
pub fn format_collection_badge(kind_label: &str, track_count: Option<u64>) -> String {
    match track_count {
        None => kind_label.to_string(),
        Some(n) => format!("{kind_label} · {n}"),
    }
}

/// `bravaisLayer.ts`: `BravaisCoverArt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BravaisCoverArt {
    Mosaic { url: String },
    Shard { url: String },
}

/// `bravaisLayer.ts`: `BravaisItem` (pure data projection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisItem {
    pub key: String,
    pub kind: BravaisItemKind,
    pub title: String,
    pub subtitle: String,
    pub subtitle_hint: Option<String>,
    pub cover_url: Option<String>,
    pub cover_art: Option<BravaisCoverArt>,
    pub badge: Option<String>,
    pub badge_is_index: bool,
    pub track_count_label: Option<String>,
    pub playback_key: Option<String>,
    pub album: Option<String>,
    pub artists: Vec<String>,
    pub duration_label: Option<String>,
    pub unavailable: bool,
    pub direct: bool,
    pub hideable: bool,
    pub hidden: bool,
    pub selected: bool,
    pub dimmed: bool,
    pub special: Option<LibraryHomeSpecialKind>,
}

/// `bravaisProjection.ts`: `homeCardItemKey`.
pub fn home_card_item_key(card_type: Option<&str>, id: &str) -> String {
    format!("card:{}:{}", card_type.unwrap_or("item"), id)
}

/// `bravaisProjection.ts`: `homeCardKind`.
pub fn home_card_kind(card_type: Option<&str>) -> BravaisItemKind {
    match card_type {
        Some("album") => BravaisItemKind::Album,
        Some("artist") => BravaisItemKind::Artist,
        Some("folder") => BravaisItemKind::Folder,
        Some("tag") => BravaisItemKind::Tag,
        Some("radio") | Some("daily_recommendations") => BravaisItemKind::Feed,
        _ => BravaisItemKind::Playlist,
    }
}

/// Input card for `project_home_card_item`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisHomeCardInput {
    pub id: String,
    pub card_type: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub track_count: Option<f64>,
    pub cover_url: Option<String>,
}

/// `bravaisProjection.ts`: `projectHomeCardItem`.
pub fn project_home_card_item(
    card: &BravaisHomeCardInput,
    kind_label: impl Fn(BravaisItemKind) -> String,
    track_count_label: impl Fn(u64) -> String,
    key_override: Option<String>,
    direct: bool,
) -> BravaisItem {
    let kind = home_card_kind(card.card_type.as_deref());
    let collection_count =
        resolve_collection_track_count(resolve_bravais_tile_form(kind, direct), card.track_count);
    let count_part = if collection_count.is_none()
        && let Some(tc) = card.track_count
        && tc.is_finite()
        && tc > 0.0
    {
        Some(track_count_label(tc as u64))
    } else {
        None
    };
    let mut sub_parts: Vec<&str> = Vec::new();
    if let Some(ref c) = count_part
        && !c.is_empty()
    {
        sub_parts.push(c.as_str());
    }
    if let Some(ref d) = card.description
        && !d.is_empty()
    {
        sub_parts.push(d.as_str());
    }
    BravaisItem {
        key: key_override.unwrap_or_else(|| home_card_item_key(card.card_type.as_deref(), &card.id)),
        kind,
        title: card.name.clone(),
        subtitle: sub_parts.join(" · "),
        subtitle_hint: None,
        cover_url: card.cover_url.clone(),
        cover_art: None,
        badge: Some(format_collection_badge(&kind_label(kind), collection_count)),
        badge_is_index: false,
        track_count_label: collection_count.map(&track_count_label),
        playback_key: None,
        album: None,
        artists: Vec::new(),
        duration_label: None,
        unavailable: false,
        direct,
        hideable: false,
        hidden: false,
        selected: false,
        dimmed: false,
        special: None,
    }
}

/// `bravaisProjection.ts`: `TrackDescription`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisTrackDescription {
    pub artists: Vec<String>,
    pub album: String,
    pub cover_url: Option<String>,
    pub duration_ms: f64,
    pub playback_key: String,
    pub unavailable: bool,
    pub note: Option<String>,
    pub hint: Option<String>,
}

/// `bravaisProjection.ts`: `formatDuration`.
pub fn format_bravais_duration(duration_ms: f64) -> String {
    if !duration_ms.is_finite() || duration_ms <= 0.0 {
        return String::new();
    }
    let total_seconds = (duration_ms / 1000.0).floor() as u64;
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{minutes}:{seconds:02}")
}

/// `bravaisProjection.ts`: `formatEntryBadge`.
pub fn format_entry_badge(index: usize, total: usize) -> String {
    let width = total.to_string().len().max(2);
    format!("{:0width$}", index + 1)
}

/// Input track row for `project_collection_tracks`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisTrackInput {
    pub name: String,
    pub listen_count: Option<u64>,
    pub description: BravaisTrackDescription,
}

/// `bravaisProjection.ts`: `projectCollectionTracks`.
pub fn project_collection_tracks(
    tracks: &[BravaisTrackInput],
    entry_key_at: impl Fn(usize) -> Option<String>,
    unknown_artist: &str,
    listen_count_label: Option<&dyn Fn(u64) -> String>,
) -> Vec<BravaisItem> {
    let mut items = Vec::new();
    let total = tracks.len();
    for (index, track) in tracks.iter().enumerate() {
        let Some(key) = entry_key_at(index) else {
            continue;
        };
        let d = &track.description;
        let artists_joined = d.artists.join(", ");
        let named = if !artists_joined.is_empty() {
            artists_joined.as_str()
        } else if !d.album.is_empty() {
            d.album.as_str()
        } else {
            unknown_artist
        };
        let who = match d.note.as_deref() {
            Some(note) if !note.is_empty() => format!("{named} · {note}"),
            _ => named.to_string(),
        };
        let subtitle = match (track.listen_count, listen_count_label) {
            (Some(count), Some(fmt)) => format!("{who} · {}", fmt(count)),
            _ => who,
        };
        items.push(BravaisItem {
            key,
            kind: BravaisItemKind::Track,
            title: track.name.clone(),
            subtitle,
            subtitle_hint: d.hint.clone().filter(|h| !h.is_empty()),
            cover_url: d.cover_url.clone(),
            cover_art: None,
            badge: Some(format_entry_badge(index, total)),
            badge_is_index: true,
            track_count_label: None,
            playback_key: Some(d.playback_key.clone()),
            album: if d.album.is_empty() { None } else { Some(d.album.clone()) },
            artists: d.artists.clone(),
            duration_label: Some(format_bravais_duration(d.duration_ms)),
            unavailable: d.unavailable,
            direct: false,
            hideable: false,
            hidden: false,
            selected: false,
            dimmed: false,
            special: None,
        });
    }
    items
}

/// `bravaisProjection.ts`: `findNowPlayingKey`.
pub fn find_now_playing_key(items: &[BravaisItem], playback_key: Option<&str>) -> Option<String> {
    let pk = playback_key?;
    if pk.is_empty() {
        return None;
    }
    items
        .iter()
        .find(|item| item.playback_key.as_deref() == Some(pk))
        .map(|item| item.key.clone())
}

/// `bravaisProjection.ts`: `collectQueuedKeys`.
pub fn collect_queued_keys(
    items: &[BravaisItem],
    queued_playback_keys: &std::collections::HashSet<String>,
) -> Vec<String> {
    if queued_playback_keys.is_empty() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in items {
        if let Some(ref pk) = item.playback_key
            && queued_playback_keys.contains(pk)
            && seen.insert(item.key.clone())
        {
            keys.push(item.key.clone());
        }
    }
    keys
}

/// Civil year from Unix epoch milliseconds (Howard Hinnant algorithm, UTC).
fn year_from_epoch_ms(ms: f64) -> Option<i32> {
    if !ms.is_finite() {
        return None;
    }
    let days = (ms / 86_400_000.0).floor() as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    i32::try_from(year).ok()
}

/// `artistModel.ts`: `ARTIST_ALBUM_PAGE_SIZE`.
pub const ARTIST_ALBUM_PAGE_SIZE: usize = 50;

/// `artistModel.ts`: `toHttpsCoverUrl`.
pub fn to_https_cover_url(url: Option<&str>) -> String {
    let Some(url) = url else {
        return String::new();
    };
    if url.is_empty() {
        return String::new();
    }
    if url.starts_with("http:")
        && !url.contains("/rest/")
        && !url.contains("localhost")
        && !url.contains("127.0.0.1")
        && !url.contains("192.168.")
        && !url.contains("10.")
        && !url.contains("172.")
    {
        return url.replacen("http:", "https:", 1);
    }
    url.to_string()
}

/// Input album for `project_artist_items`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisArtistAlbumInput {
    pub id: String,
    pub name: String,
    pub published_at: Option<f64>,
    pub track_count: Option<f64>,
    pub cover_url: Option<String>,
}

/// Input song for `project_artist_items`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisArtistSongInput {
    pub entry_key: String,
    pub name: String,
    pub description: BravaisTrackDescription,
}

/// `bravaisArtistModel.ts`: `projectArtistItems`.
pub fn project_artist_items(
    top_songs: &[BravaisArtistSongInput],
    albums: &[BravaisArtistAlbumInput],
    unknown_artist: &str,
    album_label: &str,
    track_count_label: impl Fn(u64) -> String,
) -> Vec<BravaisItem> {
    let mut items = Vec::with_capacity(top_songs.len() + albums.len());
    let mut seen = std::collections::HashSet::new();
    let mut unique_key = |key: String| -> String {
        let mut candidate = key.clone();
        let mut copy = 1usize;
        while seen.contains(&candidate) {
            candidate = format!("{key}#{copy}");
            copy += 1;
        }
        seen.insert(candidate.clone());
        candidate
    };

    for (index, song) in top_songs.iter().enumerate() {
        let d = &song.description;
        let artists_joined = d.artists.join(", ");
        let subtitle = if !artists_joined.is_empty() {
            artists_joined
        } else if !d.album.is_empty() {
            d.album.clone()
        } else {
            unknown_artist.to_string()
        };
        items.push(BravaisItem {
            key: unique_key(song.entry_key.clone()),
            kind: BravaisItemKind::Track,
            title: song.name.clone(),
            subtitle,
            subtitle_hint: None,
            cover_url: d.cover_url.clone(),
            cover_art: None,
            badge: Some(format_entry_badge(index, top_songs.len())),
            badge_is_index: true,
            track_count_label: None,
            playback_key: Some(d.playback_key.clone()),
            album: if d.album.is_empty() { None } else { Some(d.album.clone()) },
            artists: d.artists.clone(),
            duration_label: Some(format_bravais_duration(d.duration_ms)),
            unavailable: d.unavailable,
            direct: false,
            hideable: false,
            hidden: false,
            selected: false,
            dimmed: false,
            special: None,
        });
    }

    for album in albums {
        let year = album
            .published_at
            .filter(|&p| p.is_finite() && p > 0.0)
            .and_then(year_from_epoch_ms)
            .map(|y| y.to_string())
            .unwrap_or_default();
        let count = resolve_collection_track_count(BravaisTileForm::Stack, album.track_count);
        let cover = album
            .cover_url
            .as_deref()
            .filter(|u| !u.is_empty())
            .map(|u| to_https_cover_url(Some(u)));
        items.push(BravaisItem {
            key: unique_key(format!("album:{}", album.id)),
            kind: BravaisItemKind::Album,
            title: album.name.clone(),
            subtitle: year,
            subtitle_hint: None,
            cover_url: cover,
            cover_art: None,
            badge: Some(format_collection_badge(album_label, count)),
            badge_is_index: false,
            track_count_label: count.map(&track_count_label),
            playback_key: None,
            album: None,
            artists: Vec::new(),
            duration_label: None,
            unavailable: false,
            direct: false,
            hideable: false,
            hidden: false,
            selected: false,
            dimmed: false,
            special: None,
        });
    }

    items
}

/// `artist.contract.ts`: `LibraryArtistAlbumSync`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistAlbumSyncState {
    None,
    Syncing,
    InterruptedFailed,
    InterruptedPaused,
}

fn estimate_album_period(loaded: usize) -> usize {
    let mut period = ARTIST_ALBUM_PAGE_SIZE;
    while period < loaded + ARTIST_ALBUM_PAGE_SIZE {
        period *= 2;
    }
    period
}

/// `bravaisArtistModel.ts`: `resolveArtistWallPeriod`.
pub fn resolve_artist_wall_period(
    top_song_count: usize,
    album_count: usize,
    album_total: Option<f64>,
    album_sync: ArtistAlbumSyncState,
) -> usize {
    let item_count = top_song_count + album_count;
    if album_sync == ArtistAlbumSyncState::None {
        return item_count;
    }
    let total = match album_total {
        Some(t) if t.is_finite() && t >= album_count as f64 => t.floor() as usize,
        _ => estimate_album_period(album_count),
    };
    top_song_count + album_count.max(total)
}

/// `bravaisSeamModels.ts`: status tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSeamStatusTone {
    Loading,
    Error,
    Empty,
    NoMatch,
}

impl BravaisSeamStatusTone {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Error => "error",
            Self::Empty => "empty",
            Self::NoMatch => "no-match",
        }
    }
}

/// Pure status action descriptor (no closures).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamStatusAction {
    pub id: String,
    pub label: String,
}

/// Pure status line descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamStatusLine {
    pub tone: BravaisSeamStatusTone,
    pub text: String,
    pub action: Option<BravaisSeamStatusAction>,
}

/// Pure sync line descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamSyncLine {
    pub state: &'static str,
    pub label: String,
    pub has_resume: bool,
}

/// Snapshot fields read by `project_artist_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistSnapshotStatus {
    Idle,
    Loading,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistStatusSnapshotInput {
    pub status: ArtistSnapshotStatus,
    pub error: Option<String>,
    pub has_detail: bool,
    pub top_song_count: usize,
    pub album_count: usize,
    pub album_sync: ArtistAlbumSyncState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistStatusProjection {
    pub status: Option<BravaisSeamStatusLine>,
    pub sync: Option<BravaisSeamSyncLine>,
    pub loading: bool,
}

/// `bravaisArtistModel.ts`: `projectArtistStatus`.
pub fn project_artist_status(
    snapshot: Option<&ArtistStatusSnapshotInput>,
    album_total: Option<usize>,
    shown_album_count: usize,
    is_filter_active: bool,
    has_reload: bool,
    has_retry_albums: bool,
    loading_label: &str,
    load_failed_label: impl Fn(&str) -> String,
    empty_label: &str,
    no_match_label: &str,
    retry_label: &str,
    clear_filter_label: &str,
    albums_syncing_label: impl Fn(usize, Option<usize>) -> String,
    albums_interrupted_label: impl Fn(usize) -> String,
) -> ArtistStatusProjection {
    let status = snapshot.map(|s| s.status).unwrap_or(ArtistSnapshotStatus::Idle);
    let is_loading = matches!(status, ArtistSnapshotStatus::Idle | ArtistSnapshotStatus::Loading);
    let item_count = snapshot.map(|s| s.top_song_count + s.album_count).unwrap_or(0);
    let has_detail = snapshot.is_some_and(|s| s.has_detail);
    let album_count = snapshot.map(|s| s.album_count).unwrap_or(0);

    let line = if status == ArtistSnapshotStatus::Error {
        let err = snapshot.and_then(|s| s.error.as_deref()).unwrap_or("load-failed");
        Some(BravaisSeamStatusLine {
            tone: BravaisSeamStatusTone::Error,
            text: load_failed_label(err),
            action: has_reload.then(|| BravaisSeamStatusAction {
                id: "retry".to_string(),
                label: retry_label.to_string(),
            }),
        })
    } else if is_loading {
        Some(BravaisSeamStatusLine {
            tone: BravaisSeamStatusTone::Loading,
            text: loading_label.to_string(),
            action: None,
        })
    } else if !has_detail || item_count == 0 {
        Some(BravaisSeamStatusLine {
            tone: BravaisSeamStatusTone::Empty,
            text: empty_label.to_string(),
            action: None,
        })
    } else if is_filter_active && shown_album_count == 0 && album_count > 0 {
        Some(BravaisSeamStatusLine {
            tone: BravaisSeamStatusTone::NoMatch,
            text: no_match_label.to_string(),
            action: Some(BravaisSeamStatusAction {
                id: "clear-filter".to_string(),
                label: clear_filter_label.to_string(),
            }),
        })
    } else {
        None
    };

    let sync = if status == ArtistSnapshotStatus::Ready
        && let Some(snap) = snapshot
        && snap.album_sync != ArtistAlbumSyncState::None
    {
        if snap.album_sync == ArtistAlbumSyncState::InterruptedFailed {
            Some(BravaisSeamSyncLine {
                state: "interrupted",
                label: format!("{} · {}", albums_interrupted_label(album_count), retry_label),
                has_resume: has_retry_albums,
            })
        } else {
            Some(BravaisSeamSyncLine {
                state: "syncing",
                label: albums_syncing_label(album_count, album_total),
                has_resume: false,
            })
        }
    } else {
        None
    };

    ArtistStatusProjection {
        status: line,
        sync,
        loading: is_loading && item_count == 0,
    }
}

// ---- bravaisAlbumWall.ts ----

const ALBUM_WALL_PITCH: f64 = (BRAVAIS_CELL_SIZE + BRAVAIS_GAP) as f64;
const MOSAIC_BLOCK_W: f64 = (crate::lattice_wall::BLOCK_COLS as f64) * ALBUM_WALL_PITCH - (BRAVAIS_GAP as f64);
const MOSAIC_BLOCK_H: f64 = (crate::lattice_wall::BLOCK_ROWS as f64) * ALBUM_WALL_PITCH - (BRAVAIS_GAP as f64);

/// `bravaisAlbumWall.ts`: `BRAVAIS_ALBUM_MOSAIC_PX`.
pub const BRAVAIS_ALBUM_MOSAIC_PX: f64 = if MOSAIC_BLOCK_W > MOSAIC_BLOCK_H {
    MOSAIC_BLOCK_W
} else {
    MOSAIC_BLOCK_H
};

const ALBUM_SHARD_ZOOM_MIN: f64 = 2.0;
const ALBUM_SHARD_ZOOM_MAX: f64 = 3.5;
const ALBUM_SPOT_COUNT: usize = 6;

/// `bravaisAlbumWall.ts`: `BravaisCoverSpot`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisCoverSpot {
    pub x: f64,
    pub y: f64,
}

const ALBUM_FALLBACK_SPOTS: [BravaisCoverSpot; 5] = [
    BravaisCoverSpot { x: 0.5, y: 0.5 },
    BravaisCoverSpot { x: 0.35, y: 0.4 },
    BravaisCoverSpot { x: 0.65, y: 0.6 },
    BravaisCoverSpot { x: 0.4, y: 0.65 },
    BravaisCoverSpot { x: 0.6, y: 0.35 },
];

/// `bravaisAlbumWall.ts`: `BravaisArtPlacement`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisArtPlacement {
    pub size: f64,
    pub x: f64,
    pub y: f64,
}

fn cover_identity_opt(url: Option<&str>) -> String {
    match url {
        Some(u) if !u.is_empty() => crate::cover_url::cover_identity(u),
        _ => String::new(),
    }
}

/// `bravaisAlbumWall.ts`: `assignAlbumCoverArt`.
pub fn assign_album_cover_art(
    items: &[BravaisItem],
    album_cover_url: Option<&str>,
) -> Vec<BravaisItem> {
    let album = cover_identity_opt(album_cover_url);
    let mut covers = std::collections::HashSet::new();
    for item in items {
        let id = cover_identity_opt(item.cover_url.as_deref());
        if !id.is_empty() {
            covers.insert(id);
        }
    }
    let single = covers.is_empty() || (covers.len() == 1 && (album.is_empty() || covers.contains(&album)));
    if single {
        let url = album_cover_url
            .filter(|u| !u.is_empty())
            .map(str::to_string)
            .or_else(|| items.iter().find_map(|i| i.cover_url.clone().filter(|u| !u.is_empty())));
        let Some(url) = url else {
            return items.to_vec();
        };
        let art = BravaisCoverArt::Mosaic { url };
        return items
            .iter()
            .map(|item| {
                let mut copy = item.clone();
                copy.cover_art = Some(art.clone());
                copy
            })
            .collect();
    }

    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .map(|item| {
            let cover = cover_identity_opt(item.cover_url.as_deref());
            if cover.is_empty() {
                if let Some(alb) = album_cover_url.filter(|u| !u.is_empty()) {
                    let mut copy = item.clone();
                    copy.cover_url = Some(alb.to_string());
                    copy.cover_art = Some(BravaisCoverArt::Shard { url: alb.to_string() });
                    return copy;
                }
                return item.clone();
            }
            if seen.insert(cover) {
                return item.clone();
            }
            let mut copy = item.clone();
            if let Some(ref url) = item.cover_url {
                copy.cover_art = Some(BravaisCoverArt::Shard { url: url.clone() });
            }
            copy
        })
        .collect()
}

/// `bravaisAlbumWall.ts`: `findCoverSpots`.
pub fn find_cover_spots(pixels: &[u8], side: usize, count: usize) -> Vec<BravaisCoverSpot> {
    let count = if count == 0 { ALBUM_SPOT_COUNT } else { count };
    let total = side * side;
    if side == 0 || pixels.len() < total * 4 {
        return ALBUM_FALLBACK_SPOTS.iter().take(count).copied().collect();
    }
    let mut lum = vec![0.0f32; total];
    for index in 0..total {
        let base = index * 4;
        lum[index] = (0.2126 * f64::from(pixels[base])
            + 0.7152 * f64::from(pixels[base + 1])
            + 0.0722 * f64::from(pixels[base + 2])) as f32;
    }
    let mut energy = vec![0.0f32; total];
    if side >= 3 {
        for y in 1..(side - 1) {
            for x in 1..(side - 1) {
                let index = y * side + x;
                energy[index] = (lum[index + 1] - lum[index - 1]).abs()
                    + (lum[index + side] - lum[index - side]).abs();
            }
        }
    }
    let window = (js_round(side as f64 / 5.0).max(4)) as usize;
    let step = (js_round(window as f64 / 2.0).max(2)) as usize;
    let mut candidates: Vec<(f64, f64, f64)> = Vec::new();
    let mut top = 0usize;
    while top + window <= side {
        let mut left = 0usize;
        while left + window <= side {
            let mut score = 0.0f64;
            for y in top..(top + window) {
                for x in left..(left + window) {
                    score += f64::from(energy[y * side + x]);
                }
            }
            candidates.push((
                (left as f64 + window as f64 / 2.0) / side as f64,
                (top as f64 + window as f64 / 2.0) / side as f64,
                score,
            ));
            left += step;
        }
        top += step;
    }
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2));
    if candidates.is_empty() || candidates[0].2 <= 0.0 {
        return ALBUM_FALLBACK_SPOTS.iter().take(count).copied().collect();
    }
    let gap = window as f64 / side as f64;
    let mut spots: Vec<BravaisCoverSpot> = Vec::new();
    for (cx, cy, score) in candidates {
        if score <= 0.0 {
            break;
        }
        if spots.iter().any(|spot| (spot.x - cx).abs().max((spot.y - cy).abs()) < gap) {
            continue;
        }
        spots.push(BravaisCoverSpot { x: cx, y: cy });
        if spots.len() >= count {
            break;
        }
    }
    spots
}

/// `bravaisAlbumWall.ts`: `mosaicPlacement`.
pub fn bravais_mosaic_placement(
    rect_x: f64,
    rect_y: f64,
    block_column: i32,
    block_row: i32,
) -> BravaisArtPlacement {
    let size = BRAVAIS_ALBUM_MOSAIC_PX;
    let left = (block_column as f64) * (crate::lattice_wall::BLOCK_COLS as f64) * ALBUM_WALL_PITCH
        + (MOSAIC_BLOCK_W - size) / 2.0;
    let top = (block_row as f64) * (crate::lattice_wall::BLOCK_ROWS as f64) * ALBUM_WALL_PITCH
        + (MOSAIC_BLOCK_H - size) / 2.0;
    BravaisArtPlacement {
        size,
        x: left - rect_x,
        y: top - rect_y,
    }
}

/// `bravaisAlbumWall.ts`: `shardPlacement`.
pub fn bravais_shard_placement(
    spots: &[BravaisCoverSpot],
    seed: &str,
    width: f64,
    height: f64,
) -> BravaisArtPlacement {
    let mut random = create_poster_random(hash_poster_seed(&format!("shard:{seed}")));
    let list: &[BravaisCoverSpot] = if spots.is_empty() {
        &ALBUM_FALLBACK_SPOTS
    } else {
        spots
    };
    let idx = ((random() * list.len() as f64).floor() as usize) % list.len();
    let spot = list[idx];
    let size = width.max(height)
        * (ALBUM_SHARD_ZOOM_MIN + (ALBUM_SHARD_ZOOM_MAX - ALBUM_SHARD_ZOOM_MIN) * random());
    let clamp = |value: f64, extent: f64| (extent - size).max(value).min(0.0);
    BravaisArtPlacement {
        size,
        x: clamp(width / 2.0 - spot.x * size, width),
        y: clamp(height / 2.0 - spot.y * size, height),
    }
}

// ---- bravaisAlbumModel.ts + albumDuration.ts ----

/// `albumDuration.ts`: `formatAlbumDuration`.
pub fn format_album_duration(duration_seconds: Option<f64>) -> String {
    let Some(s) = duration_seconds else {
        return String::new();
    };
    if !s.is_finite() || s <= 0.0 {
        return String::new();
    }
    let total_seconds = js_round(s) as u64;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// `bravaisSeamModels.ts`: `BravaisSeamAlbumArtist`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamAlbumArtist {
    pub name: String,
    pub target_id: Option<String>,
}

/// `bravaisSeamModels.ts`: `BravaisSeamAlbum`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamAlbum {
    pub cover_url: Option<String>,
    pub artists: Vec<BravaisSeamAlbumArtist>,
    pub kicker: String,
    pub facts: Vec<String>,
}

/// Artist entry on a collection descriptor for `project_bravais_seam_album`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionArtistSummary {
    pub id: Option<String>,
    pub entity_id: Option<String>,
    pub name: String,
}

/// Merged collection + detail fields for `project_bravais_seam_album`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisSeamAlbumInput {
    pub collection_type: String,
    pub source: String,
    pub cover_url: Option<String>,
    pub album_artist: Option<String>,
    pub artists: Vec<CollectionArtistSummary>,
    pub album_year: Option<f64>,
    pub published_at: Option<f64>,
    pub album_publish_time: Option<f64>,
    pub album_duration: Option<f64>,
    pub album_genre: Option<String>,
    pub track_count: usize,
}

/// `bravaisAlbumModel.ts`: `projectBravaisSeamAlbum`.
pub fn project_bravais_seam_album(
    input: &BravaisSeamAlbumInput,
    kind_label: &str,
    track_count_label: impl Fn(usize) -> String,
    resolve_online_artist: impl Fn(&CollectionArtistSummary) -> Option<String>,
) -> Option<BravaisSeamAlbum> {
    if input.collection_type != "album" {
        return None;
    }
    let year = if let Some(y) = input.album_year
        && y.is_finite()
        && y != 0.0
    {
        format!("{}", y as i64)
    } else if let Some(time) = input.published_at.or(input.album_publish_time)
        && time.is_finite()
        && time != 0.0
    {
        year_from_epoch_ms(time).map(|y| y.to_string()).unwrap_or_default()
    } else {
        String::new()
    };

    let mut artists: Vec<BravaisSeamAlbumArtist> = input
        .artists
        .iter()
        .filter(|a| !a.name.is_empty())
        .map(|a| {
            let target_id = if input.source == "online" {
                resolve_online_artist(a)
            } else {
                a.entity_id
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or_else(|| a.id.as_deref().filter(|s| !s.is_empty()))
                    .map(str::to_string)
            };
            BravaisSeamAlbumArtist {
                name: a.name.clone(),
                target_id,
            }
        })
        .collect();

    if artists.is_empty()
        && let Some(ref fallback) = input.album_artist
        && !fallback.is_empty()
    {
        artists.push(BravaisSeamAlbumArtist {
            name: fallback.clone(),
            target_id: None,
        });
    }

    let kicker = if year.is_empty() {
        kind_label.to_string()
    } else {
        format!("{kind_label} · {year}")
    };

    let mut facts = Vec::new();
    if input.track_count > 0 {
        let s = track_count_label(input.track_count);
        if !s.is_empty() {
            facts.push(s);
        }
    }
    let dur = format_album_duration(input.album_duration);
    if !dur.is_empty() {
        facts.push(dur);
    }
    if let Some(ref genre) = input.album_genre
        && !genre.is_empty()
    {
        facts.push(genre.clone());
    }

    Some(BravaisSeamAlbum {
        cover_url: input.cover_url.clone().filter(|u| !u.is_empty()),
        artists,
        kicker,
        facts,
    })
}

// ============================================================================
// Core Home Special Cards + Directory Visibility / Tree / Batch +
// Bravais Home Projection (`bravaisHomeProjection.ts`)
// ============================================================================

/// `core/home/homeCards.ts`: `PERSONAL_FM_CARD_ID`.
pub const PERSONAL_FM_CARD_ID: &str = "personal_fm";
/// `core/home/homeCards.ts`: `DAILY_RECOMMENDATIONS_CARD_ID`.
pub const DAILY_RECOMMENDATIONS_CARD_ID: &str = "daily_recommendations";
/// `core/home/localHomeModel.ts`: `LOCAL_ALL_SONGS_ID`.
pub const LOCAL_ALL_SONGS_ID: &str = "folder-__all-songs__";
/// `core/home/navidrome/navidromeHomeModel.ts`: `NAVIDROME_RANDOM_PLAYLIST_ID`.
pub const NAVIDROME_RANDOM_PLAYLIST_ID: &str = "__navi_random__";
/// `core/home/navidrome/navidromeHomeModel.ts`: `NAVIDROME_FAVORITES_PLAYLIST_ID`.
pub const NAVIDROME_FAVORITES_PLAYLIST_ID: &str = "__navi_favorites__";

/// `core/home/homeSpecialCards.ts`: `LibraryHomeSpecialKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LibraryHomeSpecialKind {
    Liked,
    Cloud,
    PersonalFm,
    FmStation,
    Daily,
    AllSongs,
    LocalFavorites,
    NavidromeRandom,
    NavidromeFavorites,
}

impl LibraryHomeSpecialKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Liked => "liked",
            Self::Cloud => "cloud",
            Self::PersonalFm => "personal-fm",
            Self::FmStation => "fm-station",
            Self::Daily => "daily",
            Self::AllSongs => "all-songs",
            Self::LocalFavorites => "local-favorites",
            Self::NavidromeRandom => "navidrome-random",
            Self::NavidromeFavorites => "navidrome-favorites",
        }
    }
}

/// `core/home/homeSpecialCards.ts`: `LIBRARY_HOME_SPECIAL_ORDER`.
pub const LIBRARY_HOME_SPECIAL_ORDER: &[LibraryHomeSpecialKind] = &[
    LibraryHomeSpecialKind::Liked,
    LibraryHomeSpecialKind::Cloud,
    LibraryHomeSpecialKind::PersonalFm,
    LibraryHomeSpecialKind::FmStation,
    LibraryHomeSpecialKind::Daily,
    LibraryHomeSpecialKind::AllSongs,
    LibraryHomeSpecialKind::LocalFavorites,
    LibraryHomeSpecialKind::NavidromeRandom,
    LibraryHomeSpecialKind::NavidromeFavorites,
];

/// `core/home/homeSpecialCards.ts`: `LibraryHomeCardSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryHomeCardSource {
    Online,
    Local,
    Navidrome,
}

/// Metadata flags extracted from `LibraryHomeCard.raw` for special-card resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomeCardSpecialInput {
    pub id: String,
    pub card_type: Option<String>,
    pub is_virtual: bool,
    pub is_liked: bool,
    pub raw_id: Option<String>,
    pub has_personal_fm: bool,
    pub has_personal_fm_station: bool,
}

/// `core/home/homeSpecialCards.ts`: `resolveLibraryHomeSpecial`.
pub fn resolve_library_home_special(
    card: &HomeCardSpecialInput,
    source: LibraryHomeCardSource,
) -> Option<LibraryHomeSpecialKind> {
    let ct = card.card_type.as_deref().unwrap_or("");
    match source {
        LibraryHomeCardSource::Online => {
            if card.has_personal_fm_station {
                return Some(LibraryHomeSpecialKind::FmStation);
            }
            if card.id == PERSONAL_FM_CARD_ID
                || card.raw_id.as_deref() == Some(PERSONAL_FM_CARD_ID)
                || card.has_personal_fm
            {
                return Some(LibraryHomeSpecialKind::PersonalFm);
            }
            if ct == "daily_recommendations" && card.id == DAILY_RECOMMENDATIONS_CARD_ID {
                return Some(LibraryHomeSpecialKind::Daily);
            }
            if ct == "cloud" {
                return Some(LibraryHomeSpecialKind::Cloud);
            }
            if ct != "album" && card.is_liked {
                return Some(LibraryHomeSpecialKind::Liked);
            }
            None
        }
        LibraryHomeCardSource::Local => {
            if ct == "folder" && card.id == LOCAL_ALL_SONGS_ID {
                return Some(LibraryHomeSpecialKind::AllSongs);
            }
            if ct == "playlist" && card.is_virtual {
                return Some(LibraryHomeSpecialKind::LocalFavorites);
            }
            None
        }
        LibraryHomeCardSource::Navidrome => {
            if card.id == NAVIDROME_RANDOM_PLAYLIST_ID {
                return Some(LibraryHomeSpecialKind::NavidromeRandom);
            }
            if card.id == NAVIDROME_FAVORITES_PLAYLIST_ID {
                return Some(LibraryHomeSpecialKind::NavidromeFavorites);
            }
            None
        }
    }
}

/// `core/directory/directory.contract.ts`: `LibraryDirectoryVisibilityMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryDirectoryVisibilityMode {
    Browse,
    Manage,
    ManageHiddenOnly,
}

impl LibraryDirectoryVisibilityMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Browse => "browse",
            Self::Manage => "manage",
            Self::ManageHiddenOnly => "manage-hidden-only",
        }
    }
}

/// `core/directory/directoryVisibility.ts`: `isHideableDirectoryItem`.
pub fn is_hideable_directory_item(item_type: Option<&str>, hideable_override: Option<bool>) -> bool {
    if let Some(h) = hideable_override {
        return h;
    }
    matches!(
        item_type,
        Some("playlist" | "cloud" | "listening_rank" | "radio" | "daily_recommendations")
    )
}

/// `core/directory/directoryVisibility.ts`: `isDirectoryItemHidden`.
pub fn is_directory_item_hidden(
    id: &str,
    item_type: Option<&str>,
    hideable_override: Option<bool>,
    hidden_ids: &std::collections::HashSet<String>,
) -> bool {
    is_hideable_directory_item(item_type, hideable_override) && hidden_ids.contains(id)
}

/// `bravaisHomeProjection.ts`: `BravaisHomeWallMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisWallMode {
    Infinite,
    Finite,
}

impl BravaisWallMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Infinite => "infinite",
            Self::Finite => "finite",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisHomeWallMode {
    pub mode: BravaisWallMode,
    pub filter_key: String,
}

/// `bravaisHomeProjection.ts`: `resolveHomeWallMode`.
pub fn resolve_home_wall_mode(
    section: &str,
    visibility_mode: LibraryDirectoryVisibilityMode,
    batch: bool,
    query: &str,
    finite_only: bool,
) -> BravaisHomeWallMode {
    let text = query.trim();
    if batch {
        return BravaisHomeWallMode {
            mode: BravaisWallMode::Finite,
            filter_key: format!("{section}|batch|{text}"),
        };
    }
    if visibility_mode == LibraryDirectoryVisibilityMode::ManageHiddenOnly {
        let filter_key = if text.is_empty() {
            format!("{section}|hidden-only")
        } else {
            format!("{section}|hidden-only|{text}")
        };
        return BravaisHomeWallMode {
            mode: BravaisWallMode::Finite,
            filter_key,
        };
    }
    if !text.is_empty() {
        return BravaisHomeWallMode {
            mode: BravaisWallMode::Finite,
            filter_key: format!("{section}|{}|filter|{text}", visibility_mode.as_str()),
        };
    }
    let mode = if finite_only {
        BravaisWallMode::Finite
    } else {
        BravaisWallMode::Infinite
    };
    if visibility_mode == LibraryDirectoryVisibilityMode::Manage {
        return BravaisHomeWallMode {
            mode,
            filter_key: format!("{section}|manage"),
        };
    }
    BravaisHomeWallMode {
        mode,
        filter_key: section.to_string(),
    }
}

/// Input entry for `project_home_wall_items` and `project_home_shortcuts`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisHomeCardEntry {
    pub card: BravaisHomeCardInput,
    pub hideable_override: Option<bool>,
    pub special_input: HomeCardSpecialInput,
    pub direct: bool,
}

/// `bravaisHomeProjection.ts`: `projectHomeWallItems`.
pub fn project_home_wall_items(
    entries: &[BravaisHomeCardEntry],
    hidden_ids: &std::collections::HashSet<String>,
    visibility_mode: LibraryDirectoryVisibilityMode,
    selected_ids: Option<&std::collections::HashSet<String>>,
    source: LibraryHomeCardSource,
    kind_label: impl Fn(BravaisItemKind) -> String,
    track_count_label: impl Fn(u64) -> String,
) -> Vec<BravaisItem> {
    entries
        .iter()
        .map(|entry| {
            let id = entry.card.id.as_str();
            let hideable =
                is_hideable_directory_item(entry.card.card_type.as_deref(), entry.hideable_override);
            let hidden = hideable && hidden_ids.contains(id);
            let selected = selected_ids.is_some_and(|set| set.contains(id));
            let dimmed = match selected_ids {
                Some(_) => !selected,
                None => visibility_mode != LibraryDirectoryVisibilityMode::Browse && hidden,
            };
            let item_key = home_card_item_key(entry.card.card_type.as_deref(), &entry.card.id);
            let mut item = project_home_card_item(
                &entry.card,
                &kind_label,
                &track_count_label,
                Some(item_key),
                entry.direct,
            );
            item.hideable = hideable;
            item.hidden = hidden && visibility_mode != LibraryDirectoryVisibilityMode::Browse;
            item.selected = selected;
            item.dimmed = dimmed;
            item.direct = entry.direct;
            item.special = resolve_library_home_special(&entry.special_input, source);
            item
        })
        .collect()
}

/// `bravaisHomeProjection.ts`: `BravaisHomeShortcutSpec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisHomeShortcutSpec {
    pub special: LibraryHomeSpecialKind,
    pub label: String,
    pub item_key: String,
    pub direct: bool,
}

/// `bravaisHomeProjection.ts`: `projectHomeShortcuts`.
pub fn project_home_shortcuts(
    entries: &[BravaisHomeCardEntry],
    source: LibraryHomeCardSource,
    hidden_ids: &std::collections::HashSet<String>,
) -> Vec<BravaisHomeShortcutSpec> {
    let mut found: std::collections::HashMap<LibraryHomeSpecialKind, BravaisHomeShortcutSpec> =
        std::collections::HashMap::new();
    for entry in entries {
        let Some(special) = resolve_library_home_special(&entry.special_input, source) else {
            continue;
        };
        if found.contains_key(&special) {
            continue;
        }
        if is_directory_item_hidden(
            &entry.card.id,
            entry.card.card_type.as_deref(),
            entry.hideable_override,
            hidden_ids,
        ) {
            continue;
        }
        found.insert(
            special,
            BravaisHomeShortcutSpec {
                special,
                label: entry.card.name.clone(),
                item_key: home_card_item_key(entry.card.card_type.as_deref(), &entry.card.id),
                direct: entry.direct,
            },
        );
    }
    LIBRARY_HOME_SPECIAL_ORDER
        .iter()
        .filter_map(|special| found.remove(special))
        .collect()
}

/// `core/directory/directory.contract.ts`: `LibraryDirectoryItem` (projection subset).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryDirectoryItemInput {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub description: Option<String>,
    pub summary: Option<String>,
    pub track_count: Option<u64>,
    pub is_virtual: bool,
}

/// `core/directory/directory.contract.ts`: `LibraryDirectoryNode`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDirectoryNode {
    pub id: String,
    pub name: String,
    pub path: String,
    pub root_path: Option<String>,
    pub depth: usize,
    pub direct_track_count: u64,
    pub total_track_count: u64,
    pub ignored: bool,
    pub children: Vec<LibraryDirectoryNode>,
}

/// `bravaisHomeModels.ts`: `BravaisDirectoryRow.selection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectorySelectionState {
    None,
    Partial,
    Direct,
    All,
}

impl DirectorySelectionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Partial => "partial",
            Self::Direct => "direct",
            Self::All => "all",
        }
    }
}

/// `bravaisHomeModels.ts`: `BravaisDirectoryRow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisDirectoryRow {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub depth: usize,
    pub selection: DirectorySelectionState,
    pub selectable: bool,
    pub expandable: bool,
    pub expanded: bool,
    pub node_id: Option<String>,
    pub ignored: bool,
    pub root_path: Option<String>,
    pub ignored_path: Option<String>,
}

/// `bravaisHomeProjection.ts`: `BravaisDirectoryRowTarget`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisDirectoryRowTarget {
    pub ids: Vec<String>,
    pub selected: bool,
}

fn normalize_dir_path(path: &str) -> String {
    path.replace('\\', "/")
        .trim_matches('/')
        .to_lowercase()
}

fn normalize_item_path(item: &LibraryDirectoryItemInput) -> String {
    let raw = item
        .path
        .as_deref()
        .filter(|p| !p.is_empty())
        .unwrap_or(&item.name);
    normalize_dir_path(raw)
}

/// `core/directory/directorySearch.ts`: `matchesDirectorySearch`.
pub fn matches_directory_search(
    name: &str,
    path: Option<&str>,
    description: Option<&str>,
    summary: Option<&str>,
    query: &str,
) -> bool {
    let lower_query = query.trim().to_lowercase();
    let terms: Vec<&str> = lower_query.split_whitespace().collect();
    if terms.is_empty() {
        return true;
    }
    let mut parts = Vec::new();
    if !name.is_empty() {
        parts.push(name);
    }
    if let Some(p) = path && !p.is_empty() {
        parts.push(p);
    }
    if let Some(d) = description && !d.is_empty() {
        parts.push(d);
    }
    if let Some(s) = summary && !s.is_empty() {
        parts.push(s);
    }
    let searchable = parts.join(" ").to_lowercase();
    terms.iter().all(|term| searchable.contains(term))
}

fn filter_directory_trees_by_items(
    roots: &[LibraryDirectoryNode],
    items: &[LibraryDirectoryItemInput],
    query: &str,
) -> Vec<LibraryDirectoryNode> {
    let item_paths: Vec<String> = items.iter().map(normalize_item_path).collect();
    fn filter_node(
        node: &LibraryDirectoryNode,
        item_paths: &[String],
        query: &str,
    ) -> Option<LibraryDirectoryNode> {
        let node_path = normalize_dir_path(&node.path);
        let prefix = format!("{node_path}/");
        let children: Vec<LibraryDirectoryNode> = node
            .children
            .iter()
            .filter_map(|c| filter_node(c, item_paths, query))
            .collect();
        let is_context_or_match = item_paths
            .iter()
            .any(|p| p == &node_path || p.starts_with(&prefix));
        let matches_ignored = node.ignored
            && !query.trim().is_empty()
            && matches_directory_search(&node.name, Some(&node.path), None, None, query);
        if is_context_or_match || matches_ignored || !children.is_empty() {
            let mut copy = node.clone();
            copy.children = children;
            Some(copy)
        } else {
            None
        }
    }
    roots
        .iter()
        .filter_map(|r| filter_node(r, &item_paths, query))
        .collect()
}

fn compact_directory_trees(roots: &[LibraryDirectoryNode]) -> Vec<LibraryDirectoryNode> {
    fn compact_node(
        source: &LibraryDirectoryNode,
        visual_depth: usize,
        preserve_node: bool,
    ) -> LibraryDirectoryNode {
        let mut terminal = source;
        let mut names = vec![source.name.clone()];
        if !preserve_node {
            while !terminal.ignored
                && terminal.direct_track_count == 0
                && terminal.children.len() == 1
                && !terminal.children[0].ignored
            {
                terminal = &terminal.children[0];
                names.push(terminal.name.clone());
            }
        }
        LibraryDirectoryNode {
            id: terminal.id.clone(),
            name: names.join(" / "),
            path: terminal.path.clone(),
            root_path: terminal.root_path.clone(),
            depth: visual_depth,
            direct_track_count: terminal.direct_track_count,
            total_track_count: terminal.total_track_count,
            ignored: terminal.ignored,
            children: terminal
                .children
                .iter()
                .map(|c| compact_node(c, visual_depth + 1, false))
                .collect(),
        }
    }
    roots.iter().map(|r| compact_node(r, 0, true)).collect()
}

fn collect_directory_node_ids(nodes: &[LibraryDirectoryNode], into: &mut Vec<String>) {
    for node in nodes {
        into.push(node.id.clone());
        collect_directory_node_ids(&node.children, into);
    }
}

fn flatten_expanded_directory_nodes<'a>(
    roots: &'a [LibraryDirectoryNode],
    expanded_ids: &std::collections::HashSet<String>,
) -> Vec<&'a LibraryDirectoryNode> {
    let mut out = Vec::new();
    fn visit<'a>(
        node: &'a LibraryDirectoryNode,
        expanded_ids: &std::collections::HashSet<String>,
        out: &mut Vec<&'a LibraryDirectoryNode>,
    ) {
        out.push(node);
        if !expanded_ids.contains(&node.id) {
            return;
        }
        for child in &node.children {
            visit(child, expanded_ids, out);
        }
    }
    for root in roots {
        visit(root, expanded_ids, &mut out);
    }
    out
}

struct NodeSelection {
    item_ids: Vec<String>,
    direct_item_ids: Vec<String>,
    selected_count: usize,
    state: DirectorySelectionState,
}

fn resolve_directory_node_selection(
    node_path: &str,
    display_items: &[LibraryDirectoryItemInput],
    selected_ids: &std::collections::HashSet<String>,
) -> NodeSelection {
    let normalized = normalize_dir_path(node_path);
    let prefix = format!("{normalized}/");
    let item_ids: Vec<String> = display_items
        .iter()
        .filter(|item| {
            let p = normalize_item_path(item);
            p == normalized || p.starts_with(&prefix)
        })
        .map(|item| item.id.clone())
        .collect();
    let direct_item_ids: Vec<String> = display_items
        .iter()
        .filter(|item| normalize_item_path(item) == normalized)
        .map(|item| item.id.clone())
        .collect();
    let selected_count = item_ids
        .iter()
        .filter(|id| selected_ids.contains(id.as_str()))
        .count();
    let direct_selected_count = direct_item_ids
        .iter()
        .filter(|id| selected_ids.contains(id.as_str()))
        .count();
    let has_only_direct = !direct_item_ids.is_empty()
        && direct_selected_count == direct_item_ids.len()
        && selected_count == direct_selected_count;
    let state = if selected_count == 0 {
        DirectorySelectionState::None
    } else if selected_count == item_ids.len() {
        DirectorySelectionState::All
    } else if has_only_direct {
        DirectorySelectionState::Direct
    } else {
        DirectorySelectionState::Partial
    };
    NodeSelection {
        item_ids,
        direct_item_ids,
        selected_count,
        state,
    }
}

fn row_selection_target(selection: &NodeSelection) -> BravaisDirectoryRowTarget {
    if selection.state == DirectorySelectionState::All {
        return BravaisDirectoryRowTarget {
            ids: selection.item_ids.clone(),
            selected: false,
        };
    }
    if selection.state == DirectorySelectionState::None
        && !selection.direct_item_ids.is_empty()
        && selection.direct_item_ids.len() < selection.item_ids.len()
    {
        return BravaisDirectoryRowTarget {
            ids: selection.direct_item_ids.clone(),
            selected: true,
        };
    }
    BravaisDirectoryRowTarget {
        ids: selection.item_ids.clone(),
        selected: true,
    }
}

/// `bravaisHomeProjection.ts`: `projectDirectoryRows`.
#[allow(clippy::too_many_arguments)]
pub fn project_directory_rows(
    display_items: &[LibraryDirectoryItemInput],
    trees: Option<&[LibraryDirectoryNode]>,
    query: &str,
    collapsed_ids: &std::collections::HashSet<String>,
    selected_ids: &std::collections::HashSet<String>,
    ignored_label: &str,
    direct_label: impl Fn(u64) -> String,
    selection_label: impl Fn(usize, usize) -> String,
    tracks_label: impl Fn(u64) -> String,
) -> (
    Vec<BravaisDirectoryRow>,
    std::collections::HashMap<String, BravaisDirectoryRowTarget>,
) {
    let mut targets = std::collections::HashMap::new();
    let make_flat = |item: &LibraryDirectoryItemInput,
                     targets: &mut std::collections::HashMap<String, BravaisDirectoryRowTarget>| {
        let key = format!("item:{}", item.id);
        let selected = selected_ids.contains(&item.id);
        targets.insert(
            key.clone(),
            BravaisDirectoryRowTarget {
                ids: vec![item.id.clone()],
                selected: !selected,
            },
        );
        let detail = match item.track_count {
            Some(tc) => tracks_label(tc),
            None => item.description.clone().unwrap_or_default(),
        };
        BravaisDirectoryRow {
            key,
            label: item.name.clone(),
            detail,
            depth: 0,
            selection: if selected {
                DirectorySelectionState::All
            } else {
                DirectorySelectionState::None
            },
            selectable: true,
            expandable: false,
            expanded: false,
            node_id: None,
            ignored: false,
            root_path: None,
            ignored_path: None,
        }
    };

    let Some(trees) = trees.filter(|t| !t.is_empty()) else {
        let rows = display_items
            .iter()
            .map(|item| make_flat(item, &mut targets))
            .collect();
        return (rows, targets);
    };

    let visible_trees = if !query.trim().is_empty() {
        filter_directory_trees_by_items(trees, display_items, query)
    } else {
        trees.to_vec()
    };
    let compacted = compact_directory_trees(&visible_trees);
    let mut all_ids = Vec::new();
    collect_directory_node_ids(&compacted, &mut all_ids);
    let all_ids_set: std::collections::HashSet<String> = all_ids.iter().cloned().collect();
    let expanded_set: std::collections::HashSet<String> = all_ids
        .into_iter()
        .filter(|id| !collapsed_ids.contains(id))
        .collect();
    let nodes = flatten_expanded_directory_nodes(&compacted, &expanded_set);

    let mut items_by_path: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for (idx, item) in display_items.iter().enumerate() {
        if let Some(ref p) = item.path && !p.is_empty() && !item.is_virtual {
            items_by_path.insert(normalize_dir_path(p), idx);
        }
    }

    let mut matched: std::collections::HashSet<usize> = std::collections::HashSet::new();
    for node in flatten_expanded_directory_nodes(&compacted, &all_ids_set) {
        if let Some(&idx) = items_by_path.get(&normalize_dir_path(&node.path)) {
            matched.insert(idx);
        }
    }

    let mut rows = Vec::new();
    for (idx, item) in display_items.iter().enumerate() {
        if !matched.contains(&idx) {
            rows.push(make_flat(item, &mut targets));
        }
    }

    for node in nodes {
        let item_idx = items_by_path.get(&normalize_dir_path(&node.path)).copied();
        let key = match item_idx {
            Some(idx) => format!("item:{}", display_items[idx].id),
            None => format!("node:{}", node.id),
        };
        let expandable = !node.children.is_empty();
        let expanded = expandable && expanded_set.contains(&node.id);
        let selection = resolve_directory_node_selection(&node.path, display_items, selected_ids);
        targets.insert(key.clone(), row_selection_target(&selection));
        let detail = if node.ignored {
            ignored_label.to_string()
        } else if selection.state == DirectorySelectionState::Direct {
            direct_label(node.direct_track_count)
        } else if !selection.item_ids.is_empty() && selection.selected_count > 0 {
            selection_label(selection.selected_count, selection.item_ids.len())
        } else {
            tracks_label(node.total_track_count)
        };
        rows.push(BravaisDirectoryRow {
            key,
            label: node.name.clone(),
            detail,
            depth: node.depth,
            selection: selection.state,
            selectable: !selection.item_ids.is_empty(),
            expandable,
            expanded,
            node_id: Some(node.id.clone()),
            ignored: node.ignored,
            root_path: if node.depth == 0 && !node.ignored {
                node.root_path.clone()
            } else {
                None
            },
            ignored_path: if node.ignored {
                Some(node.path.clone())
            } else {
                None
            },
        });
    }

    (rows, targets)
}

/// `bravaisHomeProjection.ts`: `resolveSelectAllState`.
pub fn resolve_select_all_state(
    selected_count: usize,
    display_count: usize,
) -> DirectorySelectionState {
    if selected_count == 0 {
        DirectorySelectionState::None
    } else if selected_count >= display_count {
        DirectorySelectionState::All
    } else {
        DirectorySelectionState::Partial
    }
}

/// `core/home/homeSources.ts`: `cycleIndex`.
pub fn cycle_index<T>(
    items: &[T],
    current: Option<usize>,
    delta: i32,
    enabled: impl Fn(&T) -> bool,
) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let start: i64 = match current {
        Some(c) => c as i64,
        None => {
            if delta == 1 {
                -1
            } else {
                n as i64
            }
        }
    };
    let n_i64 = n as i64;
    let delta_i64 = delta as i64;
    for step in 1..=n_i64 {
        let idx = (((start + delta_i64 * step) % n_i64) + n_i64) % n_i64;
        let idx_u = idx as usize;
        if enabled(&items[idx_u]) {
            return Some(idx_u);
        }
    }
    None
}

/// Input tab descriptor for `cycle_home_tab` and `cycle_home_seam_tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeTabInput {
    pub key: String,
    pub disabled_reason: Option<String>,
}

/// `bravaisHomeProjection.ts`: `cycleHomeTab`.
pub fn cycle_home_tab(tabs: &[HomeTabInput], active: &str, delta: i32) -> Option<String> {
    let current = tabs.iter().position(|t| t.key == active);
    let idx = cycle_index(tabs, current, delta, |tab| {
        tab.disabled_reason.as_deref().unwrap_or("").is_empty()
    })?;
    if tabs[idx].key == active {
        None
    } else {
        Some(tabs[idx].key.clone())
    }
}

/// `bravaisLayer.ts`: `BravaisSeamTab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisSeamTab {
    pub key: String,
    pub label: String,
    pub active: bool,
    pub disabled: bool,
    pub title: Option<String>,
}

/// Input group for `project_home_seam_groups`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeGroupViewInput {
    pub key: String,
    pub label: String,
    pub active: bool,
    pub has_target: bool,
    pub disabled_reason: Option<String>,
}

/// Input extra tab for `project_home_seam_groups` and `cycle_home_seam_tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeExtraTabInput {
    pub id: String,
    pub label: String,
    pub active: bool,
}

/// `bravaisHomeProjection.ts`: `projectHomeSeamGroups`.
pub fn project_home_seam_groups(
    groups: &[HomeGroupViewInput],
    extra_tabs: &[HomeExtraTabInput],
) -> Vec<BravaisSeamTab> {
    let extra_active = extra_tabs.iter().any(|t| t.active);
    let mut out = Vec::with_capacity(groups.len() + extra_tabs.len());
    for g in groups {
        out.push(BravaisSeamTab {
            key: g.key.clone(),
            label: g.label.clone(),
            active: !extra_active && g.active,
            disabled: !g.has_target,
            title: g.disabled_reason.clone().filter(|s| !s.is_empty()),
        });
    }
    for e in extra_tabs {
        out.push(BravaisSeamTab {
            key: e.id.clone(),
            label: e.label.clone(),
            active: e.active,
            disabled: false,
            title: None,
        });
    }
    out
}

/// `bravaisHomeProjection.ts`: `cycleHomeSeamTab`.
pub fn cycle_home_seam_tab(
    tabs: &[HomeTabInput],
    active: &str,
    extra_tabs: &[HomeExtraTabInput],
    delta: i32,
) -> Option<String> {
    let mut combined: Vec<HomeTabInput> = Vec::with_capacity(tabs.len() + extra_tabs.len());
    combined.extend(tabs.iter().cloned());
    for e in extra_tabs {
        combined.push(HomeTabInput {
            key: e.id.clone(),
            disabled_reason: None,
        });
    }
    let current = extra_tabs
        .iter()
        .find(|e| e.active)
        .map(|e| e.id.as_str())
        .unwrap_or(active);
    cycle_home_tab(&combined, current, delta)
}

// ============================================================================
// Remaining Bravais Pure Helpers:
// - bravaisSeamQuickCells.ts
// - bravaisSeamTabLabels.ts
// - bravaisSeamTitleClick.ts
// - bravaisFormModel.ts
// - bravaisEmptyWallHint.ts
// - bravaisDeleteSession.ts
// - bravaisDisplayUpdate.ts
// - bravaisSeamMotion.ts (constants)
// - useBravaisSeamTabsFit.ts (resolveSeamTabsFit)
// - useBravaisSeamRowFit.ts (resolveSeamRowFit)
// - useBravaisPlayerSafeArea.ts (pure inset math)
// - bravaisExploreProjection.ts
// ============================================================================

/// `bravaisSeamQuickCells.ts`: `BravaisQuickCandidate`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisQuickCandidate {
    pub id: String,
    pub priority: Option<f64>,
}

/// `bravaisSeamQuickCells.ts`: `BravaisQuickPlan`.
#[derive(Debug, Clone, PartialEq)]
pub struct BravaisQuickPlan<T> {
    pub promoted: Vec<T>,
    pub rest: Vec<T>,
    pub more: bool,
}

/// `bravaisSeamQuickCells.ts`: `quickPriority`.
pub fn quick_priority(id: &str) -> Option<f64> {
    match id {
        "add-to-playlist" => Some(0.0),
        "collect-scratchpad" => Some(1.0),
        "save-to-folia" | "refresh-from-origin" => Some(1.5),
        "rename" => Some(2.0),
        "set-cover" => Some(3.0),
        "resync-folder" | "resync-all-folders" | "reload" => Some(4.0),
        "edit-entity" => Some(5.0),
        "export-playlist" => Some(6.0),
        "organize-song-info" => Some(7.0),
        "directory" => Some(0.0),
        "home-import-folder" => Some(1.0),
        "home-refresh-folders" | "refresh-navidrome" | "refresh-explore" => Some(2.0),
        "home-import-playlist" => Some(3.0),
        "home-folia-new-playlist" => Some(1.0),
        "home-folia-reorder-playlists" => Some(2.0),
        "home-folia-import-playlist" => Some(3.0),
        "home-folia-open-scratchpad" => Some(4.0),
        _ => None,
    }
}

/// `bravaisSeamQuickCells.ts`: `pickQuickCells`.
pub fn pick_quick_cells(
    items: &[BravaisQuickCandidate],
    count: isize,
) -> (Vec<BravaisQuickCandidate>, Vec<BravaisQuickCandidate>) {
    let mut indexed: Vec<(usize, &BravaisQuickCandidate)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.priority.is_some())
        .collect();
    indexed.sort_by(|(ia, a), (ib, b)| {
        let pa = a.priority.unwrap_or(0.0);
        let pb = b.priority.unwrap_or(0.0);
        pa.total_cmp(&pb).then_with(|| ia.cmp(ib))
    });
    let take_n = count.max(0) as usize;
    let promoted: Vec<BravaisQuickCandidate> = indexed
        .into_iter()
        .take(take_n)
        .map(|(_, item)| item.clone())
        .collect();
    let taken: std::collections::HashSet<&str> =
        promoted.iter().map(|item| item.id.as_str()).collect();
    let rest: Vec<BravaisQuickCandidate> = items
        .iter()
        .filter(|item| !taken.contains(item.id.as_str()))
        .cloned()
        .collect();
    (promoted, rest)
}

/// `bravaisSeamQuickCells.ts`: `planQuickCells`.
pub fn plan_quick_cells(
    items: &[BravaisQuickCandidate],
    slots: Option<usize>,
    fixed: usize,
    extra_menu: bool,
) -> BravaisQuickPlan<BravaisQuickCandidate> {
    let promotable = items.iter().filter(|item| item.priority.is_some()).count();
    let Some(slots) = slots else {
        let (promoted, rest) = pick_quick_cells(items, promotable as isize);
        let more = !rest.is_empty() || extra_menu;
        return BravaisQuickPlan {
            promoted,
            rest,
            more,
        };
    };
    let free = slots.saturating_sub(fixed);
    if !extra_menu && promotable == items.len() && promotable <= free {
        let (promoted, rest) = pick_quick_cells(items, promotable as isize);
        return BravaisQuickPlan {
            promoted,
            rest,
            more: false,
        };
    }
    let (promoted, rest) = pick_quick_cells(items, free as isize - 1);
    let more = !rest.is_empty() || extra_menu;
    BravaisQuickPlan {
        promoted,
        rest,
        more,
    }
}

/// `bravaisSeamQuickCells.ts`: `quickSlotsForWidth`.
pub fn quick_slots_for_width(width: f64, cell: f64, gap: f64) -> usize {
    if cell <= 0.0 {
        return 0;
    }
    let raw = ((width + gap) / (cell + gap) + 1e-6).floor();
    if raw <= 0.0 || !raw.is_finite() {
        0
    } else {
        raw as usize
    }
}

fn upper_initial(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out: String = first.to_uppercase().collect();
    out.push_str(chars.as_str());
    out
}

/// `bravaisSeamTabLabels.ts`: `abbreviateSeamTabLabel`.
pub fn abbreviate_seam_tab_label(label: &str, length: usize) -> String {
    let leading: String = label.trim().chars().take(length).collect();
    upper_initial(&leading)
}

fn disambiguate_tab_labels(labels: &[&str]) -> Vec<String> {
    let all: Vec<Vec<char>> = labels.iter().map(|s| s.trim().chars().collect()).collect();
    let longest = all.iter().map(Vec::len).max().unwrap_or(0);
    for pos in 1..longest {
        let shorts: Vec<String> = all
            .iter()
            .map(|chars| {
                let mut s = String::new();
                if let Some(&c0) = chars.first() {
                    s.push(c0);
                }
                if let Some(&cp) = chars.get(pos) {
                    s.push(cp);
                }
                s
            })
            .collect();
        let unique: std::collections::HashSet<String> =
            shorts.iter().map(|s| s.to_lowercase()).collect();
        if unique.len() == shorts.len() {
            return shorts.iter().map(|s| upper_initial(s)).collect();
        }
    }
    labels
        .iter()
        .map(|s| abbreviate_seam_tab_label(s, 2))
        .collect()
}

/// `bravaisSeamTabLabels.ts`: `abbreviateSeamTabLabels`.
pub fn abbreviate_seam_tab_labels(labels: &[&str]) -> Vec<String> {
    let mut shorts: Vec<String> = labels
        .iter()
        .map(|s| abbreviate_seam_tab_label(s, 1))
        .collect();
    let mut groups: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::new();
    for (idx, short) in shorts.iter().enumerate() {
        groups.entry(short.clone()).or_default().push(idx);
    }
    for indexes in groups.values() {
        if indexes.len() < 2 {
            continue;
        }
        let subset: Vec<&str> = indexes.iter().map(|&i| labels[i]).collect();
        let resolved = disambiguate_tab_labels(&subset);
        for (&idx, res) in indexes.iter().zip(resolved.into_iter()) {
            shorts[idx] = res;
        }
    }
    shorts
}

/// `bravaisSeamTitleClick.ts`: `BRAVAIS_SEAM_TITLE_DRAG_PX`.
pub const BRAVAIS_SEAM_TITLE_DRAG_PX: f64 = 4.0;

/// `bravaisSeamTitleClick.ts`: `shouldToggleSeamFromTitle`.
pub fn should_toggle_seam_from_title(
    detail: i32,
    down: Option<(f64, f64)>,
    at: (f64, f64),
    has_selection: bool,
) -> bool {
    if detail == 0 {
        return true;
    }
    if has_selection {
        return false;
    }
    let Some((dx, dy)) = down else {
        return true;
    };
    (at.0 - dx).hypot(at.1 - dy) <= BRAVAIS_SEAM_TITLE_DRAG_PX
}

/// `bravaisFormModel.ts`: `BravaisPlaylistScope`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BravaisPlaylistScope {
    Entry(String),
    Collection,
}

/// `bravaisFormModel.ts`: `BravaisFormState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BravaisFormState {
    Rename {
        initial: String,
        error: Option<String>,
    },
    ConfirmDelete {
        error: Option<String>,
    },
    PickPlaylist {
        scope: BravaisPlaylistScope,
        creating: bool,
        error: Option<String>,
    },
    PickDailyStyle {
        error: Option<String>,
    },
}

/// `bravaisFormModel.ts`: `BravaisFormEvent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BravaisFormEvent {
    OpenRename {
        initial: String,
    },
    OpenDelete,
    OpenPick {
        scope: BravaisPlaylistScope,
    },
    OpenDailyStyle,
    StartCreate,
    Cancel,
    Result {
        ok: bool,
        busy: bool,
        message: Option<String>,
        error_text: Option<String>,
    },
}

/// `bravaisFormModel.ts`: `reduceBravaisForm`.
pub fn reduce_bravais_form(
    state: Option<BravaisFormState>,
    event: BravaisFormEvent,
) -> Option<BravaisFormState> {
    match event {
        BravaisFormEvent::OpenRename { initial } => Some(BravaisFormState::Rename {
            initial,
            error: None,
        }),
        BravaisFormEvent::OpenDelete => Some(BravaisFormState::ConfirmDelete { error: None }),
        BravaisFormEvent::OpenPick { scope } => Some(BravaisFormState::PickPlaylist {
            scope,
            creating: false,
            error: None,
        }),
        BravaisFormEvent::OpenDailyStyle => Some(BravaisFormState::PickDailyStyle { error: None }),
        BravaisFormEvent::StartCreate => match state {
            Some(BravaisFormState::PickPlaylist { scope, .. }) => {
                Some(BravaisFormState::PickPlaylist {
                    scope,
                    creating: true,
                    error: None,
                })
            }
            other => other,
        },
        BravaisFormEvent::Cancel => match state {
            Some(BravaisFormState::PickPlaylist {
                scope,
                creating: true,
                ..
            }) => Some(BravaisFormState::PickPlaylist {
                scope,
                creating: false,
                error: None,
            }),
            _ => None,
        },
        BravaisFormEvent::Result {
            ok,
            busy,
            message,
            error_text,
        } => {
            let cur = state?;
            if ok {
                return None;
            }
            if busy {
                return Some(cur);
            }
            let err = error_text.or(message);
            Some(match cur {
                BravaisFormState::Rename { initial, .. } => {
                    BravaisFormState::Rename { initial, error: err }
                }
                BravaisFormState::ConfirmDelete { .. } => {
                    BravaisFormState::ConfirmDelete { error: err }
                }
                BravaisFormState::PickPlaylist {
                    scope, creating, ..
                } => BravaisFormState::PickPlaylist {
                    scope,
                    creating,
                    error: err,
                },
                BravaisFormState::PickDailyStyle { .. } => {
                    BravaisFormState::PickDailyStyle { error: err }
                }
            })
        }
    }
}

/// `bravaisFormModel.ts`: `hasOpenForm`.
pub fn has_open_form(state: &Option<BravaisFormState>) -> bool {
    state.is_some()
}

/// `bravaisEmptyWallHint.ts`: `onlineWallHint` — which wall-hint copy an
/// unauthenticated online source gets, as i18n keys plus interpolation
/// inputs. `account_view` is the source's account view; hints exist only
/// for `guest`. Relogin-expired sources get the relogin variant; the body
/// key depends on whether a usable local tab exists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallHintKeys {
    pub title_key: &'static str,
    pub body_key: &'static str,
    /// `connect` interpolates to `libraryBravaisHome.connect` in all bodies.
    /// `provider`/`local` are the other interpolation inputs when present.
    pub uses_provider: bool,
    pub uses_local: bool,
}

pub fn online_wall_hint_keys(account_view: &str, needs_relogin: bool, has_local_tab: bool) -> Option<WallHintKeys> {
    if account_view != "guest" {
        return None;
    }
    if needs_relogin {
        return Some(WallHintKeys {
            title_key: "libraryBravaisHome.wallHint.reloginTitle",
            body_key: "libraryBravaisHome.wallHint.reloginBody",
            uses_provider: true,
            uses_local: false,
        });
    }
    Some(WallHintKeys {
        title_key: "libraryBravaisHome.wallHint.guestTitle",
        body_key: if has_local_tab {
            "libraryBravaisHome.wallHint.guestBodyWithLocal"
        } else {
            "libraryBravaisHome.wallHint.guestBody"
        },
        uses_provider: false,
        uses_local: has_local_tab,
    })
}

/// `bravaisEmptyWallHint.ts`: `localWallHint` — the empty local library
/// hint. The body (which names the import action) exists only when the
/// seam menu can import.
pub fn local_wall_hint_keys(can_import: bool) -> (&'static str, Option<&'static str>) {
    (
        "libraryBravaisHome.wallHint.localTitle",
        if can_import { Some("libraryBravaisHome.wallHint.localBody") } else { None },
    )
}

/// `bravaisEmptyWallHint.ts`: `availableLocalTabLabel`.
pub fn available_local_tab_label(tabs: &[BravaisSeamTab]) -> Option<String> {
    tabs.iter()
        .find(|tab| tab.key == "local" && !tab.disabled)
        .map(|tab| tab.label.clone())
}

/// `bravaisDeleteSession.ts`: `BravaisDeleteSession`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BravaisDeleteSession {
    pub active: bool,
    pub panel_was_open: bool,
    pub removed: Vec<String>,
    pub undone: Vec<String>,
    pub committing: Vec<Vec<String>>,
}

/// `bravaisDeleteSession.ts`: `hiddenDeleteKeys`.
pub fn hidden_delete_keys(session: &BravaisDeleteSession) -> std::collections::HashSet<String> {
    let mut set = std::collections::HashSet::new();
    for k in &session.removed {
        set.insert(k.clone());
    }
    for batch in &session.committing {
        for k in batch {
            set.insert(k.clone());
        }
    }
    set
}

/// `bravaisDeleteSession.ts`: `enterDeleteSession`.
pub fn enter_delete_session(
    session: &BravaisDeleteSession,
    panel_was_open: bool,
) -> BravaisDeleteSession {
    if session.active {
        return session.clone();
    }
    BravaisDeleteSession {
        active: true,
        panel_was_open,
        removed: Vec::new(),
        undone: Vec::new(),
        committing: session.committing.clone(),
    }
}

/// `bravaisDeleteSession.ts`: `removeInDeleteSession`.
pub fn remove_in_delete_session(
    session: &BravaisDeleteSession,
    key: &str,
) -> BravaisDeleteSession {
    if !session.active || hidden_delete_keys(session).contains(key) {
        return session.clone();
    }
    let mut next = session.clone();
    next.removed.push(key.to_string());
    next.undone.clear();
    next
}

/// `bravaisDeleteSession.ts`: `undoDeleteSession`.
pub fn undo_delete_session(session: &BravaisDeleteSession) -> BravaisDeleteSession {
    if !session.active {
        return session.clone();
    }
    let mut next = session.clone();
    if let Some(last) = next.removed.pop() {
        next.undone.push(last);
    }
    next
}

/// `bravaisDeleteSession.ts`: `redoDeleteSession`.
pub fn redo_delete_session(session: &BravaisDeleteSession) -> BravaisDeleteSession {
    if !session.active {
        return session.clone();
    }
    let mut next = session.clone();
    if let Some(item) = next.undone.pop() {
        next.removed.push(item);
    }
    next
}

/// `bravaisDeleteSession.ts`: `exitDeleteSession`.
pub fn exit_delete_session(session: &BravaisDeleteSession) -> (BravaisDeleteSession, Vec<String>) {
    if !session.active {
        return (session.clone(), Vec::new());
    }
    let batch = session.removed.clone();
    let mut committing = session.committing.clone();
    if !batch.is_empty() {
        committing.push(batch.clone());
    }
    (
        BravaisDeleteSession {
            active: false,
            panel_was_open: false,
            removed: Vec::new(),
            undone: Vec::new(),
            committing,
        },
        batch,
    )
}

/// `bravaisDeleteSession.ts`: `settleDeleteBatch`.
pub fn settle_delete_batch(
    session: &BravaisDeleteSession,
    batch: &[String],
) -> BravaisDeleteSession {
    let Some(idx) = session.committing.iter().position(|b| b.as_slice() == batch) else {
        return session.clone();
    };
    let mut next = session.clone();
    next.committing.remove(idx);
    next
}

/// `bravaisDisplayUpdate.ts`: `BravaisDataUpdate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BravaisDataUpdate {
    Refresh,
    Filter,
    Removal(std::collections::HashSet<String>),
    Update,
}

/// `bravaisDisplayUpdate.ts`: `decideDataUpdate` (value-based comparison for Rust).
#[allow(clippy::too_many_arguments)]
pub fn decide_data_update(
    prev_keys: &[String],
    prev_mode: BravaisWallMode,
    prev_period: usize,
    prev_plan: usize,
    prev_filter_key: &str,
    next_keys: &[String],
    next_mode: BravaisWallMode,
    next_period: usize,
    next_plan: usize,
    next_filter_key: &str,
) -> BravaisDataUpdate {
    let same_wall =
        prev_period == next_period && prev_plan == next_plan && prev_filter_key == next_filter_key;
    if prev_keys == next_keys && prev_mode == next_mode && same_wall {
        return BravaisDataUpdate::Refresh;
    }
    if prev_mode != next_mode || prev_filter_key != next_filter_key {
        return BravaisDataUpdate::Filter;
    }
    if let Some(removed) = detect_removed_entries(prev_keys, next_keys) {
        return BravaisDataUpdate::Removal(removed);
    }
    BravaisDataUpdate::Update
}

/// `bravaisSeamMotion.ts`: constants & motion enums.
pub const BRAVAIS_SEAM_FLIP_PERSPECTIVE_PX: f64 = 1400.0;
pub const BRAVAIS_SEAM_FLIP_IN_EASING_BEZIER: [f64; 4] = [0.2, 0.7, 0.25, 1.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSeamFlipAxis {
    X,
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSeamFlipPhase {
    FlipOut,
    FlipIn,
    FadeOut,
    FadeIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisPopAnchor {
    Below,
    Above,
}

/// `useBravaisSeamTabsFit.ts`: `BravaisSeamHeadLevel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisSeamHeadLevel {
    Titled,
    Untitled,
    Short,
}

impl BravaisSeamHeadLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Titled => "titled",
            Self::Untitled => "untitled",
            Self::Short => "short",
        }
    }
}

/// `useBravaisSeamTabsFit.ts`: `BRAVAIS_PAGE_TOOLS_GAP`.
pub const BRAVAIS_PAGE_TOOLS_GAP: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BravaisSeamTabsFitResult {
    pub level: BravaisSeamHeadLevel,
    pub shortcuts: bool,
    pub page_rows: usize,
}

/// `useBravaisSeamTabsFit.ts`: `resolveSeamTabsFit`.
pub fn resolve_seam_tabs_fit(
    available: f64,
    pad: f64,
    titled_head: f64,
    bare_head: f64,
    with_shortcuts: f64,
    without_shortcuts: f64,
    page_heights: &[f64],
) -> BravaisSeamTabsFitResult {
    let max = page_heights.len().saturating_sub(1);
    let fits = |head: f64, middle: f64, rows: usize| {
        head + pad + middle + page_heights.get(rows).copied().unwrap_or(0.0) <= available
    };
    if fits(titled_head, with_shortcuts, max) {
        return BravaisSeamTabsFitResult {
            level: BravaisSeamHeadLevel::Titled,
            shortcuts: true,
            page_rows: max,
        };
    }
    let min_with_shortcuts = max.min(1);
    for rows in (min_with_shortcuts..=max).rev() {
        if fits(bare_head, with_shortcuts, rows) {
            return BravaisSeamTabsFitResult {
                level: BravaisSeamHeadLevel::Untitled,
                shortcuts: true,
                page_rows: rows,
            };
        }
    }
    for rows in (0..=max).rev() {
        if fits(bare_head, without_shortcuts, rows) {
            return BravaisSeamTabsFitResult {
                level: BravaisSeamHeadLevel::Untitled,
                shortcuts: false,
                page_rows: rows,
            };
        }
    }
    BravaisSeamTabsFitResult {
        level: BravaisSeamHeadLevel::Short,
        shortcuts: false,
        page_rows: 0,
    }
}

/// `useBravaisSeamRowFit.ts`: `BravaisSeamRowWidths`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BravaisSeamRowWidths {
    pub titled: f64,
    pub untitled: f64,
    pub no_shortcuts: f64,
    pub short: f64,
}

/// `useBravaisSeamRowFit.ts`: `BravaisSeamRowFit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BravaisSeamRowFit {
    pub level: BravaisSeamHeadLevel,
    pub shortcuts: bool,
    pub account_compact: bool,
    pub page_rows: usize,
    pub overflowing: bool,
}

/// `useBravaisSeamRowFit.ts`: `resolveSeamRowFit`.
pub fn resolve_seam_row_fit(
    available: f64,
    extras: f64,
    nav: BravaisSeamRowWidths,
    account_full: f64,
    account_compact: f64,
    page_widths: &[f64],
) -> BravaisSeamRowFit {
    let max = page_widths.len().saturating_sub(1);
    let fits = |width: f64, account_width: f64, cells: usize| {
        width + extras + account_width + page_widths.get(cells).copied().unwrap_or(0.0)
            <= available + 0.5
    };
    if fits(nav.titled, account_full, max) {
        return BravaisSeamRowFit {
            level: BravaisSeamHeadLevel::Titled,
            shortcuts: true,
            account_compact: false,
            page_rows: max,
            overflowing: false,
        };
    }
    if fits(nav.untitled, account_full, max) {
        return BravaisSeamRowFit {
            level: BravaisSeamHeadLevel::Untitled,
            shortcuts: true,
            account_compact: false,
            page_rows: max,
            overflowing: false,
        };
    }
    if fits(nav.no_shortcuts, account_full, max) {
        return BravaisSeamRowFit {
            level: BravaisSeamHeadLevel::Untitled,
            shortcuts: false,
            account_compact: false,
            page_rows: max,
            overflowing: false,
        };
    }
    for cells in (0..=max).rev() {
        if fits(nav.no_shortcuts, account_compact, cells) {
            return BravaisSeamRowFit {
                level: BravaisSeamHeadLevel::Untitled,
                shortcuts: false,
                account_compact: true,
                page_rows: cells,
                overflowing: false,
            };
        }
    }
    BravaisSeamRowFit {
        level: BravaisSeamHeadLevel::Short,
        shortcuts: false,
        account_compact: true,
        page_rows: 0,
        overflowing: !fits(nav.short, account_compact, 0),
    }
}

/// `bravaisConstants.ts`: safe-area bottom constants.
pub const BRAVAIS_SEAM_SAFE_AREA_EXTRA_PX: f64 = 8.0;
pub const BRAVAIS_SEAM_BASE_BOTTOM_PX: f64 = 20.0;

/// `useBravaisPlayerSafeArea.ts`: presence spring parameters and inset math.
pub const BRAVAIS_PLAYER_SAFE_SPRING_STIFFNESS: f64 = 280.0;
pub const BRAVAIS_PLAYER_SAFE_SPRING_DAMPING: f64 = 28.0;

pub fn resolve_bravais_player_safe_bottom(presence: f64, player_bottom_offset_px: f64) -> f64 {
    // resolvePlayerSubtitleBottomFromPresence(offset, 1) = offset + 80 + 8
    let safe = player_bottom_offset_px + 80.0 + 8.0 + BRAVAIS_SEAM_SAFE_AREA_EXTRA_PX;
    BRAVAIS_SEAM_BASE_BOTTOM_PX + presence * (safe - BRAVAIS_SEAM_BASE_BOTTOM_PX)
}

// ============================================================================
// Stage Store (`bravaisStageStore.ts`, `bravaisUiStore.ts`,
// `bravaisHomeUiStore.ts`) + `libraryStage.ts`
// ============================================================================

/// `core/suite/suite.contract.ts`: `LibrarySuiteId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LibrarySuiteId {
    #[default]
    Grid,
    Bravais,
    Tui,
}

impl LibrarySuiteId {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Bravais => "bravais",
            Self::Tui => "tui",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s {
            "grid" => Some(Self::Grid),
            "bravais" => Some(Self::Bravais),
            "tui" => Some(Self::Tui),
            _ => None,
        }
    }
}

/// `core/suite/libraryStage.ts`: `LibraryLayerPresentation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryLayerPresentation {
    pub show_backdrop: bool,
    pub hide_home: bool,
}

/// `core/suite/libraryStage.ts`: `resolveLibraryLayerPresentation`.
pub fn resolve_library_layer_presentation(
    has_open_layer: bool,
    stage_suite_id: Option<LibrarySuiteId>,
    layer_suite_id: LibrarySuiteId,
) -> LibraryLayerPresentation {
    if !has_open_layer {
        return LibraryLayerPresentation {
            show_backdrop: false,
            hide_home: false,
        };
    }
    if stage_suite_id == Some(layer_suite_id) {
        LibraryLayerPresentation {
            show_backdrop: false,
            hide_home: false,
        }
    } else {
        LibraryLayerPresentation {
            show_backdrop: true,
            hide_home: true,
        }
    }
}

/// `bravaisStageStore.ts`: `BravaisLayerSlot`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisLayerSlot {
    Home,
    Top,
}

/// `bravaisStageStore.ts`: `BravaisLayerRegistration`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisLayerRegistration<L> {
    pub token: u64,
    pub layer: L,
}

/// `bravaisStageStore.ts`: `BravaisPendingOrigin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisPendingOrigin {
    pub from_layer_key: String,
    pub slot_key: Option<String>,
}

/// `bravaisStageStore.ts`: `BravaisStageState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisStageState<L> {
    pub home: Option<BravaisLayerRegistration<L>>,
    pub top: Option<BravaisLayerRegistration<L>>,
    pub pending_origin: Option<BravaisPendingOrigin>,
    next_token: u64,
}

impl<L> Default for BravaisStageState<L> {
    fn default() -> Self {
        Self {
            home: None,
            top: None,
            pending_origin: None,
            next_token: 1,
        }
    }
}

impl<L: Clone> BravaisStageState<L> {
    pub fn take_token(&mut self) -> u64 {
        let token = self.next_token;
        self.next_token += 1;
        token
    }

    pub fn register(&mut self, slot: BravaisLayerSlot, token: u64, layer: L) {
        let reg = Some(BravaisLayerRegistration { token, layer });
        match slot {
            BravaisLayerSlot::Home => self.home = reg,
            BravaisLayerSlot::Top => self.top = reg,
        }
    }

    pub fn release(&mut self, slot: BravaisLayerSlot, token: u64) {
        match slot {
            BravaisLayerSlot::Home => {
                if self.home.as_ref().is_some_and(|r| r.token == token) {
                    self.home = None;
                }
            }
            BravaisLayerSlot::Top => {
                if self.top.as_ref().is_some_and(|r| r.token == token) {
                    self.top = None;
                }
            }
        }
    }

    pub fn set_pending_origin(&mut self, origin: Option<BravaisPendingOrigin>) {
        self.pending_origin = origin;
    }

    pub fn take_pending_origin(&mut self, from_layer_key: Option<&str>) -> Option<BravaisPendingOrigin> {
        let origin = self.pending_origin.take()?;
        if from_layer_key == Some(origin.from_layer_key.as_str()) {
            Some(origin)
        } else {
            None
        }
    }
}

/// `bravaisStageStore.ts`: `resolveCurrentLayer`.
pub fn resolve_current_layer<'a, L>(
    depth: usize,
    home: Option<&'a BravaisLayerRegistration<L>>,
    top: Option<&'a BravaisLayerRegistration<L>>,
    previous: Option<&'a L>,
) -> (Option<&'a L>, bool) {
    if depth == 0 {
        return (home.map(|r| &r.layer).or(previous), home.is_some());
    }
    if let Some(t) = top {
        return (Some(&t.layer), true);
    }
    (previous, false)
}

/// `bravaisUiStore.ts`: `BravaisRemovalOrigin`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BravaisRemovalOrigin {
    pub layer_key: String,
    pub slot_key: String,
}

/// `bravaisUiStore.ts`: `BravaisUiState`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BravaisUiState {
    pub panel_for: Option<String>,
    pub linked_key: Option<String>,
    pub wall_hover_key: Option<String>,
    pub filter_editing: bool,
    pub filter_composing: bool,
    pub removal_origin: Option<BravaisRemovalOrigin>,
}

impl BravaisUiState {
    pub fn take_removal_origin(&mut self, layer_key: &str) -> Option<String> {
        let origin = self.removal_origin.take()?;
        if origin.layer_key == layer_key {
            Some(origin.slot_key)
        } else {
            None
        }
    }

    /// `bravaisPanelHistory.ts`: `releasePanelOnLayerChange`.
    pub fn release_panel_on_layer_change(&mut self, is_push: bool, next_layer_key: &str) {
        if is_push {
            return;
        }
        if let Some(ref open) = self.panel_for && open != next_layer_key {
            self.panel_for = None;
        }
    }
}

/// `bravaisHomeUiStore.ts`: `BravaisHomePopover` / `BravaisHomeOpenRequest`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BravaisHomePopover {
    Menu,
}

/// `bravaisHomeUiStore.ts`: `BravaisHomeUiState`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BravaisHomeUiState {
    pub search_open: bool,
    pub open_request: Option<BravaisHomePopover>,
    pub popover: Option<BravaisHomePopover>,
}

impl BravaisHomeUiState {
    pub fn close_popover(&mut self, popover: BravaisHomePopover) {
        if self.popover == Some(popover) {
            self.popover = None;
        }
    }
}







#[cfg(test)]
mod seam_flip_tests {
    use super::seam_flip_angle;

    #[test]
    fn flip_out_runs_zero_to_quarter_turn() {
        let start = seam_flip_angle(0.0).unwrap();
        assert!(start.abs() < 1e-9, "starts upright, got {start}");
        let mid = seam_flip_angle(80.0).unwrap();
        assert!(mid > 0.0 && mid < std::f64::consts::FRAC_PI_2, "mid-out positive below 90deg, got {mid}");
        let edge = seam_flip_angle(159.9).unwrap();
        assert!((edge - std::f64::consts::FRAC_PI_2).abs() < 0.05, "ends edge-on, got {edge}");
    }

    #[test]
    fn flip_in_lands_from_negative_quarter_turn() {
        let edge = seam_flip_angle(161.0).unwrap();
        assert!(edge < 0.0, "flip-in starts negative, got {edge}");
        assert!((edge + std::f64::consts::FRAC_PI_2).abs() < 0.3, "near -90deg at the swap, got {edge}");
        let end = seam_flip_angle(399.9).unwrap();
        assert!(end.abs() < 0.05, "lands upright, got {end}");
    }

    #[test]
    fn settled_flip_returns_none() {
        assert_eq!(seam_flip_angle(400.0), None);
        assert_eq!(seam_flip_angle(1000.0), None);
    }
}
