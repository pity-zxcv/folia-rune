//! Golden test: hanabi transition selection/durations + beat pulse/envelope math dumped from
//! the Electron original.

use folia_visualizer::styles::hanabi::beatfx::resolve_hanabi_beat_pulse;
use folia_visualizer::styles::hanabi::transitions::{TransitionKind, choose_transition, duration, enter_duration};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn kind_of(name: &str) -> TransitionKind {
    match name {
        "ascend" => TransitionKind::Ascend,
        "flash" => TransitionKind::Flash,
        _ => TransitionKind::Bloom,
    }
}

fn name_of(kind: TransitionKind) -> &'static str {
    match kind {
        TransitionKind::Ascend => "ascend",
        TransitionKind::Flash => "flash",
        _ => "bloom",
    }
}

#[test]
fn hanabi_misc_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_misc.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    for entry in fixture.get("transitions").unwrap().as_array().unwrap() {
        let seed = entry.get("seed").unwrap().as_str().unwrap();
        let paragraph = entry.get("paragraph").unwrap().as_u64().unwrap() as usize;
        let prev = entry.get("prev").unwrap();
        let previous = if prev.is_null() { None } else { Some(kind_of(prev.as_str().unwrap())) };
        let got = choose_transition(seed, paragraph, previous);
        let want = entry.get("result").unwrap().as_str().unwrap();
        if name_of(got) != want {
            errors.push(format!("transition {seed} p{paragraph} prev{prev:?}: {} vs {want}", name_of(got)));
        }
    }

    for entry in fixture.get("enterDurations").unwrap().as_array().unwrap() {
        let kind = kind_of(entry.get("kind").unwrap().as_str().unwrap());
        let got = enter_duration(kind, 10.0, 14.0);
        let want = num(entry.get("result").unwrap());
        if !close(got, want) {
            errors.push(format!("enterDuration {:?}: {got} vs {want}", entry.get("kind").unwrap()));
        }
    }

    for entry in fixture.get("durations").unwrap().as_array().unwrap() {
        let kind = kind_of(entry.get("kind").unwrap().as_str().unwrap());
        for (key, gap) in [("gap2", 2.0), ("gap8", 8.0)] {
            let got = duration(kind, gap);
            let want = num(entry.get(key).unwrap());
            if !close(got, want) {
                errors.push(format!("duration {:?} gap{gap}: {got} vs {want}", entry.get("kind").unwrap()));
            }
        }
    }

    for entry in fixture.get("pulses").unwrap().as_array().unwrap() {
        let args: Vec<f64> = entry.get("args").unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let got = resolve_hanabi_beat_pulse(args[0], args[1], args[2]);
        let want = entry.get("result").unwrap();
        if !close(got.scale, num(want.get("scale").unwrap())) || !close(got.rotation, num(want.get("rotation").unwrap())) {
            errors.push(format!("pulse {args:?}: {} {} vs {}", got.scale, got.rotation, want));
        }
    }

    for entry in fixture.get("rescales").unwrap().as_array().unwrap() {
        let args: Vec<f64> = entry.get("args").unwrap().as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let got = folia_visualizer::styles::hanabi::beatfx::rescale_beat_envelope(args[0], args[1], args[2]);
        let want = num(entry.get("result").unwrap());
        if !close(got, want) {
            errors.push(format!("rescale {args:?}: {got} vs {want}"));
        }
    }

    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.join("\n"));
}
