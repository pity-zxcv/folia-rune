//! Fixture verification of wall motion/reveal/flip logic against
//! upstream-computed JSON.

use folia_ui_rune::lattice_wall::{Bounds, Metrics};
use folia_ui_rune::wall_fixed::WallView;
use folia_ui_rune::wall_motion::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("wall_motion_fixtures.json")).expect("fixture json parses")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn assert_close(actual: f64, expected: f64, ctx: &str) {
    let tolerance = 1e-9 * expected.abs().max(1.0);
    assert!((actual - expected).abs() <= tolerance, "mismatch at {ctx}: {actual} vs {expected}");
}

fn metrics() -> Metrics {
    Metrics { cell_size: 30.0, gap: 6.0 }
}

fn view() -> WallView {
    WallView { width: 1280.0, height: 800.0, scale: 1.4, line_x: None }
}

#[test]
fn wrap_indices_match() {
    let data = fixtures();
    for entry in data["wraps"].as_array().unwrap() {
        let count = entry["count"].as_u64().unwrap() as usize;
        let reserved = entry["reserved"].as_i64().unwrap() as i32;
        if let Some(period_json) = entry.get("period") {
            let period = get_wrap_period(count, reserved);
            assert_eq!(period.blocks_per_row, period_json["blocksPerRow"].as_i64().unwrap() as i32, "period bpr count{count} r{reserved}");
            assert_eq!(period.block_rows, period_json["blockRows"].as_i64().unwrap() as i32, "period br count{count} r{reserved}");
            assert_eq!(period.per_block, period_json["perBlock"].as_u64().unwrap() as usize, "period pb count{count} r{reserved}");
            for index_entry in entry["indices"].as_array().unwrap() {
                let slot = SlotAddress {
                    column: index_entry["column"].as_i64().unwrap() as i32,
                    row: index_entry["row"].as_i64().unwrap() as i32,
                    slot_index: index_entry["slotIndex"].as_u64().unwrap() as usize,
                };
                let actual = get_wrap_index(slot, count, reserved);
                if index_entry["index"].is_null() {
                    assert!(actual.is_none(), "wrap index none at {slot:?} count{count} r{reserved}");
                } else {
                    assert_eq!(actual, Some(index_entry["index"].as_u64().unwrap() as usize), "wrap index at {slot:?} count{count} r{reserved}");
                }
            }
            let start = get_start_wrap_offset(Some(SlotAddress { column: 0, row: 0, slot_index: 3 }), count, reserved);
            assert_eq!(start, entry["startOffset"].as_u64().unwrap() as usize, "start offset count{count} r{reserved}");
            assert_eq!(get_start_wrap_offset(None, count, reserved), entry["startOffsetNull"].as_u64().unwrap() as usize, "start null count{count} r{reserved}");
        }
        if let Some(item) = entry.get("infiniteItem") {
            let actual = get_infinite_slot_item(SlotAddress { column: 0, row: 0, slot_index: 1 }, count, 3, reserved);
            if item.is_null() {
                assert!(actual.is_none(), "infinite item none count{count} r{reserved}");
            } else {
                assert_eq!(actual, Some(item.as_u64().unwrap() as usize), "infinite item count{count} r{reserved}");
            }
        }
    }
}

#[test]
fn reveals_match() {
    let data = fixtures();
    let m = metrics();
    let v = view();
    for entry in data["reveals"].as_array().unwrap() {
        let kind = entry["kind"].as_str().unwrap();
        let (anchor_x, anchor_y, seam, centered, rect) = match kind {
            "plain" => (None, None, 0.0, false, (500.0, 300.0, 100.0, 80.0)),
            "seamed" => (Some(200.0), None, 120.0, false, (500.0, 300.0, 100.0, 80.0)),
            "centered" => (None, None, 0.0, true, (500.0, 300.0, 100.0, 80.0)),
            "rowseam" => (None, Some(150.0), 90.0, false, (500.0, 300.0, 100.0, 80.0)),
            "rowseam-centered" => (None, Some(150.0), 90.0, true, (500.0, 300.0, 100.0, 80.0)),
            "left-of-seam" => (Some(200.0), None, 120.0, false, (50.0, 300.0, 100.0, 80.0)),
            _ => panic!("unknown kind {kind}"),
        };
        let result = resolve_reveal_center(rect, (0.0, 0.0), &v, m, anchor_x, anchor_y, seam, REVEAL_PAD, REVEAL_PAD, centered);
        assert_close(result.0, f(&entry["result"]["x"]), &format!("reveal {kind} x"));
        assert_close(result.1, f(&entry["result"]["y"]), &format!("reveal {kind} y"));
    }
}

