//! Fixture comparison — bravais pure cores against upstream TypeScript
//! executed under vitest (bravaisCoresFixture.json, captured 2026-12-14).

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisCoresFixture.json")).expect("fixture json")
}

fn variant_of(name: &str) -> SeamContentVariant {
    match name {
        "none" => SeamContentVariant::None,
        "home" => SeamContentVariant::Home,
        "home-spine" => SeamContentVariant::HomeSpine,
        "full" => SeamContentVariant::Full,
        "spine" => SeamContentVariant::Spine,
        "panel" => SeamContentVariant::Panel,
        "form" => SeamContentVariant::Form,
        "search" => SeamContentVariant::Search,
        "poster" => SeamContentVariant::Poster,
        other => panic!("unknown variant {other}"),
    }
}

fn axis_of(value: &serde_json::Value) -> Option<char> {
    value.as_str().and_then(|s| s.chars().next())
}

#[test]
fn scale_ladder_matches() {
    for row in fixture()["scale"].as_array().unwrap() {
        let w = row["w"].as_f64().unwrap() as f32;
        let expected = row["scale"].as_f64().unwrap() as f32;
        assert_eq!(bravais_scale(w), expected, "scale at {w}");
    }
}

#[test]
fn panel_and_poster_widths_match() {
    let f = fixture();
    for row in f["panelWidth"].as_array().unwrap() {
        let w = row["w"].as_f64().unwrap() as f32;
        assert_eq!(resolve_panel_width(w), row["width"].as_f64().unwrap() as f32, "panel {w}");
    }
    for row in f["posterWidth"].as_array().unwrap() {
        let w = row["w"].as_f64().unwrap() as f32;
        assert_eq!(resolve_poster_width(w), row["width"].as_f64().unwrap() as f32, "poster {w}");
    }
}

#[test]
fn seam_axis_matches() {
    for row in fixture()["seamAxis"].as_array().unwrap() {
        let variant = variant_of(row["variant"].as_str().unwrap());
        let horizontal = row["horizontal"].as_bool().unwrap();
        let expected = axis_of(&row["axis"]);
        assert_eq!(resolve_seam_axis(variant, horizontal), expected, "{variant:?} horizontal={horizontal}");
    }
}

#[test]
fn tilt_full_matrix_matches() {
    let f = fixture();
    // The fixture lists only non-zero rows; the port must reproduce those
    // AND yield zero everywhere else in the same matrix.
    let mut expected = std::collections::HashMap::new();
    for row in f["tiltNonZero"].as_array().unwrap() {
        let key = tilt_key(
            row["variant"].as_str().unwrap(),
            row["openWidth"].as_f64().unwrap() as f32,
            row["targetAxis"].as_str().map(|s| s.chars().next().unwrap()),
            row["renderedAxis"].as_str().map(|s| s.chars().next().unwrap()),
            row["finite"].as_bool().unwrap(),
            row["reducedMotion"].as_bool().unwrap(),
            row["collectionTilt"].as_bool().unwrap(),
        );
        expected.insert(key, row["deg"].as_f64().unwrap() as f32);
    }
    let variants = ["none", "home", "home-spine", "full", "spine", "panel", "form", "search", "poster"];
    let mut checked = 0usize;
    for v in variants {
        for open_width in [0.0f32, 120.0, 300.0] {
            for target in [None, Some('x'), Some('y')] {
                for rendered in [None, Some('x'), Some('y')] {
                    for finite in [false, true] {
                        for reduced in [false, true] {
                            for collection_tilt in [false, true] {
                                let input = BravaisTiltInput {
                                    variant: variant_of(v),
                                    open_width,
                                    target_axis: target,
                                    rendered_axis: rendered,
                                    finite,
                                    reduced_motion: reduced,
                                    collection_tilt,
                                };
                                let got = resolve_bravais_tilt_deg(&input, BRAVAIS_TILT_TABLE);
                                let key = tilt_key(v, open_width, target, rendered, finite, reduced, collection_tilt);
                                let want = expected.get(&key).copied().unwrap_or(0.0);
                                assert_eq!(got, want, "tilt mismatch at {key}");
                                checked += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(checked, f["tiltTotalMatrixSize"].as_u64().unwrap() as usize);
}

fn tilt_key(v: &str, w: f32, t: Option<char>, r: Option<char>, f: bool, rm: bool, ct: bool) -> String {
    format!("{v}|{w}|{}|{}|{f}|{rm}|{ct}", t.map(|c| c.to_string()).unwrap_or("-".into()), r.map(|c| c.to_string()).unwrap_or("-".into()))
}

#[test]
fn home_keys_match() {
    for row in fixture()["homeKeys"].as_array().unwrap() {
        let input = BravaisKeyInput {
            key: row["key"].as_str().unwrap(),
            shift_key: row["shiftKey"].as_bool().unwrap(),
            alt_key: row["altKey"].as_bool().unwrap(),
            ctrl_key: row["ctrlKey"].as_bool().unwrap(),
            meta_key: row["metaKey"].as_bool().unwrap(),
            repeat: row["repeat"].as_bool().unwrap(),
        };
        let got = resolve_bravais_home_key(&input);
        let expected = &row["action"];
        let matches = if expected.is_null() {
            got.is_none()
        } else {
            let ty = expected["type"].as_str().unwrap();
            match (ty, got) {
                ("cycle-tab", Some(BravaisHomeKeyAction::CycleTab { delta })) => delta == expected["delta"].as_i64().unwrap() as i32,
                ("open-search", Some(BravaisHomeKeyAction::OpenSearch)) => true,
                ("batch-toggle", Some(BravaisHomeKeyAction::BatchToggle)) => true,
                ("batch-select-all", Some(BravaisHomeKeyAction::BatchSelectAll)) => true,
                ("batch-play", Some(BravaisHomeKeyAction::BatchPlay { enqueue })) => enqueue == expected["enqueue"].as_bool().unwrap(),
                ("batch-remove", Some(BravaisHomeKeyAction::BatchRemove)) => true,
                _ => false,
            }
        };
        assert!(matches, "key {:?} -> {:?}, expected {}", input.key, got, expected);
    }
}

#[test]
fn anchor_ops_match() {
    for row in fixture()["anchorOps"].as_array().unwrap() {
        match row["op"].as_str().unwrap() {
            "axis" => {
                let anchor = BravaisAnchor {
                    x: row["anchor"]["x"].as_f64(),
                    y: row["anchor"]["y"].as_f64(),
                };
                let expected = axis_of(&row["result"]);
                assert_eq!(anchor_axis(&anchor), expected);
            }
            "same" => {
                let a = BravaisAnchor { x: row["a"]["x"].as_f64(), y: row["a"]["y"].as_f64() };
                let b = BravaisAnchor { x: row["b"]["x"].as_f64(), y: row["b"]["y"].as_f64() };
                assert_eq!(is_same_anchor(&a, &b), row["result"].as_bool().unwrap());
            }
            "point" => {
                let anchor_x = row["anchorX"].as_f64();
                let anchor_y = row["anchorY"].as_f64();
                let center = (row["cx"].as_f64().unwrap(), row["cy"].as_f64().unwrap());
                let got = seam_point_of(anchor_x, anchor_y, center);
                assert_eq!(got.0, row["result"]["x"].as_f64().unwrap());
                assert_eq!(got.1, row["result"]["y"].as_f64().unwrap());
            }
            other => panic!("unknown op {other}"),
        }
    }
}
