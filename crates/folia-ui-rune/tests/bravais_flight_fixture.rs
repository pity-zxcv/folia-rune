//! Fixture comparison — bravaisCoverFlight pure parts.

use folia_ui_rune::bravais::*;

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("bravaisFlightFixture.json")).expect("fixture json")
}

#[test]
fn lerp_quad_matches() {
    let f = fixture();
    let from = Quad { cx: 100.0, cy: 200.0, width: 40.0, height: 50.0, angle: 0.3 };
    for row in f["lerp"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let to = match label {
            "plain" => Quad { cx: 500.0, cy: 600.0, width: 200.0, height: 200.0, angle: 0.8 },
            "wrapped-positive" => Quad { cx: 500.0, cy: 600.0, width: 200.0, height: 200.0, angle: 0.3 + std::f64::consts::PI * 2.5 },
            "wrapped-negative" => Quad { cx: 500.0, cy: 600.0, width: 200.0, height: 200.0, angle: 0.3 - std::f64::consts::PI * 1.8 },
            _ => Quad { cx: 100.0, cy: 200.0, width: 40.0, height: 50.0, angle: 0.3 },
        };
        let t = row["t"].as_f64().unwrap();
        let got = lerp_quad(&from, &to, t);
        let want = &row["result"];
        assert!((got.cx - want["center"]["x"].as_f64().unwrap()).abs() < 1e-9, "{label} cx");
        assert!((got.cy - want["center"]["y"].as_f64().unwrap()).abs() < 1e-9, "{label} cy");
        assert!((got.width - want["width"].as_f64().unwrap()).abs() < 1e-9, "{label} w");
        assert!((got.height - want["height"].as_f64().unwrap()).abs() < 1e-9, "{label} h");
        assert!((got.angle - want["angle"].as_f64().unwrap()).abs() < 1e-9, "{label} angle {} vs {}", got.angle, want["angle"]);
    }
    for row in f["lerpPi"].as_array().unwrap() {
        let from = Quad { cx: 0.0, cy: 0.0, width: 10.0, height: 10.0, angle: std::f64::consts::PI - 0.1 };
        let to = Quad { cx: 0.0, cy: 0.0, width: 10.0, height: 10.0, angle: -std::f64::consts::PI + 0.1 };
        let got = lerp_quad(&from, &to, row["t"].as_f64().unwrap());
        assert!((got.angle - row["result"]["angle"].as_f64().unwrap()).abs() < 1e-9, "pi crossing");
    }
}

#[test]
fn flight_constants_match_upstream() {
    // bravaisCoverFlight.ts module constants — hand-verified in the source.
    assert_eq!(COVER_FLIGHT_MS, 640.0);
    assert_eq!(COVER_BACK_FLIGHT_MS, 560.0);
    assert_eq!(COVER_SOURCE_TTL_MS, 1500.0);
    assert_eq!(COVER_BACK_WAIT_MS, 900.0);
    assert_eq!(COVER_FLIGHT_BASE_PX, 512.0);
}

#[test]
fn quad_probe_math() {
    // measureQuad math: right triangle probes.
    let quad = quad_from_probes((10.0, 20.0), (110.0, 20.0), (10.0, 70.0)).unwrap();
    assert!((quad.width - 100.0).abs() < 1e-9);
    assert!((quad.height - 50.0).abs() < 1e-9);
    assert!((quad.cx - 60.0).abs() < 1e-9);
    assert!((quad.cy - 45.0).abs() < 1e-9);
    assert!(quad.angle.abs() < 1e-9);
    // degenerate
    assert!(quad_from_probes((0.0, 0.0), (0.5, 0.0), (0.0, 0.5)).is_none());
}

#[test]
fn ease_curve() {
    // cubic easeInOut pinned points.
    assert_eq!(cover_flight_ease(0.0), 0.0);
    assert_eq!(cover_flight_ease(0.5), 0.5);
    assert!((cover_flight_ease(1.0) - 1.0).abs() < 1e-12);
    assert!((cover_flight_ease(0.25) - 0.0625).abs() < 1e-9);
    assert!((cover_flight_ease(0.75) - 0.9375).abs() < 1e-9);
}
