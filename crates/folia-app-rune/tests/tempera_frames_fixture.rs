//! Golden test: tempera camera path/breath/breath-weight and transition effect frames,
//! dumped from the Electron original.

use folia_visualizer::styles::tempera::camera::{breath_weight, camera_breath, camera_frame};
use folia_visualizer::styles::tempera::transitions::{transition_effect_frame, Phase};
use folia_visualizer::styles::tempera::types::{CameraKey, Shot, TransitionKind};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn key_of(v: &Value) -> CameraKey {
    CameraKey { x: num(v, "x"), y: num(v, "y"), zoom: num(v, "zoom"), rotation: num(v, "rotation") }
}

fn kind_of(s: &str) -> TransitionKind {
    match s {
        "block-wipe" => TransitionKind::BlockWipe,
        "camera-pan" => TransitionKind::CameraPan,
        "shape-carry" => TransitionKind::ShapeCarry,
        other => panic!("unknown kind {other}"),
    }
}

fn shot_with_camera(camera: CameraKey, camera_end: CameraKey) -> Shot {
    Shot {
        id: "fixture".into(),
        kind: folia_visualizer::styles::tempera::types::TemperaShotKind::DuoSplit,
        start_time: 0.0,
        end_time: 4.0,
        lyric_end_time: 4.0,
        slices: vec![],
        is_bridge: false,
        camera,
        camera_end,
        flow_angle: 0.0,
        decor: Default::default(),
    }
}

fn check_frame(label: &str, rv: &[(&str, f64)], up: &Value, errors: &mut Vec<String>) {
    for (key, val) in rv {
        let uv = num(up, key);
        if !close(*val, uv) {
            errors.push(format!("{label}.{key}: rust {val} vs upstream {uv}"));
        }
    }
}

#[test]
fn tempera_frames_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_frames.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    // Camera path: reconstruct the two shots from the fixture.
    let mut shots: Vec<Shot> = Vec::new();
    for case in fixture["camera"].as_array().unwrap() {
        let si = case["shot"].as_u64().unwrap() as usize;
        if shots.len() <= si {
            let sd = &case["shotData"];
            shots.push(shot_with_camera(key_of(&sd["camera"]), key_of(&sd["cameraEnd"])));
        }
    }
    for case in fixture["camera"].as_array().unwrap() {
        compared += 1;
        let frame = camera_frame(&shots[case["shot"].as_u64().unwrap() as usize], num(case, "progress"));
        let label = format!("camera/s{}/p{}", case["shot"], num(case, "progress"));
        check_frame(&label, &[("x", frame.x), ("y", frame.y), ("scale", frame.scale), ("rotation", frame.rotation)], &case["result"], &mut errors);
    }

    // Breath.
    for case in fixture["breath"].as_array().unwrap() {
        let phase = num(case, "phase");
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let frame = camera_breath(num(sample, "t"), phase);
            let label = format!("breath/p{phase}/t{}", num(sample, "t"));
            check_frame(&label, &[("x", frame.x), ("y", frame.y), ("scale", frame.scale), ("rotation", frame.rotation)], &sample["result"], &mut errors);
        }
    }
    for case in fixture["breathWeight"].as_array().unwrap() {
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let w = breath_weight(num(sample, "t"), num(case, "reveal"), num(case, "ramp"));
            let uw = num(sample, "weight");
            if !close(w, uw) {
                errors.push(format!("breathWeight t{}: rust {w} vs upstream {uw}", num(sample, "t")));
            }
        }
    }

    // Transitions.
    for case in fixture["transitions"].as_array().unwrap() {
        compared += 1;
        let phase = if case["phase"].as_str().unwrap() == "enter" { Phase::Enter } else { Phase::Exit };
        let frame = transition_effect_frame(kind_of(case["kind"].as_str().unwrap()), phase, num(case, "progress"), num(case, "flow"));
        let label = format!("transition/{}/{}/p{}", case["kind"].as_str().unwrap(), case["phase"].as_str().unwrap(), num(case, "progress"));
        check_frame(
            &label,
            &[
                ("x", frame.x),
                ("y", frame.y),
                ("scale", frame.scale),
                ("rotation", frame.rotation),
                ("alpha", frame.alpha),
                ("blur", frame.blur),
                ("wipe", frame.wipe),
                ("wipeAngle", frame.wipe_angle),
            ],
            &case["result"],
            &mut errors,
        );
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} samples:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("tempera frames: {} samples, zero divergence", compared);
}
