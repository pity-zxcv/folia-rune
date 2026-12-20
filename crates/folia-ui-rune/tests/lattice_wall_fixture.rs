//! Fixture verification of the lattice wall geometry against upstream-computed
//! JSON (evidence chain: `latticeWallData.test.ts` in folia-major executes the
//! production TypeScript; this test compares every output bit-for-bit).

use folia_ui_rune::lattice_wall::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("lattice_wall_fixtures.json")).expect("fixture json parses")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn assert_f64_eq(actual: f64, expected: f64, ctx: &str) {
    assert_eq!(actual.to_bits(), expected.to_bits(), "bit mismatch at {ctx}: {actual} vs {expected}");
}

fn compare_instance(inst: &Instance, json: &Value, ctx: &str) {
    assert_eq!(inst.instance_id, json["instanceId"].as_str().unwrap(), "{ctx} id");
    assert_eq!(inst.queue_index, json["queueIndex"].as_u64().unwrap() as usize, "{ctx} queueIndex");
    assert_eq!(inst.cell_slot, json["cellSlot"].as_u64().unwrap() as usize, "{ctx} cellSlot");
    assert_eq!(inst.repeat_x, json["repeatX"].as_i64().unwrap() as i32, "{ctx} repeatX");
    assert_eq!(inst.repeat_y, json["repeatY"].as_i64().unwrap() as i32, "{ctx} repeatY");
    assert_f64_eq(inst.x, f(&json["x"]), &format!("{ctx} x"));
    assert_f64_eq(inst.y, f(&json["y"]), &format!("{ctx} y"));
    assert_f64_eq(inst.width, f(&json["width"]), &format!("{ctx} width"));
    assert_f64_eq(inst.height, f(&json["height"]), &format!("{ctx} height"));
}

#[test]
fn orientations_match_upstream() {
    let data = fixtures();
    let metrics = Metrics { cell_size: 30.0, gap: 6.0 };
    let _ = metrics;
    for entry in data["orientations"].as_array().unwrap() {
        let col = entry["col"].as_i64().unwrap() as i32;
        let row = entry["row"].as_i64().unwrap() as i32;
        let template = get_block_template(col, row);
        let expected = entry["template"].as_array().unwrap();
        assert_eq!(template.len(), expected.len(), "template len at {col},{row}");
        for (i, slot) in template.iter().enumerate() {
            let e = &expected[i];
            assert_eq!(slot.x, e["x"].as_i64().unwrap() as i32, "slot {i} x at {col},{row}");
            assert_eq!(slot.y, e["y"].as_i64().unwrap() as i32, "slot {i} y at {col},{row}");
            assert_eq!(slot.cols, e["cols"].as_i64().unwrap() as i32, "slot {i} cols at {col},{row}");
            assert_eq!(slot.rows, e["rows"].as_i64().unwrap() as i32, "slot {i} rows at {col},{row}");
        }
    }
}

