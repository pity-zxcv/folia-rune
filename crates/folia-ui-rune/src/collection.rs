//! The collection screen assembly: production `grid/collection.rs` structure
//! composed from this crate's widgets.
//!
//! ## Provenance
//!
//! Production structure (the truth this follows):
//!
//! - the hex wall canvas fills the body; cards are the production card face
//!   ([`crate::card`]) at the scroll-driven falloff;
//! - chrome pinned over the canvas: back disc at (24, 22), the title pill
//!   centred at y = 22, the tools column at bottom-right
//!   (viewport − 112, viewport − 124);
//! - the entrance cascade: on first paint cards fly in radially
//!   (`fly_in`/`entrance_travel`), delay capped at .32s, 0.42s travel.
//!
//! Chrome styling is production-verbatim: discs 42×42 radius 21, ink 0.10
//! fill (0.20 hovered — rune springs this), hairline ink 0.12; the pill is
//! padding [8, 20], fill ink 0.09, radius 999, hairline ink 0.10; type sizes
//! 15/13/10.5 as production. Keys are part of the debug-layout contract the
//! app shell relies on: `collection`, `collection_wall`, `collection_back`,
//! `collection_pill`, `collection_tools` — matching how the scene root
//! anchors surfaces for `/api/debug/layout`.

use std::path::PathBuf;
use std::time::Instant;

use rune::{col, el, row, text, Color, El, TextStyle};

use crate::card::grid_position;
use crate::card::hex_transform_with_falloff;
use crate::card::{card, entrance_travel, fly_in, CardColors, CardGeometry, CardTrack};
use crate::cover::grid_view_layout;
use crate::cover::CoverLibrary;
use crate::grid3d_slider::{
    grid3d_card_frame, grid3d_closest_index, grid3d_default_window_range, grid3d_scroll_width,
    grid3d_slider_display_name, grid3d_slider_secondary_text, grid3d_target_scroll_left, resolve_grid3d_wheel_input,
    Grid3DSliderTextItem, DISCRETE_WHEEL_DISTANCE_MULTIPLIER,
};
use crate::hexwall::{card_rect_with_falloff, culled, render_limit, HexWall};

/// One track row the wall shows.
#[derive(Debug, Clone, Default)]
pub struct CollectionTrack {
    pub id: i64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration: f64,
    /// Local cover file (the library cover cache's output), if any.
    pub cover: Option<PathBuf>,
    // --- sort metadata (Electron localSongSorting.ts inputs) ---
    pub file_name: Option<String>,
    pub file_path: Option<String>,
    pub file_last_modified: Option<i64>,
    pub disc_number: Option<u32>,
    pub track_number: Option<u32>,
    // --- filter metadata (Electron SongResult matching inputs) ---
    /// Electron `aliases` — alternative names joined into the search text.
    pub aliases: Vec<String>,
    /// Electron `translatedNames`.
    pub translated_names: Vec<String>,
    /// The account's liked list holds this song (online collections); local rows
    /// answer from the library database instead. Electron rows read the same heart.
    pub liked: bool,
    /// Provider+id for online rows — the removal mutation keys its request by it.
    pub online: Option<(String, String)>,
    // --- bravais describe inputs (upstream SongResult fields the conversion path reads) ---
    /// The artists as upstream's `artists: [{name}]` array carries them — one name per entry.
    pub artists: Vec<String>,
    /// Remote cover address from the platform (upstream `album.coverUrl` / the metadata helper's answer).
    pub cover_url: Option<String>,
    /// Upstream `listenCount` on listening-rank rows.
    pub listen_count: Option<u64>,
}

impl CollectionTrack {
    /// The row the sort comparators read — falls back to the title when no
    /// file name is wired (Electron `getSongName` does the same fallback).
    pub fn sortable(&self) -> crate::sortlist::SortableTrack {
        let file_name = self.file_name.clone().unwrap_or_else(|| self.title.clone());
        crate::sortlist::SortableTrack {
            file_path: self.file_path.clone().unwrap_or_else(|| file_name.clone()),
            file_name,
            file_last_modified: self.file_last_modified,
            disc_number: self.disc_number,
            track_number: self.track_number,
            album_name: self.album.clone(),
            album_entity: None,
        }
    }
}

/// The stand-in's draw state one frame (upstream standInHandover kinds).
pub struct MorphStandInDraw {
    /// Cover/title the stand-in shows.
    pub cover: Option<PathBuf>,
    pub title: Option<String>,
    /// Stand-in opacity multiplier.
    pub opacity: f32,
    /// The stand-in's rotateY while it turns away (upstream `rotate: y 0→90deg`
    /// on cubic-bezier(0.4, 0, 1, 1)); `None` while it stands whole or is gone.
    pub turn_away: Option<f32>,
    /// The hero's rotateY while it turns in (upstream `rotate: y -90→0deg` on
    /// cubic-bezier(0.22, 1, 0.36, 1)); `None` once it stands face-on. Edge-on
    /// angles cull themselves in the renderer, exactly upstream's fill behavior.
    pub hero_turn_in: Option<f32>,
    /// How the hero under it shows: 0 hidden, 1 whole.
    pub hero_reveal: f32,
}

/// The morph carrier as the surface draws it one frame — upstream's
/// transform-sample evaluation collapsed to direct interpolation, valid
/// because rune positions elements absolutely rather than by CSS transform.
pub struct MorphCarrierDraw {
    pub rect: (f32, f32, f32, f32),
    pub radius: f32,
    pub opacity: f32,
    pub cover: Option<PathBuf>,
    pub title: Option<String>,
}

/// One section of the home surface (upstream LOCAL_HOME_SECTIONS row).
pub struct HomeSectionData {
    pub key: String,
    pub label: String,
    pub cards: Vec<HomeCardData>,
}

/// One collection card as the home row renders it — upstream
/// Grid3DSliderItem trimmed to the local surface's fields.
pub struct HomeCardData {
    pub id: String,
    pub name: String,
    /// Secondary line — upstream folder cards show the folder path here,
    /// albums the artist credit (the group description).
    pub secondary: String,
    pub track_count: usize,
    pub cover: Option<PathBuf>,
    pub is_virtual: bool,
    /// Upstream `kindLabel(kind)` — the singular localized type label the
    /// in-tile badge merges with the count (`format_collection_badge`).
    pub kind_label: String,
}

/// What the collection screen reads and mutates on app state.
/// `CoverLibrary` and `HexWall` are implemented alongside — the screen
/// composes both contracts.
pub trait CollectionScreen: HexWall + CoverLibrary {
    fn collection_tracks(&self) -> &[CollectionTrack];
    /// The viewport size in points (the app's window content size — the same
    /// value production reads from canvas bounds).
    fn collection_viewport(&self) -> (f32, f32);
    /// When the collection opened, while the entrance cascade runs.
    fn collection_entered_at(&self) -> Option<Instant>;
    /// The focused card index (hairline emphasis).
    fn collection_focus(&self) -> usize;
    /// Collection name and meta line for the pill.
    fn collection_name(&self) -> &str;
    fn collection_meta(&self) -> &str;
    /// Whether reduced motion is on for the collection surface
    /// (`MotionSurface::CollectionMorph` in production): the cascade becomes
    /// a quick fade.
    fn collection_reduced_motion(&self) -> bool {
        false
    }

