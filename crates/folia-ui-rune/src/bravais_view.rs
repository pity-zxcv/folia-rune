//! Bravais library suite Rune surface (`BravaisStage` + `BravaisWall` +
//! `BravaisSeam` + `BravaisListPanel`).
//!
//! Consumes the fixture-verified pure Bravais cores in [`crate::bravais`]
//! directly (no DOM/CSS string encoding): `bravais_scale`,
//! `resolve_seam_variant`, `resolve_seam_open_width`, `resolve_panel_width`,
//! `compute_bravais_frame`, `bravais_block_size`, `bravais_block_slots`,
//! `plan_bravais_finite`, `resolve_bravais_back_step`, `apply_seam_level`.

use std::path::PathBuf;

use rune::{Color, El, TextStyle, col, el, row, text};

use crate::bravais::{
    BRAVAIS_CELL_SIZE, BRAVAIS_GAP, BRAVAIS_OVERSCAN, BravaisCrumb, BravaisFrameInput,
    LayerSurface, SeamLevel, SeamVariant, blocks_shape_block_size, blocks_shape_slots,
    bravais_scale, compute_bravais_frame, resolve_bravais_back_step, resolve_panel_width,
    resolve_seam_open_width, resolve_seam_variant, resolve_seam_axis, resolve_seam_target,
    resolve_bravais_tilt_deg, resolve_variant_width, BravaisSeamTargetInput, BravaisTiltInput,
    SeamContentVariant, BRAVAIS_TILT_TABLE, interleave_poster_colors, parse_color_channels,
    resolve_bravais_album_palette, resolve_bravais_poster_palette,
};
use crate::collection::{CollectionTrack, HomeSectionData};
use crate::cover::{CoverGridSpec, CoverLibrary, cover_cell};
use crate::wall_fixed::WallView;

/// What the Bravais Rune surface reads and mutates on app state.
pub trait BravaisScreen: CoverLibrary {
    /// The wall handoff session resolved for the home side (upstream
    /// useBravaisWallHandoff's session+role), None outside a handoff.
    fn bravais_wall_handoff(&self) -> Option<crate::wall_handoff::WallHandoffView> {
        None
    }
    fn bravais_viewport(&self) -> (f32, f32);
    fn bravais_camera(&self) -> (f64, f64);
    fn bravais_set_camera(&mut self, center: (f64, f64), tx: &mut rune::Tx);
    fn bravais_seam_level(&self) -> SeamLevel;
    fn bravais_cycle_seam_level(&mut self, tx: &mut rune::Tx);
    fn bravais_restore_seam(&mut self, tx: &mut rune::Tx);
    fn bravais_panel_open(&self) -> bool;
    fn bravais_toggle_panel(&mut self, tx: &mut rune::Tx);

    /// The folders directory's batch panel rows, projected with their
    /// selection targets — upstream layer.home.panel's rows. None whenever
    /// the directory panel is not the open panel.
    fn bravais_directory_rows(
        &self,
    ) -> Option<(
        Vec<crate::bravais::BravaisDirectoryRow>,
        std::collections::HashMap<String, crate::bravais::BravaisDirectoryRowTarget>,
    )> {
        None
    }
    /// A row's selection checkbox click — the tri-state cycle applies the
    /// row's target ids (upstream panel.onToggleRow).
    fn bravais_directory_row_select(&mut self, _row_key: &str, _tx: &mut rune::Tx) {}
    /// A row's expand chevron click (upstream panel.onToggleExpanded).
    fn bravais_directory_row_toggle_expand(&mut self, _node_id: &str, _tx: &mut rune::Tx) {}
    /// The bottom action row's assembled actions (upstream directoryPanelActions).
    fn bravais_directory_actions(&self) -> Vec<crate::bravais_directory_panel::DirectoryPanelAction> {
        Vec::new()
    }
    /// A bottom action button by upstream action id.
    fn bravais_directory_action_run(&mut self, _id: &str, _tx: &mut rune::Tx) {}
    /// The header's select-all toggle (upstream replaceSelection).
    fn bravais_directory_select_all(&mut self, _tx: &mut rune::Tx) {}
    /// (selected, shown) counts for the header readout.
    fn bravais_directory_selection_counts(&self) -> (usize, usize) {
        (0, 0)
    }
    /// The create-playlist form's input state — mirrors the rename pattern.
    fn bravais_directory_create_edit(&self) -> Option<&rune::TextEdit> {
        None
    }
    fn bravais_directory_create_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        None
    }
    fn bravais_directory_create_submit(&mut self, _tx: &mut rune::Tx) {}
    fn bravais_directory_create_cancel(&mut self, _tx: &mut rune::Tx) {}
    /// The remove confirm form's open state and its two answers.
    fn bravais_directory_remove_confirm_open(&self) -> bool {
        false
    }
    fn bravais_directory_remove_confirm(&mut self, _tx: &mut rune::Tx) {}
    fn bravais_directory_remove_cancel(&mut self, _tx: &mut rune::Tx) {}
    /// The open form's error line — upstream keeps failed forms open with
    /// the reason visible.
    fn bravais_directory_form_error(&self) -> Option<&str> {
        None
    }
    /// The root-row hover ops: (render-them, disabled-while-pending) —
    /// upstream gates on capabilities.actions including rescan-root.
    fn bravais_directory_root_ops(&self) -> (bool, bool) {
        (false, false)
    }
    /// A root-row op by upstream action id and the row's root/ignored path.
    fn bravais_directory_root_action(&mut self, _id: &str, _path: &str, _tx: &mut rune::Tx) {}
    /// The remove-root confirm form: the path it confirms while open.
    fn bravais_directory_remove_root_confirm_open(&self) -> Option<&str> {
        None
    }
    fn bravais_directory_remove_root_confirm(&mut self, _tx: &mut rune::Tx) {}
    fn bravais_directory_remove_root_cancel(&mut self, _tx: &mut rune::Tx) {}
    /// The panel-bottom mutation notice while fresh (upstream
    /// useBravaisMutationNotice — 4.2 s then the seam returns to plain).
    fn bravais_directory_notice(&self) -> Option<&str> {
        None
    }
    fn bravais_in_collection(&self) -> bool;
    fn bravais_home_finite(&self) -> bool;
    fn bravais_stack_edges(&self) -> bool;
    fn bravais_collection_tilt(&self) -> bool;

    fn bravais_home_sections(&self) -> &[HomeSectionData];
    fn bravais_home_active_section(&self) -> usize;
    fn bravais_home_select_section(&mut self, index: usize, tx: &mut rune::Tx);
    fn bravais_home_open_card(&mut self, index: usize, tx: &mut rune::Tx);

    fn bravais_collection_tracks(&self) -> &[CollectionTrack];
    /// The upstream projection chain's per-row output (subtitle, hint) aligned with
    /// `bravais_collection_tracks` by index, when the host wires the conversion path.
    /// `None` falls back to the flat artist subtitle.
    fn bravais_projected_rows(&self) -> Option<Vec<(String, Option<String>)>> {
        None
    }
    fn bravais_collection_name(&self) -> &str;
    fn bravais_collection_meta(&self) -> &str;
    /// The open collection layer's upstream kind (`album`, `artist`,
    /// `folder`, or an online collection type). Empty at the home root.
    fn bravais_collection_kind(&self) -> &str {
        ""
    }
    fn bravais_collection_activate_track(&mut self, index: usize, tx: &mut rune::Tx);
    /// A press on a track tile (upstream BravaisTile handleClick +
    /// handleDoubleClick, #834): a plain click grows the focus card and
    /// never plays — clicking the expanded card does nothing; a double
    /// click (same slot showing the same item within the double-click
    /// time, because the grow pans the wall out from under the cursor)
    /// plays the track — except the now-playing track, which resumes when
    /// paused and is never paused or restarted.
    fn bravais_press_track_tile(&mut self, _index: usize, _slot_key: &str, _tx: &mut rune::Tx) {}
    /// Upstream handlers.play: the now-playing track toggles (pauses
    /// playing, resumes paused) — anything else plays. The Enter key on the
    /// expanded card and the focus-card chrome play/pause button go through
    /// this; row-click surfaces keep direct-play semantics.
    fn bravais_play_or_toggle_track(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// Wall pointer pan input (upstream useWallPointerPan): cumulative
    /// drag deltas in screen px, the wall camera scale. Down arms the
    /// gesture, Move pans 1:1 from the gesture start camera past the 7px
    /// threshold, Up launches release-velocity inertia or settles.
    fn bravais_drag_input(&mut self, _phase: rune::Phase, _dx: f64, _dy: f64, _scale: f64, _cancelled: bool, _tx: &mut rune::Tx) {}
    /// Whether a wall pan drag is currently past its threshold — the
    /// grabbing cursor while one is.
    fn bravais_pan_dragging(&self) -> bool { false }
    /// The hover pop transition clock: when the hovered slot last changed
    /// and whether it was an enter.
    fn bravais_hover_motion(&self) -> Option<(std::time::Instant, bool)> { None }
    /// Wall wheel input (upstream wallPanMotion): mouse notches accumulate
    /// into the exponentially-chased pending displacement, trackpad-class
    /// events write directly. Deltas in screen px.
    fn bravais_wheel_input(&mut self, _dx: f64, _dy: f64, _scale: f64, _tx: &mut rune::Tx) {}
    fn bravais_play_all(&mut self, tx: &mut rune::Tx);
    fn bravais_shuffle_all(&mut self, tx: &mut rune::Tx);

    fn bravais_crumbs(&self) -> Vec<BravaisCrumb>;
    fn bravais_pop_crumb(&mut self, index: usize, tx: &mut rune::Tx);
    fn bravais_back(&mut self, tx: &mut rune::Tx);
    fn bravais_has_player(&self) -> bool;

    fn bravais_hovered_slot(&self) -> Option<String>;
    fn bravais_set_hovered_slot(&mut self, slot: Option<String>, tx: &mut rune::Tx);
    fn bravais_focused_slot(&self) -> Option<String>;
    fn bravais_set_focused_slot(&mut self, slot: Option<String>, tx: &mut rune::Tx);
    /// The grown focus card (upstream expandedRef in useBravaisInteractions):
    /// the view-format slot key of the expanded track tile. Track tiles
    /// expand on first activation and play on the second; non-track cards
    /// never expand. None on layers without an expansion.
    fn bravais_expanded_slot(&self) -> Option<String> {
        None
    }
    fn bravais_set_expanded_slot(&mut self, _slot: Option<String>, _tx: &mut rune::Tx) {}
    /// When the expansion last changed — the wall tweens the reflow from
    /// this clock (upstream's layout transition, ~260ms ease-out).
    fn bravais_expanded_since(&self) -> Option<std::time::Instant> {
        None
    }
    /// Focus-card chrome (upstream BravaisFocusCardBody): enqueue the item
    /// through the queue-add behavior, and collect it to the scratchpad.
    fn bravais_enqueue_track(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    fn bravais_collect_track(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// Upstream canSaveToPlaylist: the layer-declared capability — the port
    /// mirrors its online-only shape (the picker answers for account songs).
    fn bravais_can_save_to_playlist(&self, _index: usize) -> bool {
        false
    }
    /// Upstream saveToPlaylist: opens the add-to-playlist picker for the
    /// tile's song (AddToPlaylistHost), never bubbles to the tile press.
    fn bravais_save_to_playlist(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// Whether the item is the queue's current track — the play glyph
    /// toggles pause/resume on it (upstream fb3).
    fn bravais_is_current_track(&self, _index: usize) -> bool {
        false
    }
    fn bravais_playback_playing(&self) -> bool {
        false
    }
    /// B9 batch mode (upstream layer.home.batch): while active, clicks and
    /// Enter only toggle selection — never expand, play, or open. Selected
    /// tiles carry the selection badge.
    fn bravais_batch_active(&self) -> bool {
        false
    }
    fn bravais_batch_selected(&self, _index: usize) -> bool {
        false
    }
    fn bravais_batch_toggle_index(&mut self, _index: usize, _tx: &mut rune::Tx) {}
    /// The layer's start tile (upstream startSlotKey): the slot the user
    /// clicked to open the layer. The wrap offset re-derives from it at render
    /// time, so flipping finite and back restores exactly the same wall.
    fn bravais_start_slot(&self) -> Option<(i32, i32, usize)>;
    fn bravais_note_start_slot(&mut self, slot: (i32, i32, usize));
    /// tweenTo (useBravaisCamera): fly the camera to a target center over
    /// BRAVAIS_CAMERA_TWEEN_S with the upstream cubic-bezier ease, instead
    /// of snapping. Drag/wheel writes cancel the flight (stopCamera).
    fn bravais_fly_camera(&mut self, target: (f64, f64), tx: &mut rune::Tx);
    /// settle (useBravaisCamera): on drag release the camera tweens back
    /// into the finite range when the rubber band carried it outside.
    fn bravais_settle_camera(&mut self, tx: &mut rune::Tx);

    /// `(paper, ink, soft)` surface colors.
    fn bravais_colors(&self) -> (Color, Color, Color);

    // ---- Seam interaction surface (bravaisSeamFocus.ts + the filter field) ----
    /// The filter input's live text — the wall narrows on it every keystroke
    /// (upstream writes the layer session query from the draft; the port's
    /// single source is the edit text, the committed/draft split documented).
    fn bravais_filter_edit(&self) -> &rune::TextEdit;
    fn bravais_filter_edit_mut(&mut self) -> &mut rune::TextEdit;
    /// `filterEditing` — wall typing / the palette's open-filter request /
    /// the spine's filter icon all set it; the input autofocuses while on.
    fn bravais_filter_editing(&self) -> bool;
    fn bravais_set_filter_editing(&mut self, editing: bool, tx: &mut rune::Tx);
    /// Escape with a query: the text clears, editing continues.
    fn bravais_filter_clear(&mut self, tx: &mut rune::Tx);
    /// Escape without a query: editing ends, focus leaves for the wall.
    fn bravais_filter_end(&mut self, tx: &mut rune::Tx);
    /// ↓/Enter: editing ends and the wall's first rank takes keyboard focus
    /// (upstream focusFirst), the query kept.
    fn bravais_filter_hand_to_wall(&mut self, tx: &mut rune::Tx);
    /// The seam content flip (useBravaisSeam): the content column's rotateY
    /// in radians this frame — 0 when no flip runs. Pure function of the
    /// host's flip clock (bravais::seam_flip_angle does the math).
    fn bravais_seam_flip_angle(&self) -> f64 {
        0.0
    }
    // ---- Seam global search (BravaisSeamSearch, 设计稿 §10.5) ----
    /// `/` or the search tool expands the home seam to full width with the
    /// query composition inside — the wall stays alive behind it. Only the
    /// submit leaves the wall for the fullscreen workspace.
    fn bravais_seam_search_open(&self) -> bool {
        false
    }
    fn bravais_seam_search_set_open(&mut self, _open: bool, _tx: &mut rune::Tx) {}
    /// The uncontrolled input (upstream types never go through the layer
    /// description — only the submit hands the query to the surface).
    fn bravais_seam_search_edit(&self) -> Option<&rune::TextEdit> {
        None
    }
    fn bravais_seam_search_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        None
    }
    /// Enter / the primary chrome button: the seam input closes and the
    /// fullscreen search workspace opens with the query submitted.
    fn bravais_seam_search_submit(&mut self, _tx: &mut rune::Tx) {}
    /// The seam menu rows (assembly kernels in bravais_seam_surface) — empty
    /// on layers without a menu, exactly upstream's absent quick cells.
    fn bravais_seam_menu_items(&self) -> Vec<crate::bravais_seam_surface::SeamMenuItem> {
        Vec::new()
    }
    fn bravais_seam_menu_run(&mut self, _id: &str, _tx: &mut rune::Tx) {}
    /// Menu rows carry i18n keys from the assembly kernels; the host resolves
    /// them (with the key itself as the fallback, upstream's missing-key
    /// behaviour in development).
    fn bravais_seam_menu_label(&self, key: &str) -> String {
        key.to_string()
    }

    /// The seam's rename input (upstream's rename prompt ported inline): Some
    /// while a rename draft is open, seeded with the collection's name.
    fn bravais_rename_edit(&self) -> Option<&rune::TextEdit> {
        None
    }
    fn bravais_rename_edit_mut(&mut self) -> Option<&mut rune::TextEdit> {
        None
    }
    /// Enter submits (blank/unchanged never sends — the host trims), Escape
    /// cancels; both close the input exactly like the prompt's buttons.
    fn bravais_rename_submit(&mut self, _tx: &mut rune::Tx) {}
    fn bravais_rename_cancel(&mut self, _tx: &mut rune::Tx) {}
    /// The control index holding seam focus when the station is inside the
    /// seam (positions in `bravais_seam_controls`' order); None on the wall.
    fn bravais_seam_focused_control(&self) -> Option<usize> {
        None
    }
    /// Upstream's edge-tab fallback station: the seam folded, Tab rested on
    /// the restore tab — the tab draws its focus ring.
    fn bravais_seam_edge_tab_focused(&self) -> bool {
        false
    }
}

struct WallItem {
    key: String,
    title: String,
    subtitle: String,
    cover: Option<PathBuf>,
    index: usize,
    is_collection_track: bool,
    /// Upstream `.lattice-poster-badge` content: the kind label with the count
    /// merged for collection cards (`format_collection_badge`), the 1-based
    /// index for collection tracks (`badgeIsIndex`).
    badge: String,
}

/// The item count driving the wall — the collection's tracks or the active
/// home section's cards. Camera clamping needs it outside render.
/// Upstream BravaisTile.tsx `fallbackBackground`: the cover-less tile fill is
/// a hue-derived gradient keyed on the item key — `linear-gradient(145deg,
/// hsl(hue 68% 58%), hsl(hue+52 62% 18%))` with hue = sum of char codes % 360.
fn hsl_color(hue: f32, saturation: f32, lightness: f32, alpha: f32) -> Color {
    let h = (hue % 360.0 + 360.0) % 360.0 / 360.0;
    let q = if lightness < 0.5 { lightness * (1.0 + saturation) } else { lightness + saturation - lightness * saturation };
    let p = 2.0 * lightness - q;
    let channel = |t0: f32| {
        let mut t = t0;
        if t < 0.0 { t += 1.0; }
        if t > 1.0 { t -= 1.0; }
        if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t }
        else if t < 1.0 / 2.0 { q }
        else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 }
        else { p }
    };
    Color { r: channel(h + 1.0 / 3.0), g: channel(h), b: channel(h - 1.0 / 3.0), a: alpha }
}

