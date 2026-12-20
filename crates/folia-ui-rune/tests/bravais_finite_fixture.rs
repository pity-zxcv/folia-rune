//! Fixture comparison — bravaisFiniteWall.ts + bravaisCrumbs.ts.

use folia_ui_rune::bravais::*;
use folia_ui_rune::wall_fixed::WallView;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisFiniteFixture.json")).expect("fixture json")
}

fn view() -> WallView {
    WallView { width: 1280.0, height: 800.0, scale: 0.76, line_x: None }
}

fn opt(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

#[test]
fn plans_match() {
    for row in fixture()["plans"].as_array().unwrap() {
        let count = row["count"].as_u64().unwrap() as usize;
        let anchor_x = opt(&row["anchorX"]);
        let anchor_y = opt(&row["anchorY"]);
        let reserved = row["reservedPerBlock"].as_i64().unwrap() as i32;
        let state = plan_bravais_finite(count, anchor_x, anchor_y, (1000.0, -500.0), &view(), reserved);
        let want = &row["result"];
        let ctx = format!("count={count} ax={anchor_x:?} ay={anchor_y:?} res={reserved}");
        assert_eq!(state.origin.0, want["origin"]["x"].as_f64().unwrap(), "{ctx} origin x");
        assert_eq!(state.origin.1, want["origin"]["y"].as_f64().unwrap(), "{ctx} origin y");
        assert_eq!(state.axis.to_string(), want["axis"].as_str().unwrap(), "{ctx}");
        assert_eq!(state.capacity, want["capacity"].as_u64().unwrap() as usize, "{ctx} capacity");
        assert_eq!(state.order.len(), want["orderLength"].as_u64().unwrap() as usize, "{ctx} order length");
        for (index, slot) in want["firstSlots"].as_array().unwrap().iter().enumerate() {
            assert_eq!(state.order[index].key, slot["key"].as_str().unwrap(), "{ctx} slot {index} key");
            assert_eq!(state.order[index].x, slot["x"].as_f64().unwrap(), "{ctx} slot {index} x");
            assert_eq!(state.order[index].y, slot["y"].as_f64().unwrap(), "{ctx} slot {index} y");
        }
        for (index, rank) in want["rankOfFirst"].as_array().unwrap().iter().enumerate() {
            let key = state.order[index].key.clone();
            assert_eq!(resolve_finite_rank(&state, &key).map(|r| r as i64), rank.as_i64(), "{ctx} rank {index}");
        }
        assert_eq!(resolve_finite_rank(&state, "999:999:0").is_none(), want["rankOfAbsent"].is_null(), "{ctx} absent rank");
    }
}

#[test]
fn reuse_matches() {
    let base = plan_bravais_finite(80, Some(512.0), None, (1000.0, -500.0), &view(), 0);
    for row in fixture()["reuse"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let got = if label == "null-prev" {
            can_reuse_finite_plan(None, opt(&row["anchorX"]), opt(&row["anchorY"]), row["count"].as_u64().unwrap() as usize, row["reservedPerBlock"].as_i64().unwrap() as i32)
        } else {
            can_reuse_finite_plan(Some(&base), opt(&row["anchorX"]), opt(&row["anchorY"]), row["count"].as_u64().unwrap() as usize, row["reservedPerBlock"].as_i64().unwrap() as i32)
        };
        assert_eq!(got, row["result"].as_bool().unwrap(), "{label}");
    }
}

#[test]
fn camera_range_matches() {
    let finite = plan_bravais_finite(20, Some(512.0), None, (1000.0, -500.0), &view(), 0);
    for row in fixture()["cameraRange"].as_array().unwrap() {
        let range = resolve_finite_camera_range(&finite, row["itemCount"].as_u64().unwrap() as usize, &view(), 300.0, None);
        let want = &row["result"];
        let ctx = format!("itemCount {}", row["itemCount"]);
        assert!((range.min_x - want["minX"].as_f64().unwrap()).abs() < 1e-9, "{ctx} minX {} vs {}", range.min_x, want["minX"]);
        assert!((range.max_x - want["maxX"].as_f64().unwrap()).abs() < 1e-9, "{ctx} maxX");
        assert!((range.min_y - want["minY"].as_f64().unwrap()).abs() < 1e-9, "{ctx} minY");
        assert!((range.max_y - want["maxY"].as_f64().unwrap()).abs() < 1e-9, "{ctx} maxY");
        assert_eq!(range.locked_x, want["lockedX"].as_bool().unwrap(), "{ctx} lockedX");
        assert_eq!(range.locked_y, want["lockedY"].as_bool().unwrap(), "{ctx} lockedY");
    }
}

#[test]
fn rubber_band_matches() {
    for row in fixture()["rubberBand"].as_array().unwrap() {
        let got = rubber_band_default(row["value"].as_f64().unwrap(), row["min"].as_f64().unwrap(), row["max"].as_f64().unwrap());
        assert!((got - row["result"].as_f64().unwrap()).abs() < 1e-9, "rubber {} vs {}", got, row["result"]);
    }
}

#[test]
fn crumbs_match() {
    for row in fixture()["crumbs"].as_array().unwrap() {
        let input = &row["input"];
        let trail = input["trail"].as_array().map(|items| {
            items.iter().map(|c| (c["key"].as_str().unwrap().to_string(), c["name"].as_str().unwrap().to_string())).collect::<Vec<_>>()
        });
        let crumbs_input = BravaisCrumbsInput {
            root_label: input["rootLabel"].as_str().unwrap().to_string(),
            depth: input["depth"].as_i64().unwrap() as i32,
            trail,
            layer_key: input["layerKey"].as_str().unwrap().to_string(),
            current_label: input["currentLabel"].as_str().unwrap().to_string(),
            panel_label: input["panelLabel"].as_str().map(|s| s.to_string()),
            expanded: input["expanded"].as_bool().unwrap(),
        };
        let got = build_bravais_crumbs(&crumbs_input);
        let want = row["result"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "crumb count for depth {}", crumbs_input.depth);
        for (index, expected) in want.iter().enumerate() {
            let kind = expected["kind"].as_str().unwrap();
            match (kind, &got[index]) {
                ("root", BravaisCrumb::Root { label, depth }) => {
                    assert_eq!(label, expected["label"].as_str().unwrap());
                    assert_eq!(*depth, expected["depth"].as_i64().unwrap() as i32);
                }
                ("layer", BravaisCrumb::Layer { label, depth }) => {
                    assert_eq!(label, expected["label"].as_str().unwrap());
                    assert_eq!(*depth, expected["depth"].as_i64().unwrap() as i32);
                }
                ("more", BravaisCrumb::More { hidden }) => {
                    let want_hidden = expected["hidden"].as_array().unwrap();
                    assert_eq!(hidden.len(), want_hidden.len(), "hidden len");
                    for (h, w) in hidden.iter().zip(want_hidden.iter()) {
                        assert_eq!(h.0, w["label"].as_str().unwrap());
                        assert_eq!(h.1, w["depth"].as_i64().unwrap() as i32);
                    }
                }
                ("current", BravaisCrumb::Current { label, closes_panel }) => {
                    assert_eq!(label, expected["label"].as_str().unwrap());
                    assert_eq!(*closes_panel, expected["closesPanel"].as_bool().unwrap());
                }
                ("panel", BravaisCrumb::Panel { label }) => {
                    assert_eq!(label, expected["label"].as_str().unwrap());
                }
                (k, g) => panic!("kind mismatch at {index}: fixture {k} vs got {g:?}"),
            }
        }
    }
}
