//! Fixture comparison — bravaisWallWave + bravaisLayoutMemory.

use folia_ui_rune::bravais::*;
use folia_ui_rune::lattice_wall::Bounds;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisWaveFixture.json")).expect("fixture json")
}

fn opt(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

#[test]
fn wave_stagger_matches() {
    for row in fixture()["stagger"].as_array().unwrap() {
        let got = get_wave_stagger(row["x"].as_f64().unwrap(), row["y"].as_f64().unwrap(), 0.0, 0.0);
        assert!((got - row["result"].as_f64().unwrap()).abs() < 1e-9, "stagger at {},{}: {} vs {}", row["x"], row["y"], got, row["result"]);
    }
}

fn wave_changes(rows: &[serde_json::Value]) -> Vec<WaveChange> {
    rows.iter()
        .map(|c| WaveChange {
            key: c["slot"]["key"].as_str().unwrap().to_string(),
            x: c["slot"]["x"].as_f64().unwrap(),
            y: c["slot"]["y"].as_f64().unwrap(),
            width: 120.0,
            height: 120.0,
            from: c["from"].as_str().map(|s| s.to_string()),
            to: c["to"].as_str().map(|s| s.to_string()),
        })
        .collect()
}

fn compare_plan(got: &WallWavePlan, want: &serde_json::Value, ctx: &str) {
    let want_steps = want["steps"].as_array().unwrap();
    assert_eq!(got.steps.len(), want_steps.len(), "{ctx} step count");
    for (step, w) in got.steps.iter().zip(want_steps.iter()) {
        assert_eq!(step.key, w["key"].as_str().unwrap(), "{ctx} key");
        assert_eq!(step.to.as_deref(), w["to"].as_str(), "{ctx} to");
        assert_eq!(step.out_delay, w["outDelay"].as_i64().unwrap(), "{ctx} outDelay");
        assert_eq!(step.in_delay, w["inDelay"].as_i64().unwrap(), "{ctx} inDelay");
    }
    let want_swaps = want["swaps"].as_array().unwrap();
    assert_eq!(got.swaps.len(), want_swaps.len(), "{ctx} swap count");
    for (swap, w) in got.swaps.iter().zip(want_swaps.iter()) {
        assert_eq!(swap.0, w["key"].as_str().unwrap(), "{ctx} swap key");
        assert_eq!(swap.1.as_deref(), w["to"].as_str(), "{ctx} swap to");
    }
    assert_eq!(got.duration_ms, want["durationMs"].as_i64().unwrap(), "{ctx} duration");
}

#[test]
fn wave_plans_match() {
    let f = fixture();
    let viewport = Bounds { left: 0.0, top: 0.0, right: 1280.0, bottom: 800.0 };
    let visible = Bounds { left: -420.0, top: -420.0, right: 1700.0, bottom: 1220.0 };
    // the 'mixed' plan inputs are fixed in the generator
    let mixed = [
        ("a", 0.0, 0.0, Some("x"), Some("y")),
        ("b", 136.0, 0.0, Some("x"), Some("z")),
        ("c", 272.0, 136.0, None, Some("q")),
        ("d", 5000.0, 5000.0, Some("m"), Some("n")),
        ("e", 136.0, 136.0, Some("same"), Some("same")),
    ];
    let changes: Vec<WaveChange> = mixed
        .iter()
        .map(|(key, x, y, from, to)| WaveChange {
            key: key.to_string(),
            x: *x,
            y: *y,
            width: 120.0,
            height: 120.0,
            from: from.map(|s| s.to_string()),
            to: to.map(|s| s.to_string()),
        })
        .collect();
    for row in f["plans"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let inputs = if label == "mixed" { changes.clone() } else { Vec::new() };
        let got = plan_wall_wave(&inputs, viewport, visible, folia_ui_rune::wall_motion::FLIP_MAX_TILES);
        compare_plan(&got, &row["result"], label);
    }
    // over-cap: 500 in-range tiles
    let many: Vec<WaveChange> = (0..500)
        .map(|i| WaveChange {
            key: format!("k{i}"),
            x: (i % 20) as f64 * 136.0,
            y: (i / 20) as f64 * 136.0,
            width: 120.0,
            height: 120.0,
            from: Some("a".to_string()),
            to: Some("b".to_string()),
        })
        .collect();
    let got = plan_wall_wave(&many, viewport, visible, folia_ui_rune::wall_motion::FLIP_MAX_TILES);
    compare_plan(&got, &f["overCap"], "overCap");
}

#[test]
fn layout_parse_matches() {
    for row in fixture()["layoutParse"].as_array().unwrap() {
        let raw = row["raw"].as_str();
        let got = raw.and_then(parse_bravais_layout_record);
        let want = &row["result"];
        if want.is_null() {
            assert!(got.is_none(), "raw {raw:?} should parse to null, got {got:?}");
            continue;
        }
        let Some(record) = got else { panic!("raw {raw:?} should parse") };
        // compare field-wise against the fixture JSON (camelCase keys)
        let cx = want["center"]["x"].as_f64();
        assert_eq!(record.center.map(|c| c.0), cx, "center x for {raw:?}");
        assert_eq!(record.center.map(|c| c.1), want["center"]["y"].as_f64(), "center y");
        assert_eq!(record.anchor_x, opt(&want["anchorX"]), "anchorX");
        assert_eq!(record.anchor_y, opt(&want["anchorY"]), "anchorY");
        assert_eq!(record.start_slot_key.as_deref(), want["startSlotKey"].as_str(), "startSlotKey");
        assert_eq!(record.focus_slot_key.as_deref(), want["focusSlotKey"].as_str(), "focusSlotKey");
        assert_eq!(record.shape_kind.as_deref(), want["shapeKind"].as_str(), "shapeKind");
    }
}

#[test]
fn layout_fit_matches() {
    for row in fixture()["layoutFit"].as_array().unwrap() {
        let input = &row["record"];
        let record = LayoutRecord {
            center: input["center"].as_object().map(|c| {
                (c["x"].as_f64().unwrap_or(0.0), c["y"].as_f64().unwrap_or(0.0))
            }),
            anchor_x: opt(&input["anchorX"]),
            anchor_y: opt(&input["anchorY"]),
            start_slot_key: input["startSlotKey"].as_str().map(|s| s.to_string()),
            focus_slot_key: input["focusSlotKey"].as_str().map(|s| s.to_string()),
            shape_kind: input["shapeKind"].as_str().map(|s| s.to_string()),
        };
        let got = fit_bravais_layout_to_shape(&record);
        let want = &row["result"];
        let ctx = format!("fit {input}");
        assert_eq!(got.anchor_x, opt(&want["anchorX"]), "{ctx} anchorX");
        assert_eq!(got.anchor_y, opt(&want["anchorY"]), "{ctx} anchorY: {:?} vs {:?}", got.anchor_y, want["anchorY"]);
        assert_eq!(got.start_slot_key.as_deref(), want["startSlotKey"].as_str(), "{ctx} start");
        assert_eq!(got.focus_slot_key.as_deref(), want["focusSlotKey"].as_str(), "{ctx} focus");
    }
}
