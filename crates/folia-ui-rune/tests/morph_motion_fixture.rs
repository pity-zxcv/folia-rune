//! Fixture verification for the scatter push, cascade fly-in and entrance
//! travel against captured upstream output (`morphScatter.ts`,
//! `morphGeometry.ts`).

use folia_ui_rune::artist_detail::{artist_morph_fly_in, artist_morph_seed};
use folia_ui_rune::card::entrance_travel;
use folia_ui_rune::morph_motion::*;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/morphPlanFixture.json")).expect("fixture json")
}

fn close32(actual: f64, expected: f64, label: &str) {
    // scatter_push renders to f32; agreement within f32 precision at this magnitude.
    assert!((actual - expected).abs() <= 1e-4, "{label}: actual {actual} vs expected {expected}");
}

fn close(actual: f64, expected: f64, label: &str) {
    assert!((actual - expected).abs() <= 1e-9, "{label}: actual {actual} vs expected {expected}");
}

#[test]
fn scatter_push_matches_upstream() {
    let f = fixture();
    for entry in f["scatter"].as_array().unwrap() {
        let card = (entry["card"]["x"].as_f64().unwrap() as f32, entry["card"]["y"].as_f64().unwrap() as f32);
        let origin = (entry["origin"]["x"].as_f64().unwrap() as f32, entry["origin"]["y"].as_f64().unwrap() as f32);
        let push = scatter_push(
            card,
            origin,
            entry["reach"].as_f64().unwrap() as f32,
            entry["farthest"].as_f64().unwrap() as f32,
            entry["seed"].as_f64().unwrap() as f32,
        );
        close32(push.x as f64, entry["want"]["x"].as_f64().unwrap(), "scatter x");
        close32(push.y as f64, entry["want"]["y"].as_f64().unwrap(), "scatter y");
        close32(push.rotate as f64, entry["want"]["rotate"].as_f64().unwrap(), "scatter rotate");
        close32(push.delay as f64, entry["want"]["delay"].as_f64().unwrap(), "scatter delay");
    }
    assert_eq!(SCATTER_MS, 420.0);
    assert_eq!(f["scatterMs"].as_f64().unwrap(), SCATTER_MS as f64);
}

#[test]
fn entrance_travel_matches_upstream() {
    let f = fixture();
    for entry in f["travel"].as_array().unwrap() {
        let got = entrance_travel(entry["viewport"]["width"].as_f64().unwrap() as f32, entry["viewport"]["height"].as_f64().unwrap() as f32);
        close(got as f64, entry["want"].as_f64().unwrap(), "travel");
    }
}

#[test]
fn morph_seed_matches_upstream_utf16_hash() {
    let f = fixture();
    let keys = ["alpha", "beta-2", "", "zz", "item:42"];
    for (key, want) in keys.iter().zip(f["seedValues"].as_array().unwrap()) {
        close(artist_morph_seed(key), want.as_f64().unwrap(), "seed");
    }
    // A non-ASCII key exercises the UTF-16 hashing path: U+10000 and up are
    // surrogate pairs upstream, never one unit.
    assert_ne!(artist_morph_seed("é"), artist_morph_seed("e"));
}

#[test]
fn fly_in_matches_upstream() {
    let f = fixture();
    for entry in f["flyIn"].as_array().unwrap() {
        let got = artist_morph_fly_in(
            (entry["card"]["x"].as_f64().unwrap(), entry["card"]["y"].as_f64().unwrap()),
            (entry["origin"]["x"].as_f64().unwrap(), entry["origin"]["y"].as_f64().unwrap()),
            entry["spacing"].as_f64().unwrap(),
            entry["reach"].as_f64().unwrap(),
            entry["seed"].as_f64().unwrap(),
        );
        close(got.x, entry["want"]["x"].as_f64().unwrap(), "flyIn x");
        close(got.y, entry["want"]["y"].as_f64().unwrap(), "flyIn y");
        close(got.rotate, entry["want"]["rotate"].as_f64().unwrap(), "flyIn rotate");
        close(got.delay, entry["want"]["delay"].as_f64().unwrap(), "flyIn delay");
    }
}

#[test]
fn scatter_selection_is_visible_nearest_capped() {
    let origin = (500.0, 400.0);
    let viewport = (1920.0, 1080.0);
    let card = |id, x, y| ScatterCard { id, rect: (x - 50.0, y - 50.0, 100.0, 100.0), centre: (x, y) };
    let mut cards: Vec<ScatterCard> = (0..80).map(|i| card(Box::leak(format!("c{i}").into_boxed_str()) as &'static str, 500.0 + i as f32 * 10.0, 400.0)).collect();
    // Offscreen cards are not pushed: one entirely left, one entirely above,
    // one zero-width.
    cards.push(ScatterCard { id: "off-left", rect: (-200.0, 100.0, 100.0, 100.0), centre: (-150.0, 150.0) });
    cards.push(ScatterCard { id: "off-top", rect: (100.0, -200.0, 100.0, 100.0), centre: (150.0, -150.0) });
    cards.push(ScatterCard { id: "zero", rect: (300.0, 300.0, 0.0, 100.0), centre: (300.0, 300.0) });
    // A partially visible one IS pushed.
    cards.push(ScatterCard { id: "edge", rect: (-50.0, 100.0, 100.0, 100.0), centre: (0.0, 150.0) });
    let selected = select_scatter_cards(&cards, origin, viewport);
    assert_eq!(selected.len(), SCATTER_MOST, "capped at MOST");
    assert!(!selected.iter().any(|card| card.id == "off-left" || card.id == "off-top" || card.id == "zero"));
    // Nearest first: c0 sits at the origin.
    assert_eq!(selected[0].id, "c0");
    assert_eq!(selected[1].id, "c1");
}

#[test]
fn backdrop_and_page_exit_constants() {
    let on = grid_backdrop(false);
    assert!(on.enabled);
    assert_eq!(on.enter.duration, 0.62);
    assert_eq!(on.enter.ease, [0.22, 1.0, 0.36, 1.0]);
    assert_eq!(on.exit.unwrap().duration, 0.28);
    assert_eq!(on.exit.unwrap().ease, [0.4, 0.0, 0.2, 1.0]);
    // Reduced motion removes the transition entirely — no morph, no slow fade.
    let off = grid_backdrop(true);
    assert!(!off.enabled);
    assert_eq!(off.enter.duration, 0.18);
    assert_eq!(off.enter.ease, [0.16, 1.0, 0.3, 1.0]);
    assert!(off.exit.is_none());
    // The page exit with a flight armed: 0.4s, slow to start.
    assert_eq!(page_exit_with_flight(true), Some((0.4, [0.4, 0.0, 1.0, 1.0])));
    assert_eq!(page_exit_with_flight(false), None);
    // The entrance animation's own constants.
    assert_eq!(FLY_IN_MS, 500.0);
    assert_eq!(FLY_IN_SCALE, 0.94);
    assert_eq!(FLY_IN_EASE, [0.32, 0.72, 0.0, 1.0]);
}
