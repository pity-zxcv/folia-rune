//! Golden test: sonnet background-decor particle placements — positions and rotations of the
//! floating shape particles, dumped from the Electron original's buildSonnetBackgroundDecor
//! under node with real pixi.js (positions read off the constructed layer tree).

use folia_visualizer::styles::sonnet::mgdecor::{background_decor_variant, placement};
use serde::Deserialize;

#[derive(Deserialize)]
struct Run {
    kind: String,
    seed: u32,
    kids: Vec<Kid>,
}

#[derive(Deserialize)]
struct Kid {
    x: f64,
    y: f64,
    rotation: f64,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

#[test]
fn sonnet_decor_placement_matches_electron() {
    let runs: Vec<Run> = serde_json::from_str(include_str!("fixtures/sonnet_decor.json")).expect("fixture parses");
    let mut errors = Vec::new();
    for run in &runs {
        let variant = background_decor_variant(run.seed);
        let count = if run.kind == "type-impact" { 24u32 } else { 12 };
        assert_eq!(count as usize, run.kids.len(), "count mismatch");
        for (i, kid) in run.kids.iter().enumerate() {
            let (x, y, rotation) = placement(variant, i as u32, count, run.seed, 1000.0, 700.0);
            let ctx = format!("{}s{}k{}", run.kind, run.seed, i);
            if !close(x as f64, kid.x) {
                errors.push(format!("{ctx}: x {} vs {}", x, kid.x));
            }
            if !close(y as f64, kid.y) {
                errors.push(format!("{ctx}: y {} vs {}", y, kid.y));
            }
            if !close(rotation as f64, kid.rotation) {
                errors.push(format!("{ctx}: rotation {} vs {}", rotation, kid.rotation));
            }
        }
    }
    if !errors.is_empty() {
        let shown: Vec<&str> = errors.iter().take(24).map(String::as_str).collect();
        panic!("{} divergences:\n{}", errors.len(), shown.join("\n"));
    }
}
