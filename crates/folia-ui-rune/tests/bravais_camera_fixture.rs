//! Fixture comparison — useBravaisCamera.ts visible-bounds geometry and
//! needsRecull, captured from upstream by vitest.

use folia_ui_rune::bravais_camera::*;
use folia_ui_rune::lattice_wall::Bounds;
use folia_ui_rune::wall_fixed::WallView;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("bravaisCameraFixture.json")).expect("fixture json")
}

fn bounds_close(got: &Bounds, want: &Value, ctx: &str) {
    for (key, g) in [
        ("left", got.left),
        ("right", got.right),
        ("top", got.top),
        ("bottom", got.bottom),
    ] {
        let w = want[key].as_f64().unwrap();
        assert!((g - w).abs() < 1e-3, "{ctx} {key}: got {g} want {w}");
    }
}

#[test]
fn visible_bounds_match_upstream() {
    let f = fixture();
    let vw = &f["view"];
    let view = WallView {
        width: vw["width"].as_f64().unwrap(),
        height: vw["height"].as_f64().unwrap(),
        scale: vw["scale"].as_f64().unwrap(),
        line_x: None,
    };
    for case in f["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let patch = &case["patch"];
        let center = &patch["center"];
        let state = BravaisFrameCameraState {
            center: (center["x"].as_f64().unwrap(), center["y"].as_f64().unwrap()),
            view: Some(view),
            anchor_x: patch["anchorX"].as_f64(),
            anchor_y: patch["anchorY"].as_f64(),
            open_width: patch["openWidth"].as_f64().unwrap(),
            content_width: patch["contentWidth"].as_f64().unwrap(),
            hidden: false,
            poster: false,
            tilt_deg: patch["tiltDeg"].as_f64().unwrap(),
            tilt_lift_y: patch["tiltLiftY"].as_f64().unwrap(),
        };
        let center_arg = case["centerArg"].as_object().map(|c| {
            (c["x"].as_f64().unwrap(), c["y"].as_f64().unwrap())
        });
        let got = get_visible_world_bounds(
            &state,
            center_arg,
            case["seam"].as_bool().unwrap(),
            case["overscan"].as_f64().unwrap(),
        );
        if case["bounds"].is_null() {
            assert!(got.is_none(), "{name} expected null");
            continue;
        }
        bounds_close(&got.expect("bounds"), &case["bounds"], name);
    }
}

#[test]
fn needs_recull_matches_upstream() {
    let f = fixture();
    for row in f["recull"].as_array().unwrap() {
        let name = row["name"].as_str().unwrap();
        let v = &row["visible"];
        let c = &row["culled"];
        let visible = Bounds {
            left: v["left"].as_f64().unwrap(),
            right: v["right"].as_f64().unwrap(),
            top: v["top"].as_f64().unwrap(),
            bottom: v["bottom"].as_f64().unwrap(),
        };
        let culled = Bounds {
            left: c["left"].as_f64().unwrap(),
            right: c["right"].as_f64().unwrap(),
            top: c["top"].as_f64().unwrap(),
            bottom: c["bottom"].as_f64().unwrap(),
        };
        assert_eq!(needs_recull(&visible, Some(&culled)), row["result"].as_bool().unwrap(), "{name}");
        assert!(needs_recull(&visible, None), "{name} null cull must recull");
    }
}

#[test]
fn flip_ranges_match_upstream() {
    let f = fixture();
    let vw = &f["view"];
    let view = WallView {
        width: vw["width"].as_f64().unwrap(),
        height: vw["height"].as_f64().unwrap(),
        scale: vw["scale"].as_f64().unwrap(),
        line_x: None,
    };
    let state = BravaisFrameCameraState {
        center: (0.0, 0.0),
        view: Some(view),
        anchor_x: Some(0.0),
        anchor_y: None,
        open_width: 300.0,
        content_width: 300.0,
        hidden: false,
        poster: false,
        tilt_deg: -10.0,
        tilt_lift_y: 0.0,
    };
    let (viewport, visible) = get_flip_ranges(&state, 160.0).expect("ranges");
    bounds_close(&viewport, &f["flipRanges"]["viewport"], "flip viewport");
    bounds_close(&visible, &f["flipRanges"]["visible"], "flip visible");
}

#[test]
fn reserve_merge_and_camera_range_decisions() {
    // Merge: inside the area budget the union wins; outside it only the
    // destination survives.
    let destination = Bounds { left: 0.0, right: 100.0, top: 0.0, bottom: 100.0 };
    let near = Bounds { left: -50.0, right: 100.0, top: 0.0, bottom: 100.0 };
    let merged = merge_reserved_bounds(Some(&near), &destination);
    assert_eq!(merged.left, -50.0);
    assert_eq!(merged.right, 100.0);
    let far = Bounds { left: -10000.0, right: 100.0, top: -10000.0, bottom: 100.0 };
    let dropped = merge_reserved_bounds(Some(&far), &destination);
    assert_eq!(dropped, destination);
    assert_eq!(merge_reserved_bounds(None, &destination), destination);

    // Camera range: rubber band while dragging, hard clamp otherwise.
    let range = WallCameraRange { min_x: 0.0, max_x: 100.0, min_y: 0.0, max_y: 100.0 };
    assert_eq!(constrain_camera_center((50.0, 50.0), Some(&range), true), (50.0, 50.0));
    let (x, _) = constrain_camera_center((120.0, 50.0), Some(&range), true);
    assert!((x - 107.0).abs() < 1e-9, "rubber band 120 -> 107, got {x}");
    let (x, _) = constrain_camera_center((-20.0, 50.0), Some(&range), true);
    assert!((x - -7.0).abs() < 1e-9);
    assert_eq!(constrain_camera_center((120.0, -20.0), Some(&range), false), (100.0, 0.0));
    assert_eq!(constrain_camera_center((120.0, -20.0), None, false), (120.0, -20.0));

    // Settle: outside the range tweens back, inside does nothing.
    assert_eq!(settle_camera_target((150.0, 50.0), &range), Some((100.0, 50.0)));
    assert_eq!(settle_camera_target((50.0, 50.0), &range), None);
    assert_eq!(settle_camera_target((100.3, 50.0), &range), None);
}
