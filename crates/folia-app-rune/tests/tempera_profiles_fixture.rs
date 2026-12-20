//! Golden test: TEMPERA_SHOT_PROFILES dumped from the Electron original compared against the
//! rust `shot_profile` tables — region geometry/align/fontScale, enter vector, camera travel
//! and zooms, mood, sharedDecor for all 121 shot kinds.

use folia_visualizer::styles::tempera::shot_profiles::shot_profile;
use folia_visualizer::styles::tempera::types::TemperaShotKind;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

#[test]
fn tempera_profiles_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_profiles.json")).unwrap();
    let fixture: serde_json::Map<String, Value> = serde_json::from_str::<Value>(&raw).unwrap().as_object().unwrap().clone();
    assert_eq!(fixture.len(), 121);
    assert_eq!(TemperaShotKind::ALL.len(), 121);
    let mut errors: Vec<String> = Vec::new();
    for kind in TemperaShotKind::ALL {
        let name = kind.name();
        let Some(exp) = fixture.get(name) else {
            errors.push(format!("{name}: missing in fixture"));
            continue;
        };
        let got = shot_profile(*kind);
        let region = exp.get("region").unwrap();
        for (key, a) in [
            ("cx", got.region.cx),
            ("cy", got.region.cy),
            ("w", got.region.w),
            ("h", got.region.h),
            ("rotation", got.region.rotation),
            ("fontScale", got.region.font_scale),
        ] {
            let b = num(region, key);
            if !close(a, b) {
                errors.push(format!("{name}: region.{key} {a} vs {b}"));
            }
        }
        let align = region.get("align").and_then(Value::as_str).unwrap_or("");
        let got_align = format!("{:?}", got.region.align).to_lowercase();
        if got_align != align {
            errors.push(format!("{name}: align {got_align} vs {align}"));
        }
        let enter = exp.get("enter").unwrap();
        if !close(got.enter[0], num(enter, "x")) || !close(got.enter[1], num(enter, "y")) {
            errors.push(format!("{name}: enter {:?} vs {}", got.enter, enter));
        }
        let camera = exp.get("camera").unwrap();
        for (key, a) in [
            ("travel", got.camera_travel),
            ("zoomStart", got.camera_zoom_start),
            ("zoomEnd", got.camera_zoom_end),
        ] {
            let b = num(camera, key);
            if !close(a, b) {
                errors.push(format!("{name}: camera.{key} {a} vs {b}"));
            }
        }
        let mood = exp.get("mood").and_then(Value::as_str).unwrap_or("");
        let got_mood = format!("{:?}", got.mood).to_lowercase();
        if got_mood != mood {
            errors.push(format!("{name}: mood {got_mood} vs {mood}"));
        }
        // sharedDecor is optional upstream, default true
        let want_shared = exp.get("sharedDecor").and_then(Value::as_bool).unwrap_or(true);
        if got.shared_decor != want_shared {
            errors.push(format!("{name}: sharedDecor {} vs {want_shared}", got.shared_decor));
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors[..errors.len().min(40)].join("\n"));
}
