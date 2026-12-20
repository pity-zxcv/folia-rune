//! Replicates bravaisReflowDriver.test.ts plus the spring fixture captured
//! from motion-dom under node.

use std::collections::HashMap;

use folia_ui_rune::bravais::resolve_focus_reflow;
use folia_ui_rune::bravais_wall_shape::bravais_block_shape;
use folia_ui_rune::wall_fixed::get_block_slots;
use folia_ui_rune::bravais::bravais_metrics;
use folia_ui_rune::wall_reflow::*;

fn reflow_map(slot_key: Option<&str>) -> HashMap<String, PlateRect> {
    resolve_focus_reflow(slot_key)
        .into_iter()
        .map(|(key, slot)| (key, PlateRect { x: slot.x, y: slot.y, width: slot.width, height: slot.height }))
        .collect()
}

fn ease() -> impl Fn(f64) -> f64 + Copy {
    bravais_reflow_ease
}

const REFLOW_MS: f64 = 649.0;

// ---- spring / curve fixture (motion-dom under node) ----

#[test]
fn reflow_curve_matches_motion_dom_fixture() {
    let curve = bravais_reflow_curve();
    assert_eq!(curve.duration_ms, 649.0);
    assert_eq!(curve.points.len(), 163);
    let expected_head = [
        0.0, 0.0023, 0.0088, 0.01893, 0.03218, 0.0481, 0.06628, 0.08634, 0.10796, 0.13084,
        0.15472, 0.17936, 0.20455, 0.23012, 0.25589, 0.28173, 0.30752, 0.33313, 0.35848, 0.38349,
        0.40809, 0.43223, 0.45584, 0.47889, 0.50136, 0.5232, 0.54441, 0.56497, 0.58487, 0.6041,
    ];
    for (index, expected) in expected_head.iter().enumerate() {
        assert!((curve.points[index] - expected).abs() < 1e-9, "point {index}: {} vs {expected}", curve.points[index]);
    }
    assert_eq!(*curve.points.last().unwrap(), 1.0);
    // The tail creeps up on 1.
    assert!((curve.points[157] - 0.99991).abs() < 2e-5);
}

#[test]
fn spring_samples_match_motion_dom() {
    let spring = Spring::new(300.0, 34.0, 1.0, 0.0, 1624.0);
    let samples = [
        (0.0, 0.0),
        (100.0, 0.5223727163745797),
        (200.0, 0.8683743493462344),
        (300.0, 0.9704691935000985),
        (400.0, 0.9941912020300911),
        (500.0, 0.9989788589962718),
        (600.0, 0.9998410999168094),
    ];
    for (t, expected) in samples {
        let value = spring.next(t).value / 1624.0;
        assert!((value - expected).abs() < 1e-9, "t={t}: {value} vs {expected}");
    }
    // Settle durations.
    assert_eq!(wall_reflow_settle_ms(1624.0), 649.0);
    assert_eq!(wall_reflow_settle_ms(1.0), 535.0);
}

#[test]
fn spring_never_overshoots() {
    let curve = bravais_reflow_curve();
    for index in 0..curve.points.len() {
        assert!(curve.points[index] >= 0.0 && curve.points[index] <= 1.0 + 1e-9);
        if index > 0 {
            assert!(curve.points[index] >= curve.points[index - 1] - 1e-9);
        }
    }
}

// ---- planReflowTracks (upstream test scenarios) ----

fn slots() -> Vec<folia_ui_rune::wall_fixed::WallSlot> {
    get_block_slots(0, 0, bravais_metrics())
}

fn expand_a() -> HashMap<String, PlateRect> {
    reflow_map(Some(&slots()[0].key))
}

fn expand_b() -> HashMap<String, PlateRect> {
    reflow_map(Some(&slots()[5].key))
}

fn other_block() -> HashMap<String, PlateRect> {
    let key = get_block_slots(1, 0, bravais_metrics())[0].key.clone();
    reflow_map(Some(&key))
}

