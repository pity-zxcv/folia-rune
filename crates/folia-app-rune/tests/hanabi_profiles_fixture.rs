//! Golden test: HANABI_PROFILES (50 shot-style profiles) dumped from the Electron original,
//! deep-compared against the rust catalog tables — text spec, region, bursts, ornaments,
//! camera for every profile.

use folia_visualizer::styles::hanabi::catalog::profiles;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn kebab<T: std::fmt::Debug>(value: T) -> String {
    let mut out = String::new();
    for ch in format!("{value:?}").chars() {
        if ch.is_uppercase() {
            if !out.is_empty() {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn check_burst(tag: &str, got: &folia_visualizer::styles::hanabi::types::BurstSpec, want: &Value, errors: &mut Vec<String>) {
    if kebab(got.kind) != want.get("kind").and_then(Value::as_str).unwrap_or("") {
        errors.push(format!("{tag}: burst kind {:?} vs {}", got.kind, want.get("kind").unwrap()));
    }
    for (key, a) in [
        ("count", f64::from(got.count)),
        ("radius", got.radius),
        ("duration", got.duration),
        ("trail", got.trail),
        ("twinkle", got.twinkle),
    ] {
        let b = num(want, key);
        if !close(a, b) {
            errors.push(format!("{tag}: burst {key} {a} vs {b}"));
        }
    }
    let colors: Vec<u64> = want.get("colors").unwrap().as_array().unwrap().iter().map(|c| c.as_u64().unwrap()).collect();
    let got_colors: Vec<u64> = got.colors.iter().map(|c| u64::from(*c)).collect();
    if got_colors != colors {
        errors.push(format!("{tag}: burst colors {got_colors:?} vs {colors:?}"));
    }
}

#[test]
fn hanabi_profiles_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_profiles.json")).unwrap();
    let fixture: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(fixture.len(), 50);
    let got = profiles();
    assert_eq!(got.len(), 50);
    let mut errors: Vec<String> = Vec::new();
    for (profile, want) in got.iter().zip(&fixture) {
        let tag = profile.kind.to_string();
        if profile.kind != want.get("kind").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: kind mismatch vs {}", want.get("kind").unwrap()));
            continue;
        }
        if profile.label != want.get("label").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: label {} vs {}", profile.label, want.get("label").unwrap()));
        }
        if profile.family != want.get("family").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: family mismatch"));
        }
        if kebab(profile.mood) != want.get("mood").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: mood {:?} vs {}", profile.mood, want.get("mood").unwrap()));
        }
        let text = want.get("text").unwrap();
        for (key, a) in [
            ("heroSize", profile.text.hero_size),
            ("emphasis", profile.text.emphasis),
            ("tilt", profile.text.tilt),
            ("stagger", profile.text.stagger),
        ] {
            let b = num(text, key);
            if !close(a, b) {
                errors.push(format!("{tag}: text.{key} {a} vs {b}"));
            }
        }
        for (key, a) in [("outline", profile.text.outline), ("hardShadow", profile.text.hard_shadow)] {
            let b = text.get(key).and_then(Value::as_bool).unwrap();
            if a != b {
                errors.push(format!("{tag}: text.{key} {a} vs {b}"));
            }
        }
        for (key, val) in [
            ("layout", kebab(profile.text.layout)),
            ("block", kebab(profile.text.block)),
            ("enter", kebab(profile.text.enter)),
            ("sing", kebab(profile.text.sing)),
            ("exit", kebab(profile.text.exit)),
        ] {
            if val != text.get(key).and_then(Value::as_str).unwrap_or("") {
                errors.push(format!("{tag}: text.{key} {val} vs {}", text.get(key).unwrap()));
            }
        }
        let region = want.get("region").unwrap();
        for (key, a) in [("cx", profile.region.cx), ("cy", profile.region.cy), ("w", profile.region.w), ("h", profile.region.h)] {
            let b = num(region, key);
            if !close(a, b) {
                errors.push(format!("{tag}: region.{key} {a} vs {b}"));
            }
        }
        match (&profile.burst, want.get("burst").unwrap()) {
            (Some(g), w) if !w.is_null() => check_burst(&tag, g, w, &mut errors),
            (None, w) if w.is_null() => {}
            (g, w) => errors.push(format!("{tag}: burst presence {g:?} vs {w}")),
        }
        match (&profile.sung_burst, want.get("sungBurst").unwrap()) {
            (Some(g), w) if !w.is_null() => check_burst(&format!("{tag} sung"), g, w, &mut errors),
            (None, w) if w.is_null() => {}
            (g, w) => errors.push(format!("{tag}: sungBurst presence {g:?} vs {w}")),
        }
        if kebab(profile.burst_at) != want.get("burstAt").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: burstAt {:?} vs {}", profile.burst_at, want.get("burstAt").unwrap()));
        }
        let ornaments = want.get("ornaments").unwrap().as_array().unwrap();
        if profile.ornaments.len() != ornaments.len() {
            errors.push(format!("{tag}: ornament count {} vs {}", profile.ornaments.len(), ornaments.len()));
        } else {
            for (oi, (g, w)) in profile.ornaments.iter().zip(ornaments).enumerate() {
                let otag = format!("{tag} orn{oi}");
                for (key, val) in [
                    ("kind", kebab(g.kind)),
                    ("placement", kebab(g.placement)),
                    ("color", kebab(g.color)),
                    ("layer", kebab(g.layer)),
                ] {
                    if val != w.get(key).and_then(Value::as_str).unwrap_or("") {
                        errors.push(format!("{otag}: {key} {val} vs {}", w.get(key).unwrap()));
                    }
                }
                for (key, a) in [("density", g.density), ("scale", g.scale), ("delay", g.delay)] {
                    let b = num(w, key);
                    if !close(a, b) {
                        errors.push(format!("{otag}: {key} {a} vs {b}"));
                    }
                }
            }
        }
        if profile.launch != want.get("launch").and_then(Value::as_bool).unwrap() {
            errors.push(format!("{tag}: launch mismatch"));
        }
        if kebab(profile.palette) != want.get("palette").and_then(Value::as_str).unwrap_or("") {
            errors.push(format!("{tag}: palette {:?} vs {}", profile.palette, want.get("palette").unwrap()));
        }
        let camera = want.get("camera").unwrap();
        for (key, a) in [
            ("rise", profile.camera.rise),
            ("push", profile.camera.push),
            ("roll", profile.camera.roll),
            ("punch", profile.camera.punch),
        ] {
            let b = num(camera, key);
            if !close(a, b) {
                errors.push(format!("{tag}: camera.{key} {a} vs {b}"));
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors[..errors.len().min(40)].join("\n"));
}
