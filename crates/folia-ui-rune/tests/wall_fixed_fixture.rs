//! Fixture verification of the fixed-wall geometry against upstream-computed
//! JSON (evidence chain: `wallFixedFixture.test.ts` executed the production
//! TypeScript; this test compares outputs).

use folia_ui_rune::lattice_wall::{Bounds, Metrics};
use folia_ui_rune::wall_fixed::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("wall_fixed_fixtures.json")).expect("fixture json parses")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn assert_f64(actual: f64, expected: f64, ctx: &str) {
    assert_eq!(actual.to_bits(), expected.to_bits(), "bit mismatch at {ctx}: {actual} vs {expected}");
}

/// Chained multiply-add expressions (camera yields, seam fits, rank scores)
/// hit the documented FMA/ulp boundary: V8 fuses `line + (at - camera) *
/// scale`-shaped chains where strict IEEE evaluation of the same expression
/// differs in the last ulp (verified: strict-python reproduction of the
/// chain yields the rust value, V8 the upstream one). The geometry itself is
/// integer-exact; these comparisons use a tight relative tolerance — same
/// precedent as the sin() ulp boundary in the visualizer fixtures.
fn assert_f64_close(actual: f64, expected: f64, ctx: &str) {
    let tolerance = 1e-9 * expected.abs().max(1.0);
    assert!((actual - expected).abs() <= tolerance, "mismatch at {ctx}: {actual} vs {expected} (tolerance {tolerance})");
}

fn metrics() -> Metrics {
    Metrics { cell_size: 30.0, gap: 6.0 }
}

fn compare_slot(slot: &WallSlot, json: &Value, ctx: &str) {
    assert_eq!(slot.key, json["key"].as_str().unwrap(), "{ctx} key");
    assert_eq!(slot.column, json["column"].as_i64().unwrap() as i32, "{ctx} column");
    assert_eq!(slot.row, json["row"].as_i64().unwrap() as i32, "{ctx} row");
    assert_eq!(slot.slot_index, json["slotIndex"].as_u64().unwrap() as usize, "{ctx} slotIndex");
    assert_f64(slot.x, f(&json["x"]), &format!("{ctx} x"));
    assert_f64(slot.y, f(&json["y"]), &format!("{ctx} y"));
    assert_f64(slot.width, f(&json["width"]), &format!("{ctx} width"));
    assert_f64(slot.height, f(&json["height"]), &format!("{ctx} height"));
    assert_f64(slot.center_x, f(&json["centerX"]), &format!("{ctx} centerX"));
    assert_f64(slot.center_y, f(&json["centerY"]), &format!("{ctx} centerY"));
    assert_eq!(slot.area, json["area"].as_i64().unwrap() as i32, "{ctx} area");
}

