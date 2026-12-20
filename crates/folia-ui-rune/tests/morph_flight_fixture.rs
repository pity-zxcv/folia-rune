//! Fixture verification for `morph_flight` against captured upstream output.
//! Tolerance: upstream rounds the CSS string form to 4 decimals, so numeric
//! agreement within 1e-4 is exact equality of the underlying math.

use folia_ui_rune::morph_flight::*;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/morphFlightFixture.json")).expect("fixture json")
}

fn close(actual: f32, expected: f64, label: &str) {
    let diff = (actual as f64 - expected).abs();
    assert!(diff <= 1e-4, "{label}: actual {actual} vs expected {expected}");
}

#[test]
fn spring_progress_exact() {
    let f = fixture();
    let expected: Vec<f64> = serde_json::from_value(f["progress"].clone()).unwrap();
    for (i, t) in [0.0f32, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0].iter().enumerate() {
        close(folia_ui_rune::morph::flight_progress(*t), expected[i], "progress");
    }
}

#[test]
fn box_samples_exact() {
    let f = fixture();
    let source = Rect { x: 100.0, y: 200.0, width: 160.0, height: 160.0 };
    let target = Rect { x: 400.0, y: 80.0, width: 300.0, height: 300.0 };
    let samples = samples_of(source, target);
    let expected = f["box"].as_array().unwrap();
    assert_eq!(samples.len(), expected.len());
    for (sample, want) in samples.iter().zip(expected.iter()) {
        close(sample.offset, want["offset"].as_f64().unwrap(), "box offset");
        close(sample.x, want["x"].as_f64().unwrap(), "box x");
        close(sample.y, want["y"].as_f64().unwrap(), "box y");
        close(sample.scale_x, want["scaleX"].as_f64().unwrap(), "box scaleX");
        close(sample.scale_y, want["scaleY"].as_f64().unwrap(), "box scaleY");
    }

    let corners = corner_samples(12.0, 16.0, &samples);
    let want_corners = f["corners"].as_array().unwrap();
    for (corner, want) in corners.iter().zip(want_corners.iter()) {
        close(corner.radius_x, want["rx"].as_f64().unwrap(), "corner rx");
        close(corner.radius_y, want["ry"].as_f64().unwrap(), "corner ry");
    }
}

#[test]
fn picture_samples_exact() {
    let f = fixture();
    let source = Rect { x: 100.0, y: 200.0, width: 160.0, height: 160.0 };
    let target = Rect { x: 400.0, y: 80.0, width: 300.0, height: 300.0 };
    let (layout, samples) = picture_flight(source, target, 1.5);
    let want_layout = &f["pictureRect"];
    close(layout.x, want_layout["x"].as_f64().unwrap(), "picture layout x");
    close(layout.y, want_layout["y"].as_f64().unwrap(), "picture layout y");
    close(layout.width, want_layout["width"].as_f64().unwrap(), "picture layout w");
    close(layout.height, want_layout["height"].as_f64().unwrap(), "picture layout h");
    let expected = f["picture"].as_array().unwrap();
    for (sample, want) in samples.iter().zip(expected.iter()) {
        close(sample.scale_x, want["scaleX"].as_f64().unwrap(), "picture scaleX");
        close(sample.scale_y, want["scaleY"].as_f64().unwrap(), "picture scaleY");
    }
}

#[test]
fn fades_exact() {
    let f = fixture();
    let turn = flight_fade(1.0, 0.0, 0.2, 0.7);
    let want: Vec<(f64, f64)> = serde_json::from_value::<Vec<Value>>(f["fade"]["turn"].clone())
        .unwrap()
        .iter()
        .map(|k| (k["offset"].as_f64().unwrap(), k["opacity"].as_f64().unwrap()))
        .collect();
    assert_eq!(turn.len(), want.len());
    for ((offset, opacity), (wo, wop)) in turn.iter().zip(want.iter()) {
        close(*offset, *wo, "fade offset");
        close(*opacity, *wop, "fade opacity");
    }
    let full = flight_fade(1.0, 0.0, 0.0, 1.0);
    assert_eq!(full.len(), 2, "start=0/end=1 collapse to the endpoints");
}

#[test]
fn title_anchors_exact() {
    let f = fixture();
    let anchor = title_anchor(110.0, 370.0, 120.0, 100.0, 13.0);
    close(anchor.x, f["titleAnchor"]["x"].as_f64().unwrap(), "anchor x");
    close(anchor.size, f["titleAnchor"]["size"].as_f64().unwrap(), "anchor size");

    let cover = Rect { x: 100.0, y: 200.0, width: 160.0, height: 160.0 };
    let there = Rect { x: 400.0, y: 80.0, width: 300.0, height: 300.0 };
    let carried = title_anchor_carried(anchor, cover, there);
    close(carried.x, f["titleCarried"]["x"].as_f64().unwrap(), "carried x");
    close(carried.y, f["titleCarried"]["y"].as_f64().unwrap(), "carried y");
    close(carried.size, f["titleCarried"]["size"].as_f64().unwrap(), "carried size");

    let keys = title_flight(TitleAnchor { x: 110.0, y: 370.0, size: 15.6 }, TitleAnchor { x: 420.0, y: 390.0, size: 20.8 }, 13.0);
    let want = f["titleKeys"].as_array().unwrap();
    assert_eq!(keys.len(), want.len());
    for (key, w) in keys.iter().zip(want.iter()) {
        close(key.x, w["x"].as_f64().unwrap(), "title key x");
        close(key.y, w["y"].as_f64().unwrap(), "title key y");
        close(key.scale, w["scale"].as_f64().unwrap(), "title key scale");
    }
}

#[test]
fn plan_shapes_exact() {
    let f = fixture();
    // Edge swells: verify the numeric shape against the captured plan.
    let stays = flight_edge_stays();
    let want = f["planBoth"]["frameEdge"].as_array().unwrap();
    assert_eq!(stays.len(), want.len());
    for ((offset, opacity), w) in stays.iter().zip(want.iter()) {
        close(*offset, w["offset"].as_f64().unwrap(), "edge offset");
        close(*opacity, w["opacity"].as_f64().unwrap(), "edge opacity");
    }
    let goes = flight_edge_goes();
    let want_goes = f["planFrameGoes"]["edge"].as_array().unwrap();
    for ((offset, opacity), w) in goes.iter().zip(want_goes.iter()) {
        close(*offset, w["offset"].as_f64().unwrap(), "edge-goes offset");
        close(*opacity, w["opacity"].as_f64().unwrap(), "edge-goes opacity");
    }
    // Frame fade for the goes way: COMES/GOES constants.
    let fade = flight_fade(1.0, 0.0, GOES.0, GOES.1);
    let want_fade = f["planFrameGoes"]["fade"].as_array().unwrap();
    for ((offset, opacity), w) in fade.iter().zip(want_fade.iter()) {
        close(*offset, w["offset"].as_f64().unwrap(), "frame-fade offset");
        close(*opacity, w["opacity"].as_f64().unwrap(), "frame-fade opacity");
    }
}
