//! Golden test: machi car pass schedules (resolveMachiCar) dumped from the Electron
//! original — 120 time samples x 3 seeds x 2 lane sets x 2 chances.

use folia_visualizer::styles::machi::traffic::{resolve_car, Lane};
use serde_json::Value;

#[test]
fn machi_schedules_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/machi_schedules.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;
    let mut present = 0usize;

    for case in fixture["cases"].as_array().unwrap() {
        let lanes: Vec<Lane> = case["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Lane {
                from: [l["from"][0].as_f64().unwrap(), l["from"][1].as_f64().unwrap()],
                to: [l["to"][0].as_f64().unwrap(), l["to"][1].as_f64().unwrap()],
            })
            .collect();
        let chance = case["chance"].as_f64().unwrap();
        let seed = case["seed"].as_str().unwrap();
        let label = format!("{}/{}", seed, case["label"].as_str().unwrap());
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let t = sample["t"].as_f64().unwrap();
            let rust = resolve_car(t, seed, &lanes, chance);
            let up = &sample["result"];
            match (rust, up.is_null()) {
                (None, true) => {}
                (Some(pass), false) => {
                    present += 1;
                    if pass.lane as u64 != up["lane"].as_u64().unwrap() {
                        errors.push(format!("{label}@t{t}.lane: rust {} vs upstream {}", pass.lane, up["lane"]));
                    }
                    let ud = up["distance"].as_f64().unwrap();
                    if (pass.distance - ud).abs() > 1e-9 {
                        errors.push(format!("{label}@t{t}.distance: rust {} vs upstream {ud}", pass.distance));
                    }
                    if pass.color_index as u64 != up["colorIndex"].as_u64().unwrap() {
                        errors.push(format!("{label}@t{t}.colorIndex: rust {} vs upstream {}", pass.color_index, up["colorIndex"]));
                    }
                }
                (None, false) => errors.push(format!("{label}@t{t}: rust None vs upstream car")),
                (Some(_), true) => errors.push(format!("{label}@t{t}: rust car vs upstream null")),
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(20).cloned().collect();
        panic!("{} divergences across {} samples:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("machi schedules: {} samples ({} with cars), zero divergence", compared, present);
}