    /// Activation: the row's track plays with the display order as the queue
    /// (upstream `onSelectTrack(track, playableTracks)`). Default inert for
    /// surfaces without playback.
    fn collection_activate_track(&mut self, _original_index: usize, _tx: &mut rune::Tx) {}
    /// Upstream's editable-collection surface: rows of an account-owned online playlist
    /// carry the removal affordance.
    /// The subscribe star's standing for the open collection — `Some` where upstream shows
    /// the star (non-owned online playlists), the bool its current standing.
    fn collection_subscribe_state(&self) -> Option<bool> {
        None
    }
    fn collection_toggle_subscribe(&mut self, _tx: &mut rune::Tx) {}
    fn collection_rows_removable(&self) -> bool {
        false
    }
    fn collection_remove_track(&mut self, _original_index: usize, _tx: &mut rune::Tx) {}

    // --- cut-in info panel data (Electron GridView `showCutInPanel`) ---
    /// Local cover file for the collection art, if any.
    fn info_cover(&self) -> Option<&std::path::Path> {
        None
    }
    /// The description body (whitespace-pre-wrap), if any.
    fn info_description(&self) -> Option<&str> {
        None
    }
    /// Track count for the "N songs" line.
    fn info_track_count(&self) -> Option<u64> {
        None
    }
    /// Play count, where the collection carries one.
    fn info_play_count(&self) -> Option<u64> {
        None
    }
    /// Bottom inset: the panel's bottom edge above the player bar
    /// (Electron `useSidePanelBottomPx`).
    fn info_bottom_inset(&self) -> f32 {
        96.0
    }
    /// Localized action labels in upstream panel order. The first row is the
    /// inverted play-all/shuffle split row; the rest are secondary pills.
    fn info_action_labels(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether the cut-in info panel is open, and when it was opened (the
    /// entrance animation's clock). Electron `showCutInPanel`.
    fn collection_info_open(&self) -> bool {
        false
    }
    fn collection_info_opened_at(&self) -> Option<Instant> {
        None
    }
    /// Whether the track side list is open. Electron `showSidePanel`.
    fn collection_list_open(&self) -> bool {
        false
    }
    /// When the side list was last opened — its entrance clock.
    fn collection_list_opened_at(&self) -> Option<Instant> {
        None
    }
    /// The list's sort state — `Some((field, direction))` when this
    /// collection supports local track sorting (which also hides the panel
    /// title and leads the header with the direction button, exactly like
    /// Electron `supportsLocalTrackSorting`).
    fn collection_list_sort(&self) -> Option<(crate::sortlist::SortField, crate::sortlist::SortDirection)> {
        None
    }
    /// The focused row index in the side list (active-row emphasis +
    /// scroll reveal). Electron `listFocusedIndex`.
    fn collection_list_focus(&self) -> Option<usize> {
        None
    }
    /// The collection's committed filter query (Electron `committedQuery`
    /// from the library session query port). Empty string = no filter.
    fn collection_query(&self) -> &str {
        ""
    }
    /// The search disc / Ctrl+F: open the grid's inline filter box.
    fn collection_open_filter(&mut self, _tx: &mut rune::Tx) {}

    // --- artist surface album strip ---
    /// The artist surface's album cards (upstream's albums pane). Empty on every
    /// non-artist layer — the strip renders only when cards exist.
    fn collection_strip_cards(&self) -> &[HomeCardData] {
        &[]
    }
    /// Open the strip card at `index` (upstream open-album: the album opens as
    /// its own collection layer).
    fn collection_strip_open(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// The strip's scroll window — the first card the shelf shows (upstream's albums pane
    /// scrolling compressed to the shelf idiom).
    fn collection_strip_window(&self) -> usize {
        0
    }
    fn collection_strip_scroll(&mut self, _delta: isize, _tx: &mut rune::Tx) {}

    // --- chrome actions ---
    fn collection_back(&mut self, tx: &mut rune::Tx);
    fn collection_toggle_info(&mut self, tx: &mut rune::Tx);
    fn collection_toggle_list(&mut self, tx: &mut rune::Tx);

    // --- morph stand-in (upstream GridView stand-in at the hero slot) ---
    /// What the stand-in draws this frame, or None. While present, the hero
    /// card under it renders only as the handover says (the turn's second
    /// half / the plain fade's underneath).
    fn morph_stand_in_draw(&self) -> Option<MorphStandInDraw> {
        None
    }

    // --- collection morph carrier (upstream CollectionMorphOverlay) ---

    /// The live flight: the carrier's current rect/corner radius/opacity and
    /// the cover+title it draws, or None when no flight is in the air. The
    /// state machine lives in the app; the surface only draws it.
    fn morph_carrier(&self) -> Option<MorphCarrierDraw> {
        None
    }

    // --- home root surface (upstream suites/grid/home) ---
    /// True when the surface sits at the library home root — the sectioned
    /// collection-card surface replaces the track wall. Upstream's home is
    /// not a collection layer at all; the port renders it inside the same
    /// surface shell so chrome (back/pill) stays consistent.
    fn home_active(&self) -> bool {
        false
    }
    fn home_sections(&self) -> &[HomeSectionData] {
        &[]
    }
    fn home_active_section(&self) -> usize {
        0
    }
    /// Horizontal scroll offset of the card row in points.
    fn home_scroll(&self) -> f32 {
        0.0
    }
    fn home_select_section(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// Open a card of the active section (index into its cards).
    fn home_open_card(&mut self, _card_index: usize, _tx: &mut rune::Tx) {}
    fn home_scroll_by(&mut self, _dx: f32, _tx: &mut rune::Tx) {}
    /// Upstream home-import-folder: opens the host folder picker.
    fn home_import_folder(&mut self, _tx: &mut rune::Tx) {}

    // --- theme: production midnight defaults, override from the app theme ---
    fn collection_paper(&self) -> Color {
        Color { r: 0.012, g: 0.012, b: 0.016, a: 1.0 }
    }
    fn collection_ink(&self) -> Color {
        Color { r: 0.92, g: 0.92, b: 0.94, a: 1.0 }
    }
    fn collection_accent(&self) -> Color {
        Color { r: 0.45, g: 0.65, b: 1.0, a: 1.0 }
    }
}

/// A chrome disc: 42×42, radius 21, ink fill and hairline at production
/// alphas. `active` switches the label to the accent colour.
pub fn disc<S: 'static>(
    key: &'static str,
    label: &'static str,
    ink: Color,
    accent: Color,
    active: bool,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    disc_with_blur(key, label, ink, accent, active, 0.0, on_press)
}

/// `disc` with the upstream backdrop blur — the chrome discs float over the
/// wall/visualizer and upstream blurs each at its own grade (WallBackButton
/// blur(8px), WallToolsButton blur(24px), GridLocateButton backdrop-blur-md
/// = blur(12px); the CSS blur parameter is the gaussian sigma).
pub fn disc_with_blur<S: 'static>(
    key: &'static str,
    label: &'static str,
    ink: Color,
    accent: Color,
    active: bool,
    blur: f32,
    on_press: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    let color = if active { accent } else { Color { a: 0.72, ..ink } };
    let base =
        el().key(key).w(42.0).h(42.0).radius(21.0).fill(Color { a: 0.10, ..ink }).border(1.0, Color { a: 0.12, ..ink });
    let base = if blur > 0.0 { base.backdrop_blur(blur) } else { base };
    base.center().on_press(on_press).child(text(label).font(TextStyle::new(17.0, 400.0)).color(color))
}

/// The title pill: name + expand chevron over the meta line, production
/// padding [8, 20] and radius 999.
pub fn title_pill<S: CollectionScreen + 'static>(
    key: &'static str,
    name: &str,
    meta: &str,
    ink: Color,
    soft: Color,
    info_open: bool,
) -> El {
    let expand = if info_open { "⌄" } else { "⌃" };
    el().key(key)
        .radius(999.0)
        .fill(Color { a: 0.09, ..ink })
        .border(1.0, Color { a: 0.10, ..ink })
        .px(20.0)
        .py(8.0)
        .on_press(|s: &mut S, tx: &mut rune::Tx| s.collection_toggle_info(tx))
        .child(
            col()
                .key("collection_pill_rows")
                .gap(1.0)
                .items_center()
                .child(
                    row()
                        .key("collection_pill_title")
                        .gap(7.0)
                        .items_center()
                        .child(text(name.to_owned()).font(TextStyle::new(15.0, 400.0)).color(ink))
                        .child(text(expand).font(TextStyle::new(13.0, 400.0)).color(soft)),
                )
                .child(text(meta.to_owned()).font(TextStyle::new(10.5, 400.0)).color(soft)),
        )
}

/// CSS `cubic-bezier(x1, y1, x2, y2)`, evaluated as browsers do: solve the
/// bezier's x-parameter for `x` by Newton–Raphson with a bisection
/// fallback, then read y.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let (x1c, y1c, x2c, y2c) = (x1, y1, x2, y2);
    let sample = |t: f32, a1: f32, a2: f32| -> f32 {
        let inv = 1.0 - t;
        3.0 * inv * inv * t * a1 + 3.0 * inv * t * t * a2 + t * t * t
    };
    let x = x.clamp(0.0, 1.0);
    if x == 0.0 || x == 1.0 {
        return x;
    }
    let mut t = x;
    for _ in 0..8 {
        let cx = sample(t, x1c, x2c) - x;
        if cx.abs() < 1e-6 {
            return sample(t, y1c, y2c);
        }
        let inv = 1.0 - t;
        let dx = 3.0 * inv * inv * x1c + 6.0 * inv * t * (x2c - x1c) + 3.0 * t * t * (1.0 - x2c);
        if dx.abs() < 1e-6 {
            break;
        }
        t -= cx / dx;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    let mut tb = x;
    while hi - lo > 1e-6 {
        if sample(tb, x1c, x2c) < x {
            lo = tb
        } else {
            hi = tb
        }
        tb = (lo + hi) / 2.0;
    }
    sample(tb, y1c, y2c)
}

/// framer-motion's cubicBezier — the REAL implementation (motion-utils):
/// Newton-Raphson was removed upstream; the solver is pure binary
/// subdivision, precision 1e-7, at most 12 iterations, in f64. The shared
/// cubic_bezier in collection.rs is the CSS-browser approximation class —
/// framer-fed eases must use this one instead.
fn framer_calc_bezier(t: f64, a1: f64, a2: f64) -> f64 {
    (((1.0 - 3.0 * a2 + 3.0 * a1) * t + (3.0 * a2 - 6.0 * a1)) * t + 3.0 * a1) * t
}

pub fn framer_cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x1 == y1 && x2 == y2 {
        return x;
    }
    if x == 0.0 || x == 1.0 {
        return x;
    }
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut current_t = 0.0f64;
    let mut i = 0u32;
    loop {
        current_t = lo + (hi - lo) / 2.0;
        let current_x = framer_calc_bezier(current_t, x1, x2) - x;
        if current_x > 0.0 {
            hi = current_t;
        } else {
            lo = current_t;
        }
        // The do-while condition verbatim: short-circuit means the
        // iteration count only increments when precision is unmet.
        if current_x.abs() <= 0.0000001 {
            break;
        }
        i += 1;
        if i >= 12 {
            break;
        }
    }
    framer_calc_bezier(current_t, y1, y2)
}

