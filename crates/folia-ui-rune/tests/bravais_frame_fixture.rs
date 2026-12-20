//! Fixture comparison — bravaisFrame.ts + bravaisSeamLevel.ts against
//! upstream TypeScript executed under vitest.

use folia_ui_rune::bravais::*;
use folia_ui_rune::wall_fixed::WallView;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisFrameFixture.json")).expect("fixture json")
}

fn view() -> WallView {
    WallView { width: 1280.0, height: 800.0, scale: 0.76, line_x: None }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 || (a - b).abs() / b.abs().max(1.0) < 1e-9
}

fn assert_close(a: f64, b: f64, ctx: &str) {
    assert!(close(a, b), "{ctx}: got {a}, want {b}");
}

fn opt_f64(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

#[test]
fn frames_match() {
    for row in fixture()["frames"].as_array().unwrap() {
        let input = &row["input"];
        let frame_input = BravaisFrameInput {
            center: (1000.0, -500.0),
            view: view(),
            anchor_x: opt_f64(&input["anchorX"]),
            anchor_y: opt_f64(&input["anchorY"]),
            open_width: input["openWidth"].as_f64().unwrap(),
            content_width: 300.0,
            hidden: input["hidden"].as_bool().unwrap_or(false),
            poster: input["poster"].as_bool().unwrap(),
            tilt_deg: input["tiltDeg"].as_f64().unwrap(),
            lift_y: input["liftY"].as_f64().unwrap_or(0.0),
        };
        let got = compute_bravais_frame(&frame_input);
        let want = &row["frame"];
        let ctx = format!("input {input}");
        assert_close(got.left.0, want["left"]["x"].as_f64().unwrap(), &ctx);
        assert_close(got.left.1, want["left"]["y"].as_f64().unwrap(), &ctx);
        assert_close(got.right.0, want["right"]["x"].as_f64().unwrap(), &ctx);
        assert_close(got.right.1, want["right"]["y"].as_f64().unwrap(), &ctx);
        assert_close(got.scale, want["scale"].as_f64().unwrap(), &ctx);
        assert_eq!(got.seam_axis.to_string(), want["seam"]["axis"].as_str().unwrap(), "{ctx}");
        assert_close(got.seam_x, want["seam"]["x"].as_f64().unwrap(), &ctx);
        assert_close(got.seam_y, want["seam"]["y"].as_f64().unwrap(), &ctx);
        assert_close(got.seam_width, want["seam"]["width"].as_f64().unwrap(), &ctx);
        assert_eq!(got.seam_visible, want["seam"]["visible"].as_bool().unwrap(), "{ctx}");
        assert_close(got.content_opacity, want["contentOpacity"].as_f64().unwrap(), &ctx);
        assert_eq!(got.tab_visible, want["tab"]["visible"].as_bool().unwrap(), "{ctx}");
        assert_eq!(
            if got.tab_side_left { "left" } else { "right" },
            want["tab"]["side"].as_str().unwrap(),
            "{ctx}"
        );
        assert_close(got.tilt_deg, want["tilt"]["deg"].as_f64().unwrap(), &ctx);
        assert_close(got.tilt_pivot_x, want["tilt"]["pivotX"].as_f64().unwrap(), &ctx);
        assert_close(got.tilt_pivot_y, want["tilt"]["pivotY"].as_f64().unwrap(), &ctx);
    }
}

#[test]
fn hint_spans_match() {
    // The fixture's spans derive from the first 12 captured frames; replay
    // the same frames and compare.
    let frames = fixture();
    let rows = frames["frames"].as_array().unwrap();
    for (index, row) in frames["hintSpans"].as_array().unwrap().iter().enumerate() {
        let input = &rows[index]["input"];
        let frame_input = BravaisFrameInput {
            center: (1000.0, -500.0),
            view: view(),
            anchor_x: opt_f64(&input["anchorX"]),
            anchor_y: opt_f64(&input["anchorY"]),
            open_width: input["openWidth"].as_f64().unwrap(),
            content_width: 300.0,
            hidden: false,
            poster: input["poster"].as_bool().unwrap(),
            tilt_deg: input["tiltDeg"].as_f64().unwrap(),
            lift_y: 0.0,
        };
        let frame = compute_bravais_frame(&frame_input);
        let (left, width) = wall_hint_span(&frame, 1280.0);
        assert_close(left, row["x"]["left"].as_f64().unwrap(), "hint x left");
        assert_close(width, row["x"]["width"].as_f64().unwrap(), "hint x width");
        let (top, height) = wall_hint_row_span(&frame, 800.0);
        assert_close(top, row["y"]["top"].as_f64().unwrap(), "hint y top");
        assert_close(height, row["y"]["height"].as_f64().unwrap(), "hint y height");
    }
}

#[test]
fn poster_safe_area_matches() {
    for row in fixture()["posterSafeArea"].as_array().unwrap() {
        let (scale, offset_y) = poster_safe_area(
            row["width"].as_f64().unwrap(),
            row["height"].as_f64().unwrap(),
            row["deg"].as_f64().unwrap(),
        );
        assert_close(scale, row["result"]["scale"].as_f64().unwrap(), "poster scale");
        assert_close(offset_y, row["result"]["offsetY"].as_f64().unwrap(), "poster offsetY");
    }
}

#[test]
fn rotate_around_matches() {
    for row in fixture()["rotateAround"].as_array().unwrap() {
        let (x, y) = rotate_around(
            row["x"].as_f64().unwrap(),
            row["y"].as_f64().unwrap(),
            row["px"].as_f64().unwrap(),
            row["py"].as_f64().unwrap(),
            row["deg"].as_f64().unwrap(),
        );
        assert_close(x, row["result"]["x"].as_f64().unwrap(), "rotate x");
        assert_close(y, row["result"]["y"].as_f64().unwrap(), "rotate y");
    }
}

#[test]
fn reanchor_lift_matches() {
    for row in fixture()["reanchorLift"].as_array().unwrap() {
        let input = BravaisFrameInput {
            center: (1000.0, -500.0),
            view: view(),
            anchor_x: Some(512.0),
            anchor_y: None,
            open_width: 300.0,
            content_width: 300.0,
            hidden: false,
            poster: false,
            tilt_deg: row["tiltDeg"].as_f64().unwrap(),
            lift_y: 0.0,
        };
        assert_close(reanchor_lift(&input, Some(1024.0)), row["result"].as_f64().unwrap(), "reanchor");
        assert_close(reanchor_lift(&input, None), row["toNull"].as_f64().unwrap(), "reanchor null");
    }
}

#[test]
fn tilt_edges_and_insets_match() {
    let f = fixture();
    for row in f["tiltEdgeRoom"].as_array().unwrap() {
        assert_close(tilt_edge_room(800.0, row["deg"].as_f64().unwrap()), row["result"].as_f64().unwrap(), "edge room");
    }
    for row in f["seamPlanEdge"].as_array().unwrap() {
        let got = seam_plan_edge(1280.0, 800.0, row["openWidth"].as_f64().unwrap(), row["tiltDeg"].as_f64().unwrap(), 14.0);
        assert_close(got, row["result"].as_f64().unwrap(), "plan edge");
    }
    for row in f["seamTiltInsets"].as_array().unwrap() {
        let (top, bottom) = seam_tilt_insets(row["width"].as_f64().unwrap(), 800.0, row["deg"].as_f64().unwrap());
        assert_close(top, row["result"]["top"].as_f64().unwrap(), "inset top");
        assert_close(bottom, row["result"]["bottom"].as_f64().unwrap(), "inset bottom");
    }
    for row in f["tiltReach"].as_array().unwrap() {
        let (l, r, t, b) = get_tilt_reach(1280.0, 800.0, row["deg"].as_f64().unwrap(), 640.0, 400.0);
        assert_close(l, row["result"]["left"].as_f64().unwrap(), "reach left");
        assert_close(r, row["result"]["right"].as_f64().unwrap(), "reach right");
        assert_close(t, row["result"]["top"].as_f64().unwrap(), "reach top");
        assert_close(b, row["result"]["bottom"].as_f64().unwrap(), "reach bottom");
    }
}

#[test]
fn poster_opening_matches() {
    for row in fixture()["posterOpening"].as_array().unwrap() {
        let prefer = row["preferX"].as_f64();
        let (anchor, center) = plan_poster_opening((1000.0, -500.0), &view(), row["width"].as_f64().unwrap(), prefer);
        assert_close(anchor, row["result"]["anchorX"].as_f64().unwrap(), "poster anchor");
        assert_close(center.0, row["result"]["center"]["x"].as_f64().unwrap(), "poster cx");
        assert_close(center.1, row["result"]["center"]["y"].as_f64().unwrap(), "poster cy");
    }
}

fn level_of(name: &str) -> SeamLevel {
    match name {
        "full" => SeamLevel::Full,
        "spine" => SeamLevel::Spine,
        "hidden" => SeamLevel::Hidden,
        other => panic!("unknown level {other}"),
    }
}

fn level_name(level: SeamLevel) -> &'static str {
    match level {
        SeamLevel::Full => "full",
        SeamLevel::Spine => "spine",
        SeamLevel::Hidden => "hidden",
    }
}