#[test]
fn expanding_moves_each_reflowed_slot_from_resting() {
    let shape = bravais_block_shape();
    let none = HashMap::new();
    let expand = expand_a();
    let tracks = plan_reflow_tracks(&HashMap::new(), &none, &expand, 0.0, &shape, ease(), REFLOW_MS);
    assert!(!tracks.is_empty());
    for slot in slots() {
        let to = expand.get(&slot.key).unwrap();
        let moved = to.x != slot.x || to.y != slot.y || to.width != slot.width || to.height != slot.height;
        assert_eq!(tracks.contains_key(&slot.key), moved, "{}", slot.key);
        if !moved {
            continue;
        }
        let track = &tracks[&slot.key];
        assert_eq!(track.from, PlateRect { x: slot.x, y: slot.y, width: slot.width, height: slot.height });
        assert_eq!(sample_reflow_track(track, 0.0, ease(), REFLOW_MS), track.from);
        assert_eq!(sample_reflow_track(track, REFLOW_MS, ease(), REFLOW_MS), track.to);
    }
}

#[test]
fn interruption_starts_from_drawn_rect() {
    let shape = bravais_block_shape();
    let none = HashMap::new();
    let expand1 = expand_a();
    let expand2 = expand_b();
    let first = plan_reflow_tracks(&HashMap::new(), &none, &expand1, 0.0, &shape, ease(), REFLOW_MS);
    let half = REFLOW_MS / 2.0;
    let second = plan_reflow_tracks(&first, &expand1, &expand2, half, &shape, ease(), REFLOW_MS);
    for (key, track) in &second {
        if let Some(running) = first.get(key) {
            assert_eq!(track.from, sample_reflow_track(running, half, ease(), REFLOW_MS));
        }
        let to = expand2.get(key).copied().unwrap_or(track.to);
        assert_eq!(to, track.to);
        assert_eq!(track.start, half);
    }
}

#[test]
fn switching_blocks_keeps_old_returning() {
    let shape = bravais_block_shape();
    let none = HashMap::new();
    let expand = expand_a();
    let other = other_block();
    let opened = plan_reflow_tracks(&HashMap::new(), &none, &expand, 0.0, &shape, ease(), REFLOW_MS);
    let switched = plan_reflow_tracks(&opened, &expand, &other, REFLOW_MS * 2.0, &shape, ease(), REFLOW_MS);
    let keys: Vec<_> = switched.keys().cloned().collect();
    assert!(keys.iter().any(|k| k.starts_with("0,0,")));
    assert!(keys.iter().any(|k| k.starts_with("1,0,")));
    for key in keys.iter().filter(|k| k.starts_with("0,0,")) {
        assert_eq!(expand.get(key).copied().unwrap(), switched[key].from);
    }
    // Everything settled: no tracks.
    let done = plan_reflow_tracks(&switched, &other, &other, REFLOW_MS * 4.0, &shape, ease(), REFLOW_MS);
    assert_eq!(done.len(), 0);
}

#[test]
fn samples_stay_within_start_and_end() {
    let shape = bravais_block_shape();
    let none = HashMap::new();
    let expand = expand_a();
    let tracks = plan_reflow_tracks(&HashMap::new(), &none, &expand, 0.0, &shape, ease(), REFLOW_MS);
    let track = tracks.values().next().unwrap();
    let mut t = 0.0;
    while t <= REFLOW_MS {
        let rect = sample_reflow_track(track, t, ease(), REFLOW_MS);
        assert!(rect.x >= track.from.x.min(track.to.x) - 1e-9);
        assert!(rect.x <= track.from.x.max(track.to.x) + 1e-9);
        assert!(rect.width >= track.from.width.min(track.to.width) - 1e-9);
        assert!(rect.width <= track.from.width.max(track.to.width) + 1e-9);
        t += REFLOW_MS / 50.0;
    }
}

#[test]
fn tracks_remember_shape_and_split_on_change() {
    let shape = bravais_block_shape();
    let none = HashMap::new();
    let expand = expand_a();
    let tracks = plan_reflow_tracks(&HashMap::new(), &none, &expand, 0.0, &shape, ease(), REFLOW_MS);
    assert!(tracks.values().all(|t| t.shape_id == "blocks"));
    // Same shape: all live.
    let (live, settled) = split_stale_tracks(&tracks, &none, &shape);
    assert_eq!(settled.len(), 0);
    assert_eq!(live.len(), tracks.len());
    // Another shape: all settled onto their rects.
    let mut other = shape.clone();
    other.id = "explore:0,0:x".to_string();
    let (live, settled) = split_stale_tracks(&tracks, &none, &other);
    assert_eq!(live.len(), 0);
    assert_eq!(settled.len(), tracks.len());
    for (key, rect) in &settled {
        // Not in the reflow table: the resting rect in the (block-layout)
        // shape is still found because the geometry is the blocks one.
        assert!(rect.is_some(), "{key}");
    }
}
