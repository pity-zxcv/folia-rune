//! The poster wall's side of the collection morph, ported verbatim from
//! upstream `wallFlight.ts`, `wallLayer.ts` and the wall-facing parts of
//! `collectionMorphStore.ts`/`morphProbes.ts` (`planPageFromWall`,
//! `latticeSourceKey`, the source-key classification, `isCardToCome`).
//!
//! The wall is not a grid surface: its grown tile is captured and committed
//! here rather than by the overlay's click listener, because neither the
//! listener nor the home screen is mounted while the wall is up. The DOM
//! parts evaporate — the host knows its tiles and whether the wall is up.

use std::time::Instant;

use crate::morph::{MorphCard, MorphPending, MorphStore};

/// The source key of the poster wall's grown tile with this id.
pub fn lattice_source_key(tile_id: &str) -> String {
    format!("lattice:{tile_id}")
}

/// What a morph source key addresses — upstream's four handle kinds. The key
/// is a stable logical id in the port exactly as upstream: `grid3d:<index>`
/// for home slider cards, `item:<id>` for detail grid cards, `source:<key>`
/// for a card that names itself, `lattice:<tile id>` for the poster wall's
/// grown tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKeyKind<'a> {
    Grid3d(&'a str),
    Item(&'a str),
    Source(&'a str),
    Lattice(&'a str),
}

pub fn classify_source_key(source_key: &str) -> Option<SourceKeyKind<'_>> {
    if let Some(rest) = source_key.strip_prefix("grid3d:") {
        return Some(SourceKeyKind::Grid3d(rest));
    }
    if let Some(rest) = source_key.strip_prefix("item:") {
        return Some(SourceKeyKind::Item(rest));
    }
    if let Some(rest) = source_key.strip_prefix("source:") {
        return Some(SourceKeyKind::Source(rest));
    }
    if let Some(rest) = source_key.strip_prefix("lattice:") {
        return Some(SourceKeyKind::Lattice(rest));
    }
    None
}

/// Whether the card a source key stands for, not on the page now, is still to
/// come: the poster wall's tile, while the wall is on the page. A flight back
/// to such a card waits for it. `wall_present` is the host's knowledge of
/// whether the wall is up (upstream reads the DOM for `LATTICE_WALL_ATTR`).
pub fn is_card_to_come(source_key: Option<&str>, wall_present: bool) -> bool {
    wall_present && matches!(source_key.and_then(classify_source_key), Some(SourceKeyKind::Lattice(_)))
}

/// Whether a flight back to the wall's grown tile with this id is armed and
/// has not landed — `useFlightBackTo`. The carrier stands for the tile for
/// that long, and the tile is not shown.
pub fn flight_back_to(exit_source_key: Option<&str>, tile_id: Option<&str>) -> bool {
    match (tile_id, exit_source_key) {
        (Some(tile_id), Some(key)) => key == lattice_source_key(tile_id),
        _ => false,
    }
}

/// `planPageFromWall` verbatim: readies the morph for the page the wall is
/// about to open, called BEFORE the navigation so the page reads its plan at
/// its first render.
///
/// - `capture` is the wall's grown tile measured as a card (its rect, cover
///   url, title) plus nothing else: the source key is derived from the tile
///   id the host passes. `None` where no tile is grown or it has no cover.
/// - `flies` is motion-not-reduced.
///
/// Rules, exactly as upstream: with a capture and motion on, the tile becomes
/// the pending click (its back-out landing); without one the store is cleared
/// — where no card flies to the page, none is left remembered as the one a
/// flight back lands on. With motion on a plan is committed for depth 1:
/// the morph's where a capture stands, the cascade alone otherwise.
pub fn plan_page_from_wall(
    store: &mut MorphStore,
    capture: Option<(MorphCard, String)>,
    flies: bool,
    nav_was_open: bool,
    nav_depth: usize,
    now: Instant,
) {
    if flies {
        if let Some((card, tile_id)) = capture {
            store.capture(MorphPending {
                source_key: Some(lattice_source_key(&tile_id)),
                was_open: nav_was_open,
                depth: nav_depth,
                captured_at: now,
                card,
            });
        } else {
            store.clear();
        }
        let plan = store.plan_for_opening();
        store.commit_plan(plan, 1);
    } else {
        store.clear();
    }
}

// ---------------------------------------------------------------------------
// `wallLayer.ts` — how the wall's layer leaves, and the visualizer's timing
// around it.
// ---------------------------------------------------------------------------

/// Left for the player or the home screen, the wall fades for as long as its
/// posters take to leave in their wave.
pub const WALL_FADE_SECONDS: f32 = 0.62;
/// Left for a collection's page it is out of the way in a moment: the page
/// comes up under it, and a cover is in flight from its tile to that page.
pub const WALL_FADE_FOR_PAGE_SECONDS: f32 = 0.18;

/// The wall layer's exit duration and easing — `WALL_LAYER.gone`. With
/// reduced motion the fade is 0 in both cases.
pub fn wall_layer_exit(left_for_page: bool, reduced_motion: bool) -> (f32, &'static str) {
    if reduced_motion {
        return (0.0, "easeOut");
    }
    if left_for_page { (WALL_FADE_FOR_PAGE_SECONDS, "easeOut") } else { (WALL_FADE_SECONDS, "easeIn") }
}

/// How long after the wall has left for a collection's page the visualizer is
/// put back: by then the cover has landed and handed over (460 ms and 140 ms)
/// and the cards of a page whose tracks were at hand have come in (up to
/// 0.32 s late, 0.5 s each).
pub const VISUALIZER_AFTER_PAGE_ENTRANCE_MS: u64 = 900;

/// How long a wall that fades in over a collection's page has the visualizer
/// under it: the fade lasts 200 ms and starts with the wall's first frame,
/// which comes after the wall's first render, given 300 ms.
pub const WALL_COVERS_PAGE_MS: u64 = 500;

/// `wallFadesInOverPage`: a wall being put up fades in over the page under it
/// only when it is come back to from a collection's page, that page's cover
/// is to fly back to it (an exit is armed), and motion is not reduced.
pub fn wall_fades_in_over_page(return_tile_id_present: bool, flight_back_armed: bool, reduced_motion: bool) -> bool {
    return_tile_id_present && flight_back_armed && !reduced_motion
}

/// The visualizer decision when a wall is put up, from `useVisualizerAroundWall`'s
/// subscription: under a wall that fades in over a page the visualizer stays
/// for `WALL_COVERS_PAGE_MS`; any other wall covers it from its first frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualizerOnWallUp {
    /// Taken down in the wall's first frame.
    CoveredImmediately,
    /// Kept for `WALL_COVERS_PAGE_MS`, then taken down.
    KeptBriefly,
}

pub fn visualizer_on_wall_up(fades_in_over_page: bool) -> VisualizerOnWallUp {
    if fades_in_over_page { VisualizerOnWallUp::KeptBriefly } else { VisualizerOnWallUp::CoveredImmediately }
}