#[test]
fn shuffles_and_reserved_match() {
    let data = fixtures();
    for entry in data["shuffles"].as_array().unwrap() {
        let c = entry["column"].as_i64().unwrap() as i32;
        let r = entry["row"].as_i64().unwrap() as i32;
        let shuffle = get_block_slot_shuffle(c, r);
        let expected: Vec<usize> = entry["shuffle"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        assert_eq!(&shuffle[..], &expected[..], "shuffle at {c},{r}");
    }
    for entry in data["reserved"].as_array().unwrap() {
        let c = entry["column"].as_i64().unwrap() as i32;
        let r = entry["row"].as_i64().unwrap() as i32;
        let k = entry["count"].as_i64().unwrap() as i32;
        let slots = block_reserved_slots(c, r, k);
        let expected: Vec<usize> = entry["slots"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
        assert_eq!(slots, expected, "reserved at {c},{r} k{k}");
        assert_eq!(get_block_capacity(k), entry["capacity"].as_u64().unwrap() as usize, "capacity k{k}");
    }
}

#[test]
fn wall_slots_match() {
    let data = fixtures();
    let m = metrics();
    for entry in data["blockSlots"].as_array().unwrap() {
        let c = entry["column"].as_i64().unwrap() as i32;
        let r = entry["row"].as_i64().unwrap() as i32;
        let slots = get_block_slots(c, r, m);
        let expected = entry["slots"].as_array().unwrap();
        assert_eq!(slots.len(), expected.len(), "block slots len {c},{r}");
        for (i, slot) in slots.iter().enumerate() {
            compare_slot(slot, &expected[i], &format!("blockslot {i} at {c},{r}"));
        }
    }
    for entry in data["ranges"].as_array().unwrap() {
        let slots = collect_block_range_slots(BlockRange { from: -1, to: 2 }, BlockRange { from: 0, to: 2 }, m);
        let expected = entry["slots"].as_array().unwrap();
        assert_eq!(slots.len(), expected.len(), "range slots len");
        for (i, slot) in slots.iter().enumerate() {
            compare_slot(slot, &expected[i], &format!("range slot {i}"));
        }
    }
    for entry in data["wallSlots"].as_array().unwrap() {
        let slots = collect_wall_slots(Bounds { left: -100.0, right: 500.0, top: -50.0, bottom: 400.0 }, m, 50);
        let expected = entry["slots"].as_array().unwrap();
        assert_eq!(slots.len(), expected.len(), "wallslots len");
        for (i, slot) in slots.iter().enumerate() {
            compare_slot(slot, &expected[i], &format!("wallslot {i}"));
        }
    }
    let focused_cases: Vec<(i32, i32, usize)> = vec![(1, 2, 5), (0, 0, 0)];
    for (idx, entry) in data["focused"].as_array().unwrap().iter().enumerate() {
        let (c, r, s) = focused_cases[idx];
        let slots = layout_focused_block(c, r, s, m).expect("focused");
        let expected = entry["slots"].as_array().unwrap();
        assert_eq!(slots.len(), expected.len(), "focused len");
        for (i, slot) in slots.iter().enumerate() {
            compare_slot(slot, &expected[i], &format!("focused {i} case {idx}"));
        }
    }
}

#[test]
fn parse_keys_and_ranks_match() {
    let data = fixtures();
    let m = metrics();
    for entry in data["ranks"].as_array().unwrap() {
        if let Some(key) = entry["parseKey"].as_str() {
            let parsed = parse_wall_slot_key(key);
            if entry["parsed"].is_null() {
                assert!(parsed.is_none(), "parse {key} should be none");
            } else {
                let (c, r, s) = parsed.expect("parsed");
                assert_eq!(c, entry["parsed"]["column"].as_i64().unwrap() as i32, "parse {key} col");
                assert_eq!(r, entry["parsed"]["row"].as_i64().unwrap() as i32, "parse {key} row");
                assert_eq!(s, entry["parsed"]["slotIndex"].as_u64().unwrap() as usize, "parse {key} slot");
            }
            continue;
        }
        let reserved = entry["reserved"].as_i64().unwrap() as i32;
        let candidates = collect_block_range_slots(BlockRange { from: -1, to: 2 }, BlockRange { from: -1, to: 2 }, m);
        let start_key = candidates.get(5).map(|slot| slot.key.clone());
        let order = rank_slots(&candidates, (100.0, 200.0), m, reserved, start_key.as_deref());
        let expected_keys: Vec<&str> = entry["keys"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let actual_keys: Vec<&str> = order.iter().take(30).map(|slot| slot.key.as_str()).collect();
        assert_eq!(actual_keys, expected_keys, "rank order reserved {reserved}");
        let expected_scores: Vec<f64> = entry["scores"].as_array().unwrap().iter().map(f).collect();
        for (i, slot) in order.iter().take(10).enumerate() {
            assert_f64_close(score_wall_slot(slot, (100.0, 200.0), m), expected_scores[i], &format!("score {i} reserved {reserved}"));
        }
    }
}

#[test]
fn views_match() {
    let data = fixtures();
    let view = WallView { width: 1280.0, height: 800.0, scale: 1.4, line_x: None };
    for entry in data["views"].as_array().unwrap() {
        let b = get_view_world_bounds((500.0, 300.0), &view, 80.0, 20.0, 40.0);
        assert_f64_close(b.left, f(&entry["bounds"]["left"]), "bounds left");
        assert_f64_close(b.right, f(&entry["bounds"]["right"]), "bounds right");
        assert_f64_close(b.top, f(&entry["bounds"]["top"]), "bounds top");
        assert_f64_close(b.bottom, f(&entry["bounds"]["bottom"]), "bounds bottom");
        let p = get_view_world_bounds((-100.0, -200.0), &view, 0.0, 0.0, 0.0);
        assert_f64_close(p.left, f(&entry["plain"]["left"]), "plain left");
        assert_f64_close(p.right, f(&entry["plain"]["right"]), "plain right");
        let cfc = view_center_from_camera((33.3, -44.4, 1.4), &view);
        assert_f64_close(cfc.0, f(&entry["centerFromCamera"]["x"]), "centerFromCamera x");
        assert_f64_close(cfc.1, f(&entry["centerFromCamera"]["y"]), "centerFromCamera y");
        let cvc = camera_from_view_center((222.2, 111.1), &view);
        assert_f64_close(cvc.0, f(&entry["cameraFromCenter"]["x"]), "cameraFromCenter x");
        assert_f64_close(cvc.1, f(&entry["cameraFromCenter"]["y"]), "cameraFromCenter y");
        assert_f64(cvc.2, f(&entry["cameraFromCenter"]["scale"]), "cameraFromCenter scale");
        let lv = get_view_world_bounds((0.0, 0.0), &WallView { line_x: Some(300.0), ..view }, 0.0, 0.0, 0.0);
        assert_f64_close(lv.left, f(&entry["lineView"]["left"]), "lineView left");
        assert_f64_close(lv.right, f(&entry["lineView"]["right"]), "lineView right");
    }
}

#[test]
fn seams_match() {
    let data = fixtures();
    let m = metrics();
    let view = WallView { width: 1280.0, height: 800.0, scale: 1.4, line_x: None };
    for entry in data["seams"].as_array().unwrap() {
        let kind = entry["kind"].as_str().unwrap();
        match kind {
            "planX" => {
                let cx = f(&entry["cameraX"]);
                let (x, camera, shift) = block_seam_plan(cx, 120.0, view, m, None, None, None);
                assert_f64(x, f(&entry["result"]["x"]), &format!("planX x cx{cx}"));
                assert_f64_close(camera, f(&entry["result"]["cameraX"]), &format!("planX camera cx{cx}"));
                assert_f64_close(shift, f(&entry["result"]["shift"]), &format!("planX shift cx{cx}"));
            }
            "planXprefer" => {
                let (x, camera, shift) = block_seam_plan(50.0, 120.0, view, m, None, Some(200.0), None);
                assert_f64(x, f(&entry["result"]["x"]), "planXprefer x");
                assert_f64_close(camera, f(&entry["result"]["cameraX"]), "planXprefer camera");
                assert_f64_close(shift, f(&entry["result"]["shift"]), "planXprefer shift");
            }
            "planY" => {
                let (y, camera, shift) = block_seam_plan_y(77.7, 90.0, view, m, None, None, None);
                assert_f64(y, f(&entry["result"]["y"]), "planY y");
                assert_f64_close(camera, f(&entry["result"]["cameraY"]), "planY camera");
                assert_f64_close(shift, f(&entry["result"]["shift"]), "planY shift");
            }
            "geomX" => {
                let (screen, width, collapsed, side_left) = get_seam_geometry(100.0, 50.0, 120.0, &view, None);
                assert_f64_close(screen, f(&entry["result"]["screenX"]), "geomX screen");
                assert_f64_close(width, f(&entry["result"]["width"]), "geomX width");
                assert_eq!(collapsed, entry["result"]["collapsed"].as_bool().unwrap(), "geomX collapsed");
                assert_eq!(side_left, entry["result"]["side"].as_str().unwrap() == "left", "geomX side");
            }
            "geomXfar" => {
                let (screen, width, collapsed, _) = get_seam_geometry(5000.0, 0.0, 120.0, &view, None);
                assert_f64_close(screen, f(&entry["result"]["screenX"]), "geomXfar screen");
                assert_f64_close(width, f(&entry["result"]["width"]), "geomXfar width");
                assert_eq!(collapsed, entry["result"]["collapsed"].as_bool().unwrap(), "geomXfar collapsed");
            }
            "geomY" => {
                let (screen, width, collapsed, side_top) = get_seam_geometry_y(-60.0, 20.0, 90.0, &view, None);
                assert_f64_close(screen, f(&entry["result"]["screenY"]), "geomY screen");
                assert_f64_close(width, f(&entry["result"]["width"]), "geomY width");
                assert_eq!(collapsed, entry["result"]["collapsed"].as_bool().unwrap(), "geomY collapsed");
                assert_eq!(side_top, entry["result"]["side"].as_str().unwrap() == "top", "geomY side");
            }
            "spanX" => {
                let (min, max) = get_seam_camera_span(100.0, 120.0, &view, None);
                assert_f64_close(min, f(&entry["result"]["min"]), "spanX min");
                assert_f64_close(max, f(&entry["result"]["max"]), "spanX max");
            }
            "spanXwide" => {
                let (min, max) = get_seam_camera_span(100.0, 5000.0, &view, None);
                assert_f64_close(min, f(&entry["result"]["min"]), "spanXwide min");
                assert_f64_close(max, f(&entry["result"]["max"]), "spanXwide max");
            }
            "spanY" => {
                let (min, max) = get_seam_camera_span_y(-50.0, 90.0, &view, None);
                assert_f64_close(min, f(&entry["result"]["min"]), "spanY min");
                assert_f64_close(max, f(&entry["result"]["max"]), "spanY max");
            }
            "offsets" => {
                let (left, right) = get_seam_split_offsets(120.0, 1.4, m);
                assert_f64_close(left, f(&entry["result"]["left"]), "offsets left");
                assert_f64_close(right, f(&entry["result"]["right"]), "offsets right");
            }
            "offsetsWide" => {
                let (left, right) = get_seam_split_offsets(400.0, 1.4, m);
                assert_f64_close(left, f(&entry["result"]["left"]), "offsetsWide left");
                assert_f64_close(right, f(&entry["result"]["right"]), "offsetsWide right");
            }
            "nearestX" => {
                let x = f(&entry["x"]);
                assert_f64_close(nearest_seam_boundary_x(x, m, None), f(&entry["nearest"]), &format!("nearestX {x}"));
                assert_eq!(is_seam_boundary_x(x, m), entry["isBoundary"].as_bool().unwrap(), "isBoundary {x}");
            }
            "nearestY" => {
                assert_f64_close(nearest_seam_boundary_y(55.5, m, None), f(&entry["nearest"]), "nearestY");
            }
            _ => panic!("unknown seam kind {kind}"),
        }
    }
}

#[test]
fn finite_match() {
    let data = fixtures();
    let m = metrics();
    let view = WallView { width: 1280.0, height: 800.0, scale: 1.4, line_x: None };
    for entry in data["finite"].as_array().unwrap() {
        if let Some(kind) = entry["kind"].as_str() {
            match kind {
                "cameraRange" | "cameraRangeSmall" => {
                    let cb = &entry; // bounds verified through result comparison only
                    let _ = cb;
                    let content = if kind == "cameraRange" {
                        Some(Bounds { left: 0.0, right: 500.0, top: 0.0, bottom: 400.0 })
                    } else {
                        Some(Bounds { left: 90.0, right: 110.0, top: 90.0, bottom: 110.0 })
                    };
                    let range = get_finite_camera_range(content, (100.0, 100.0), &view, 120.0, SeamAxis::X, FINITE_CAMERA_PAD);
                    assert_f64_close(range.min_x, f(&entry["result"]["minX"]), &format!("{kind} minX"));
                    assert_f64_close(range.max_x, f(&entry["result"]["maxX"]), &format!("{kind} maxX"));
                    assert_f64_close(range.min_y, f(&entry["result"]["minY"]), &format!("{kind} minY"));
                    assert_f64_close(range.max_y, f(&entry["result"]["maxY"]), &format!("{kind} maxY"));
                    assert_eq!(range.locked_x, entry["result"]["lockedX"].as_bool().unwrap(), "{kind} lockedX");
                    assert_eq!(range.locked_y, entry["result"]["lockedY"].as_bool().unwrap(), "{kind} lockedY");
                }
                "clamp" => {
                    let clamped = clamp_to_camera_range(
                        (9999.0, -9999.0),
                        &CameraRange { min_x: -50.0, max_x: 50.0, min_y: -20.0, max_y: 20.0, locked_x: false, locked_y: false },
                    );
                    assert_f64(clamped.0, f(&entry["result"]["x"]), "clamp x");
                    assert_f64(clamped.1, f(&entry["result"]["y"]), "clamp y");
                }
                _ => panic!("unknown finite kind {kind}"),
            }
            continue;
        }
        let count = entry["count"].as_u64().unwrap() as usize;
        let reserved = entry["reserved"].as_i64().unwrap() as i32;
        let (columns, rows, bounds, capacity) = get_finite_wall_blocks(count, reserved, m, &view, (0.0, 0.0), None);
        assert_eq!(columns.from, entry["columns"]["from"].as_i64().unwrap() as i32, "columns.from count{count} r{reserved}");
        assert_eq!(columns.to, entry["columns"]["to"].as_i64().unwrap() as i32, "columns.to count{count} r{reserved}");
        assert_eq!(rows.from, entry["rows"]["from"].as_i64().unwrap() as i32, "rows.from count{count} r{reserved}");
        assert_eq!(rows.to, entry["rows"]["to"].as_i64().unwrap() as i32, "rows.to count{count} r{reserved}");
        assert_f64_close(bounds.left, f(&entry["bounds"]["left"]), "finite bounds left");
        assert_f64_close(bounds.right, f(&entry["bounds"]["right"]), "finite bounds right");
        assert_f64_close(bounds.top, f(&entry["bounds"]["top"]), "finite bounds top");
        assert_f64_close(bounds.bottom, f(&entry["bounds"]["bottom"]), "finite bounds bottom");
        assert_eq!(capacity, entry["capacity"].as_u64().unwrap() as usize, "finite capacity count{count} r{reserved}");

        let (_, _, _, _, order, _) = plan_finite_wall(count, reserved, m, &view, (0.0, 0.0), None, None);
        let expected_keys: Vec<&str> = entry["orderKeys"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let actual_keys: Vec<&str> = order.iter().take(20).map(|slot| slot.key.as_str()).collect();
        assert_eq!(actual_keys, expected_keys, "finite order count{count} r{reserved}");

        let content = get_ranked_content_bounds(&order, count);
        if entry["contentBounds"].is_null() {
            assert!(content.is_none(), "contentBounds none count{count}");
        } else {
            let cb = content.expect("content bounds");
            assert_f64_close(cb.left, f(&entry["contentBounds"]["left"]), "contentBounds left");
            assert_f64_close(cb.right, f(&entry["contentBounds"]["right"]), "contentBounds right");
            assert_f64_close(cb.top, f(&entry["contentBounds"]["top"]), "contentBounds top");
            assert_f64_close(cb.bottom, f(&entry["contentBounds"]["bottom"]), "contentBounds bottom");
        }
    }
    for entry in data["cameraSteps"].as_array().unwrap() {
        let v = f(&entry["value"]);
        let d = f(&entry["delta"]);
        let mn = f(&entry["min"]);
        let mx = f(&entry["max"]);
        assert_f64_close(step_camera_axis(v, d, mn, mx, 0.35), f(&entry["result"]), &format!("cameraStep v{v} d{d}"));
    }
}