#[test]
fn seam_level_machine_matches() {
    let f = fixture();
    for row in f["seamTransitions"].as_array().unwrap() {
        let state = SeamLevelState {
            level: level_of(row["state"]["level"].as_str().unwrap()),
            restore_level: level_of(row["state"]["restoreLevel"].as_str().unwrap()),
        };
        let next = level_of(row["next"].as_str().unwrap());
        let applied = apply_seam_level(state, next);
        assert_eq!(level_name(applied.level), row["applied"]["level"].as_str().unwrap());
        assert_eq!(level_name(applied.restore_level), row["applied"]["restoreLevel"].as_str().unwrap());
        let restored = restore_seam_level(state);
        assert_eq!(level_name(restored.level), row["restored"]["level"].as_str().unwrap());
        assert_eq!(level_name(restored.restore_level), row["restored"]["restoreLevel"].as_str().unwrap());
    }
    for row in f["seamResize"].as_array().unwrap() {
        let state = SeamLevelState {
            level: level_of(row["level"].as_str().unwrap()),
            restore_level: level_of(row["restoreLevel"].as_str().unwrap()),
        };
        let got = resolve_seam_level_on_resize(state, row["prev"].as_f64().unwrap() as f32, row["next"].as_f64().unwrap() as f32);
        assert_eq!(level_name(got.level), row["result"]["level"].as_str().unwrap(), "resize");
        assert_eq!(level_name(got.restore_level), row["result"]["restoreLevel"].as_str().unwrap(), "resize restore");
    }
    for row in f["defaultLevel"].as_array().unwrap() {
        assert_eq!(level_name(default_seam_level(row["w"].as_f64().unwrap() as f32)), row["result"].as_str().unwrap());
    }
    for row in f["seamWidths"].as_array().unwrap() {
        let surface = if row["surface"].as_str().unwrap() == "home" { LayerSurface::Home } else { LayerSurface::Collection };
        let level = level_of(row["level"].as_str().unwrap());
        let axis = row["axis"].as_str().unwrap().chars().next().unwrap();
        assert_close(
            resolve_seam_open_width(surface, level, axis) as f64,
            row["width"].as_f64().unwrap(),
            "seam width",
        );
        let variant = resolve_seam_variant(surface, level);
        let variant_name = match variant {
            SeamVariant::Home => "home",
            SeamVariant::HomeSpine => "home-spine",
            SeamVariant::Full => "full",
            SeamVariant::Spine => "spine",
            SeamVariant::None => "none",
        };
        assert_eq!(variant_name, row["variant"].as_str().unwrap());
    }
    for row in f["variantWidths"].as_array().unwrap() {
        let variant = match row["variant"].as_str().unwrap() {
            "home" => SeamVariant::Home,
            "home-spine" => SeamVariant::HomeSpine,
            "full" => SeamVariant::Full,
            "spine" => SeamVariant::Spine,
            _ => SeamVariant::None,
        };
        let axis = row["axis"].as_str().unwrap().chars().next().unwrap();
        assert_close(seam_variant_width(variant, axis) as f64, row["width"].as_f64().unwrap(), "variant width");
    }
}