fn fallback_gradient_stops(key: &str) -> [ (f32, Color); 2 ] {
    let hue: f32 = (key.chars().map(|c| c as u32).sum::<u32>() % 360) as f32;
    [
        (0.0, hsl_color(hue, 0.68, 0.58, 1.0)),
        (1.0, hsl_color(hue + 52.0, 0.62, 0.18, 1.0)),
    ]
}


fn cached_representative_colors(path: &std::path::Path, count: usize) -> Vec<String> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<(PathBuf, usize), Vec<String>>>> = OnceLock::new();
    let key = (path.to_path_buf(), count);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(colors) = cache.lock().ok().and_then(|cache| cache.get(&key).cloned()) {
        return colors;
    }
    let colors = image::open(path)
        .ok()
        .map(|image| {
            let probe = image.thumbnail(50, 50).to_rgba8();
            crate::covercolors::extract_representative_colors_from_pixels(probe.as_raw(), count)
        })
        .unwrap_or_default();
    if let Ok(mut cache) = cache.lock() {
        cache.insert(key, colors.clone());
    }
    colors
}

fn css_srgb_color(color: &str, fallback: Color) -> Color {
    let Some(channels) = parse_color_channels(color) else { return fallback };
    let ch = |value: f64| rune::color::srgb_decode((value / 255.0) as f32);
    Color { r: ch(channels.r), g: ch(channels.g), b: ch(channels.b), a: fallback.a }
}

#[derive(Clone, Copy)]
struct PosterPaletteColors {
    paper: Color,
    ink: Color,
    block: Color,
    block_deep: Color,
    title: Color,
    accent: Color,
    ground: Color,
    ground_deep: Color,
    edge: Color,
}

/// Extract the same representative-cover palette upstream's
/// bravaisPosterPalette derives for the poster seam. The extraction cache is
/// keyed by cover path; upstream caches by cover URL in the React hook.
fn poster_palette_colors(items: &[WallItem]) -> PosterPaletteColors {
    let fallback = |hex: u32| crate::tokens_upstream::srgba(hex, 1.0);
    let mut paths: Vec<PathBuf> = Vec::new();
    for item in items {
        if let Some(path) = &item.cover
            && !paths.iter().any(|existing| existing == path)
        {
            paths.push(path.clone());
        }
        if paths.len() == 3 {
            break;
        }
    }
    let per_cover: Vec<Vec<String>> = paths.iter().map(|path| cached_representative_colors(path, 2)).collect();
    let mut colors = interleave_poster_colors(&per_cover);
    if let Some(first) = paths.first() {
        for color in cached_representative_colors(first, 5) {
            if !colors.iter().any(|existing| *existing == color) {
                colors.push(color);
            }
        }
    }
    let artist = resolve_bravais_poster_palette(&colors);
    let album = resolve_bravais_album_palette(&colors);
    PosterPaletteColors {
        paper: album.as_ref().map_or_else(|| fallback(0xefe9dc), |p| css_srgb_color(&p.paper, fallback(0xefe9dc))),
        ink: album.as_ref().map_or_else(|| fallback(0x141210), |p| css_srgb_color(&p.ink, fallback(0x141210))),
        block: album.as_ref().map_or_else(|| fallback(0x22305f), |p| css_srgb_color(&p.block, fallback(0x22305f))),
        block_deep: album.as_ref().map_or_else(|| fallback(0x141210), |p| css_srgb_color(&p.block_deep, fallback(0x141210))),
        title: album.as_ref().map_or_else(|| fallback(0xecdcae), |p| css_srgb_color(&p.title, fallback(0xecdcae))),
        accent: album.as_ref().map_or_else(|| fallback(0xe4462b), |p| css_srgb_color(&p.accent, fallback(0xe4462b))),
        ground: artist.as_ref().map_or_else(|| fallback(0x5f5f62), |p| css_srgb_color(&p.ground, fallback(0x5f5f62))),
        ground_deep: artist.as_ref().map_or_else(|| fallback(0x4c4c4f), |p| css_srgb_color(&p.ground_deep, fallback(0x4c4c4f))),
        edge: artist.as_ref().map_or_else(|| fallback(0x3a3a3d), |p| css_srgb_color(&p.edge, fallback(0x3a3a3d))),
    }
}

fn bravais_wall_item_count<S: BravaisScreen>(s: &S) -> usize {
    if s.bravais_in_collection() {
        s.bravais_collection_tracks().len()
    } else {
        let sections = s.bravais_home_sections();
        let active = s.bravais_home_active_section().min(sections.len().saturating_sub(1));
        sections.get(active).map(|sec| sec.cards.len()).unwrap_or(0)
    }
}

/// The finite wall's camera clamp (getFiniteCameraRange) for the current
/// state, or None in infinite mode — content bounds from the first
/// item_count ranks, anchor at the seam, seam width the layer's opening.
pub fn finite_camera_range<S: BravaisScreen>(s: &S) -> Option<crate::wall_fixed::CameraRange> {
    if s.bravais_in_collection() || !s.bravais_home_finite() {
        return None;
    }
    let item_count = bravais_wall_item_count(s);
    let viewport = s.bravais_viewport();
    let vw = viewport.0.max(320.0);
    let vh = viewport.1.max(240.0);
    let scale = bravais_scale(vw) as f64;
    let center = s.bravais_camera();
    let view = WallView { width: vw as f64, height: vh as f64, scale, line_x: None };
    let metrics = crate::bravais::bravais_metrics();
    let anchor = (0.0_f64, 0.0_f64);
    let seam_width = if s.bravais_panel_open() {
        resolve_panel_width(vw) as f64
    } else {
        resolve_seam_open_width(LayerSurface::Home, s.bravais_seam_level(), 'x') as f64
    };
    let (_c, _r, _b, _cap, order, _ranks) = crate::wall_fixed::plan_finite_wall(
        item_count, 0, metrics, &view, anchor, None, Some(center),
    );
    let content = crate::wall_fixed::get_ranked_content_bounds(&order, item_count);
    Some(crate::wall_fixed::get_finite_camera_range(
        content,
        anchor,
        &view,
        seam_width,
        crate::wall_fixed::SeamAxis::X,
        crate::wall_fixed::FINITE_CAMERA_PAD,
    ))
}

/// constrain (useBravaisCamera): the finger is elastic (rubber band), the
/// wheel is hard-clamped; infinite layers pan freely.
pub fn constrain_bravais_camera<S: BravaisScreen>(s: &S, center: (f64, f64), dragging: bool) -> (f64, f64) {
    let Some(range) = finite_camera_range(s) else {
        return center;
    };
    let range = crate::bravais_camera::WallCameraRange {
        min_x: range.min_x,
        max_x: range.max_x,
        min_y: range.min_y,
        max_y: range.max_y,
    };
    crate::bravais_camera::constrain_camera_center(center, Some(&range), dragging)
}

/// The seam's focusable controls in render order — the single ordering source
/// the renderer's focus rings and the host's keyboard queries share, standing
/// in for upstream's DOM-order `querySelectorAll` over the live seam. Order is
/// the seam's visual top-to-bottom: header chrome, then tabs or the
/// collection's play/shuffle, then the filter input, then the menu rows.
/// Hidden seam: nothing — upstream's empty list, where Tab falls to the edge
/// tab. Spine: the two rail buttons.
pub fn bravais_seam_controls<S: BravaisScreen>(s: &S) -> Vec<crate::bravais_seam_focus::SeamControl> {
    use crate::bravais_seam_focus::SeamControl;
    let surface = if s.bravais_in_collection() { LayerSurface::Collection } else { LayerSurface::Home };
    let variant = resolve_seam_variant(surface, s.bravais_seam_level());
    let hidden = !s.bravais_panel_open() && variant == SeamVariant::None;
    if hidden {
        return Vec::new();
    }
    let mut controls = vec![
        SeamControl::action("panel-toggle"),
        SeamControl::action("seam-toggle"),
    ];
    if matches!(variant, SeamVariant::Spine | SeamVariant::HomeSpine) && !s.bravais_panel_open() {
        return controls;
    }
    if s.bravais_in_collection() {
        controls.push(SeamControl::action("play-all"));
        controls.push(SeamControl::action("shuffle-all"));
    } else {
        let sections = s.bravais_home_sections();
        let active = s.bravais_home_active_section();
        for (index, section) in sections.iter().enumerate() {
            controls.push(SeamControl::tab(&section.key, index == active));
        }
    }
    controls.push(SeamControl::filter_input());
    for item in s.bravais_seam_menu_items() {
        let mut control = SeamControl::action(&format!("menu:{}", item.id));
        control.focusable = !item.disabled;
        controls.push(control);
    }
    controls
}

