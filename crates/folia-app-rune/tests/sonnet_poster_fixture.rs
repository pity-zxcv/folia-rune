//! Golden test: sonnetPosterBlocksLayout dumped from the Electron original under node (jiti
//! harness), compared bit-for-bit (1e-9) against the rust port — the CSS-float-like zone packing,
//! support chip wrapping, horizontal/vertical flow orientations and the fit-retry ladder.

use folia_visualizer::styles::sonnet::poster_blocks::{PosterBox, layout_poster_blocks};
use serde::Deserialize;

#[derive(Deserialize)]
struct Scenario {
    name: String,
    seed: u32,
    placements: Vec<BoxOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BoxOut {
    x: f64,
    y: f64,
    enter_x: f64,
    enter_y: f64,
    rotation: f64,
    font_scale: f64,
    w: f64,
    h: f64,
    vertical: bool,
    dir: String,
}

fn mkbox(w: f64, h: f64, is_hero: bool, is_semi: bool) -> PosterBox {
    PosterBox {
        is_hero,
        is_semi_hero: is_semi,
        font_scale: if is_hero { 2.2 } else if is_semi { 1.5 } else { 1.0 },
        measured_width: w,
        measured_height: h,
        ..PosterBox::blank()
    }
}

fn scenario(name: &str) -> Vec<PosterBox> {
    match name {
        "mixed" | "vertical-seed" => vec![
            mkbox(90.0, 36.0, false, false),
            mkbox(110.0, 40.0, false, false),
            mkbox(240.0, 95.0, true, false),
            mkbox(80.0, 34.0, false, false),
            mkbox(150.0, 60.0, false, true),
            mkbox(100.0, 38.0, false, false),
            mkbox(95.0, 36.0, false, false),
        ],
        "dense" => (0..12).map(|i| mkbox(70.0 + (i % 4) as f64 * 30.0, 30.0 + (i % 3) as f64 * 14.0, i == 5, i == 9)).collect(),
        "hero-first" => vec![mkbox(240.0, 95.0, true, false), mkbox(90.0, 36.0, false, false), mkbox(100.0, 38.0, false, false)],
        other => panic!("unknown scenario {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn sonnet_poster_blocks_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_poster.json")).unwrap();
    let scenarios: Vec<Scenario> = serde_json::from_str(&raw).unwrap();
    assert_eq!(scenarios.len(), 4);
    let mut errors: Vec<String> = Vec::new();
    for sc in &scenarios {
        let mut boxes = scenario(&sc.name);
        layout_poster_blocks(&mut boxes, 1000.0, 700.0, 48.0, sc.seed);
        if boxes.len() != sc.placements.len() {
            errors.push(format!("{}: count {} vs {}", sc.name, boxes.len(), sc.placements.len()));
            continue;
        }
        for (i, (got, w)) in boxes.iter().zip(sc.placements.iter()).enumerate() {
            let dir = if got.layout_horizontal { "horizontal" } else { "vertical" };
            if !close(got.x, w.x) || !close(got.y, w.y) {
                errors.push(format!("{} b{i}: pos ({},{}) vs ({},{})", sc.name, got.x, got.y, w.x, w.y));
            }
            if !close(got.enter_x, w.enter_x) || !close(got.enter_y, w.enter_y) {
                errors.push(format!("{} b{i}: enter ({},{}) vs ({},{})", sc.name, got.enter_x, got.enter_y, w.enter_x, w.enter_y));
            }
            if !close(got.rotation, w.rotation) {
                errors.push(format!("{} b{i}: rotation {} vs {}", sc.name, got.rotation, w.rotation));
            }
            if !close(got.font_scale, w.font_scale) || !close(got.measured_width, w.w) || !close(got.measured_height, w.h) {
                errors.push(format!("{} b{i}: scale/size {}/{}/{} vs {}/{}/{}", sc.name, got.font_scale, got.measured_width, got.measured_height, w.font_scale, w.w, w.h));
            }
            if got.vertical != w.vertical || dir != w.dir {
                errors.push(format!("{} b{i}: vertical/dir {}/{} vs {}/{}", sc.name, got.vertical, dir, w.vertical, w.dir));
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}