/// CSS `cubic-bezier(0.32, 0.72, 0, 1)` — the electron entrance easing
/// (`morphFlyIn.ts FLY_IN_EASING`).
pub fn entrance_easing(x: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0.0, 1.0, x)
}

/// The cascade state of one card at one instant: positional offset, scale
/// multiplier and opacity multiplier.
///
/// Electron truth (`transitions/morphFlyIn.ts`): each card tweens 500ms
/// (`FLY_IN_MS`) from its pushed-out offset at opacity 0 and scale 0.94
/// (`FLY_IN_SCALE`) to its slot, easing `cubic-bezier(0.32, 0.72, 0, 1)`,
/// holding the first keyframe through its delay (`fill: backwards`).
/// Reduced motion is not a quicker entrance: `useGridMorphPlan` drops the
/// plan entirely, so cards appear at rest — no cascade at all.
pub fn cascade(
    index_rect_center: (f32, f32),
    viewport: (f32, f32),
    spacing: f32,
    key: &str,
    entered_at: Option<Instant>,
    reduced: bool,
) -> (f32, f32, f32, f32) {
    let Some(entered) = entered_at else { return (0.0, 0.0, 1.0, 1.0) };
    if reduced {
        return (0.0, 0.0, 1.0, 1.0);
    }
    let elapsed = entered.elapsed().as_secs_f32();
    let origin = (viewport.0 / 2.0, viewport.1 / 2.0);
    let reach = entrance_travel(viewport.0, viewport.1);
    let (dx, dy, delay) = fly_in(index_rect_center, origin, spacing, reach, key);
    const FLY_IN_MS: f32 = 0.5;
    const FLY_IN_SCALE: f32 = 0.94;
    if elapsed < delay + FLY_IN_MS {
        let local: f32 = ((elapsed - delay).max(0.0) / FLY_IN_MS).min(1.0);
        let eased = entrance_easing(local);
        let scale = FLY_IN_SCALE + (1.0 - FLY_IN_SCALE) * eased;
        (dx * (1.0 - eased), dy * (1.0 - eased), scale, eased)
    } else {
        (0.0, 0.0, 1.0, 1.0)
    }
}

