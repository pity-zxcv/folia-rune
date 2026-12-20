//! Golden test: lumiere light rigs — upstream profiles' resolved beam/fog/glare specs
//! (fixtures/lumiere_rigs.json, aspect 1.6) vs the rust port's constant tables.
//! Shared fields compared bit-for-bit at f32 tolerance; rust Beam carries port
//! extension fields (pulse/tint/gobo/spectrum/reach) not present upstream — those are
//! out of scope here and audited separately.

use folia_visualizer::styles::lumiere::catalog::{glare as runtime_glare, special};
use folia_visualizer::styles::lumiere::profiles::PROFILES;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn num(v: &Value) -> f64 {
    // upstream consumer truth: absent optional numeric fields behave as 0 ((beam.width ?? 0) in rig.ts)
    v.as_f64().unwrap_or(0.0)
}

#[test]
fn lumiere_rigs_match_upstream() {
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/lumiere_rigs.json")).unwrap()
    ).unwrap();
    
    let mut report: Vec<String> = Vec::new();
    let mut clean = 0usize;
    for profile in PROFILES {
        let rig = &fixture[profile.kind];
        if !rig.is_object() {
            report.push(format!("{}: missing in fixture", profile.kind));
            continue;
        }
        let mut diffs: Vec<String> = Vec::new();
        let beams = rig["beams"].as_array().cloned().unwrap_or_default();
        // special() takes precedence over static tables whenever it resolves the kind —
        // same precedence as production beams_for. Seed is FNV-1a(UTF-16) of the fixture
        // rng key 'fixture-song-seed-001:light:{kind}'.
        let seed = match profile.kind {
            "prism-shard" => 1100025640,
            "optics-raytrace" => 668255896,
            "astral-eclipse" => 2838404219,
            _ => 0,
        };
        let (runtime_beams, runtime_len) = special(profile.kind, 1.6, seed).map(|(b, n)| (Some(b), n)).unwrap_or((None, 0));
        let effective_len = if runtime_beams.is_some() { runtime_len } else { profile.beams.len() };
        if beams.len() != effective_len {
            diffs.push(format!("beams len {} vs {}", beams.len(), effective_len));
        }
        for (i, beam) in beams.iter().enumerate() {
            let rb = if let Some(rt) = &runtime_beams {
                let Some(b) = rt.get(i).copied() else { break };
                if i >= runtime_len { break }
                b
            } else {
                let Some(b) = profile.beams.get(i).copied() else { break };
                b
            };
            let rb = &rb;
            let pairs: &[(&str, f32)] = &[
                ("x", rb.x), ("y", rb.y), ("angle", rb.angle), ("spread", rb.spread),
                ("width", rb.width), ("length", rb.length), ("softness", rb.softness),
                ("intensity", rb.intensity), ("streaks", rb.streaks),
                ("streakFreq", rb.streak_freq), ("streakSpeed", rb.streak_speed), ("core", rb.core),
            ];
            for (key, val) in pairs {
                let up = num(beam.get(*key).unwrap_or(&Value::Null));
                if !close(up, *val as f64) {
                    diffs.push(format!("beams[{i}].{key}: {up} vs {val}"));
                }
            }
            if let Some(sway) = beam["sway"].as_object() {
                for (j, key) in ["amplitude", "period", "phase"].iter().enumerate() {
                    let up = num(sway.get(*key).unwrap_or(&Value::Null));
                    if !close(up, rb.sway[j] as f64) {
                        diffs.push(format!("beams[{i}].sway.{key}: {up} vs {}", rb.sway[j]));
                    }
                }
            }
        }
        let fog = &rig["fog"];
        for (key, val) in [
            ("density", profile.fog_density), ("tyndallBase", profile.fog_tyndall), ("scale", profile.fog_scale),
            ("driftX", profile.fog_drift_x), ("driftY", profile.fog_drift_y), ("warp", profile.fog_warp), ("ambient", profile.fog_ambient),
        ] {
            let up = num(fog.get(key).unwrap_or(&Value::Null));
            if !close(up, val as f64) {
                diffs.push(format!("fog.{key}: {up} vs {val}"));
            }
        }
        // Runtime glare truth: catalog::glare resolves aspect/seed-dependent glare for
        // eclipse/raytrace — the static profile.glare is only the fallback.
        let seed = match profile.kind {
            "prism-shard" => 1100025640,
            "optics-raytrace" => 668255896,
            "astral-eclipse" => 2838404219,
            _ => 0,
        };
        let rust_glare = runtime_glare(profile, 1.6, seed);
        let glare = &rig["glare"];
        for (j, key) in ["x", "y", "radius", "intensity", "streak"].iter().enumerate() {
            let up = num(glare.get(*key).unwrap_or(&Value::Null));
            if !close(up, rust_glare[j] as f64) {
                diffs.push(format!("glare.{key}: {up} vs {}", rust_glare[j]));
            }
        }
        if diffs.is_empty() {
            clean += 1;
        } else {
            report.push(format!("{}: {} diffs — {}", profile.kind, diffs.len(), diffs.first().unwrap()));
        }
    }
    eprintln!("clean profiles: {clean}/{}", PROFILES.len());
    for line in report.iter().take(40) {
        eprintln!("  {line}");
    }
    assert!(clean == PROFILES.len(), "{} profiles diverge", PROFILES.len() - clean);
}
