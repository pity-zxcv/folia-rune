//! Fixture comparison — bravaisTiltReveal + collection status rules.

use folia_ui_rune::bravais::*;
use folia_ui_rune::wall_fixed::WallView;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisRevealFixture.json")).expect("fixture json")
}

fn view() -> WallView {
    WallView { width: 1280.0, height: 800.0, scale: 0.76, line_x: None }
}

fn base_frame(tilt_deg: f64, anchor_x: Option<f64>) -> BravaisFrameInput {
    BravaisFrameInput {
        center: (1000.0, -500.0),
        view: view(),
        anchor_x,
        anchor_y: None,
        open_width: 300.0,
        content_width: 300.0,
        hidden: false,
        poster: false,
        tilt_deg,
        lift_y: 0.0,
    }
}

fn opt(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-7, "{ctx}: {a} vs {b}");
}

#[test]
fn tilted_boxes_match() {
    for row in fixture()["boxes"].as_array().unwrap() {
        let frame = base_frame(row["tiltDeg"].as_f64().unwrap(), opt(&row["anchorX"]));
        let got = tilted_screen_box((400.0, -600.0, 120.0, 120.0), &frame);
        let want = &row["result"];
        let ctx = format!("box tilt={} anchor={:?}", row["tiltDeg"], row["anchorX"]);
        close(got.0, want["left"].as_f64().unwrap(), &ctx);
        close(got.1, want["right"].as_f64().unwrap(), &ctx);
        close(got.2, want["top"].as_f64().unwrap(), &ctx);
        close(got.3, want["bottom"].as_f64().unwrap(), &ctx);
    }
}

#[test]
fn reveal_centers_match() {
    let rects = [
        ("near-centre", 900.0, -500.0),
        ("far-right", 5000.0, -500.0),
        ("far-left", -3000.0, -500.0),
        ("far-below", 900.0, 2000.0),
    ];
    for row in fixture()["reveals"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let (_, rx, ry) = rects.iter().find(|(l, _, _)| *l == label).copied().unwrap_or(("", 0.0, 0.0));
        let frame = base_frame(row["tiltDeg"].as_f64().unwrap(), opt(&row["anchorX"]));
        let input = TiltedRevealInput {
            rect: (rx, ry, 120.0, 120.0),
            frame,
            seam_width: 300.0,
            pad: 24.0,
            bottom_inset: 0.0,
        };
        let got = resolve_tilted_reveal_center(&input);
        let ctx = format!("reveal {label} tilt={} anchor={:?}", row["tiltDeg"], row["anchorX"]);
        close(got.0, row["result"]["x"].as_f64().unwrap(), &ctx);
        close(got.1, row["result"]["y"].as_f64().unwrap(), &ctx);
    }
}

#[test]
fn period_counts_match() {
    for row in fixture()["periodCount"].as_array().unwrap() {
        let total = if row["totalCount"].as_str() == Some("NaN") {
            Some(f64::NAN)
        } else {
            row["totalCount"].as_f64()
        };
        let sync_active = row["sync"]["status"].as_str().unwrap() != "none";
        let got = resolve_wall_period_count(row["itemCount"].as_u64().unwrap() as usize, total, sync_active);
        assert_eq!(got, row["result"].as_u64().unwrap() as usize, "period {row}");
    }
}

#[test]
fn mutation_kinds_match() {
    for row in fixture()["mutations"].as_array().unwrap() {
        let got = describe_mutation_result_kind(
            row["ok"].as_bool().unwrap(),
            row["reason"].as_str(),
            row["message"].as_str().is_some(),
            row["isDailyRemoval"].as_bool().unwrap(),
        );
        let want = &row["result"];
        if want.is_null() {
            assert!(got.is_none(), "mutation {row} should be null");
            continue;
        }
        let Some((kind, tone)) = got else { panic!("mutation {row} should produce a notice") };
        assert_eq!(tone, want["tone"].as_str().unwrap(), "tone {row}");
        // the fixture labels encode the kind in the text
        let text = want["text"].as_str().unwrap();
        let expected_kind = if text == "LIMIT" {
            "limit-reached"
        } else if text == "STALE" {
            "stale"
        } else if text == "UNSUP" {
            "unsupported"
        } else if text == "DISLIKE" {
            "dislike-failed"
        } else if text.starts_with("FAILED ·") {
            "failed-with-message"
        } else {
            "failed"
        };
        assert_eq!(kind, expected_kind, "kind {row}");
    }
}
