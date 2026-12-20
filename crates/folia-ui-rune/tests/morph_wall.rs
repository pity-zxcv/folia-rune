//! Wall-integration logic of the collection morph: source-key classification,
//! `plan_page_from_wall` store semantics and the wall layer's motion rules.

use std::time::Instant;

use folia_ui_rune::morph::{MorphCard, MorphPlan, MorphRect, MorphStore};
use folia_ui_rune::morph_wall::*;

fn card() -> MorphCard {
    MorphCard { rect: MorphRect::new(10.0, 20.0, 200.0, 200.0), radius: 12.0, url: Some("cover.jpg".into()), proportions: 1.0, title: Some("Tile".into()) }
}

#[test]
fn source_keys_classify_like_upstream() {
    assert_eq!(classify_source_key("grid3d:4"), Some(SourceKeyKind::Grid3d("4")));
    assert_eq!(classify_source_key("item:abc"), Some(SourceKeyKind::Item("abc")));
    assert_eq!(classify_source_key("source:explore"), Some(SourceKeyKind::Source("explore")));
    assert_eq!(classify_source_key("lattice:tile-9"), Some(SourceKeyKind::Lattice("tile-9")));
    assert_eq!(classify_source_key("bogus"), None);
    assert_eq!(lattice_source_key("tile-9"), "lattice:tile-9");
}

#[test]
fn card_to_come_only_for_lattice_keys_while_the_wall_is_up() {
    assert!(is_card_to_come(Some("lattice:t1"), true));
    assert!(!is_card_to_come(Some("lattice:t1"), false));
    assert!(!is_card_to_come(Some("item:x"), true));
    assert!(!is_card_to_come(None, true));
}

#[test]
fn flight_back_to_matches_the_grown_tile_only() {
    assert!(flight_back_to(Some("lattice:t1"), Some("t1")));
    assert!(!flight_back_to(Some("lattice:t1"), Some("t2")));
    assert!(!flight_back_to(Some("item:x"), Some("t1")));
    assert!(!flight_back_to(Some("lattice:t1"), None));
    assert!(!flight_back_to(None, Some("t1")));
}

#[test]
fn plan_from_wall_with_capture_commits_the_morph_at_depth_one() {
    let mut store = MorphStore::default();
    let now = Instant::now();
    plan_page_from_wall(&mut store, Some((card(), "tile-1".into())), true, false, 0, now);
    // The tile is the pending click: the reverse flight's destination.
    let pending = store.pending.as_ref().expect("pending capture");
    assert_eq!(pending.source_key.as_deref(), Some("lattice:tile-1"));
    assert!(!pending.was_open);
    assert_eq!(pending.depth, 0);
    // The plan is the morph's, committed for the first page.
    assert_eq!(store.plan_depth, 1);
    match store.plan.as_ref().expect("plan") {
        MorphPlan::Morph { cover_url, title } => {
            assert_eq!(cover_url.as_deref(), Some("cover.jpg"));
            assert_eq!(title.as_deref(), Some("Tile"));
        }
        other => panic!("expected morph plan, got {other:?}"),
    }
}

#[test]
fn plan_from_wall_without_capture_is_a_plain_cascade() {
    let mut store = MorphStore::default();
    let now = Instant::now();
    plan_page_from_wall(&mut store, None, true, false, 0, now);
    assert!(store.pending.is_none(), "no card was clicked");
    assert_eq!(store.plan_depth, 1);
    assert!(matches!(store.plan, Some(MorphPlan::Cascade)));
}

#[test]
fn plan_from_wall_with_reduced_motion_clears_and_commits_nothing() {
    let mut store = MorphStore::default();
    let now = Instant::now();
    // Seed the store with an earlier session's state: it must all go.
    plan_page_from_wall(&mut store, Some((card(), "tile-1".into())), true, false, 0, now);
    assert!(store.pending.is_some());
    plan_page_from_wall(&mut store, Some((card(), "tile-2".into())), false, false, 0, now);
    assert!(store.pending.is_none());
    assert!(store.plan.is_none());
    assert!(store.last_home.is_none());
}

#[test]
fn wall_layer_motion_rules() {
    assert_eq!(wall_layer_exit(true, false), (WALL_FADE_FOR_PAGE_SECONDS, "easeOut"));
    assert_eq!(wall_layer_exit(false, false), (WALL_FADE_SECONDS, "easeIn"));
    assert_eq!(wall_layer_exit(true, true).0, 0.0);
    assert_eq!(wall_layer_exit(false, true).0, 0.0);
    assert_eq!(WALL_FADE_FOR_PAGE_SECONDS, 0.18);
    assert_eq!(WALL_FADE_SECONDS, 0.62);
    assert_eq!(VISUALIZER_AFTER_PAGE_ENTRANCE_MS, 900);
    assert_eq!(WALL_COVERS_PAGE_MS, 500);
}

#[test]
fn wall_fades_in_over_page_only_with_return_tile_armed_flight_and_motion() {
    assert!(wall_fades_in_over_page(true, true, false));
    assert!(!wall_fades_in_over_page(false, true, false));
    assert!(!wall_fades_in_over_page(true, false, false));
    assert!(!wall_fades_in_over_page(true, true, true));
    assert_eq!(visualizer_on_wall_up(true), VisualizerOnWallUp::KeptBriefly);
    assert_eq!(visualizer_on_wall_up(false), VisualizerOnWallUp::CoveredImmediately);
}