/// The Bravais stage surface: full-viewport tiled wall split by a live paper
/// seam, shared across Home and Collection layers.
pub fn bravais_screen<S: BravaisScreen + 'static>(key: &'static str, s: &S) -> El {
    let viewport = s.bravais_viewport();
    let vw = viewport.0.max(320.0);
    let vh = viewport.1.max(240.0);
    let (paper, ink, soft) = s.bravais_colors();
    let scale = bravais_scale(vw) as f64;
    let in_collection = s.bravais_in_collection();
    let panel_open = s.bravais_panel_open();
    let seam_level = s.bravais_seam_level();
    let surface = if in_collection {
        LayerSurface::Collection
    } else {
        LayerSurface::Home
    };
    let variant = resolve_seam_variant(surface, seam_level);

    // The seam global search (BravaisSeamSearch): `/` expands the home seam
    // to full width in place — the query composes inside the seam with the
    // wall alive behind; only the submit leaves for the workspace.
    let search_open = !in_collection && !panel_open && s.bravais_seam_search_open();
    // resolveSeamTarget: form > panel > search > filter expansion > poster
    // (album/artist full level, infinite wall) > the user's seam level. The
    // poster's 46%-viewport width is the structural difference from the
    // generic 300px information strip.
    let filter_open = s.bravais_filter_editing();
    let filter_query = s.bravais_filter_edit().text.clone();
    let finite_collection = in_collection && !filter_query.trim().is_empty();
    let poster_layer = in_collection
        && matches!(s.bravais_collection_kind(), "album" | "artist")
        && !finite_collection;
    let mut target_input = BravaisSeamTargetInput::new(surface, seam_level, vw);
    target_input.panel_open = panel_open;
    target_input.filter_open = filter_open;
    target_input.search_open = search_open;
    target_input.poster = poster_layer;
    let (target_width, content_variant) = resolve_seam_target(&target_input);
    let open_width = target_width as f64;
    let target_axis = resolve_seam_axis(content_variant, false);
    let content_width = resolve_variant_width(content_variant, vw, target_axis).max(1.0) as f64;
    let tilt_deg = resolve_bravais_tilt_deg(
        &BravaisTiltInput {
            variant: content_variant,
            open_width: target_width,
            target_axis,
            rendered_axis: target_axis,
            finite: finite_collection || (!in_collection && s.bravais_home_finite()),
            reduced_motion: false,
            collection_tilt: s.bravais_collection_tilt(),
        },
        BRAVAIS_TILT_TABLE,
    ) as f64;
    let poster_opening = content_variant == SeamContentVariant::Poster;
    let center = s.bravais_camera();
    let view = WallView {
        width: vw as f64,
        height: vh as f64,
        scale,
        line_x: None,
    };
    let anchor_x = 0.0_f64;
    let frame = compute_bravais_frame(&BravaisFrameInput {
        center,
        view,
        anchor_x: Some(anchor_x),
        anchor_y: None,
        open_width,
        content_width,
        hidden: !panel_open && !search_open && variant == SeamVariant::None,
        poster: poster_opening,
        tilt_deg,
        lift_y: 0.0,
    });

    let sections = s.bravais_home_sections();
    let active_sec = s
        .bravais_home_active_section()
        .min(sections.len().saturating_sub(1));

    let items: Vec<WallItem> = if in_collection {
        let projected_rows = s.bravais_projected_rows();
        s.bravais_collection_tracks()
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let projected = projected_rows.as_ref().and_then(|rows| rows.get(i).cloned());
                WallItem {
                    key: format!("track:{}", t.id),
                    title: t.title.clone(),
                    subtitle: projected.as_ref().map(|(subtitle, _)| subtitle.clone()).unwrap_or_else(|| t.artist.clone().unwrap_or_default()),
                    cover: t.cover.clone(),
                    index: i,
                    is_collection_track: true,
                    badge: format!("{}", i + 1),
                }
            })
            .collect()
    } else {
        sections
            .get(active_sec)
            .map(|sec| {
                sec.cards
                    .iter()
                    .enumerate()
                    .map(|(i, c)| WallItem {
                        key: format!("card:{}", c.id),
                        title: c.name.clone(),
                        subtitle: if c.secondary.is_empty() {
                            format!("{}", c.track_count)
                        } else {
                            format!("{} · {}", c.secondary, c.track_count)
                        },
                        cover: c.cover.clone(),
                        index: i,
                        is_collection_track: false,
                        badge: crate::bravais::format_collection_badge(
                            &c.kind_label,
                            if c.track_count > 0 { Some(c.track_count as u64) } else { None },
                        ),
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    // The seam filter narrows the wall in place — upstream's layer session
    // query; item.index survives the narrowing so activation still keys the
    // unfiltered track list.
    let query = filter_query;
    let items: Vec<WallItem> = if query.trim().is_empty() {
        items
    } else {
        items
            .into_iter()
            .filter(|item| crate::bravais_seam_filter::seam_filter_matches(&query, &item.title, &item.subtitle))
            .collect()
    };

    let wall = build_wall(s, &items, &frame, anchor_x, center, vw, vh, paper, ink, soft);
    let seam = build_seam(
        s,
        &sections,
        active_sec,
        &items,
        &frame,
        variant,
        panel_open,
        in_collection,
        search_open,
        vw,
        vh,
        paper,
        ink,
        soft,
    );

    // IF-7 (upstream useWallPointerPan): the wall pans even when the press
    // starts on a tile, and a press that becomes a drag never clicks the tile.
    // Rune expresses this as ancestor drag claiming (claims_drag_axis drops the
    // descendant's press without firing on_press), but a claim is single-axis,
    // so two nested layers split the axes; whichever direction leads claims the
    // press. Both forward to the same state handler. Releases inside the 7px
    // threshold (upstream DRAG_THRESHOLD_PX) still click, exactly as upstream.
    let pan_layers = {
        let drag_v = |s: &mut S, drag: &mut rune::Drag, tx: &mut rune::Tx| {
            let sc = bravais_scale(s.bravais_viewport().0.max(320.0)) as f64;
            s.bravais_drag_input(drag.phase, drag.dx as f64, drag.dy as f64, sc, drag.cancelled(), tx);
        };
        let inner = el()
            .key("bravais_pan_v")
            .absolute(0.0, 0.0)
            .w(vw)
            .h(vh)
            .claims_drag_axis(false)
            .drag_threshold(7.0)
            .on_drag(drag_v)
            .child(wall);
        el()
            .key("bravais_pan_h")
            .absolute(0.0, 0.0)
            .w(vw)
            .h(vh)
            .claims_drag_axis(true)
            .drag_threshold(7.0)
            .on_drag(move |s: &mut S, drag: &mut rune::Drag, tx: &mut rune::Tx| {
                let sc = bravais_scale(s.bravais_viewport().0.max(320.0)) as f64;
                s.bravais_drag_input(drag.phase, drag.dx as f64, drag.dy as f64, sc, drag.cancelled(), tx);
            })
            .child(inner)
    };

    // Upstream withTilt: the two wall halves turn as one layer around the
    // seam's right-edge pivot. The wall element spans the viewport, so the
    // pivot normalizes directly into Rune's unit origin.
    let pan_layers = if frame.tilt_deg.abs() >= 0.001 {
        pan_layers
            .origin(
                (frame.tilt_pivot_x as f32 / vw).clamp(-4.0, 5.0),
                (frame.tilt_pivot_y as f32 / vh).clamp(-4.0, 5.0),
            )
            .rotate((frame.tilt_deg as f32).to_radians())
            .rotate_motion(rune::Anim::INSTANT)
    } else {
        pan_layers
    };

    let mut root = el()
        .key(key)
        .absolute(0.0, 0.0)
        .w(vw)
        .h(vh)
        .fill(paper)
        .clip_x()
        .clip_y()
        .cursor(if s.bravais_pan_dragging() { rune::el::Cursor::Grabbing } else { rune::el::Cursor::Grab })
        .on_wheel(move |s: &mut S, ev: rune::WheelEvent, tx: &mut rune::Tx| {
            let sc = bravais_scale(s.bravais_viewport().0.max(320.0)) as f64;
            s.bravais_wheel_input(ev.dx as f64, ev.dy as f64, sc, tx);
            true
        })
        .child(pan_layers)
        .child(seam);

    // Floating restore tab when seam is hidden (matches `frame.tab_visible`).
    if frame.tab_visible && !panel_open {
        let tab_x = if frame.tab_side_left { 16.0 } else { (vw - 52.0).max(16.0) };
        root = root.child(
            el()
                .key("bravais_seam_restore")
                .absolute(tab_x, 56.0)
                .w(36.0)
                .h(36.0)
                .radius(18.0)
                .fill(Color { a: 0.12, ..ink })
                .border(1.0, Color { a: 0.16, ..ink })
                .center()
                .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_restore_seam(tx))
                .border(if s.bravais_seam_edge_tab_focused() { 1.5 } else { 0.0 }, soft)
                .child(text("≡").font(TextStyle::new(15.0, 500.0)).color(ink)),
        );
    }

    // Back-to-player / back-layer chrome disc (top-left, below titlebar).
    let can_back = resolve_bravais_back_step(
        panel_open,
        false,
        in_collection,
        s.bravais_has_player(),
    )
    .is_some();
    if can_back {
        root = root.child(
            el()
                .key("bravais_back")
                .absolute(20.0, 52.0)
                .w(38.0)
                .h(38.0)
                .radius(19.0)
                .fill(Color { a: 0.10, ..ink })
                .border(1.0, Color { a: 0.14, ..ink })
                .center()
                .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_back(tx))
                .child(text("‹").font(TextStyle::new(18.0, 500.0)).color(ink)),
        );
    }

    root
}

#[allow(clippy::too_many_arguments)]
fn build_wall<S: BravaisScreen + 'static>(
    s: &S,
    items: &[WallItem],
    frame: &crate::bravais::BravaisFrame,
    anchor_x: f64,
    center: (f64, f64),
    vw: f32,
    vh: f32,
    paper: Color,
    ink: Color,
    soft: Color,
) -> El {
    let mut wall = el()
        .key("bravais_wall")
        .absolute(0.0, 0.0)
        .w(vw)
        .h(vh);

    if items.is_empty() {
        return wall.center().child(
            text("No items")
                .font(TextStyle::new(14.0, 400.0))
                .color(soft),
        );
    }

    let block = blocks_shape_block_size();
    let bw = block.0.max(1.0);
    let bh = block.1.max(1.0);
    let overscan = BRAVAIS_OVERSCAN as f64;
    let sc = frame.scale.max(0.1);
    let min_wx = (-overscan - frame.left.0.max(frame.right.0)) / sc;
    let max_wx = (vw as f64 + overscan - frame.left.0.min(frame.right.0)) / sc;
    let min_wy = (-overscan - frame.left.1.max(frame.right.1)) / sc;
    let max_wy = (vh as f64 + overscan - frame.left.1.min(frame.right.1)) / sc;

    let col_min = (min_wx / bw).floor() as i32 - 1;
    let col_max = (max_wx / bw).ceil() as i32 + 1;
    let row_min = (min_wy / bh).floor() as i32 - 1;
    let row_max = (max_wy / bh).ceil() as i32 + 1;

    let wrap_offset = crate::wall_start_tile::get_start_wrap_offset(s.bravais_start_slot(), items.len().max(1), 0);
    let hovered = s.bravais_hovered_slot();
    let focused = s.bravais_focused_slot();
    let finite = !s.bravais_in_collection() && s.bravais_home_finite();
    let scale_factor = s.window_scale();
    let stack_edges = s.bravais_stack_edges() && !s.bravais_in_collection();
    let gap = BRAVAIS_GAP as f64;

    let mut tiles: Vec<El> = Vec::new();

    // Upstream resolveSlotItem, two modes. The finite wall is planFiniteWall:
    // the fewest whole blocks holding the items, centred on the seam origin
    // and grown to cover the screen, items filling the strict rank order
    // (rankSlots) — every item at most once, unused slots bare wall. The
    // infinite wall follows startTile.ts: position p of the repeating period
    // shows item p mod N, the wrap offset rotating so the start tile shows
    // item 0.
    let mut placements: Vec<(i32, i32, usize, crate::wall_fixed::WallSlot, usize)> = Vec::new();
    if finite {
        let metrics = crate::bravais::bravais_metrics();
        let view = WallView { width: vw as f64, height: vh as f64, scale: sc, line_x: None };
        let start_key = s.bravais_start_slot().map(|(c, r, i)| crate::wall_fixed::wall_slot_key(c, r, i));
        let (_cols, _rows, _bounds, _capacity, order, _ranks) = crate::wall_fixed::plan_finite_wall(
            items.len(),
            0,
            metrics,
            &view,
            (anchor_x, 0.0),
            start_key.as_deref(),
            Some(center),
        );
        for (rank, slot) in order.iter().enumerate() {
            if rank >= items.len() {
                break;
            }
            let Some((c, r, slot_idx)) = crate::wall_fixed::parse_wall_slot_key(&slot.key) else {
                continue;
            };
            placements.push((c, r, slot_idx, slot.clone(), rank));
        }
    } else {
        // The grown focus card (upstream resolveFocusReflow): the block
        // holding the expanded slot lays out through layoutFocusedBlock —
        // the expanded tile covers its 6x6 gear and the block's other slots
        // reflow into the leftover space. Item identity stays keyed on the
        // slot index, exactly like upstream's slots surviving the reflow.
        let expanded_block = s.bravais_expanded_slot().and_then(|key| {
            let rest = key.strip_prefix("bravais_slot_")?;
            let mut parts = rest.split('_');
            Some((
                parts.next()?.parse::<i32>().ok()?,
                parts.next()?.parse::<i32>().ok()?,
                parts.next()?.parse::<usize>().ok()?,
            ))
        });
        for r in row_min..=row_max {
            for c in col_min..=col_max {
                let reflowed = match expanded_block {
                    Some((ec, er, eidx)) if ec == c && er == r => crate::wall_fixed::layout_focused_block(
                        c,
                        r,
                        eidx,
                        crate::bravais::bravais_metrics(),
                    ),
                    _ => None,
                };
                match reflowed {
                    Some(slots) => {
                        // Expansion motion (upstream wallReflowMotion):
                        // every slot of the block interpolates from its base
                        // gear to the reflowed one along the mass-1 spring
                        // (stiffness 300, damping 34 — no overshoot), the
                        // duration scaling with the block's displacement.
                        // Camera transforms apply after the interpolation,
                        // so pans never fight the tween.
                        let elapsed = s.bravais_expanded_since().map(|at| at.elapsed().as_secs_f64());
                        let eased = match elapsed {
                            Some(t) => {
                                // The block's 6x6 spans 5 cells + gaps;
                                // use the block width as the displacement scale.
                                let span = 5.0 * 136.0;
                                let settle = crate::bravais::bravais_reflow_settle_s(span);
                                if t >= settle { 1.0 } else { crate::bravais::bravais_reflow_spring(t) }
                            }
                            None => 1.0,
                        };
                        let base = if eased < 1.0 { Some(blocks_shape_slots(c, r)) } else { None };
                        for mut slot in slots {
                            let slot_idx = slot.slot_index;
                            if let (Some(base_slots), true) = (&base, eased < 1.0) {
                                if let Some(b) = base_slots.get(slot_idx) {
                                    let inv = 1.0 - eased;
                                    slot.x = b.x as f64 * inv + slot.x * eased;
                                    slot.y = b.y as f64 * inv + slot.y * eased;
                                    slot.width = b.width as f64 * inv + slot.width * eased;
                                    slot.height = b.height as f64 * inv + slot.height * eased;
                                }
                            }
                            let Some(index) = crate::wall_start_tile::get_infinite_slot_item((c, r, slot_idx), items.len(), wrap_offset, 0) else {
                                continue;
                            };
                            placements.push((c, r, slot_idx, slot, index));
                        }
                    }
                    None => {
                        let slots = blocks_shape_slots(c, r);
                        for (slot_idx, slot) in slots.iter().enumerate() {
                            let Some(index) = crate::wall_start_tile::get_infinite_slot_item((c, r, slot_idx), items.len(), wrap_offset, 0) else {
                                continue;
                            };
                            placements.push((c, r, slot_idx, slot.clone(), index));
                        }
                    }
                }
            }
        }
    }

    // The flip wave's clock shares the store's epoch-ms timebase; the pitch
    // in screen pixels scales the stagger exactly as upstream's
    // getWallHandoffPitchPx.
    let handoff = s.bravais_wall_handoff();
    let flip_now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0);
    let flip_pitch_px = crate::lattice_wall::get_pitch(crate::bravais::bravais_metrics()) * sc;

    for (c, r, slot_idx, slot, item_idx) in &placements {
        let (c, r, slot_idx) = (*c, *r, *slot_idx);
        let slot = slot;
        let item_idx = *item_idx;
        {
                let Some(item) = items.get(item_idx) else {
                    continue;
                };

                let is_right = slot.x >= anchor_x;
                let cam = if is_right { frame.right } else { frame.left };
                let sx = slot.x * sc + cam.0;
                let sy = slot.y * sc + cam.1;
                let sw = slot.width * sc;
                let sh = slot.height * sc;

                if sx + sw < -overscan || sx > vw as f64 + overscan || sy + sh < -overscan || sy > vh as f64 + overscan {
                    continue;
                }

                let slot_key = format!("bravais_slot_{c}_{r}_{slot_idx}");
                let is_hovered = hovered.as_deref() == Some(slot_key.as_str());
                let is_focused = focused.as_deref() == Some(slot_key.as_str());
                // Hover pop animates over upstream's 300ms ease-out
                // (bravais.css transform transition); focus pops snap.
                let hover_factor = if is_hovered {
                    match s.bravais_hover_motion() {
                        Some((at, true)) => {
                            let t = (at.elapsed().as_secs_f64() / 0.3).min(1.0);
                            1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
                        }
                        _ => 1.0,
                    }
                } else {
                    // The leave half needs the vacated slot's identity,
                    // which the hover state no longer carries — it snaps.
                    0.0
                };
                let pop = if is_focused { gap * sc } else { gap * sc * hover_factor };
                let px = (sx - pop) as f32;
                let py = (sy - pop) as f32;
                let pw = (sw + pop * 2.0).max(BRAVAIS_CELL_SIZE as f64 * 0.25) as f32;
                let ph = (sh + pop * 2.0).max(BRAVAIS_CELL_SIZE as f64 * 0.25) as f32;

                let idx = item.index;
                let is_track = item.is_collection_track;
                let slot_address = (c, r, slot_idx);
                let slot_key_hover = slot_key.clone();
                let slot_key_focus = slot_key.clone();

                let mut tile = el()
                    .key(slot_key.clone())
                    .absolute(px, py)
                    .w(pw)
                    .h(ph)
                    .radius(6.0)
                    .linear_gradient(145.0f32.to_radians(), fallback_gradient_stops(item.key.as_str()))
                    .border(
                        if is_focused || is_hovered { 1.5 } else if stack_edges { 1.0 } else { 0.5 },
                        Color { a: if is_focused || is_hovered { 0.45 } else { 0.14 }, ..ink },
                    )
                    .clip_x()
                    .clip_y()
                    .on_hover_change(move |s: &mut S, inside: bool, tx: &mut rune::Tx| {
                        s.bravais_set_hovered_slot(if inside { Some(slot_key_hover.clone()) } else { None }, tx);
                    })
                    .cursor(rune::el::Cursor::Pointer)
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        s.bravais_set_focused_slot(Some(slot_key_focus.clone()), tx);
                        if is_track && s.bravais_batch_active() {
                            // B9 batch mode (upstream GridMap onSelect early
                            // return): a click only toggles the selection.
                            s.bravais_batch_toggle_index(idx, tx);
                        } else if is_track {
                            // Upstream activate + #834: a click grows the
                            // focus card and never plays; the double click
                            // plays. All inside the state-side handler.
                            s.bravais_press_track_tile(idx, slot_key_focus.as_str(), tx);
                        } else {
                            // Opening a layer from a tile makes that tile the
                            // new layer's start tile (upstream useBravaisInteractions).
                            s.bravais_set_expanded_slot(None, tx);
                            s.bravais_note_start_slot(slot_address);
                            s.bravais_home_open_card(idx, tx);
                        }
                    });

                // The flip wave's rotateY, evaluated per frame from the wave
                // clock (upstream handoffTransform: perspective 1400px at the
                // tile's own centre). Instant motion: the view pass already
                // supplies the exact per-frame pose.
                if let Some(h) = handoff.as_ref() {
                    let screen_rect = crate::wall_handoff::WallHandoffRect {
                        x: sx,
                        y: sy,
                        width: sw,
                        height: sh,
                    };
                    let flip = crate::wall_handoff::poster_flip_in_wave(
                        h,
                        &screen_rect,
                        flip_pitch_px,
                        (vw as f64, vh as f64),
                        flip_now_ms,
                    );
                    let angle = match flip {
                        crate::wall_handoff::FlipRender::Upright => 0.0,
                        crate::wall_handoff::FlipRender::Hold => -90.0_f64.to_radians(),
                        crate::wall_handoff::FlipRender::Angle(radians) => radians,
                    };
                    if angle != 0.0 {
                        tile = tile
                            .rotate_y(angle as f32)
                            .perspective(crate::wall_handoff::WALL_HANDOFF_PERSPECTIVE_PX as f32)
                            .rotate_y_motion(rune::Anim::INSTANT);
                    }
                }

                if let Some(ref path) = item.cover {
                    let spec = CoverGridSpec {
                        cell: pw.max(ph),
                        gap: 0.0,
                        radius: 6.0,
                    };
                    tile = tile.child(cover_cell(
                        format!("{slot_key}_cover"),
                        s.image_cache(),
                        path,
                        spec,
                        scale_factor,
                    ));
                }

                // Upstream wall.css `.lattice-poster-shade`: a full-tile vertical
                // scrim (5% at 34% -> 24% at 56% -> 92% at the bottom) keeps the
                // in-tile copy legible over covers and the fallback gradient.
                // The shade ink is near-black in both themes (upstream reads it
                // off --lattice-shade-rgb, dark in practice).
                tile = tile.child(
                    el()
                        .key(format!("{slot_key}_shade"))
                        .absolute(0.0, 0.0)
                        .w(pw)
                        .h(ph)
                        .linear_gradient(180.0f32.to_radians(), [
                            (0.34, Color { r: 0.02, g: 0.02, b: 0.03, a: 0.05 }),
                            (0.56, Color { r: 0.02, g: 0.02, b: 0.03, a: 0.24 }),
                            (1.0, Color { r: 0.02, g: 0.02, b: 0.03, a: 0.92 }),
                        ]),
                );

                // Upstream `.lattice-poster-badge`: type label (count merged)
                // top-left — inset 14px, padding 5px 8px, 11px/800 over a 62%
                // shade plate, light text in both themes.
                {
                    let badge = &item.badge;
                    if !badge.is_empty() {
                        tile = tile.child(
                            el()
                                .key(format!("{slot_key}_badge"))
                                .absolute(10.0, 10.0)
                                .px(8.0)
                                .py(4.0)
                                .fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 0.62 })
                                .child(
                                    text(badge.clone())
                                        .font(TextStyle::new(10.0, 800.0))
                                        .color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.92 }),
                                ),
                        );
                    }
                }

                // Upstream `.lattice-poster-copy`: in-tile bottom-left copy
                // (inset 17px, column gap 5px) — strong title over the shade,
                // small subtitle. Light text rides the scrim in both themes.
                tile = tile.child(
                    col()
                        .key(format!("{slot_key}_cap"))
                        .absolute(12.0, (ph - 46.0).max(0.0))
                        .w((pw - 24.0).max(0.0))
                        .h(46.0_f32.min(ph))
                        .gap(3.0)
                        .child(
                            text(item.title.clone())
                                .font(TextStyle::new(12.0, 700.0))
                                .color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.96 }),
                        )
                        .child(
                            text(item.subtitle.clone())
                                .font(TextStyle::new(10.0, 400.0))
                                .color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.66 }),
                        ),
                );


                // Upstream BravaisTileQuickActions: track tiles at least 120px
                // wide carry a top-right hover row — collect to the scratchpad
                // (pencil), save to a playlist (star, online-capable songs
                // only). Inset 12px, 6px gap, 32px square chrome buttons over a
                // 38% black plate, revealed by tile hover or keyboard focus
                // exactly like the CSS hover/focus-within pair. Buttons are
                // separate elements, so presses never reach the tile's expand
                // handler (upstream stopPropagation).
                let is_expanded_tile = is_track && s.bravais_expanded_slot().as_deref() == Some(slot_key.as_str());
                if is_track
                    && !is_expanded_tile
                    && (is_hovered || is_focused)
                    && pw >= 120.0
                {
                    let idx_q = item_idx;
                    let can_save = s.bravais_can_save_to_playlist(item_idx);
                    let mut quick = row()
                        .key(format!("{slot_key}_quick"))
                        .absolute((pw - 12.0 - if can_save { 70.0 } else { 32.0 }).max(0.0), 12.0)
                        .gap(6.0);
                    let plate = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.38 };
                    let glyph_color = Color { r: 1.0, g: 1.0, b: 1.0, a: 0.92 };
                    quick = quick.child(
                        el()
                            .key(format!("{slot_key}_qcollect"))
                            .w(32.0)
                            .h(32.0)
                            .center()
                            .radius(12.0)
                            .fill(plate)
                            .cursor(rune::el::Cursor::Pointer)
                            .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                s.bravais_collect_track(idx_q, tx);
                            })
                            .child(
                                text(format!("✎"))
                                    .font(TextStyle::new(15.0, 400.0))
                                    .color(glyph_color),
                            ),
                    );
                    if can_save {
                        quick = quick.child(
                            el()
                                .key(format!("{slot_key}_qsave"))
                                .w(32.0)
                                .h(32.0)
                                .center()
                                .radius(12.0)
                                .fill(plate)
                                .cursor(rune::el::Cursor::Pointer)
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                    s.bravais_save_to_playlist(idx_q, tx);
                                })
                                .child(
                                    text(format!("☆"))
                                        .font(TextStyle::new(15.0, 400.0))
                                        .color(glyph_color),
                                ),
                        );
                    }
                    tile = tile.child(quick);
                }

                // Focus-card chrome (upstream BravaisFocusCardBody): on the
                // expanded track tile, a bottom-right row — play/pause
                // (pause on the current track while playing, upstream fb3),
                // enqueue through the queue-add behavior, collect to the
                // scratchpad. Clicks do not bubble in upstream; here the
                // buttons are separate elements so the tile press never sees
                // them.
                if is_track && s.bravais_expanded_slot().as_deref() == Some(slot_key.as_str()) {
                    let playing_now = s.bravais_is_current_track(item_idx) && s.bravais_playback_playing();
                    let glyph = if playing_now { "\u{23f8}" } else { "\u{25b6}" };
                    let idx_play = item_idx;
                    let idx_enq = item_idx;
                    let idx_col = item_idx;
                    // Chrome reveal (upstream WALL_REFLOW_CONTROLS_REVEAL):
                    // the row starts 140ms after the card starts growing,
                    // fades in over 240ms rising 12px from below.
                    let reveal_t = s.bravais_expanded_since().map(|at| at.elapsed().as_secs_f64()).unwrap_or(1.0);
                    let reveal = ((reveal_t - 0.140) / 0.240).clamp(0.0, 1.0) as f32;
                    let rise = 12.0 * (1.0 - reveal);
                    let chrome = row()
                        .key(format!("{slot_key}_chrome"))
                        .absolute(pw - 3.0 * 40.0 - 16.0, (ph - 48.0).max(0.0) + rise)
                        .opacity(reveal)
                        .gap(4.0)
                        .child(
                            el()
                                .key(format!("{slot_key}_chrome_play"))
                                .w(40.0)
                                .h(40.0)
                                .center()
                                .radius(20.0)
                                .fill(Color { a: 0.72, ..paper })
                                .child(text(glyph).font(TextStyle::new(16.0, 400.0)).color(ink))
                                .cursor(rune::el::Cursor::Pointer)
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                    s.bravais_play_or_toggle_track(idx_play, tx);
                                }),
                        )
                        .child(
                            el()
                                .key(format!("{slot_key}_chrome_enqueue"))
                                .w(40.0)
                                .h(40.0)
                                .center()
                                .radius(20.0)
                                .fill(Color { a: 0.72, ..paper })
                                .child(text("+").font(TextStyle::new(16.0, 400.0)).color(ink))
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                    s.bravais_enqueue_track(idx_enq, tx);
                                }),
                        )
                        .child(
                            el()
                                .key(format!("{slot_key}_chrome_collect"))
                                .w(40.0)
                                .h(40.0)
                                .center()
                                .radius(20.0)
                                .fill(Color { a: 0.72, ..paper })
                                .child(text("\u{1f4d3}").font(TextStyle::new(14.0, 400.0)).color(ink))
                                .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                    s.bravais_collect_track(idx_col, tx);
                                }),
                        );
                    tile = tile.child(chrome);
                }


                // B9 batch-mode selection badge (upstream selectionKeys
                // render): a corner check disc on selected tiles.
                if is_track && s.bravais_batch_active() && s.bravais_batch_selected(item_idx) {
                    let badge = el()
                        .key(format!("{slot_key}_batchsel"))
                        .absolute(6.0, 6.0)
                        .w(22.0)
                        .h(22.0)
                        .center()
                        .radius(11.0)
                        .fill(Color { a: 0.9, ..ink })
                        .child(text("\u{2713}").font(TextStyle::new(13.0, 600.0)).color(paper));
                    tile = tile.child(badge);
                }

                // Upstream bravais.css hover/focus pop: the tile face scales
                // out by exactly one gap on each side — (w + gap*2) / w per
                // axis — 300ms ease-out, never on empty wall frames or the
                // expanded focus card. Rune springs the scale_xy change on the
                // element's layout spring; center origin matches upstream's
                // transform-origin 50% 50%.
                if (is_focused || is_hovered) && !is_expanded_tile {
                    tile = tile.scale_xy((pw + 16.0) / pw.max(1.0), (ph + 16.0) / ph.max(1.0));
                }

                // Upstream wall.css `.lattice-poster.is-expanded`
                // --lattice-poster-elevation: 0 42px 110px rgb(0 0 0 / 74%)
                // dark / 25% daylight — the focus card lifts off the wall.
                // Non-stack tiles otherwise carry NO elevation upstream
                // (the base shadow list is transparent by design).
                if is_expanded_tile {
                    // Daylight detection off the paper ink the wall already
                    // receives — upstream keys the alpha off .is-daylight.
                    let daylight = paper.r + paper.g + paper.b > 1.5;
                    let shadow_alpha = if daylight { 0.25 } else { 0.74 };
                    tile = tile.box_shadow(rune::Shadow {
                        x: 0.0,
                        y: 42.0,
                        blur: 110.0,
                        spread: 0.0,
                        color: Color { r: 0.0, g: 0.0, b: 0.0, a: shadow_alpha },
                        inset: false,
                    });
                }

                // Upstream bravaisTileKinds.css `.is-stack`: collection cards
                // wear two stacked page layers — zero-blur offsets 3px/6px
                // down-right, page colors mixed from the theme background and
                // the poster ink (near 66/34, far 80/20). The edges retract
                // under hover/focus, matching upstream's 0-offset elevation.
                if stack_edges && !is_track && !is_focused && !is_hovered {
                    for (off, ink_share) in [(6.0_f32, 0.20_f32), (3.0, 0.34)] {
                        tiles.push(
                            el()
                                .key(format!("{slot_key}_page{off}"))
                                .absolute(px + off, py + off)
                                .w(pw)
                                .h(ph)
                                .radius(6.0)
                                .fill(css_color_mix(paper, ink, 1.0 - ink_share))
                                .border(0.5, Color { a: 0.18, ..ink }),
                        );
                    }
                }

                tiles.push(tile);
        }
    }

    for tile in tiles {
        wall = wall.child(tile);
    }
    wall
}

