//! Golden test: lumiere profile static data — upstream LUMIERE_PROFILES scene params
//! (fixtures/lumiere_profiles.json) vs the rust port's constant tables.

use folia_visualizer::styles::lumiere::profiles::PROFILES;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn check(diffs: &mut Vec<String>, path: &str, up: f64, rust: f32) {
    if !close(up, rust as f64) {
        diffs.push(format!("{path}: {up} vs {rust}"));
    }
}

#[test]
fn lumiere_profiles_match_upstream() {
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/lumiere_profiles.json")).unwrap()
    ).unwrap();
    let entries = fixture.as_array().unwrap();
    let mut report: Vec<String> = Vec::new();
    let mut clean = 0usize;
    for profile in PROFILES {
        let Some(up) = entries.iter().find(|e| e["kind"].as_str() == Some(profile.kind)) else {
            report.push(format!("{}: missing in fixture", profile.kind));
            continue;
        };
        let mut diffs: Vec<String> = Vec::new();
        let m = &up["motes"];
        check(&mut diffs, "motes.count", num(m.get("count")), profile.mote_count as f32);
        check(&mut diffs, "motes.sizeMin", num(m.get("sizeMin")), profile.mote_size[0]);
        check(&mut diffs, "motes.sizeMax", num(m.get("sizeMax")), profile.mote_size[1]);
        check(&mut diffs, "motes.driftX", num(m.get("driftX")), profile.mote_drift[0]);
        check(&mut diffs, "motes.driftY", num(m.get("driftY")), profile.mote_drift[1]);
        check(&mut diffs, "motes.swirl", num(m.get("swirl")), profile.mote_swirl);
        check(&mut diffs, "motes.swirlPeriod", num(m.get("swirlPeriod")), profile.mote_period);
        check(&mut diffs, "motes.twinkle", num(m.get("twinkle")), profile.mote_twinkle);
        check(&mut diffs, "motes.ambient", num(m.get("ambient")), profile.mote_ambient);
        check(&mut diffs, "motes.gain", num(m.get("gain")), profile.mote_gain);
        if up.get("front").is_some() {
            let f = &up["front"];
            check(&mut diffs, "front.count", num(f.get("count")), profile.front_count as f32);
            check(&mut diffs, "front.sizeMin", num(f.get("sizeMin")), profile.front_size[0]);
            check(&mut diffs, "front.sizeMax", num(f.get("sizeMax")), profile.front_size[1]);
            check(&mut diffs, "front.driftX", num(f.get("driftX")), profile.front_drift[0]);
            check(&mut diffs, "front.driftY", num(f.get("driftY")), profile.front_drift[1]);
            check(&mut diffs, "front.swirl", num(f.get("swirl")), profile.front_swirl);
            check(&mut diffs, "front.swirlPeriod", num(f.get("swirlPeriod")), profile.front_period);
            check(&mut diffs, "front.twinkle", num(f.get("twinkle")), profile.front_twinkle);
            check(&mut diffs, "front.ambient", num(f.get("ambient")), profile.front_ambient);
            check(&mut diffs, "front.gain", num(f.get("gain")), profile.front_gain);
        }
        let r = &up["region"];
        check(&mut diffs, "region.cx", num(r.get("cx")), profile.region_cx);
        check(&mut diffs, "region.cy", num(r.get("cy")), profile.region_cy);
        check(&mut diffs, "region.w", num(r.get("w")), profile.region_w);
        check(&mut diffs, "region.h", num(r.get("h")), profile.region_h);
        check(&mut diffs, "heroSize", num(up.get("heroSize")), profile.hero);
        let c = &up["camera"];
        check(&mut diffs, "camera.push", num(c.get("push")), profile.camera_push);
        check(&mut diffs, "camera.driftX", num(c.get("driftX")), profile.camera_drift[0]);
        check(&mut diffs, "camera.driftY", num(c.get("driftY")), profile.camera_drift[1]);
        let d = &up["decay"];
        check(&mut diffs, "decay.strength", num(d.get("strength")), profile.decay);
        check(&mut diffs, "decay.delay", num(d.get("delay")), profile.decay_delay);
        if up.get("starfall").map(|v| !v.is_null()).unwrap_or(false) {
            let sf = &up["starfall"];
            check(&mut diffs, "starfall.stars", num(sf.get("stars")), profile.star_count as f32);
            check(&mut diffs, "starfall.opening", num(sf.get("opening")), profile.star_opening);
            check(&mut diffs, "starfall.rain", num(sf.get("rain")), profile.rain as f32);
            check(&mut diffs, "starfall.rainSpeed", num(sf.get("rainSpeed")), profile.rain_speed);
            check(&mut diffs, "starfall.rainSpread", num(sf.get("rainSpread")), profile.rain_spread);
            check(&mut diffs, "starfall.brightness", num(sf.get("brightness")), profile.star_brightness);
        }
        // strings + burst
        let typo = match profile.typography {
            folia_visualizer::styles::lumiere::profiles::Type::Horizontal => "horizontal",
            folia_visualizer::styles::lumiere::profiles::Type::Vertical => "vertical",
            folia_visualizer::styles::lumiere::profiles::Type::Crossed => "crossed",
        };
        if up["typography"].as_str() != Some(typo) {
            diffs.push(format!("typography: {:?} vs {typo}", up["typography"].as_str()));
        }
        let mood = match profile.mood {
            folia_visualizer::styles::lumiere::profiles::Mood::Quiet => "quiet",
            folia_visualizer::styles::lumiere::profiles::Mood::Neutral => "neutral",
            folia_visualizer::styles::lumiere::profiles::Mood::Loud => "loud",
        };
        if up["mood"].as_str() != Some(mood) {
            diffs.push(format!("mood: {:?} vs {mood}", up["mood"].as_str()));
        }
        if up["family"].as_str() != Some(profile.family) {
            diffs.push(format!("family: {:?} vs {}", up["family"].as_str(), profile.family));
        }
        if let Some(b) = up.get("burst").filter(|b| b.is_object()) {
            let mode = match b["mode"].as_str().unwrap_or("") {
                "sung" => 1u8,
                "sweep" => 2u8,
                other => { diffs.push(format!("burst.mode unknown {other}")); 0 }
            };
            if profile.burst_mode != mode {
                diffs.push(format!("burst.mode: {mode} vs {}", profile.burst_mode));
            }
            check(&mut diffs, "burst.density", num(b.get("density")), profile.burst);
            check(&mut diffs, "burst.every", num(b.get("every")), profile.burst_every as f32);
            check(&mut diffs, "burst.offset", num(b.get("offset")), profile.burst_offset as f32);
            check(&mut diffs, "burst.size", num(b.get("size")), profile.burst_size);
            for (j, tc) in b["tint"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                check(&mut diffs, "burst.tint", num(Some(tc)), profile.burst_tint.get(j).copied().unwrap_or(f32::NAN));
            }
        } else if profile.burst_mode != 0 {
            diffs.push(format!("burst: absent upstream but rust mode {}", profile.burst_mode));
        }
        if diffs.is_empty() {
            clean += 1;
        } else {
            report.push(format!("{}: {} diffs — {}", profile.kind, diffs.len(), diffs.join("; ")));
        }
    }
    eprintln!("clean profiles: {clean}/{}", PROFILES.len());
    for line in report.iter().take(40) {
        eprintln!("  {line}");
    }
    assert!(report.is_empty(), "{} profiles diverge", report.len());
}
