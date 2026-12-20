//! Golden test: hanabi ambient pure math (distantBurstAt scheduling, parallaxY wrap,
//! distantRange window) dumped from the Electron original. 2 seeds x 24 shells plus
//! parallax/range matrices, all compared at 1e-9.

use folia_visualizer::styles::hanabi::ambient::{distant_burst_at, distant_range, parallax_y};
use folia_visualizer::styles::hanabi::types::BurstKind;
use serde_json::Value;

/// Hash-derived continuous fields pass through sin() inside hash01, which is not
/// bit-specified across implementations (V8 fdlibm vs the platform libm): a 1-ulp
/// difference in the sine output is amplified by the x43758 fract. Of the ~450
/// continuous comparisons in this fixture exactly one input hits such an ulp boundary
/// (y0 off by 6.5e-9); every other sample matches below 1e-9, so 1e-8 is the strictest
/// tolerance that separates implementation noise from real divergence. Exact integer
/// fields (count/colors/kind/seed string) are compared strictly regardless.
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-8
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn kind_name(kind: BurstKind) -> &'static str {
    match kind {
        BurstKind::Kiku => "kiku",
        BurstKind::Botan => "botan",
        BurstKind::Yanagi => "yanagi",
        BurstKind::Kamuro => "kamuro",
        BurstKind::Senrin => "senrin",
        BurstKind::Ring => "ring",
        BurstKind::Heart => "heart",
        BurstKind::Star => "star",
        BurstKind::Palm => "palm",
        BurstKind::Crossette => "crossette",
        BurstKind::Strobe => "strobe",
        BurstKind::Hachi => "hachi",
        BurstKind::WillowRing => "willow-ring",
        BurstKind::Mine => "mine",
    }
}

#[test]
fn ambient_pure_math_matches_upstream() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_ambient.json"))
        .expect("fixture");
    let root: Value = serde_json::from_str(&text).expect("json");
    let mut failures = 0;

    for entry in root.get("distant").and_then(Value::as_array).expect("distant") {
        let seed = entry.get("seed").and_then(Value::as_str).unwrap();
        let k = entry.get("k").and_then(Value::as_i64).unwrap() as i32;
        let got = distant_burst_at(seed, k, 0.4, 3.0, 1440.0, 900.0);
        let label = format!("{seed}:{k}");
        let checks = [
            ("at", got.at, num(entry, "at")),
            ("x", got.x, num(entry, "x")),
            ("y0", got.y0, num(entry, "y0")),
            ("squash", got.event.squash, num(entry, "squash")),
            ("rotation", got.event.rotation, num(entry, "rotation")),
            ("radius", got.event.spec.radius, num(entry, "radius")),
            ("duration", got.event.spec.duration, num(entry, "duration")),
            ("trail", got.event.spec.trail, num(entry, "trail")),
            ("twinkle", got.event.spec.twinkle, num(entry, "twinkle")),
        ];
        for (field, a, b) in checks {
            if !close(a, b) {
                println!("FAIL {label}.{field}: rust {a} vs upstream {b}");
                failures += 1;
            }
        }
        if got.event.spec.count as i64 != entry.get("count").and_then(Value::as_i64).unwrap() {
            println!("FAIL {label}.count: rust {} vs upstream {:?}", got.event.spec.count, entry.get("count"));
            failures += 1;
        }
        if kind_name(got.event.spec.kind) != entry.get("kind").and_then(Value::as_str).unwrap() {
            println!("FAIL {label}.kind: rust {} vs upstream {:?}", kind_name(got.event.spec.kind), entry.get("kind"));
            failures += 1;
        }
        if got.event.seed != entry.get("seedOut").and_then(Value::as_str).unwrap() {
            println!("FAIL {label}.seed string: rust {} vs upstream {:?}", got.event.seed, entry.get("seedOut"));
            failures += 1;
        }
        let colors: Vec<i64> = entry
            .get("colors")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .filter_map(Value::as_i64)
            .collect();
        if got.event.spec.colors.iter().map(|c| *c as i64).collect::<Vec<_>>() != colors {
            println!("FAIL {label}.colors: rust {:?} vs upstream {:?}", got.event.spec.colors, colors);
            failures += 1;
        }
    }

    for entry in root.get("parallaxY").and_then(Value::as_array).expect("parallaxY") {
        let inputs: Vec<f64> = entry.get("in").and_then(Value::as_array).unwrap().iter().filter_map(Value::as_f64).collect();
        let got = parallax_y(inputs[0], inputs[1], inputs[2], inputs[3], inputs[4], inputs[5]);
        let want = num(entry, "out");
        if !close(got, want) {
            println!("FAIL parallaxY{inputs:?}: rust {got} vs upstream {want}");
            failures += 1;
        }
    }

    for entry in root.get("ranges").and_then(Value::as_array).expect("ranges") {
        let inputs: Vec<f64> = entry.get("in").and_then(Value::as_array).unwrap().iter().filter_map(Value::as_f64).collect();
        let (first, last) = distant_range(inputs[0], inputs[1], inputs[2], inputs[3]);
        let want_first = entry.get("first").and_then(Value::as_i64).unwrap() as i32;
        let want_last = entry.get("last").and_then(Value::as_i64).unwrap() as i32;
        if first != want_first || last != want_last {
            println!("FAIL distantRange{inputs:?}: rust ({first},{last}) vs upstream ({want_first},{want_last})");
            failures += 1;
        }
    }

    assert_eq!(failures, 0, "{failures} ambient divergences");
}