/// Vertical-text column: upright per-glyph stacking, the CJK half of CSS
/// `writing-mode: vertical-rl` (upstream .bravais-seam-vtitle /
/// .bravais-seam-tabs button). Deviation noted for Latin-only labels: CSS
/// mixed orientation rotates Latin runs 90 degrees, while this stacks all
/// glyphs upright — upstream's own tab labels read upright-stacked in
/// captures and the seam's labels are CJK-dominant, so the approximation is
/// the slice-2 tradeoff; a rotated-run refinement is the fast-follow if
/// Latin labels ever land in the seam.
fn vertical_text(key: String, label: &str, size: f32, weight: f32, color: Color) -> El {
    // CSS mixed orientation: CJK glyphs stack upright; Latin runs rotate 90
    // degrees clockwise as one horizontal run. The rune rotation is a visual
    // transform, so the run lays out horizontally inside a container sized to
    // the rotated extents (width = cap band, height = estimated run width)
    // and centers — rotation about the element center then fills it.
    let font = TextStyle::new(size, weight);
    let mut column = col().key(key).items_center().gap((size * 0.12).max(1.0));
    let mut latin = String::new();
    let mut runs: Vec<El> = Vec::new();
    let flush_latin = |latin: &mut String, runs: &mut Vec<El>| {
        if latin.is_empty() {
            return;
        }
        let est_w = latin.chars().count() as f32 * size * 0.62 + size * 0.4;
        let band = (size * 1.35).max(14.0);
        runs.push(
            el()
                .key(format!("vrun_{runs_len}", runs_len = runs.len()))
                .w(band)
                .h(est_w)
                .center()
                .child(
                    text(latin.clone())
                        .font(font)
                        .color(color)
                        .rotate(std::f32::consts::FRAC_PI_2),
                ),
        );
        latin.clear();
    };
    for ch in label.chars() {
        if ch.is_ascii() {
            latin.push(ch);
        } else {
            flush_latin(&mut latin, &mut runs);
            runs.push(
                text(ch.to_string())
                    .font(font)
                    .color(color),
            );
        }
    }
    flush_latin(&mut latin, &mut runs);
    for run in runs {
        column = column.child(run);
    }
    column
}