/// The collection screen: paper, hex wall of full production cards with the
/// entrance cascade, and the pinned chrome. This is the drop-in surface the
/// app scene root hangs as one keyed child.
pub fn collection_screen<S: CollectionScreen + 'static>(key: &'static str, s: &S) -> El {
    let viewport = s.collection_viewport();
    let offsets = s.wall_offsets();
    let layout = grid_view_layout(viewport.0);
    let tracks = s.collection_tracks();
    let count = tracks.len();
    let colors = CardColors { paper: s.collection_paper(), ink: s.collection_ink() };
    let ink = colors.ink;
    let soft = Color { a: 0.55, ..ink };
    let accent = s.collection_accent();
    let focus = s.collection_focus();
    let entered_at = s.collection_entered_at();
    let reduced = s.collection_reduced_motion();
    let scale_factor = s.window_scale();
    let falloff = s.hex_card_falloff();

    // Filtering: Electron `matchTrackIndexes` — when the query is active
    // the grid compresses over matching tracks (positions close ranks; the
    // wall does not leave holes), and `focusedIndex` refers to the filtered
    // order. `None` means no filter — distinct from "filtered to nothing".
    // One collection order for every surface — upstream sorts the collection
    // itself (compareLocalFolderSongs), so wall, list and the activation queue
    // all agree. Filter first (indices close ranks), then the sort.
    let mut visible: Vec<usize> = match crate::query::match_track_indexes(tracks, s.collection_query()) {
        Some(matches) => matches,
        None => (0..count).collect(),
    };
    if let Some((field, direction)) = s.collection_list_sort() {
        let sortable: std::collections::HashMap<usize, crate::sortlist::SortableTrack> =
            tracks.iter().enumerate().map(|(i, track)| (i, track.sortable())).collect();
        visible.sort_by(|a, b| crate::sortlist::compare_tracks(&sortable[a], &sortable[b], field, direction));
    }
    // The wall: production geometry, full cards, cascade applied to the
    // absolute positions.
    let limit = render_limit(visible.len(), viewport);
    let mut cards = Vec::new();
    for index in 0..limit {
        if culled(index, viewport, offsets) {
            continue;
        }
        let (x, y) = grid_position(index, layout);
        let distance = (x + offsets.0).hypot(y + offsets.1);
        let (scale, opacity, z) = hex_transform_with_falloff(distance, layout.max_distance, falloff);
        let (mut rx, mut ry, width, height) = card_rect_with_falloff(index, viewport, offsets, falloff);
        if index == 0 && s.morph_stand_in_draw().is_some_and(|draw| draw.hero_reveal <= 0.0) {
            continue;
        }
        let Some(track) = visible.get(index).and_then(|track_index| tracks.get(*track_index)) else { continue };
        // Entrance cascade: travel offsets subtract from the resting rect;
        // the entrance scale shrinks the whole card about its centre, as the
        // CSS `scale` transform does in production. Electron passes
        // `max(spacingX, spacingY)` as the spacing.
        let center = (rx + width / 2.0, ry + height / 2.0);
        // Upstream useGridMorphPlan suppresses the hero card's radial cascade
        // when a morph handover is active so card 0 stays anchored at rest while
        // the stand-in/carrier lands on it.
        let hero_morphing = index == 0 && s.morph_stand_in_draw().is_some();
        let (cx, cy, cascade_scale, cascade_opacity) = if hero_morphing {
            (0.0, 0.0, 1.0, 1.0)
        } else {
            cascade(
                center,
                viewport,
                layout.spacing_x.max(layout.spacing_y),
                &track.id.to_string(),
                entered_at,
                reduced,
            )
        };
        let width = width * cascade_scale;
        let height = height * cascade_scale;
        rx = center.0 - width / 2.0 - cx;
        ry = center.1 - height / 2.0 - cy;
        let opacity = opacity * cascade_opacity;
        // The morph stand-in holds the hero (card 0) out of sight until its
        // handover reveals it (upstream: the hero is hidden until the turn).
        let hero_dim =
            if index == 0 { s.morph_stand_in_draw().map(|draw| draw.hero_reveal).unwrap_or(1.0) } else { 1.0 };
        let opacity = opacity * hero_dim;
        let geom = CardGeometry { scale: scale * cascade_scale, opacity };
        let original_index = visible[index];
        let mut card_el = card(
            format!("collection_card_{index}"),
            CardTrack {
                id: track.id,
                title: &track.title,
                artist: track.artist.as_deref(),
                album: track.album.as_deref(),
                duration: track.duration,
            },
            track.cover.as_deref(),
            width,
            height,
            geom,
            colors,
            index == focus,
            s.image_cache(),
            scale_factor,
        )
        .absolute(rx, ry)
        .paint_order(z as i16)
        // Tracks-mode card select is activation upstream (GridView
        // onSelect → onSelectTrack with the context queue) — same entry
        // point as the list rows.
        .on_press(move |s: &mut S, tx: &mut rune::Tx| s.collection_activate_track(original_index, tx));
        if index == 0 {
            if let Some(angle) = s.morph_stand_in_draw().and_then(|draw| draw.hero_turn_in) {
                // Upstream `rotate: y -90→0deg` in the card boxes' 1200px
                // perspective: the hero turns in as the stand-in leaves.
                card_el = card_el
                    .rotate_y(angle)
                    .perspective(crate::morph::MORPH_TURN_PERSPECTIVE_PX)
                    .rotate_y_motion(rune::Anim::INSTANT);
            }
        }
        cards.push(card_el);
    }

    // The artist surface's album strip: a flat bottom shelf of small cards, upstream's
    // albums pane compressed to the port's idiom — upstream pages a grid; the shelf shows
    // the first page in a row. Pressing a card opens the album as its own layer.
    let strip_cards = s.collection_strip_cards();
    let mut strip_el: Option<El> = None;
    if !strip_cards.is_empty() {
        const STRIP_COVER: f32 = 56.0;
        const STRIP_CARD_W: f32 = 200.0;
        let fit = ((viewport.0 - 48.0) / STRIP_CARD_W).floor().max(1.0) as usize;
        let mut strip_row = row().key("artist_strip_row").gap(10.0);
        let window = s.collection_strip_window();
        for (index, card) in strip_cards.iter().enumerate().skip(window).take(fit) {
            let name = card.name.clone();
            let secondary = card.secondary.clone();
            let cover = card.cover.clone();
            strip_row = strip_row.child(
                el().key(format!("strip_card_{index}").leak())
                    .w(STRIP_CARD_W)
                    .h(STRIP_COVER + 12.0)
                    .radius(10.0)
                    .fill(Color { a: 0.05, ..ink })
                    .border(1.0, Color { a: 0.08, ..ink })
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| s.collection_strip_open(index, tx))
                    .child(
                        row()
                            .key(format!("strip_card_row_{index}").leak())
                            .gap(8.0)
                            .px(6.0)
                            .py(6.0)
                            .child({
                                let cover_el = el()
                                    .key(format!("strip_cover_{index}").leak())
                                    .w(STRIP_COVER)
                                    .h(STRIP_COVER)
                                    .radius(8.0)
                                    .fill(Color { a: 0.08, ..ink })
                                    .clip_x()
                                    .clip_y();
                                match cover {
                                    Some(path) => {
                                        let spec =
                                            crate::cover::CoverGridSpec { cell: STRIP_COVER, gap: 0.0, radius: 8.0 };
                                        cover_el.child(crate::cover::cover_cell(
                                            format!("strip_img_{index}"),
                                            s.image_cache(),
                                            &path,
                                            spec,
                                            scale_factor,
                                        ))
                                    }
                                    None => cover_el.center().child(
                                        text("♪").font(TextStyle::new(20.0, 300.0)).color(Color { a: 0.25, ..ink }),
                                    ),
                                }
                            })
                            .child(
                                col()
                                    .key(format!("strip_text_{index}").leak())
                                    .gap(2.0)
                                    .py(4.0)
                                    .child(text(name).font(TextStyle::new(12.0, 500.0)).color(ink))
                                    .child(text(secondary).font(TextStyle::new(10.5, 400.0)).color(soft)),
                            ),
                    ),
            );
        }
        strip_el = Some(
            el().key("artist_strip_pin")
                .absolute(24.0, (viewport.1 - STRIP_COVER - 40.0).max(0.0))
                .on_wheel_handler(rune::WheelHandler::new(|s: &mut S, event, tx| {
                    let notch = if event.dy != 0.0 { event.dy } else { event.dx };
                    s.collection_strip_scroll(if notch < 0.0 { 1 } else { -1 }, tx);
                    true
                }))
                .child(strip_row),
        );
    }

    let wall = el()
        .key("collection_wall")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .on_wheel_handler(rune::WheelHandler::new(|s: &mut S, event, _tx| {
            s.wall_pan(event.dx, event.dy);
            true
        }))
        .on_drag(|s: &mut S, drag: &mut rune::Drag, _tx| {
            s.wall_drag(drag.phase, drag.dx, drag.dy);
        })
        .children(cards);

    // Chrome: back disc pinned top-left, pill centred top, tools bottom-right.
    let back = disc_with_blur::<S>("collection_back", "‹", ink, accent, false, 8.0, |s, tx| s.collection_back(tx))
        .absolute(24.0, 22.0);
    let pill = el().key("collection_pill_pin").absolute(0.0, 22.0).w_full().center().child(title_pill::<S>(
        "collection_pill",
        s.collection_name(),
        s.collection_meta(),
        ink,
        soft,
        s.collection_info_open(),
    ));
    // Upstream `.lattice-tools` anchors right 24 / bottom 24 (WallToolsButton.css)
    // with the column's items end-aligned and the has-above gap 12. The anchor
    // must be computed from the column's real width — a zero-width placeholder
    // inside the row still takes part in the gap count, which pushed the discs
    // past the inset and off the test's probe. The row is always the widest
    // child (91px without the subscribe disc, 140 with, both over the locate
    // disc's 42), so the column width is the row width.
    let subscribe_state = s.collection_subscribe_state();
    let row_discs = if subscribe_state.is_some() { 3.0_f32 } else { 2.0 };
    let tools_width = row_discs * 42.0 + (row_discs - 1.0) * 7.0;
    let mut tools_row = row().key("collection_tools_row").gap(7.0);
    if let Some(subscribed) = subscribe_state {
        tools_row = tools_row.child(disc::<S>(
            "collection_tools_subscribe",
            if subscribed { "★" } else { "☆" },
            ink,
            accent,
            subscribed,
            |s, tx| s.collection_toggle_subscribe(tx),
        ));
    }
    let tools_row = tools_row
        .child(disc::<S>("collection_tools_search", "⌕", ink, accent, false, |s, tx| s.collection_open_filter(tx)))
        .child(disc::<S>("collection_tools_list", "☰", ink, accent, false, |s, tx| s.collection_toggle_list(tx)));
    // Column height: locate 42 + gap 12 + row 42 = 96; bottom edge rides 24
    // above the viewport bottom, right edge 24 off the right edge.
    let tools_height = 42.0 + 12.0 + 42.0;
    let tools = col()
        .key("collection_tools")
        .absolute((viewport.0 - 24.0 - tools_width).max(0.0), (viewport.1 - 24.0 - tools_height).max(0.0))
        .gap(12.0)
        .items_end()
        .child(disc_with_blur::<S>("collection_tools_locate", "⌖", ink, accent, false, 12.0, |_s, _tx| {}))
        .child(tools_row);

    let body = if s.home_active() { home_surface::<S>(s, viewport, ink, soft, scale_factor) } else { wall };

    let mut root = el()
        .key(key)
        .w_full()
        .h_full()
        // Grid home is a transparent surface over the animated cover-derived
        // backdrop upstream; only collection detail layers use the paper veil.
        .fill(if s.home_active() { Color { a: 0.0, ..colors.paper } } else { colors.paper });
    if !s.home_active()
        && let Some(path) = s.info_cover()
        && let Some(cache) = s.image_cache()
    {
        // GridView's collection backdrop: the collection cover object-fitted
        // across the page at 12% (18% daylight), blurred 30px upstream. The
        // fixture art is already low-frequency once scaled to the window, so
        // the cover-fit surface is the close native approximation.
        let daylight = colors.paper.r * 0.2126 + colors.paper.g * 0.7152 + colors.paper.b * 0.0722 > 0.5;
        let image = cache.file_scaled(path, viewport.0.max(viewport.1), scale_factor.max(1.0));
        root = root.child(
            el()
                .key("collection_cover_backdrop")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
                .opacity(if daylight { 0.18 } else { 0.12 }),
        );
    }
    root = root.child(body);
    if let Some(strip) = strip_el {
        root = root.child(strip);
    }
    if s.collection_info_open() {
        let data = crate::infopanel::InfoPanel {
            name: s.collection_name(),
            cover: s.info_cover(),
            description: s.info_description(),
            track_count: s.info_track_count(),
            play_count: s.info_play_count(),
            bottom_inset: s.info_bottom_inset(),
            actions: s.info_action_labels(),
        };
        root = root.child(crate::infopanel::info_panel(
            "collection_info",
            &data,
            ink,
            colors.paper,
            s.collection_info_opened_at(),
            (24.0, 96.0),
            viewport,
            s.image_cache(),
            scale_factor,
        ));
    }
    if s.collection_list_open() {
        // Rows come sorted — sorting is state logic, not view logic
        // (Electron sorts in the selector/hook layer the same way).
        let mut order: Vec<(usize, crate::sortlist::SortableTrack)> =
            s.collection_tracks().iter().enumerate().map(|(i, t)| (i, t.sortable())).collect();
        if let Some((field, direction)) = s.collection_list_sort() {
            order.sort_by(|a, b| crate::sortlist::compare_tracks(&a.1, &b.1, field, direction));
        }
        // Daylight: paper luminance decides the dark:/light alpha variants,
        // the same switch Electron's theme-glass classes make.
        let daylight = colors.paper.r * 0.2126 + colors.paper.g * 0.7152 + colors.paper.b * 0.0722 > 0.5;
        let rows_removable = s.collection_rows_removable();
        let rows: Vec<crate::sidelist::ListRow> = order
            .iter()
            .map(|(original_index, _sortable)| {
                let track = &s.collection_tracks()[*original_index];
                crate::sidelist::ListRow {
                    activate_index: *original_index,
                    title: track.title.clone(),
                    sub: track.artist.clone().unwrap_or_default(),
                    cover: track.cover.clone(),
                    album_track_label: track.track_number.map(|n| n.to_string()),
                    liked: track.liked,
                    removable: rows_removable,
                    active: s.collection_list_focus() == Some(*original_index),
                    daylight,
                }
            })
            .collect();
        let list = crate::sidelist::SideList {
            title: s.collection_name(),
            rows,
            bottom_inset: s.info_bottom_inset(),
            sort: s.collection_list_sort(),
            focused_index: s.collection_list_focus(),
            daylight,
        };
        root = root.child(crate::sidelist::side_list_panel(
            "collection_list",
            &list,
            ink,
            colors.paper,
            s.collection_list_opened_at(),
            viewport,
            s.image_cache(),
            scale_factor,
            |s: &mut S, index, tx: &mut rune::Tx| s.collection_activate_track(index, tx),
            if rows_removable {
                Some(
                    (|s: &mut S, index, tx: &mut rune::Tx| s.collection_remove_track(index, tx))
                        as fn(&mut S, usize, &mut rune::Tx),
                )
            } else {
                None
            },
        ));
    }
    if let Some(stand) = s.morph_stand_in_draw() {
        if !s.home_active() && stand.opacity > 0.0 {
            // The hero slot's cover rect: card 0 geometry with the pad inset
            // (the same math the app's grid_card_cover_rect computes — the
            // surface owns its own geometry).
            let (hx, hy, hw, _hh) = crate::hexwall::card_rect(0, viewport, offsets);
            let layout = grid_view_layout(viewport.0);
            let card_scale = if layout.card_width > 0.0 { hw / layout.card_width } else { 1.0 };
            let pad = 12.0 * card_scale;
            let side = (hw - pad * 2.0).max(1.0);
            let mut stand_el = el()
                .key("morph_stand_in")
                .absolute(hx + pad, hy + pad)
                .w(side)
                .h(side)
                .radius(8.0 * card_scale)
                .fill(Color { a: 0.10 * stand.opacity, ..ink })
                .clip_x()
                .clip_y();
            if let Some(angle) = stand.turn_away {
                // Upstream `rotate: y 0→90deg` in the card boxes' 1200px
                // perspective — the real transform, rune renders it exactly.
                stand_el = stand_el
                    .rotate_y(angle)
                    .perspective(crate::morph::MORPH_TURN_PERSPECTIVE_PX)
                    .rotate_y_motion(rune::Anim::INSTANT);
            }
            if let Some(path) = &stand.cover {
                let spec = crate::cover::CoverGridSpec { cell: side, gap: 0.0, radius: 8.0 * card_scale };
                stand_el = stand_el.child(crate::cover::cover_cell(
                    "morph_stand_cover".to_owned(),
                    s.image_cache(),
                    path,
                    spec,
                    scale_factor,
                ));
            }
            root = root.child(stand_el);
        }
    }

    if let Some(carrier) = s.morph_carrier() {
        let (cx, cy, cw, ch) = carrier.rect;
        let mut box_el = el()
            .key("morph_carrier")
            .absolute(cx, cy)
            .w(cw)
            .h(ch)
            .radius(carrier.radius)
            .fill(Color { a: 0.10 * carrier.opacity, ..ink })
            .clip_x()
            .clip_y();
        if let Some(path) = &carrier.cover {
            let spec = crate::cover::CoverGridSpec { cell: cw.max(ch), gap: 0.0, radius: carrier.radius };
            box_el = box_el.child(crate::cover::cover_cell(
                "morph_carrier_cover".to_owned(),
                s.image_cache(),
                path,
                spec,
                scale_factor,
            ));
        }
        let carrier_el = if let Some(title) = &carrier.title {
            el().key("morph_carrier_root").child(box_el).child(
                text(title.clone())
                    .font(TextStyle::new(13.5, 500.0))
                    .color(Color { a: carrier.opacity, ..ink })
                    .key("morph_carrier_title")
                    .absolute(cx, cy + ch + 8.0),
            )
        } else {
            box_el
        };
        root = root.child(carrier_el);
    }

    if s.home_active() {
        // Upstream grid home owns its source capsule/search chrome outside the
        // collection-layer shell; the detail-layer title pill and wall tools do
        // not exist on that surface. Keep the back disc so the workspace can
        // still be dismissed from the home root (and the layout/debug contract
        // and collection integration test retain `collection_back`).
        root.child(back)
    } else {
        root.child(back).child(pill).child(tools)
    }
}

