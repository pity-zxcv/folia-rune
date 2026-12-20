//! Golden test: hanabi timeline (buildTimeline + planSpin + easings) dumped from the Electron
//! original — per-shot timing plan (launch/enter/exit/punch/rise windows/drift/spin) plus a
//! per-frame evaluation series (shotAt/rise/spin/camera) over the whole unit.

use folia_visualizer::seed_hash::Rng;
use folia_visualizer::styles::hanabi::timeline::{TimelineOptions, TimelineShot, build_timeline, plan_spin};
use folia_visualizer::styles::hanabi::types::CameraSpec;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn shot(start: f64, end: f64, first: Option<f64>, last: Option<f64>, bridge: bool, camera: CameraSpec) -> TimelineShot {
    TimelineShot { start_time: start, end_time: end, first_sung: first, last_sung_end: last, is_bridge: bridge, camera }
}

fn cam(rise: f64, push: f64, roll: f64, punch: f64) -> CameraSpec {
    CameraSpec { rise, push, roll, punch }
}

#[test]
fn hanabi_timeline_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_timeline.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    let shots = vec![
        shot(0.0, 4.0, Some(0.5), Some(3.2), false, cam(1.0, 0.5, 0.02, 1.0)),
        shot(4.0, 9.0, Some(4.5), Some(8.0), false, cam(0.8, 1.0, -0.03, 0.6)),
        shot(9.0, 14.0, None, None, true, cam(1.2, 0.2, 0.0, 0.0)),
        shot(14.0, 20.0, Some(14.5), Some(19.0), false, cam(0.6, 0.8, 0.04, 0.9)),
    ];
    let durations: Vec<f64> = shots.iter().map(|sh| sh.end_time - sh.start_time).collect();
    let mut rng = Rng::from_str("fixture-song-seed-001:spin");
    let mut draws = move || rng.next();
    let (angles, drift) = plan_spin(&durations, 1.0, 1.0, &mut draws);

    let want_spin = fixture.get("spin").unwrap();
    for (i, a) in angles.iter().enumerate() {
        let b = want_spin.get("angles").unwrap().get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !close(*a, b) {
            errors.push(format!("spin angle {i}: {a} vs {b}"));
        }
    }
    for (i, a) in drift.iter().enumerate() {
        let b = want_spin.get("drift").unwrap().get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !close(*a, b) {
            errors.push(format!("spin drift {i}: {a} vs {b}"));
        }
    }

    let timeline = build_timeline(&shots, &TimelineOptions {
        unit_start: 0.0,
        unit_end: 22.0,
        height: 800.0,
        rise_speed: 1.0,
        motion: 1.0,
        exit_start: Some(20.5),
        spin_angles: &angles,
        spin_drift: &drift,
    });

    let want_timings = fixture.get("timings").unwrap().as_array().unwrap();
    if timeline.shots.len() != want_timings.len() {
        errors.push(format!("timing count {} vs {}", timeline.shots.len(), want_timings.len()));
    } else {
        for (i, (g, w)) in timeline.shots.iter().zip(want_timings).enumerate() {
            for (key, a) in [
                ("start", g.start),
                ("end", g.end),
                ("worldY", g.world_y),
                ("launchAt", g.launch_at),
                ("enterAt", g.enter_at),
                ("exitAt", g.exit_at),
                ("exitDuration", g.exit_duration),
                ("punchAt", g.punch_at),
                ("drift", g.drift),
                ("spin", g.spin),
                ("spinDrift", g.spin_drift),
            ] {
                let b = num(w, key);
                if !close(a, b) {
                    errors.push(format!("timing {i} {key}: {a} vs {b}"));
                }
            }
            match (&g.rise_in, w.get("riseIn")) {
                (Some(win), Some(ew)) if !ew.is_null() => {
                    if !close(win.0, num(ew, "from")) || !close(win.1, num(ew, "to")) {
                        errors.push(format!("timing {i} riseIn: {:?} vs {}", win, ew));
                    }
                }
                (None, v) if v.is_none() || v.unwrap().is_null() => {}
                _ => errors.push(format!("timing {i} riseIn presence mismatch: {:?} vs {:?}", g.rise_in, w.get("riseIn"))),
            }
        }
    }

    for entry in fixture.get("series").unwrap().as_array().unwrap() {
        let t = num(entry, "t");
        let tag = format!("series t={t}");
        let shot_idx = timeline.shot_at(t);
        if (shot_idx as f64) != num(entry, "shot") {
            errors.push(format!("{tag}: shot {shot_idx} vs {}", num(entry, "shot")));
        }
        if !close(timeline.rise(t), num(entry, "rise")) {
            errors.push(format!("{tag}: rise {} vs {}", timeline.rise(t), num(entry, "rise")));
        }
        if !close(timeline.spin(t), num(entry, "spinAt")) {
            errors.push(format!("{tag}: spin {} vs {}", timeline.spin(t), num(entry, "spinAt")));
        }
        let camera = timeline.camera(t);
        let want_cam = entry.get("camera").unwrap();
        for (key, a) in [
            ("scale", camera.scale),
            ("rotation", camera.rotation),
            ("dx", camera.dx),
            ("dy", camera.dy),
        ] {
            let b = num(want_cam, key);
            if !close(a, b) {
                errors.push(format!("{tag}: camera.{key} {a} vs {b}"));
            }
        }
    }

    let easings = fixture.get("easings").unwrap();
    for (i, x) in [0.0, 0.25, 0.5, 0.75, 1.0].iter().enumerate() {
        let septic = folia_visualizer::styles::hanabi::motion::ease_septic(*x);
        let swing = folia_visualizer::styles::hanabi::timeline::ease_swing(*x);
        let ws = easings.get("septic").unwrap().get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        let ww = easings.get("swing").unwrap().get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
        if !close(septic, ws) {
            errors.push(format!("easeSeptic({x}): {septic} vs {ws}"));
        }
        if !close(swing, ww) {
            errors.push(format!("easeSwing({x}): {swing} vs {ww}"));
        }
    }

    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors[..errors.len().min(30)].join("\n"));
}