/// CSS `color-mix(in srgb, a <weight>, b)` for Rune's linear colors.
fn css_color_mix(a: Color, b: Color, weight_a: f32) -> Color {
    let weight_b = 1.0 - weight_a;
    let channel = |x: f32, y: f32| {
        rune::color::srgb_decode(rune::color::srgb_encode(x) * weight_a + rune::color::srgb_encode(y) * weight_b)
    };
    Color {
        r: channel(a.r, b.r),
        g: channel(a.g, b.g),
        b: channel(a.b, b.b),
        a: a.a * weight_a + b.a * weight_b,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_seam<S: BravaisScreen + 'static>(
    s: &S,
    sections: &[HomeSectionData],
    active_sec: usize,
    items: &[WallItem],
    frame: &crate::bravais::BravaisFrame,
    variant: SeamVariant,
    panel_open: bool,
    in_collection: bool,
    search_open: bool,
    vw: f32,
    vh: f32,
    paper: Color,
    ink: Color,
    soft: Color,
) -> El {
    if !frame.seam_visible && !panel_open {
        return el().key("bravais_seam_empty");
    }

    let seam_controls = bravais_seam_controls(s);
    let focused_control = s.bravais_seam_focused_control();
    // Focus rings answer by identity: the control whose plan position is the
    // focused index draws the ring (upstream's :focus-visible outline).
    let ring_on = |id: &crate::bravais_seam_focus::SeamControlId| -> bool {
        match focused_control {
            Some(focused) => seam_controls.iter().position(|control| &control.id == id) == Some(focused),
            None => false,
        }
    };
    let ring_col = Color { a: 0.75, ..ink };

    let width = (frame.seam_width as f32).clamp(40.0, vw);
    let left_x = ((frame.seam_x as f32) - width * 0.5).clamp(0.0, (vw - width).max(0.0));
    // Upstream .bravais-seam: a full-height flush strip (top: 0; bottom: 0)
    // with square corners and no border ring — separation from the wall is
    // the shadow alone (upstream user decision 2026-11-05: 信息条只有投影，不描边).
    // The player capsule and other chrome float over it; the seam's content
    // scrolls, so there is no capsule-avoidance margin.
    let top_y = 0.0_f32;
    let seam_h = vh.max(120.0);

    // Upstream --bravais-seam-paper: color-mix(in srgb, bg 90%, text-primary),
    // opaque. Rune colors are linear-light, so the CSS mix has to leave linear
    // space first; mixing these linear channels directly reads much brighter
    // after output encoding (most visibly as the old washed-out seam).
    let seam_fill = css_color_mix(paper, ink, 0.9);

    let poster_shell_active = in_collection
        && matches!(s.bravais_collection_kind(), "album" | "artist")
        && s.bravais_seam_level() == crate::bravais::SeamLevel::Full
        && !s.bravais_filter_editing()
        && s.bravais_filter_edit().text.trim().is_empty();
    let album_poster_shell = poster_shell_active && s.bravais_collection_kind() == "album";
    let artist_poster_shell = poster_shell_active && s.bravais_collection_kind() == "artist";
    let poster_palette = poster_palette_colors(items);

    // useBravaisSeam: the strip shell (paper, shadow) never flips — the
    // CONTENT column inside it turns out 0 → +90deg over 160ms ease-in and
    // lands −90 → 0 over 240ms cubic-bezier(.2,.7,.25,1) when the layer or
    // morph changes. The port's content is a pure function of state, so the
    // new content is what rotates out — upstream freezes the old children;
    // at 160ms the difference is barely perceptible, noted as a delta.
    let flip_angle = s.bravais_seam_flip_angle() as f32;
    let finish = move |inner: El| -> El {
        let inner = if flip_angle.abs() > 1e-4 {
            inner
                .rotate_y(flip_angle)
                .perspective(crate::bravais::BRAVAIS_SEAM_FLIP_PERSPECTIVE_PX as f32)
                .rotate_y_motion(rune::Anim::INSTANT)
        } else {
            inner
        };
        let shell = el()
            .key("bravais_seam")
            .absolute(left_x, top_y)
            .w(width)
            .h(seam_h);
        // bravaisAlbumPoster.css: an album seam is not the ordinary theme
        // paper. Its shell itself is the poster ground — light dotted paper
        // for the upper 44vh, the cover-derived dark block below it. Until
        // the pixel-extracted palette is threaded through the wall session,
        // the upstream fallbacks/Edge-Cases-derived warm block are the closer
        // structural approximation than the dark generic seam.
        let shell = if album_poster_shell {
            shell.linear_gradient(std::f32::consts::PI, [
                (0.0, poster_palette.paper),
                (0.44, poster_palette.paper),
                (0.44, poster_palette.block),
                (1.0, poster_palette.block_deep),
            ])
        } else if artist_poster_shell {
            // bravaisPoster.css: the artist seam carries one dark radial
            // poster ground, brightest around 42% height and compressed at
            // the edges. A vertical three-stop linear field is the canvas
            // backend's close structural approximation.
            shell.linear_gradient(std::f32::consts::PI, [
                (0.0, poster_palette.edge),
                (0.42, poster_palette.ground),
                (0.72, poster_palette.ground_deep),
                (1.0, poster_palette.edge),
            ])
        } else {
            shell.fill(seam_fill)
        };
        let shell = shell
            // Upstream --bravais-seam-shadow (dark): 0 24px 64px rgb(0 0 0 / 42%).
            .box_shadow(rune::Shadow {
                x: 0.0,
                y: 24.0,
                blur: 64.0,
                spread: 0.0,
                color: Color { r: 0.0, g: 0.0, b: 0.0, a: 0.42 },
                inset: false,
            })
            .child(inner);
        if frame.tilt_deg.abs() >= 0.001 {
            shell
                .origin(
                    ((frame.tilt_pivot_x as f32 - left_x) / width).clamp(-8.0, 9.0),
                    ((frame.tilt_pivot_y as f32 - top_y) / seam_h).clamp(-8.0, 9.0),
                )
                .rotate((frame.tilt_deg as f32).to_radians())
                .rotate_motion(rune::Anim::INSTANT)
        } else {
            shell
        }
    };
    let mut content = col()
        .key("bravais_seam_content")
        .w(width)
        .h(seam_h)
        .gap(10.0)
        .clip_x()
        .clip_y();

    let title = if in_collection {
        s.bravais_collection_name().to_string()
    } else {
        sections
            .get(active_sec)
            .map(|sec| sec.label.clone())
            .unwrap_or_else(|| "Library".to_string())
    };

    // The seam global search (BravaisSeamSearch, 设计稿 §10.5): the whole
    // seam becomes the query composition — crumbs row, the framed magnifier
    // input, hint, and the primary chrome submit. The input is uncontrolled
    // upstream (typing never goes through the layer description); here the
    // TextEdit holds the draft but nothing reads it until the submit. Esc
    // and the × close only the input; Enter/submit leaves the wall for the
    // fullscreen workspace — the transition period's only off-wall path.
    if search_open {
        if let Some(edit) = s.bravais_seam_search_edit() {
            let input = rune::text_input(edit, TextStyle::new(13.0, 400.0))
                .key("bravais_seam_search_input")
                .single_line()
                .autofocus()
                .h(28.0)
                .padding(4.0)
                .color(ink)
                .on_edit(|s: &mut S| s.bravais_seam_search_edit_mut().expect("seam search open"))
                .on_input_key(|s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                    if key.key == rune::Key::Enter {
                        s.bravais_seam_search_submit(tx);
                        return true;
                    }
                    if key.key == rune::Key::Escape {
                        s.bravais_seam_search_set_open(false, tx);
                        return true;
                    }
                    false
                });
            content = content
                .px(22.0)
                .py(22.0)
                .child(
                    row()
                        .key("bravais_seam_search_crumbs")
                        .w_full()
                        .gap(6.0)
                        .items_center()
                        .child(
                            text(format!("{} › Search", title))
                                .font(TextStyle::new(12.0, 600.0))
                                .color(soft),
                        )
                        .child(el().key("bravais_seam_search_crumbs_grow").grow(1.0))
                        .child(
                            el()
                                .key("bravais_seam_search_close")
                                .w(28.0)
                                .h(28.0)
                                .radius(8.0)
                                .fill(Color { a: 0.08, ..ink })
                                .center()
                                .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_seam_search_set_open(false, tx))
                                .child(text("×").font(TextStyle::new(13.0, 500.0)).color(ink)),
                        ),
                )
                .child(
                    row()
                        .key("bravais_seam_search_form")
                        .w_full()
                        .gap(8.0)
                        .items_center()
                        .child(text("⌕").font(TextStyle::new(14.0, 400.0)).color(soft))
                        .child(
                            el()
                                .key("bravais_seam_search_box")
                                .grow(1.0)
                                .radius(10.0)
                                .fill(Color { a: 0.06, ..ink })
                                .border(1.0, Color { a: 0.25, ..ink })
                                .child(input),
                        ),
                )
                .child(
                    text("Search the online platforms — Enter submits and leaves the wall")
                        .font(TextStyle::new(11.0, 400.0))
                        .color(soft),
                )
                .child(
                    el()
                        .key("bravais_seam_search_submit")
                        .h(44.0)
                        .w_full()
                        .radius(12.0)
                        .fill(Color { a: 0.14, ..ink })
                        .center()
                        .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_seam_search_submit(tx))
                        .child(
                            row()
                                .key("bravais_seam_search_submit_row")
                                .gap(8.0)
                                .items_center()
                                .child(text("⌕").font(TextStyle::new(13.0, 400.0)).color(ink))
                                .child(text("Search").font(TextStyle::new(13.0, 700.0)).color(ink)),
                        ),
                );
            return finish(content);
        }
    }

    let is_spine = !panel_open && matches!(variant, SeamVariant::Spine | SeamVariant::HomeSpine);
    if is_spine {
        // Spine strip: compact vertical action rail — upstream
        // .bravais-seam-home.is-compact padding 16px 8px 0.
        content = content
            .px(8.0)
            .py(16.0)
            .items_center()
            .child(
                el()
                    .key("bravais_seam_toggle")
                    .w(32.0)
                    .h(32.0)
                    .radius(16.0)
                    .fill(Color { a: 0.10, ..ink })
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("seam-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("↔").font(TextStyle::new(13.0, 500.0)).color(ink)),
            )
            // Upstream BravaisSeamSpineTitle: the layer title vertical,
            // activating it expands the strip (font-size scales down for
            // long titles: 30 base, 18 min, 320/len).
            .child(
                el()
                    .key("bravais_spine_title")
                    .px(4.0)
                    .py(10.0)
                    .radius(12.0)
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                    .child(vertical_text(
                        "bravais_spine_title_text".to_string(),
                        &title.clone(),
                        {
                            let len = title.chars().count().max(1) as f32;
                            (320.0 / len).round().clamp(18.0, 30.0)
                        },
                        800.0,
                        ink,
                    )),
            )
            .child(
                el()
                    .key("bravais_panel_toggle")
                    .w(32.0)
                    .h(32.0)
                    .radius(16.0)
                    .fill(Color { a: 0.08, ..ink })
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_toggle_panel(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("panel-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("☰").font(TextStyle::new(13.0, 500.0)).color(ink)),
            );
        return finish(content);
    }

    // The wide home seam (upstream BravaisSeamHomeWide, 272px at viewports
    // ≥1100px): a 76px book-spine rail separated by a hairline from a
    // directory page. The narrow branch below intentionally handles only
    // the 120px seam; previously both widths shared it, which left the wide
    // strip structurally empty.
    if !panel_open && variant == SeamVariant::Home && !in_collection && width >= 200.0 {
        let hairline = Color { a: 0.16, ..ink };
        let mut rail = col()
            .key("bravais_wide_rail")
            .w(76.0)
            .h_full()
            .items_center()
            .gap(10.0)
            .py(24.0)
            .child(text("Library").font(TextStyle::new(13.0, 400.0)).color(soft))
            .child(
                el()
                    .key("bravais_seam_toggle")
                    .w(32.0)
                    .h(32.0)
                    .radius(12.0)
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("seam-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("⇥").font(TextStyle::new(13.0, 500.0)).color(soft)),
            );
        for (i, sec) in sections.iter().enumerate() {
            let active = i == active_sec;
            rail = rail.child(
                el()
                    .key(format!("bravais_tab_{}", sec.key))
                    .px(5.0)
                    .py(11.0)
                    .radius(12.0)
                    .fill(Color { a: if active { 0.14 } else { 0.0 }, ..ink })
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_home_select_section(i, tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Tab(sec.key.clone())) { 1.5 } else { 0.0 }, ring_col)
                    .child(vertical_text(
                        format!("bravais_wide_vtab_text_{}", sec.key),
                        &sec.label,
                        14.0,
                        700.0,
                        if active { ink } else { soft },
                    )),
            );
        }
        rail = rail
            .child(el().key("bravais_wide_rail_spacer").grow(1.0))
            .child(
                el()
                    .key("bravais_panel_toggle")
                    .w(40.0)
                    .h(40.0)
                    .radius(12.0)
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_toggle_panel(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("panel-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("☰").font(TextStyle::new(13.0, 500.0)).color(soft)),
            );

        let active_title = sections.get(active_sec).map(|sec| sec.label.clone()).unwrap_or_else(|| "Library".to_string());
        let mut page = col()
            .key("bravais_wide_page")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .gap(10.0)
            .px(12.0)
            .py(24.0)
            .child(
                col()
                    .key("bravais_wide_heading")
                    .w_full()
                    .gap(8.0)
                    .child(text(active_title).font(TextStyle::new(20.0, 800.0)).color(ink))
                    .child(el().key("bravais_wide_heading_rule").w_full().h(1.0).fill(hairline)),
            );
        for (i, sec) in sections.iter().enumerate() {
            let active = i == active_sec;
            page = page.child(
                el()
                    .key(format!("bravais_wide_toc_{}", sec.key))
                    .w_full()
                    .px(8.0)
                    .py(7.0)
                    .radius(10.0)
                    .fill(Color { a: if active { 0.08 } else { 0.0 }, ..ink })
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_home_select_section(i, tx))
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(8.0)
                            .child(text(format!("{:02}", i + 1)).font(TextStyle::new(11.0, 700.0)).color(Color { a: 0.65, ..soft }))
                            .child(text(sec.label.clone()).font(TextStyle::new(13.0, if active { 800.0 } else { 600.0 })).color(if active { ink } else { soft }))
                            .child(el().grow(1.0))
                            .child(text(if active { "•" } else { "○" }).font(TextStyle::new(12.0, 500.0)).color(if active { ink } else { soft })),
                    ),
            );
        }
        let menu_items = s.bravais_seam_menu_items();
        if !menu_items.is_empty() {
            page = page.child(
                row()
                    .key("bravais_wide_tools_caption")
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(text("Page tools").font(TextStyle::new(11.0, 700.0)).color(Color { a: 0.70, ..soft }))
                    .child(el().grow(1.0).h(1.0).fill(Color { a: 0.22, ..soft })),
            );
            for item in menu_items.iter().take(8) {
                let id = item.id.clone();
                let label = s.bravais_seam_menu_label(&item.label_key);
                let disabled = item.disabled;
                let danger = item.danger;
                let label_col = if danger {
                    Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }
                } else if disabled {
                    Color { a: 0.35, ..ink }
                } else {
                    soft
                };
                let mut row_el = el()
                    .key(format!("bravais_wide_menu_{id}"))
                    .w_full()
                    .px(8.0)
                    .py(7.0)
                    .radius(10.0)
                    .fill(Color { a: if item.busy { 0.08 } else { 0.0 }, ..ink })
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action(format!("menu:{id}"))) { 1.5 } else { 0.0 }, ring_col)
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(9.0)
                            .child(text(if item.busy { "◌" } else { "▦" }).font(TextStyle::new(13.0, 500.0)).color(label_col))
                            .child(text(label).font(TextStyle::new(13.0, 600.0)).color(label_col)),
                    );
                if !disabled {
                    row_el = row_el.on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_seam_menu_run(&id, tx));
                }
                page = page.child(row_el);
            }
        }

        content = content.child(
            row()
                .key("bravais_home_wide")
                .w_full()
                .h_full()
                .child(rail)
                .child(el().key("bravais_wide_divider").w(1.0).h_full().fill(hairline))
                .child(page),
        );
        return finish(content);
    }

    // The narrow home seam (upstream .bravais-seam-home, fb2/fb3): vertical
    // composition top-down — small library header, fold button, the section
    // tabs as a row of vertical-text columns, then the tool buttons pinned
    // at the bottom. The horizontal header/chips layout below is the wide
    // strip's (panel open / full variant / collection).
    if !panel_open && variant == SeamVariant::Home && !in_collection {
        content = content
            .px(10.0)
            .py(22.0)
            .items_center()
            // 「書庫」小字 — the library header line.
            .child(
                text("Library").font(TextStyle::new(11.0, 400.0)).color(soft),
            )
            // The fold button row, directly under the header.
            .child(
                el()
                    .key("bravais_seam_toggle")
                    .w(32.0)
                    .h(32.0)
                    .radius(12.0)
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("seam-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("⇥").font(TextStyle::new(13.0, 500.0)).color(soft)),
            )
            // The section tabs: one vertical-text column per tab in a
            // horizontal row (upstream .bravais-seam-tabs — vertical-rl,
            // 14px/700, active full ink on 14% fill, inactive ink-soft).
            // Upstream useBravaisSeamTabsFit degradation ladder, port-simple:
            // when the tallest vertical label would exceed the available
            // column height every tab abbreviates to its first glyph
            // (upstream 缩成一个字); when the columns overflow the strip
            // width the row scrolls horizontally (upstream's final rung is
            // the nav-area scroll).
            .child({
                let avail_h = (vh - 170.0).max(120.0);
                // Worst-case vertical extent proxy: upright stacking — the
                // rotated-Latin path is shorter, so this upper-bounds.
                // TODO(stream C): replace with real text measurement when
                // the rune measure API surfaces in the text pipeline.
                let est_h = |label: &str| label.chars().count() as f32 * 14.0 * 1.15 + 20.0;
                let need_short = sections.iter().any(|sec| est_h(&sec.label) > avail_h);
                let mut tabs = row().key("bravais_home_vtabs").w_full().gap(4.0).scroll_x();
                for (i, sec) in sections.iter().enumerate() {
                    let active = i == active_sec;
                    let label = if need_short {
                        sec.label.chars().next().map(|c| c.to_string()).unwrap_or_else(|| sec.label.clone())
                    } else {
                        sec.label.clone()
                    };
                    tabs = tabs.child(
                        el()
                            .key(format!("bravais_tab_{}", sec.key))
                            .px(4.0)
                            .py(10.0)
                            .radius(12.0)
                            .fill(Color { a: if active { 0.14 } else { 0.0 }, ..ink })
                            .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_home_select_section(i, tx))
                            .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Tab(sec.key.clone())) { 1.5 } else { 0.0 }, ring_col)
                            .child(vertical_text(
                                format!("bravais_vtab_text_{}", sec.key),
                                &label,
                                14.0,
                                700.0,
                                if active { ink } else { soft },
                            )),
                    );
                }
                tabs
            })
            // The tools pinned at the bottom (upstream BravaisSeamHomeTools):
            // spacer then the panel toggle.
            .child(el().key("bravais_home_spacer").grow(1.0))
            .child(
                el()
                    .key("bravais_panel_toggle")
                    .w(32.0)
                    .h(32.0)
                    .radius(12.0)
                    .center()
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_toggle_panel(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("panel-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("☰").font(TextStyle::new(13.0, 500.0)).color(soft)),
            );
        return finish(content);
    }

    // Header row: title + seam-level & panel toggles (wide strip layouts).
    let directory_panel_active = panel_open && !in_collection && s.bravais_directory_rows().is_some();
    let meta = if in_collection {
        s.bravais_collection_meta().to_string()
    } else {
        format!("{} items", items.len())
    };

    // Upstream padding: the narrow home seam is 22px 10px 0, the full
    // information strip 22px 22px 0 (bottom flush — content scrolls).
    let pad_x = if width < 120.0 { 10.0 } else { 22.0 };
    content = content.px(pad_x).py(22.0).child(
        row()
            .key("bravais_seam_head")
            .w_full()
            .items_center()
            .gap(6.0)
            .child(
                // Upstream's full strip carries no horizontal title — the
                // vertical title area below is the centerpiece (fb10); the
                // home wide strip keeps the horizontal title + meta.
                if in_collection {
                    col().key("bravais_seam_head_spacer").grow(1.0).min_w(0.0)
                } else if directory_panel_active {
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("‹ Library › Directory").font(TextStyle::new(11.0, 500.0)).color(soft))
                } else {
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title.clone()).font(TextStyle::new(15.0, 600.0)).color(ink))
                        .child(text(meta.clone()).font(TextStyle::new(11.0, 400.0)).color(soft))
                },
            )
            .child(
                el()
                    .key("bravais_panel_toggle")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(Color { a: if panel_open { 0.18 } else { 0.08 }, ..ink })
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_toggle_panel(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("panel-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text(if panel_open { "×" } else { "☰" }).font(TextStyle::new(12.0, 500.0)).color(ink)),
            )
            .child(
                el()
                    .key("bravais_seam_toggle")
                    .px(8.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(Color { a: 0.08, ..ink })
                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("seam-toggle".to_string())) { 1.5 } else { 0.0 }, ring_col)
                    .child(text("↔").font(TextStyle::new(12.0, 500.0)).color(ink)),
            ),
    );

    if in_collection {
        // Breadcrumbs + Play / Shuffle controls.
        let crumbs = s.bravais_crumbs();
        if !crumbs.is_empty() {
            let mut crumb_row = row().key("bravais_crumbs").gap(4.0);
            for (i, c) in crumbs.iter().enumerate() {
                let label = match c {
                    BravaisCrumb::Root { label, .. }
                    | BravaisCrumb::Layer { label, .. }
                    | BravaisCrumb::Current { label, .. }
                    | BravaisCrumb::Panel { label } => label.clone(),
                    BravaisCrumb::More { .. } => "…".to_string(),
                };
                crumb_row = crumb_row.child(
                    el()
                        .key(format!("bravais_crumb_{i}"))
                        .px(6.0)
                        .py(3.0)
                        .radius(4.0)
                        .fill(Color { a: 0.06, ..ink })
                        .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_pop_crumb(i, tx))
                        .child(text(label).font(TextStyle::new(11.0, 400.0)).color(soft)),
                );
            }
            content = content.child(crumb_row);
        }

        let poster_kind = matches!(s.bravais_collection_kind(), "album" | "artist")
            && s.bravais_seam_level() == crate::bravais::SeamLevel::Full
            && !s.bravais_filter_editing()
            && s.bravais_filter_edit().text.trim().is_empty();
        if poster_kind {
            // Detail collections use upstream's poster seams rather than the
            // generic vertical-title strip: art on a light paper stage above,
            // then a large horizontal title block and the play controls.
            let is_album = s.bravais_collection_kind() == "album";
            let inner_w = (width - pad_x * 2.0).max(120.0);
            let stage_h = if is_album { 218.0 } else { 312.0 };
            let art_size = if is_album { (inner_w * 0.60).clamp(112.0, 168.0) } else { (inner_w * 0.76).clamp(190.0, 286.0) };
            let art_x = (inner_w - art_size) * 0.5;
            let cream = if is_album { poster_palette.title } else { crate::tokens_upstream::srgba(0xf6f6f6, 1.0) };
            let accent = if is_album { poster_palette.accent } else { cream };
            let poster_soft = if is_album { Color { a: 0.74, ..poster_palette.paper } } else { Color { a: 0.72, ..cream } };
            let mut art = el()
                .key("bravais_poster_cover")
                .absolute(art_x, 22.0)
                .w(art_size)
                .h(art_size)
                .radius(if is_album { 10.0 } else { art_size * 0.5 })
                .fill(Color { r: 0.16, g: 0.16, b: 0.18, a: 1.0 })
                .clip_x()
                .clip_y()
                .border(if is_album { 0.0 } else { 1.5 }, Color { r: 1.0, g: 1.0, b: 1.0, a: if is_album { 0.0 } else { 0.9 } })
                .rotate(if is_album { -0.10 } else { 0.0 })
                .box_shadow(rune::Shadow { x: 10.0, y: 14.0, blur: 0.0, spread: 0.0, color: Color { r: 0.08, g: 0.08, b: 0.09, a: 0.24 }, inset: false });
            if let Some(path) = items.iter().find_map(|item| item.cover.clone()) {
                if let Some(cache) = s.image_cache() {
                    let image = cache.file_scaled(&path, art_size, s.window_scale().max(1.0));
                    art = art.pixels(image.pixels());
                }
            }
            if !is_album {
                // Upstream grayscale/color-burns the portrait into the poster wall tint.
                art = art.child(
                    el().key("bravais_poster_portrait_tint")
                        .absolute(0.0, 0.0)
                        .w_full()
                        .h_full()
                        .radius(art_size * 0.5)
                        .fill(Color { a: 0.48, ..poster_palette.ground }),
                );
            }
            let mut stage = el()
                .key("bravais_poster_stage")
                .w_full()
                .h(stage_h)
                .fill(Color { r: 0.78, g: 0.77, b: 0.71, a: 0.0 })
                .clip_x()
                .clip_y()
                .child(art);
            if is_album {
                stage = stage.child(
                    el()
                        .key("bravais_poster_tape")
                        .absolute(art_x + art_size * 0.34, 12.0)
                        .w(art_size * 0.34)
                        .h(16.0)
                        .radius(2.0)
                        .fill(Color { r: 0.92, g: 0.90, b: 0.78, a: 0.42 })
                        .rotate(-0.18),
                );
            }
            if is_album {
                stage = stage.child(
                    el().key("bravais_poster_scrap").absolute(inner_w - 26.0, 14.0).child(vertical_text(
                        "bravais_poster_scrap_text".to_string(), &title.clone(), 13.0, 700.0, Color { r: 0.16, g: 0.16, b: 0.15, a: 0.52 },
                    )),
                );
            }
            content = content.child(stage);
            let columns = title.chars().map(|c| if c.is_ascii() { 0.62 } else { 1.02 }).sum::<f32>().max(2.0);
            let title_size = (inner_w * 2.65 / columns).clamp(28.0, 52.0);
            content = content.child(
                col()
                    .key("bravais_poster_title_block")
                    .w_full()
                    .gap(3.0)
                    .child(text(if is_album { "ALBUM" } else { "ARTIST" }).font(TextStyle::new(10.5, 800.0)).color(accent))
                    .child(text(title.clone()).font(TextStyle::new(title_size, 900.0)).color(cream))
                    .child(el().key("bravais_poster_underline").w((inner_w * 0.58).max(64.0)).h(4.0).radius(2.0).fill(accent)),
            );
            content = content.child(text(meta.clone()).font(TextStyle::new(11.0, 400.0)).color(poster_soft));
            if !is_album {
                let mut top_songs = col().key("bravais_poster_top_songs").w_full().gap(5.0);
                for item in items.iter().take(3) {
                    let idx = item.index;
                    top_songs = top_songs.child(
                        el()
                            .key(format!("bravais_poster_song_{}", item.key))
                            .w_full()
                            .px(8.0)
                            .py(6.0)
                            .radius(8.0)
                            .fill(Color { a: 0.055, ..ink })
                            .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_collection_activate_track(idx, tx))
                            .child(
                                row()
                                    .gap(8.0)
                                    .items_center()
                                    .child(text(item.badge.clone()).font(TextStyle::new(18.0, 900.0)).color(Color { a: 0.38, ..cream }))
                                    .child(col().gap(1.0).child(text(item.title.clone()).font(TextStyle::new(13.0, 700.0)).color(cream)).child(text(item.subtitle.clone()).font(TextStyle::new(10.5, 400.0)).color(poster_soft))),
                            ),
                    );
                }
                content = content.child(top_songs);
            }
            content = content.child(
                row()
                    .key("bravais_collection_actions")
                    .gap(8.0)
                    .child(
                        el().key("bravais_play_all").px(16.0).h(44.0).center().radius(12.0).fill(if is_album { accent } else { Color { a: 0.16, ..ink } }).on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_play_all(tx)).border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("play-all".to_string())) { 1.5 } else { 0.0 }, ring_col).child(text("Play").font(TextStyle::new(15.0, 700.0)).color(if is_album { poster_palette.paper } else { ink })),
                    )
                    .child(
                        el().key("bravais_shuffle_all").px(16.0).h(44.0).center().radius(12.0).on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_shuffle_all(tx)).border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("shuffle-all".to_string())) { 1.5 } else { 0.0 }, ring_col).child(text("Shuffle").font(TextStyle::new(15.0, 700.0)).color(if is_album { poster_palette.paper } else { ink })),
                    ),
            );
        } else {
        // Upstream BravaisSeamTitleArea (fb10): the title region itself —
        // the quote pair and the vertical big title — is the collapse-strip
        // button. Quotes sit diagonally: opening ” top-right, closing “
        // bottom-left, 28px at 35% opacity. Title font-size scales with
        // length: base 52, min 26, round(320/chars).
        let title_len = title.chars().count().max(1) as f32;
        let vtitle_size = (320.0 / title_len).round().clamp(26.0, 52.0);
        let quote_style = TextStyle::new(28.0, 400.0);
        let quote_col = Color { a: 0.35, ..ink };
        content = content.child(
            el()
                .key("bravais_title_area")
                .w_full()
                .center()
                .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_cycle_seam_level(tx))
                .child(
                    col()
                        .key("bravais_title_area_col")
                        .w_full()
                        .gap(6.0)
                        .child(
                            row().key("bravais_quote_open_row").w_full()
                                .child(el().key("bravais_quote_open_sp").grow(1.0))
                                .child(text("”").font(quote_style).color(quote_col)),
                        )
                        .child(
                            el().key("bravais_vtitle_wrap").center().child(vertical_text(
                                "bravais_vtitle".to_string(),
                                &title.clone(),
                                vtitle_size,
                                800.0,
                                ink,
                            )),
                        )
                        .child(
                            row().key("bravais_quote_close_row").w_full()
                                .child(text("“").font(quote_style).color(quote_col))
                                .child(el().key("bravais_quote_close_sp").grow(1.0)),
                        ),
                ),
        );

        // Upstream .bravais-seam-rule between the title area and the meta.
        content = content.child(
            el().key("bravais_seam_rule").w_full().h(1.0).fill(Color { a: 0.12, ..ink }),
        );
        content = content.child(
            text(meta.clone()).font(TextStyle::new(11.0, 400.0)).color(soft),
        );

        // Upstream .bravais-chrome-button: no card bottom, 44px min-height,
        // padding 0 16px, radius 12px, 15px/700; the primary action keeps a
        // constant 16% ink fill.
        content = content.child(
            row()
                .key("bravais_collection_actions")
                .gap(8.0)
                .child(
                    el()
                        .key("bravais_play_all")
                        .px(16.0)
                        .h(44.0)
                        .center()
                        .radius(12.0)
                        .fill(Color { a: 0.16, ..ink })
                        .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_play_all(tx))
                        .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("play-all".to_string())) { 1.5 } else { 0.0 }, ring_col)
                        .child(text("Play").font(TextStyle::new(15.0, 700.0)).color(ink)),
                )
                .child(
                    el()
                        .key("bravais_shuffle_all")
                        .px(16.0)
                        .h(44.0)
                        .center()
                        .radius(12.0)
                        .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_shuffle_all(tx))
                        .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action("shuffle-all".to_string())) { 1.5 } else { 0.0 }, ring_col)
                        .child(text("Shuffle").font(TextStyle::new(15.0, 700.0)).color(ink)),
                ),
        );
        }
    } else if !directory_panel_active {
        // Home section tabs (Folders / Albums / Artists).
        let mut tab_row = row().key("bravais_home_tabs").gap(6.0);
        for (i, sec) in sections.iter().enumerate() {
            let active = i == active_sec;
            let label = sec.label.clone();
            tab_row = tab_row.child(
                el()
                    .key(format!("bravais_tab_{}", sec.key))
                    .px(10.0)
                    .py(5.0)
                    .radius(999.0)
                    .fill(Color { a: if active { 0.18 } else { 0.06 }, ..ink })
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_home_select_section(i, tx))
                    .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Tab(sec.key.clone())) { 1.5 } else { 0.0 }, ring_col)
                    .child(
                        text(label)
                            .font(TextStyle::new(12.0, if active { 600.0 } else { 400.0 }))
                            .color(if active { ink } else { soft }),
                    ),
            );
        }
        content = content.child(tab_row);
    }

    // The filter field (BravaisSeamFilterField): the seam's own input row,
    // narrowing the current wall live. Upstream renders it in the strip, the
    // panel and the home narrow seam — everywhere but the spine.
    {
        let editing = s.bravais_filter_editing();
        let mut input = rune::text_input(s.bravais_filter_edit(), TextStyle::new(12.5, 400.0))
            .key("bravais_seam_filter_input")
            .single_line()
            .h(24.0)
            .padding(2.0)
            .color(ink)
            .on_edit(|s: &mut S| s.bravais_filter_edit_mut())
            .on_input_key(|s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                use crate::bravais_seam_filter::{FilterKeyOutcome, filter_key_outcome};
                // Upstream passes composition/alt/ctrl/meta through; rune key
                // events carry the modifiers — the plain keys are the table's.
                let outcome = filter_key_outcome(&key.key, !s.bravais_filter_edit().text.is_empty());
                match outcome {
                    FilterKeyOutcome::ClearQuery => {
                        s.bravais_filter_clear(tx);
                        true
                    }
                    FilterKeyOutcome::EndEditing => {
                        s.bravais_filter_end(tx);
                        true
                    }
                    FilterKeyOutcome::HandToWall => {
                        s.bravais_filter_hand_to_wall(tx);
                        true
                    }
                    FilterKeyOutcome::PassThrough => false,
                }
            });
        if editing {
            input = input.autofocus();
        }
        content = content.child(
            row()
                .key("bravais_seam_filter")
                .w_full()
                .gap(6.0)
                .items_center()
                .child(text("⌕").font(TextStyle::new(12.0, 400.0)).color(soft))
                .child(el().key("bravais_seam_filter_box").grow(1.0).child(input))
                .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::FilterInput) { 1.5 } else { 0.0 }, ring_col),
        );
    }

    // The rename input: upstream's rename prompt as an inline seam row —
    // seeded with the collection's name, Enter submits, Escape cancels.
    if let Some(edit) = s.bravais_rename_edit() {
        let input = rune::text_input(edit, TextStyle::new(12.5, 400.0))
            .key("bravais_seam_rename_input")
            .single_line()
            .autofocus()
            .h(24.0)
            .padding(2.0)
            .color(ink)
            .on_edit(|s: &mut S| s.bravais_rename_edit_mut().expect("rename edit open"))
            .on_input_key(|s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                if key.key == rune::Key::Enter {
                    s.bravais_rename_submit(tx);
                    return true;
                }
                if key.key == rune::Key::Escape {
                    s.bravais_rename_cancel(tx);
                    return true;
                }
                false
            });
        content = content.child(
            row()
                .key("bravais_seam_rename")
                .w_full()
                .gap(6.0)
                .items_center()
                .child(text("✎").font(TextStyle::new(12.0, 400.0)).color(soft))
                .child(el().key("bravais_seam_rename_box").grow(1.0).child(input)),
        );
    }

    // The seam menu rows — upstream's quick cells flattened into the strip:
    // the assembly kernel (bravais_seam_surface) decides which exist, in
    // which order, disabled/danger; the host answers what runs.
    let menu_items = s.bravais_seam_menu_items();
    if !menu_items.is_empty() {
        let mut menu_col = col().key("bravais_seam_menu").w_full().gap(2.0);
        for item in menu_items.iter() {
            let id = item.id.clone();
            let label = s.bravais_seam_menu_label(&item.label_key);
            let disabled = item.disabled;
            let danger = item.danger;
            let row_fill = Color { a: 0.05, ..ink };
            let label_col = if danger {
                Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }
            } else if disabled {
                Color { a: 0.35, ..ink }
            } else {
                ink
            };
            let mut row_el = el()
                .key(format!("bravais_seam_menu_{id}"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(row_fill)
                .border(if ring_on(&crate::bravais_seam_focus::SeamControlId::Action(format!("menu:{id}"))) { 1.5 } else { 0.0 }, ring_col)
                .child(text(label).font(TextStyle::new(12.0, 500.0)).color(label_col));
            if !disabled {
                row_el = row_el.on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_seam_menu_run(&id, tx));
            }
            menu_col = menu_col.child(row_el);
        }
        content = content.child(menu_col);
    }

    // List / directory panel when opened (scrollable). The folders
    // directory's batch panel (upstream BravaisDirectoryPanel) takes
    // precedence whenever it is the open panel: tree rows with indent,
    // expand chevron and the tri-state selection box, the header's
    // select-all, the bottom action row and the two bottom forms.
    let directory_rows = if panel_open { s.bravais_directory_rows() } else { None };
    if let Some((rows, _targets)) = directory_rows {
        // Header: panel title, selection summary, then select-all.
        let (sel_count, shown_count) = s.bravais_directory_selection_counts();
        content = content.child(
            col()
                .key("bravais_dir_title_block")
                .w_full()
                .gap(2.0)
                .child(text(title.clone()).font(TextStyle::new(24.0, 800.0)).color(ink))
                .child(text(format!("{sel_count}/{shown_count} folders")).font(TextStyle::new(11.0, 400.0)).color(soft)),
        );
        content = content.child(
            row()
                .key("bravais_dir_header")
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    el()
                        .key("bravais_dir_select_all")
                        .px(2.0)
                        .py(4.0)
                        .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_select_all(tx))
                        .child(text("Select all").font(TextStyle::new(12.0, 700.0)).color(ink)),
                )
                .child(
                    text(format!("{sel_count}/{shown_count} selected"))
                        .font(TextStyle::new(10.5, 400.0))
                        .color(soft),
                ),
        );

        let mut list = col()
            .key("bravais_panel_list")
            .w_full()
            .min_h(0.0)
            .gap(2.0)
            .scroll(rune::ScrollSpec::default());
        for row_data in rows.iter().take(500) {
            let key = row_data.key.clone();
            let node_id = row_data.node_id.clone();
            let depth_pad = (row_data.depth.min(5) * 12) as f32;
            let selectable = row_data.selectable;
            let expandable = row_data.expandable;
            let expanded = row_data.expanded;
            let ignored = row_data.ignored;
            let glyph = match row_data.selection {
                crate::bravais::DirectorySelectionState::All => "\u{2713}",
                crate::bravais::DirectorySelectionState::Direct => "\u{25c9}",
                crate::bravais::DirectorySelectionState::Partial => "\u{2212}",
                crate::bravais::DirectorySelectionState::None => "\u{25cb}",
            };
            let label_col = if ignored { Color { a: 0.35, ..ink } } else { ink };
            let row_el = row()
                .key(format!("bravais_dir_row_{key}"))
                .w_full()
                .pl(depth_pad)
                .gap(4.0)
                .items_center()
                .child({
                    let mut chev = el()
                        .key(format!("bravais_dir_chev_{key}"))
                        .w(16.0)
                        .center()
                        .child(
                            text(if expandable { if expanded { "\u{25be}" } else { "\u{25b8}" } } else { "" })
                                .font(TextStyle::new(10.0, 400.0))
                                .color(soft),
                        );
                    if expandable {
                        if let Some(nid) = node_id.clone() {
                            chev = chev.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                s.bravais_directory_row_toggle_expand(&nid, tx)
                            });
                        }
                    }
                    chev
                })
                .child({
                    let sel_key = key.clone();
                    let mut sel = el()
                        .key(format!("bravais_dir_sel_{key}"))
                        .grow(1.0)
                        .px(0.0)
                        .py(5.0)
                        .radius(10.0)
                        .child(
                            row()
                                .gap(6.0)
                                .items_center()
                                .child(text(glyph).font(TextStyle::new(11.0, 400.0)).color(label_col))
                                .child(
                                    col()
                                        .gap(1.0)
                                        .child(
                                            text(row_data.label.clone())
                                                .font(TextStyle::new(12.0, 500.0))
                                                .color(label_col),
                                        )
                                        .child(
                                            text(row_data.detail.clone())
                                                .font(TextStyle::new(10.0, 400.0))
                                                .color(soft),
                                        ),
                                ),
                        );
                    if selectable {
                        sel = sel.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                            s.bravais_directory_row_select(&sel_key, tx)
                        });
                    }
                    sel
                })
                .child({
                    // The root-row ops (upstream's hover span, always visible
                    // in the port): clear-ignore on ignored rows, rescan and
                    // remove-root on root rows — gated by the capabilities'
                    // rescan-root entry, disabled while a batch is pending.
                    let (ops_enabled, ops_pending) = s.bravais_directory_root_ops();
                    let mut ops = row().key(format!("bravais_dir_ops_{key}")).gap(2.0).items_center();
                    if ops_enabled {
                        if let Some(ignored_path) = row_data.ignored_path.clone() {
                            let path = ignored_path.clone();
                            let mut btn = el()
                                .key(format!("bravais_dir_op_clear-ignore_{key}"))
                                .w(20.0)
                                .h(20.0)
                                .center()
                                .radius(4.0)
                                .fill(Color { a: 0.08, ..ink })
                                .child(text("\u{21a9}").font(TextStyle::new(10.0, 400.0)).color(ink));
                            if !ops_pending {
                                btn = btn.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                    s.bravais_directory_root_action("clear-ignore", &path, tx)
                                });
                            }
                            ops = ops.child(btn);
                        }
                        if let Some(root_path) = row_data.root_path.clone() {
                            for (op, glyph) in [("rescan-root", "\u{27f3}"), ("remove-root", "\u{2715}")] {
                                let path = root_path.clone();
                                let mut btn = el()
                                    .key(format!("bravais_dir_op_{op}_{key}"))
                                    .w(20.0)
                                    .h(20.0)
                                    .center()
                                    .radius(4.0)
                                    .fill(Color { a: 0.08, ..ink })
                                    .child(text(glyph).font(TextStyle::new(10.0, 400.0)).color(ink));
                                if !ops_pending {
                                    btn = btn.on_press(move |s: &mut S, tx: &mut rune::Tx| {
                                        s.bravais_directory_root_action(op, &path, tx)
                                    });
                                }
                                ops = ops.child(btn);
                            }
                        }
                    }
                    ops
                });
            list = list.child(row_el);
        }
        content = content.child(list);

        // The bottom forms — upstream's bottom-form flip: create-playlist
        // input or the remove confirm, replacing the action row while open.
        let create_open = s.bravais_directory_create_edit().is_some();
        let remove_open = s.bravais_directory_remove_confirm_open();
        if create_open {
            let input = rune::text_input(
                s.bravais_directory_create_edit().expect("create form open"),
                TextStyle::new(12.0, 400.0),
            )
            .key("bravais_dir_create_input")
            .single_line()
            .autofocus()
            .h(24.0)
            .padding(2.0)
            .color(ink)
            .on_edit(|s: &mut S| s.bravais_directory_create_edit_mut().expect("create form open"))
            .on_input_key(|s: &mut S, key: &rune::KeyEvent, tx: &mut rune::Tx| {
                if key.key == rune::Key::Enter {
                    s.bravais_directory_create_submit(tx);
                    return true;
                }
                if key.key == rune::Key::Escape {
                    s.bravais_directory_create_cancel(tx);
                    return true;
                }
                false
            });
            content = content.child(
                col()
                    .key("bravais_dir_create_form")
                    .w_full()
                    .gap(6.0)
                    .child(text("Create Playlist").font(TextStyle::new(16.0, 800.0)).color(ink))
                    .child(text(format!("Create a playlist with {sel_count} selected local tracks.")).font(TextStyle::new(11.0, 400.0)).color(soft))
                    .child(text("Playlist name").font(TextStyle::new(11.0, 500.0)).color(soft))
                    .child(
                        el()
                            .key("bravais_dir_create_box")
                            .w_full()
                            .h(30.0)
                            .px(8.0)
                            .radius(8.0)
                            .fill(Color { a: 0.06, ..ink })
                            .border(1.0, Color { a: 0.22, ..ink })
                            .child(input),
                    )
                    .child(
                        row()
                            .key("bravais_dir_create_buttons")
                            .gap(8.0)
                            .child(
                                el()
                                    .key("bravais_dir_create_submit")
                                    .px(12.0)
                                    .py(6.0)
                                    .radius(8.0)
                                    .fill(Color { a: 0.18, ..ink })
                                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_create_submit(tx))
                                    .child(text("Create Playlist").font(TextStyle::new(11.5, 700.0)).color(ink)),
                            )
                            .child(
                                el()
                                    .key("bravais_dir_create_cancel")
                                    .px(12.0)
                                    .py(6.0)
                                    .radius(8.0)
                                    .fill(Color { a: 0.07, ..ink })
                                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_create_cancel(tx))
                                    .child(text("Cancel").font(TextStyle::new(11.5, 500.0)).color(ink)),
                            ),
                    ),
            );
            // Upstream: the failed form stays open with the reason below it.
            if let Some(error) = s.bravais_directory_form_error() {
                content = content.child(
                    text(error.to_string())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }),
                );
            }
        } else if remove_open {
            content = content.child(
                row()
                    .key("bravais_dir_remove_form")
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(
                        text("Remove selected?")
                            .font(TextStyle::new(11.5, 500.0))
                            .color(Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }),
                    )
                    .child(
                        el()
                            .key("bravais_dir_remove_yes")
                            .px(8.0)
                            .py(4.0)
                            .radius(6.0)
                            .fill(Color { r: 0.9, g: 0.3, b: 0.3, a: 0.25 })
                            .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_remove_confirm(tx))
                            .child(text("Remove").font(TextStyle::new(11.5, 600.0)).color(ink)),
                    )
                    .child(
                        el()
                            .key("bravais_dir_remove_no")
                            .px(8.0)
                            .py(4.0)
                            .radius(6.0)
                            .fill(Color { a: 0.08, ..ink })
                            .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_remove_cancel(tx))
                            .child(text("Cancel").font(TextStyle::new(11.5, 500.0)).color(ink)),
                    ),
            );
            if let Some(error) = s.bravais_directory_form_error() {
                content = content.child(
                    text(error.to_string())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }),
                );
            }
        } else if let Some(root_path) = s.bravais_directory_remove_root_confirm_open() {
            // Upstream's third form: remove-root, keyed by the root path it
            // confirms.
            let path_label = root_path.to_string();
            content = content.child(
                col()
                    .key("bravais_dir_remove_root_form")
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(format!("Remove root {path_label}?"))
                            .font(TextStyle::new(11.5, 500.0))
                            .color(Color { r: 0.9, g: 0.3, b: 0.3, a: 1.0 }),
                    )
                    .child(
                        row()
                            .gap(6.0)
                            .items_center()
                            .child(
                                el()
                                    .key("bravais_dir_remove_root_yes")
                                    .px(8.0)
                                    .py(4.0)
                                    .radius(6.0)
                                    .fill(Color { r: 0.9, g: 0.3, b: 0.3, a: 0.25 })
                                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_remove_root_confirm(tx))
                                    .child(text("Remove root").font(TextStyle::new(11.5, 600.0)).color(ink)),
                            )
                            .child(
                                el()
                                    .key("bravais_dir_remove_root_no")
                                    .px(8.0)
                                    .py(4.0)
                                    .radius(6.0)
                                    .fill(Color { a: 0.08, ..ink })
                                    .on_press(|s: &mut S, tx: &mut rune::Tx| s.bravais_directory_remove_root_cancel(tx))
                                    .child(text("Cancel").font(TextStyle::new(11.5, 500.0)).color(ink)),
                            ),
                    ),
            );
        } else {
            // The bottom action row — upstream directoryPanelActions' order.
            let mut actions_row = row().key("bravais_dir_actions").w_full().gap(3.0).items_center();
            for action in s.bravais_directory_actions() {
                let id = action.id;
                let disabled = action.disabled;
                let danger = action.danger;
                let label = match id {
                    "play" => "Play",
                    "enqueue" => "Enqueue",
                    "create-playlist" => "New playlist",
                    "remove" => "Remove",
                    "clear" => "Clear",
                    other => other,
                };
                let fill = if danger {
                    Color { r: 0.9, g: 0.3, b: 0.3, a: if disabled { 0.08 } else { 0.22 } }
                } else {
                    Color { a: if disabled { 0.03 } else { 0.1 }, ..ink }
                };
                let label_col = if disabled { Color { a: 0.35, ..ink } } else { ink };
                let mut btn = el()
                    .key(format!("bravais_dir_action_{id}"))
                    .px(5.0)
                    .py(5.0)
                    .radius(6.0)
                    .fill(fill)
                    .child(text(label).font(TextStyle::new(11.0, 500.0)).color(label_col));
                if !disabled {
                    btn = btn.on_press(move |s: &mut S, tx: &mut rune::Tx| s.bravais_directory_action_run(id, tx));
                }
                actions_row = actions_row.child(btn);
            }
            content = content.child(actions_row);
        }
        // The seam-bottom mutation notice (upstream useBravaisMutationNotice)
        // — failure and limitation results, never busy, gone after 4.2 s.
        if let Some(notice) = s.bravais_directory_notice() {
            content = content.child(
                text(notice.to_string())
                    .key("bravais_dir_notice")
                    .font(TextStyle::new(10.5, 400.0))
                    .color(Color { r: 0.9, g: 0.5, b: 0.2, a: 1.0 }),
            );
        }
    } else if panel_open {
        let mut list = col()
            .key("bravais_panel_list")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(4.0)
            .scroll(rune::ScrollSpec::default());
        for item in items.iter().take(200) {
            let idx = item.index;
            let is_track = item.is_collection_track;
            list = list.child(
                el()
                    .key(format!("bravais_panel_row_{}", item.key))
                    .w_full()
                    .px(8.0)
                    .py(6.0)
                    .radius(6.0)
                    .fill(Color { a: 0.05, ..ink })
                    .on_press(move |s: &mut S, tx: &mut rune::Tx| {
                        if is_track {
                            s.bravais_collection_activate_track(idx, tx);
                        } else {
                            s.bravais_home_open_card(idx, tx);
                        }
                    })
                    .child(
                        col()
                            .gap(1.0)
                            .child(text(item.title.clone()).font(TextStyle::new(12.5, 500.0)).color(ink))
                            .child(text(item.subtitle.clone()).font(TextStyle::new(10.5, 400.0)).color(soft)),
                    ),
            );
        }
        content = content.child(list);
    }
    finish(content)

}

#[cfg(test)]
mod tests {
    use rune::Color;

    use super::css_color_mix;

    #[test]
    fn css_color_mix_uses_srgb_channels() {
        let black = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        let white = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
        let mixed = css_color_mix(black, white, 0.9);
        assert!((rune::color::srgb_encode(mixed.r) - 0.1).abs() < 0.0001);
        assert!(mixed.r < 0.02, "linear channel should be near black, got {}", mixed.r);
    }
}