#[test]
fn layouts_match_upstream() {
    let data = fixtures();
    let metrics = Metrics { cell_size: 30.0, gap: 6.0 };
    for entry in data["layouts"].as_array().unwrap() {
        let total = entry["total"].as_u64().unwrap() as usize;
        let geo_json = &entry["geometry"];
        let geometry = get_lattice_geometry(total, metrics);
        assert_eq!(geometry.blocks_per_row, geo_json["blocksPerRow"].as_i64().unwrap() as i32, "blocksPerRow total {total}");
        assert_eq!(geometry.block_rows, geo_json["blockRows"].as_i64().unwrap() as i32, "blockRows total {total}");
        assert_eq!(geometry.cell_slots, geo_json["cellSlots"].as_u64().unwrap() as usize, "cellSlots total {total}");
        assert_f64_eq(geometry.cell_width, f(&geo_json["cellWidth"]), "cellWidth");
        assert_f64_eq(geometry.cell_height, f(&geo_json["cellHeight"]), "cellHeight");
        assert_f64_eq(geometry.block_width, f(&geo_json["blockWidth"]), "blockWidth");
        assert_f64_eq(geometry.block_height, f(&geo_json["blockHeight"]), "blockHeight");

        let bounds = Bounds { left: -500.0, right: 900.0, top: -300.0, bottom: 700.0 };
        let posters = layout_lattice(geometry, total, bounds, 0.0, metrics);
        let expected = entry["posters"].as_array().unwrap();
        assert_eq!(posters.len(), expected.len(), "poster count total {total}");
        for (i, inst) in posters.iter().enumerate() {
            compare_instance(inst, &expected[i], &format!("poster {i} total {total}"));
        }

        let posters_overscan = layout_lattice(geometry, total, bounds, 120.0, metrics);
        let expected_o = entry["posterOverscan"].as_array().unwrap();
        assert_eq!(posters_overscan.len(), expected_o.len(), "overscan poster count total {total}");
        for (i, inst) in posters_overscan.iter().enumerate() {
            compare_instance(inst, &expected_o[i], &format!("overscan poster {i} total {total}"));
        }

        if !entry["nearest"].is_null() {
            let nearest = locate_nearest_instance(geometry, total, 2, (333.3, 222.2), metrics).expect("nearest");
            compare_instance(&nearest, &entry["nearest"], &format!("nearest total {total}"));
        } else {
            assert!(locate_nearest_instance(geometry, total, 2, (333.3, 222.2), metrics).is_none(), "nearest none total {total}");
        }
        if !entry["nearestNegative"].is_null() {
            let nn = locate_nearest_instance(geometry, total, 0, (-777.7, -555.5), metrics).expect("nearestNegative");
            compare_instance(&nn, &entry["nearestNegative"], &format!("nearestNegative total {total}"));
        }

        if !entry["expanded"].is_null() && !posters.is_empty() {
            let expanded = layout_expanded_block(geometry, total, &posters[0], metrics);
            let expected_e = entry["expanded"].as_array().unwrap();
            assert_eq!(expanded.len(), expected_e.len(), "expanded count total {total}");
            for (i, (id, rect)) in expanded.iter().enumerate() {
                let pair = &expected_e[i];
                assert_eq!(*id, pair[0].as_str().unwrap(), "expanded key {i} total {total}");
                assert_f64_eq(rect.x, f(&pair[1]["x"]), &format!("expanded x {i}"));
                assert_f64_eq(rect.y, f(&pair[1]["y"]), &format!("expanded y {i}"));
                assert_f64_eq(rect.width, f(&pair[1]["width"]), &format!("expanded w {i}"));
                assert_f64_eq(rect.height, f(&pair[1]["height"]), &format!("expanded h {i}"));
            }
        }

        if !entry["steps"].is_null() && !posters.is_empty() {
            let steps = locate_step_candidates(geometry, total, &posters[0], metrics);
            let expected_s = entry["steps"].as_array().unwrap();
            assert_eq!(steps.len(), expected_s.len(), "step candidate count total {total}");
            for (i, inst) in steps.iter().enumerate() {
                compare_instance(inst, &expected_s[i], &format!("step {i} total {total}"));
            }
        }

        if !entry["blockOfFirst"].is_null() && !posters.is_empty() {
            let (bc, br, bs) = get_instance_block(geometry, &posters[0]);
            let bj = &entry["blockOfFirst"];
            assert_eq!(bc, bj["column"].as_i64().unwrap() as i32, "block column total {total}");
            assert_eq!(br, bj["row"].as_i64().unwrap() as i32, "block row total {total}");
            assert_eq!(bs, bj["slotIndex"].as_u64().unwrap() as usize, "block slot total {total}");
        }
    }
}

#[test]
fn data_tables_are_valid_covers() {
    // Structural invariant of the upstream solver output: every template and
    // every reflow covers the 12x8 block exactly — no gaps, no overlaps.
    use folia_ui_rune::lattice_wall_data::{REFLOWS, TEMPLATES};
    for slots in TEMPLATES.iter().chain(REFLOWS.iter().flat_map(|t| t.iter())) {
        let mut covered = [[false; 12]; 8];
        for slot in slots.iter() {
            for dy in 0..slot.rows {
                for dx in 0..slot.cols {
                    let x = (slot.x + dx) as usize;
                    let y = (slot.y + dy) as usize;
                    assert!(x < 12 && y < 8, "slot out of block: {slot:?}");
                    assert!(!covered[y][x], "overlap at {x},{y} in {slots:?}");
                    covered[y][x] = true;
                }
            }
        }
        for row in covered.iter() {
            for cell in row.iter() {
                assert!(cell, "gap in cover {slots:?}");
            }
        }
    }
}
