//! The handoff curve against upstream truth: 101-point series at five
//! crossovers plus the progressSince edge cases, fixture-captured from
//! upstream handoffProgress.ts executing in node.

use folia_player::automix::handoff::{map_track_handoff_progress, progress_since};
use serde_json::Value;

#[test]
fn handoff_curves_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/handoff_curves.json")).expect("fixture parses");
    let mut divergences = Vec::new();
    let map = fixture.get("map").expect("map section");
    for crossover in ["0", "0.35", "0.5", "0.55", "1"] {
        let series = map.get(crossover).and_then(Value::as_array).expect("series");
        let parsed: f64 = crossover.parse().unwrap();
        for pair in series {
            let pair = pair.as_array().expect("pair");
            let t = pair[0].as_f64().unwrap();
            let up = pair[1].as_f64().unwrap();
            let rust = map_track_handoff_progress(t, parsed);
            if (rust - up).abs() > 1e-12 {
                divergences.push(format!("map[{crossover}]({t}): rust {rust} vs upstream {up}"));
            }
        }
    }
    let since = fixture.get("since").expect("since section");
    for (key, entry) in since.as_object().expect("since object") {
        let (value, start) = key.split_once('|').expect("key shape");
        let rust = progress_since(value.parse().unwrap(), start.parse().unwrap());
        let up = entry.as_f64().unwrap();
        if (rust - up).abs() > 1e-12 {
            divergences.push(format!("since[{key}]: rust {rust} vs upstream {up}"));
        }
    }
    if !divergences.is_empty() {
        panic!("{} handoff divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}
