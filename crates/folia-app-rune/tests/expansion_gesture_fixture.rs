//! The expansion gesture against upstream truth: intensity choosing, build
//! planning, sample rendering and the ducking mask, fixture-captured from
//! upstream expansionGesture.ts executing in node.

use folia_player::automix::expansion::{
    choose_expansion_intensity, expansion_mask, expansion_stems, plan_expansion, render_expansion,
};
use serde_json::Value;

#[test]
fn expansion_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/expansion_gesture.json")).expect("fixture parses");
    let mut divergences = Vec::new();

    let intensity_cases: Vec<(&str, Option<f64>, Option<f64>, Option<bool>)> = vec![
        ("neutral", None, None, None),
        ("hot-incoming", None, None, Some(true)),
        ("big-lift", Some(-30.0), Some(-20.0), None),
        ("drop", Some(-14.0), Some(-30.0), None),
        ("small-drop", Some(-14.0), Some(-16.0), None),
        ("lift-and-hot", Some(-30.0), Some(-20.0), Some(true)),
        ("drop-and-hot", Some(-14.0), Some(-30.0), Some(true)),
    ];
    for (name, tail, head, hot) in intensity_cases {
        let up = fixture.get("intensity").and_then(|s| s.get(name)).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let rust = choose_expansion_intensity(tail, head, hot);
        if (rust - up).abs() > 1e-12 {
            divergences.push(format!("intensity.{name}: rust {rust} vs upstream {up}"));
        }
    }
    for intensity in ["0.25", "0.5", "0.75", "1"] {
        let up: Vec<String> = fixture
            .get("stems")
            .and_then(|s| s.get(intensity))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        let rust = expansion_stems(intensity.parse().unwrap());
        // Upstream speaks stem names; rust indexes [vocals, drums, bass, other].
        let names: Vec<&str> = rust.iter().map(|&index| ["vocals", "drums", "bass", "other"][index]).collect();
        if names.iter().map(|s| s.to_string()).collect::<Vec<_>>() != up {
            divergences.push(format!("stems[{intensity}]: rust {names:?} vs upstream {up:?}"));
        }
    }

    let plan_cases: Vec<(&str, f64, f64, Option<f64>, f64, f64)> = vec![
        ("standard", 1.0, 8.3, Some(2.0), 14.0, 4.0),
        ("half", 0.5, 8.3, Some(2.0), 14.0, 4.0),
        ("quarter", 0.25, 8.3, Some(2.0), 14.0, 4.0),
        ("three-quarter", 0.75, 8.3, Some(2.0), 14.0, 4.0),
        ("tight-swap", 1.0, 3.0, Some(2.0), 14.0, 4.0),
        ("no-room", 1.0, 0.2, Some(2.0), 14.0, 4.0),
        ("no-bar", 1.0, 8.3, None, 14.0, 4.0),
        ("fast", 1.0, 8.3, Some(1.6), 10.0, 4.0),
        ("waltz", 1.0, 8.3, Some(1.5), 14.0, 3.0),
    ];
    for (name, intensity, swap, bar, window, beats) in plan_cases {
        let up_value = fixture.get("plans").and_then(|s| s.get(name)).expect("plan entry");
        let rust = plan_expansion(intensity, swap, bar, window, beats);
        if up_value.is_null() {
            if rust.is_some() {
                divergences.push(format!("plans.{name}: rust Some vs upstream null"));
            }
            continue;
        }
        let Some(plan) = rust else {
            divergences.push(format!("plans.{name}: rust None vs upstream plan"));
            continue;
        };
        for (field, rust_value) in [("intensity", plan.intensity), ("from", plan.from), ("to", plan.to), ("spinbackSec", plan.spinback_sec)] {
            let up = up_value.get(field).and_then(Value::as_f64).unwrap_or(f64::NAN);
            if (rust_value - up).abs() > 1e-9 {
                divergences.push(format!("plans.{name}.{field}: rust {rust_value} vs upstream {up}"));
            }
        }
        let up_reason = up_value.get("reason").and_then(Value::as_str).unwrap_or("<missing>");
        if plan.reason != up_reason {
            divergences.push(format!("plans.{name}.reason:\n  rust     {}\n  upstream {}", plan.reason, up_reason));
        }
        let up_repeats = up_value.get("repeats").and_then(Value::as_array).expect("repeats");
        if plan.repeats.len() != up_repeats.len() {
            divergences.push(format!("plans.{name}.repeats: rust {} vs upstream {}", plan.repeats.len(), up_repeats.len()));
        } else {
            for (index, (rust_repeat, up_repeat)) in plan.repeats.iter().zip(up_repeats.iter()).enumerate() {
                for (field, rust_value) in [
                    ("at", rust_repeat.at),
                    ("length", rust_repeat.length),
                    ("sourceAt", rust_repeat.source_at),
                    ("sourceLength", rust_repeat.source_length),
                    ("rate", rust_repeat.rate),
                ] {
                    let up = up_repeat.get(field).and_then(Value::as_f64).unwrap_or(f64::NAN);
                    if (rust_value - up).abs() > 1e-9 {
                        divergences.push(format!("plans.{name}.repeats[{index}].{field}: rust {rust_value} vs upstream {up}"));
                    }
                }
            }
        }
    }

    // The render: sample-exact comparison of the full output buffer. The fixture
    // rounds to 1e-6, the port computes in f32 — tolerance 2e-6.
    let render = fixture.get("render").expect("render section");
    let input: Vec<f32> = render.get("input").and_then(Value::as_array).expect("input").iter().filter_map(Value::as_f64).map(|v| v as f32).collect();
    let up_output: Vec<f64> = render.get("output").and_then(Value::as_array).expect("output").iter().filter_map(Value::as_f64).collect();
    let sample_rate = render.get("sampleRate").and_then(Value::as_f64).unwrap_or(8000.0) as u32;
    let up_plan = render.get("plan").expect("render plan");
    let plan = plan_expansion(
        up_plan.get("intensity").and_then(Value::as_f64).unwrap_or(1.0),
        up_plan.get("to").and_then(Value::as_f64).unwrap_or(3.5),
        Some(2.0),
        4.0,
        4.0,
    );
    if let Some(plan) = plan {
        let rendered = render_expansion(&[&input], &plan, sample_rate);
        if rendered[0].len() != up_output.len() {
            divergences.push(format!("render.length: rust {} vs upstream {}", rendered[0].len(), up_output.len()));
        } else {
            let mut worst = 0.0_f64;
            let mut worst_at = 0usize;
            for (index, (&rust, &up)) in rendered[0].iter().zip(up_output.iter()).enumerate() {
                let diff = (f64::from(rust) - up).abs();
                if diff > worst {
                    worst = diff;
                    worst_at = index;
                }
            }
            if worst > 2e-6 {
                divergences.push(format!("render[{worst_at}]: worst divergence {worst}"));
            }
        }
    } else {
        divergences.push("render: rust plan was None".to_string());
    }

    let mask = fixture.get("mask").expect("mask section");
    let window_sec = mask.get("windowSec").and_then(Value::as_f64).unwrap_or(4.0);
    let up_values: Vec<f64> = mask.get("values").and_then(Value::as_array).expect("values").iter().filter_map(Value::as_f64).collect();
    if let Some(plan) = plan_expansion(1.0, 3.5, Some(2.0), window_sec, 4.0) {
        let rust_mask = expansion_mask(window_sec, &plan);
        if rust_mask.len() != up_values.len() {
            divergences.push(format!("mask.length: rust {} vs upstream {}", rust_mask.len(), up_values.len()));
        } else {
            for (index, (&rust, &up)) in rust_mask.iter().zip(up_values.iter()).enumerate() {
                if (f64::from(rust) - up).abs() > 1e-6 {
                    divergences.push(format!("mask[{index}]: rust {rust} vs upstream {up}"));
                    break;
                }
            }
        }
    }

    if !divergences.is_empty() {
        panic!("{} expansion divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}