// ---------------------------------------------------------------------------
// Home root surface (upstream suites/grid/home/DesktopGrid3DSurface +
// Grid3DSlider, first pass).
//
// Upstream truth captured: section tabs (folders/albums/artists with
// icons), one horizontal card row per active section, card = cover +
// display name + secondary line (folder cards show the folder path —
/// including the virtual all-songs card showing its own name), count.
/// GRID3D_CARD_GAP is 48 upstream.
///
/// Slider truth now ported here: windowed rendering at GRID3D_WINDOW_RADIUS
/// 18, scale/opacity/y/z falloff around the viewport center, folder-path text
/// projection, browser-scroll direction, drag gain 1.5, dominant-axis wheel
/// normalization, and click-to-focus then click-to-open. The pure state/geometry
/// rules are fixture-verified in `grid3d_slider.rs`.
///
/// Remaining divergences (each its own later slice):
/// - discrete-wheel smoothing, trackpad momentum, programmatic-scroll settle,
///   leap staging and keyboard focus memory need host-side animation state;
/// - the responsive cover-size matrix is ported in `grid3d_slider.rs` but the
///   app-side morph measurement still reads the compatibility constant below;
/// - the GridMap directory overlay, batch selection, polaroid/image card-face
///   composition, focused-caption block, and entrance choreography are their
///   own epics.
// ---------------------------------------------------------------------------