#[test]
fn wheel_classifier_and_delta_match() {
    let data = fixtures();
    let mut classifier = WheelClassifier::new();
    for entry in data["wheel"].as_array().unwrap() {
        let event = &entry["event"];
        let mode = event["deltaMode"].as_u64().unwrap() as u32;
        let dx = f(&event["deltaX"]);
        let dy = f(&event["deltaY"]);
        let ts = f(&event["timeStamp"]);
        let shift = event["shiftKey"].as_bool().unwrap();
        let source = classifier.classify(mode, dx, dy, ts);
        let expected = entry["source"].as_str().unwrap();
        assert_eq!(source == WheelSource::Wheel, expected == "wheel", "classifier at ts{ts}");
        let delta = wall_wheel_delta(mode, dx, dy, shift, 800.0);
        assert_close(delta.0, f(&entry["delta"]["dx"]), "wheel dx");
        assert_close(delta.1, f(&entry["delta"]["dy"]), "wheel dy");
    }
}

#[test]
fn wheel_steps_match() {
    let data = fixtures();
    let mut pending = (100.0, -60.0);
    for entry in data["steps"].as_array().unwrap() {
        if let Some(clamp) = entry.get("clampLong") {
            let (step, after) = step_wall_wheel((50.0, 0.0), 400.0);
            assert_close(step.0, f(&clamp["step"]["x"]), "clampLong step x");
            assert_close(after.0, f(&clamp["pending"]["x"]), "clampLong pending x");
            continue;
        }
        let (step, after) = step_wall_wheel(pending, 16.7);
        assert_close(step.0, f(&entry["step"]["x"]), "step x");
        assert_close(step.1, f(&entry["step"]["y"]), "step y");
        assert_close(after.0, f(&entry["pending"]["x"]), "pending x");
        assert_close(after.1, f(&entry["pending"]["y"]), "pending y");
        pending = after;
    }
}

#[test]
fn flips_match() {
    let data = fixtures();
    let m = metrics();
    for entry in data["flips"].as_array().unwrap() {
        assert_close(get_flip_delay(100.0, m), f(&entry["delay100"]), "flip delay 100");
        assert_close(get_flip_delay(99999.0, m), f(&entry["delayBig"]), "flip delay big");
        // rebuild the same changes
        use folia_ui_rune::wall_fixed::collect_block_range_slots;
        use folia_ui_rune::wall_fixed::BlockRange;
        let slots = collect_block_range_slots(BlockRange { from: 0, to: 1 }, BlockRange { from: 0, to: 1 }, m);
        let changes: Vec<(folia_ui_rune::wall_fixed::WallSlot, Option<String>, Option<String>)> = slots
            .iter()
            .take(12)
            .enumerate()
            .map(|(i, slot)| {
                (
                    slot.clone(),
                    if i % 3 == 0 { Some(format!("item-{i}")) } else { None },
                    if i % 2 == 0 { Some(format!("item-{}", i + 1)) } else { None },
                )
            })
            .collect();
        let visible = Bounds { left: -100.0, right: 600.0, top: -100.0, bottom: 500.0 };
        for (key, origin) in [
            ("point", FlipOrigin::Point { x: 100.0, y: 100.0 }),
            ("seamX", FlipOrigin::SeamEdgesX { x: 200.0 }),
            ("seamY", FlipOrigin::SeamEdgesY { y: 200.0 }),
        ] {
            let plan = plan_flip(&changes, origin, visible, m, FLIP_MAX_TILES);
            let expected = &entry[key];
            assert_eq!(plan.unchanged, expected["unchanged"].as_u64().unwrap() as usize, "{key} unchanged");
            assert_close(plan.duration_ms, f(&expected["durationMs"]), &format!("{key} duration"));
            let exp_flips = expected["flips"].as_array().unwrap();
            assert_eq!(plan.flips.len(), exp_flips.len(), "{key} flip count");
            for (i, step) in plan.flips.iter().enumerate() {
                assert_eq!(step.key, exp_flips[i]["key"].as_str().unwrap(), "{key} flip {i} key");
                assert_close(step.delay, f(&exp_flips[i]["delay"]), &format!("{key} flip {i} delay"));
                assert_eq!(step.direction, exp_flips[i]["direction"].as_i64().unwrap() as i32, "{key} flip {i} direction");
            }
            let exp_swaps = expected["swaps"].as_array().unwrap();
            assert_eq!(plan.swaps.len(), exp_swaps.len(), "{key} swap count");
        }
        let tight = plan_flip(&changes, FlipOrigin::Point { x: 100.0, y: 100.0 }, Bounds { left: 0.0, right: 50.0, top: 0.0, bottom: 50.0 }, m, FLIP_MAX_TILES);
        let expected = &entry["tight"];
        assert_eq!(tight.swaps.len(), expected["swaps"].as_array().unwrap().len(), "tight swap count");
        assert_eq!(tight.flips.len(), expected["flips"].as_array().unwrap().len(), "tight flip count");
    }
}