/// Upstream GRID3D_CARD_GAP.
pub const HOME_CARD_GAP: f32 = 48.0;
/// Compatibility cover side for the app's morph measurement. 218 is the
/// upstream non-compact desktop breakpoint; the full responsive matrix lives
/// in [`crate::grid3d_slider::grid3d_layout_metrics`] and needs the app-side
/// morph capture to consume the same value before it can replace this constant.
pub const HOME_CARD_SIDE: f32 = 218.0;

fn home_surface<S: CollectionScreen + 'static>(
    s: &S,
    viewport: (f32, f32),
    ink: Color,
    soft: Color,
    scale_factor: f32,
) -> El {
    let sections = s.home_sections();
    let active = s.home_active_section().min(sections.len().saturating_sub(1));
    let scroll = s.home_scroll();
    let daylight = ink.r * 0.2126 + ink.g * 0.7152 + ink.b * 0.0722 < 0.5;
    let inactive_text = Color { a: 0.64, ..ink };
    let active_text = Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 };
    let veil = if daylight {
        Color { r: 1.0, g: 1.0, b: 1.0, a: 0.4 }
    } else {
        Color { r: 0.0, g: 0.0, b: 0.0, a: 0.2 }
    };
    let glass_fill =
        if daylight { Color { r: 0.0, g: 0.0, b: 0.0, a: 0.05 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 } };

    // Grid3D's desktop header: brand/settings left, first-level source capsule
    // centered, local search right. The local fixture page is the Folder tab.
    let source_tab = |key: &'static str, label: &'static str, active: bool| -> El {
        let tab = el().key(key).radius(999.0).px(15.0).py(5.0).child(
            text(label).font(TextStyle::new(13.0, if active { 650.0 } else { 500.0 })).color(if active {
                active_text
            } else {
                inactive_text
            }),
        );
        if active {
            tab.fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.95 })
        } else {
            tab
        }
    };
    let source_capsule =
        el().key("home_source_capsule").radius(24.0).fill(glass_fill).backdrop_blur(12.0).padding(4.0).child(
            row()
                .key("home_source_tabs")
                .child(source_tab("home_source_folia", "Folia", false))
                .child(source_tab("home_source_online", "Bodian", false))
                .child(source_tab("home_source_folder", "Folder", true)),
        );
    let header = el()
        .key("home_header")
        .absolute(0.0, 0.0)
        .w_full()
        .h(82.0)
        .child(
            row()
                .key("home_brand")
                .absolute(32.0, 28.0)
                .items_center()
                .gap(12.0)
                .child(text("Folia").font(TextStyle::new(24.0, 700.0)).color(Color { a: 0.9, ..ink }))
                .child(text("⚙").font(TextStyle::new(19.0, 400.0)).color(Color { a: 0.45, ..ink })),
        )
        .child(el().key("home_source_pin").absolute(0.0, 27.0).w_full().center().child(source_capsule))
        .child(
            el().key("home_search")
                .absolute((viewport.0 - 256.0).max(0.0), 29.0)
                .w(224.0)
                .h(34.0)
                .radius(17.0)
                .fill(if daylight {
                    Color { r: 0.0, g: 0.0, b: 0.0, a: 0.05 }
                } else {
                    Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 }
                })
                .child(
                    row()
                        .key("home_search_content")
                        .absolute(12.0, 8.0)
                        .gap(7.0)
                        .items_center()
                        .child(text("⌕").font(TextStyle::new(14.0, 400.0)).color(Color { a: 0.42, ..ink }))
                        .child(
                            text("Search local songs...")
                                .font(TextStyle::new(12.5, 400.0))
                                .color(Color { a: 0.42, ..ink }),
                        ),
                ),
        );

    // The Folder source shows only local sections. Online provider sections are
    // part of the host model for the other source tabs, not this second-level row.
    let local_positions: Vec<usize> = sections
        .iter()
        .enumerate()
        .filter_map(|(index, section)| {
            matches!(section.key.as_str(), "folders" | "albums" | "artists").then_some(index)
        })
        .collect();
    let active_is_local =
        sections.get(active).is_some_and(|section| matches!(section.key.as_str(), "folders" | "albums" | "artists"));
    let display_positions: Vec<usize> =
        if active_is_local && !local_positions.is_empty() { local_positions } else { (0..sections.len()).collect() };

    let mut tabs_row = row().key("home_tabs").items_center();
    tabs_row = tabs_row.child(
        row()
            .key("home_map_button")
            .items_center()
            .gap(5.0)
            .px(11.0)
            .py(4.0)
            .child(text("▦").font(TextStyle::new(11.0, 400.0)).color(inactive_text))
            .child(text("All").font(TextStyle::new(11.5, 500.0)).color(inactive_text)),
    );
    if !display_positions.is_empty() {
        tabs_row = tabs_row.child(el().key("home_tabs_divider").w(1.0).h(14.0).fill(Color { a: 0.16, ..ink }));
    }
    for original_index in display_positions {
        let section = &sections[original_index];
        let is_active = original_index == active;
        let label = section.label.clone();
        let key = section.key.clone();
        let icon = match section.key.as_str() {
            "folders" => "▱",
            "albums" => "◉",
            "artists" => "♟",
            _ => "●",
        };
        let mut button = el()
            .key(format!("home_tab_{key}").leak())
            .radius(999.0)
            .py(4.0)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| s.home_select_section(original_index, tx));
        if is_active {
            button = button
                .px(11.0)
                .fill(if daylight {
                    Color { r: 0.0, g: 0.0, b: 0.0, a: 0.10 }
                } else {
                    Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 }
                })
                .child(
                    row()
                        .key(format!("home_tab_inner_{key}").leak())
                        .items_center()
                        .gap(5.0)
                        .child(text(icon).font(TextStyle::new(11.0, 400.0)).color(ink))
                        .child(text(label).font(TextStyle::new(11.5, 600.0)).color(ink)),
                );
        } else {
            button = button.w(27.0).center().child(text(icon).font(TextStyle::new(11.0, 400.0)).color(inactive_text));
        }
        tabs_row = tabs_row.child(button);
    }
    let secondary = el().key("home_tabs_pin").absolute(0.0, 90.0).w_full().center().child(
        el().key("home_secondary_capsule")
            .radius(999.0)
            .fill(glass_fill)
            .backdrop_blur(12.0)
            .padding(3.0)
            .child(tabs_row),
    );
    let actions = el().key("home_actions").absolute((viewport.0 - 238.0).max(0.0), 91.0).child(
        row()
            .key("home_actions_row")
            .gap(8.0)
            .child(
                el().key("home_action_import")
                    .radius(999.0)
                    .px(12.0)
                    .py(5.0)
                    .fill(glass_fill)
                    .backdrop_blur(8.0)
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.home_import_folder(tx))
                    .child(text("Import Folder").font(TextStyle::new(11.5, 500.0)).color(inactive_text)),
            )
            .child(
                el().key("home_action_refresh")
                    .radius(999.0)
                    .px(12.0)
                    .py(5.0)
                    .fill(glass_fill)
                    .backdrop_blur(8.0)
                    .child(text("Refresh").font(TextStyle::new(11.5, 500.0)).color(inactive_text)),
            ),
    );

    let Some(section) = sections.get(active) else {
        return el().key("collection_home").w_full().h_full().fill(veil).child(header);
    };
    if section.cards.is_empty() {
        let empty = col()
            .key("home_empty_state")
            .gap(14.0)
            .items_center()
            .child(text("♪").font(TextStyle::new(64.0, 300.0)).color(Color { a: 0.42, ..ink }))
            .child(
                text("No local music imported yet").font(TextStyle::new(18.0, 400.0)).color(Color { a: 0.72, ..ink }),
            )
            .child(
                el().key("home_empty_import")
                    .radius(999.0)
                    .px(22.0)
                    .py(10.0)
                    .fill(Color { a: 0.10, ..ink })
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.home_import_folder(tx))
                    .child(text("Import Folder").font(TextStyle::new(13.0, 500.0)).color(Color { a: 0.82, ..ink })),
            );
        return el()
            .key("collection_home")
            .w_full()
            .h_full()
            .fill(veil)
            .child(el().key("home_empty_center").absolute(0.0, 0.0).w_full().h_full().center().child(empty))
            .child(header);
    }

    let stride = HOME_CARD_SIDE + HOME_CARD_GAP;
    let edge_padding = ((viewport.0 - HOME_CARD_SIDE) / 2.0).max(0.0);
    let scroll_width = grid3d_scroll_width(section.cards.len(), viewport.0, HOME_CARD_SIDE, HOME_CARD_GAP);
    let max_scroll_left = (scroll_width - viewport.0).max(0.0);
    let scroll_left = (-scroll).clamp(0.0, max_scroll_left);
    let visual_offset = -scroll_left;
    let focused_index =
        grid3d_closest_index(scroll_left, viewport.0, edge_padding, HOME_CARD_SIDE, stride, section.cards.len());
    let window = grid3d_default_window_range(focused_index as f64, section.cards.len());
    let origin_x = edge_padding + visual_offset;
    // The upstream slider is centered as a column together with its 96px
    // vertical scroll padding and the focused caption. At the 1200x800 parity
    // size that places the unscaled polaroid top at 200px, not at the simple
    // viewport center of the card box.
    let card_y = (viewport.1 / 2.0 - 200.0).max(24.0);

    let section_kind = match section.key.as_str() {
        "folders" => "folder",
        "albums" => "album",
        "artists" => "artist",
        other => other,
    };
    let polaroid_fill = Color { r: 0.012, g: 0.012, b: 0.018, a: 0.94 };
    let polaroid_ink = Color { r: 0.94, g: 0.94, b: 0.96, a: 1.0 };
    let polaroid_soft = Color { a: 0.52, ..polaroid_ink };
    let cover_inner = HOME_CARD_SIDE - 32.0;
    let mut cards = Vec::new();
    for (index, card) in section.cards.iter().enumerate().skip(window.start).take(window.end - window.start) {
        let x = origin_x + index as f32 * stride;
        let text_item = Grid3DSliderTextItem {
            kind: section_kind,
            name: Some(&card.name),
            description: Some(&card.secondary),
            summary: None,
            is_virtual: card.is_virtual,
        };
        let name = grid3d_slider_display_name(&text_item);
        let secondary_text = grid3d_slider_secondary_text(&text_item);
        let cover = card.cover.clone();
        let frame = grid3d_card_frame(
            index,
            scroll_left,
            viewport.0,
            edge_padding,
            HOME_CARD_SIDE,
            stride,
            section.cards.len(),
            false,
        );
        let target_scroll_left = grid3d_target_scroll_left(
            index,
            viewport.0 as f64,
            scroll_width as f64,
            stride as f64,
            HOME_CARD_SIDE as f64,
            edge_padding as f64,
        ) as f32;
        let focus_scroll_delta = -target_scroll_left - visual_offset;
        let cover_box = {
            let cover_el = el()
                .key(format!("home_card_cover_{index}").leak())
                .w(cover_inner)
                .h(cover_inner)
                .radius(8.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                .clip_x()
                .clip_y();
            match cover {
                Some(path) => {
                    let spec = crate::cover::CoverGridSpec { cell: cover_inner, gap: 0.0, radius: 8.0 };
                    cover_el.child(crate::cover::cover_cell(
                        format!("home_cover_{index}"),
                        s.image_cache(),
                        &path,
                        spec,
                        scale_factor,
                    ))
                }
                None => cover_el
                    .center()
                    .child(text("♪").font(TextStyle::new(54.0, 300.0)).color(Color { a: 0.20, ..polaroid_ink })),
            }
        };
        let card_el = el()
            .key(format!("home_card_{index}").leak())
            .absolute(x, card_y + frame.y * frame.scale)
            .w(HOME_CARD_SIDE)
            .h(HOME_CARD_SIDE + 64.0)
            .scale(frame.scale)
            .opacity(frame.opacity)
            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                if index == focused_index {
                    s.home_open_card(index, tx);
                } else {
                    s.home_scroll_by(focus_scroll_delta, tx);
                }
            })
            .child(
                el().key(format!("home_polaroid_{index}").leak())
                    .w(HOME_CARD_SIDE)
                    .h(HOME_CARD_SIDE + 64.0)
                    .radius(12.0)
                    .fill(polaroid_fill)
                    .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 })
                    .backdrop_blur(12.0)
                    .padding(16.0)
                    .child(
                        col().key(format!("home_card_col_{index}").leak()).gap(12.0).child(cover_box).child(
                            col()
                                .key(format!("home_card_text_{index}").leak())
                                .gap(3.0)
                                .child(text(name).font(TextStyle::new(13.0, 700.0)).color(polaroid_ink))
                                .child(text(secondary_text).font(TextStyle::new(11.0, 500.0)).color(polaroid_soft)),
                        ),
                    ),
            );
        cards.push((frame.z, index, card_el));
    }
    cards.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let cards: Vec<El> = cards.into_iter().map(|(_, _, card)| card).collect();

    let row_el = el()
        .key("collection_home_row")
        .w_full()
        .h_full()
        .clip_x()
        .clip_y()
        .on_wheel_handler(rune::WheelHandler::new(move |s: &mut S, event, tx| {
            let input = resolve_grid3d_wheel_input(event.dx as f64, event.dy as f64, 0, viewport.0 as f64);
            let scaled = if input.is_discrete_mouse_wheel {
                input.delta * DISCRETE_WHEEL_DISTANCE_MULTIPLIER
            } else {
                input.delta * 0.6
            } as f32;
            s.home_scroll_by(-scaled, tx);
            true
        }))
        .on_drag(|s: &mut S, drag: &mut rune::Drag, tx| {
            if matches!(drag.phase, rune::Phase::Move) {
                let previous = drag.data;
                drag.data = drag.dx;
                s.home_scroll_by((drag.dx - previous) * 1.5, tx);
            } else if matches!(drag.phase, rune::Phase::Down) {
                drag.data = 0.0;
            }
        })
        .children(cards);

    let focused_caption = section.cards.get(focused_index).map(|card| {
        let text_item = Grid3DSliderTextItem {
            kind: section_kind,
            name: Some(&card.name),
            description: Some(&card.secondary),
            summary: None,
            is_virtual: card.is_virtual,
        };
        let name = grid3d_slider_display_name(&text_item);
        let secondary_text = grid3d_slider_secondary_text(&text_item);
        col()
            .key("home_focused_caption")
            .absolute(0.0, viewport.1 - 174.0)
            .w_full()
            .center()
            .gap(4.0)
            .child(
                el().key("home_focused_title_row")
                    .w_full()
                    .center()
                    .child(text(name).font(TextStyle::new(22.0, 650.0)).color(Color { a: 0.90, ..ink })),
            )
            .child(
                el().key("home_focused_meta_row").w_full().center().child(
                    text(format!("{} Tracks • {}", card.track_count, secondary_text))
                        .font(TextStyle::new(11.0, 400.0))
                        .color(Color { a: 0.52, ..ink }),
                ),
            )
    });

    let mut root = el()
        .key("collection_home")
        .w_full()
        .h_full()
        .fill(veil)
        .child(row_el)
        .child(secondary)
        .child(actions)
        .child(header);
    if let Some(caption) = focused_caption {
        root = root.child(caption);
    }
    root
}
