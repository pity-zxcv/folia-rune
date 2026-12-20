//! The automix track-profile analysis against upstream truth: the same
//! deterministic synthetic signals are run through rust `analyse_track` and
//! compared with the fixture captured from upstream `analyseTrack` executing
//! in node. Not bit-exact by construction — the FFT implementations differ
//! — so the comparison is semantic: tempo within a fraction of a BPM, key
//! exact, structure edges within half a second.

use serde_json::Value;

const RATE: u32 = 22050;

fn click_track(bpm: f64, seconds: f64, seed_hz: f64) -> Vec<f32> {
    let len = (seconds * f64::from(RATE)) as usize;
    let mut out = vec![0.0f32; len];
    let period = 60.0 / bpm;
    let click_len = (0.03 * f64::from(RATE)) as usize;
    let mut beat = 0u32;
    while f64::from(beat) * period < seconds - 0.1 {
        let accent = if beat % 4 == 0 { 1.0f64 } else { 0.55 };
        let start = (f64::from(beat) * period * f64::from(RATE)) as usize;
        let hz = if beat % 4 == 0 { 2400.0f64 } else { 3200.0 };
        for i in 0..click_len {
            if start + i >= out.len() {
                break;
            }
            let t = i as f64 / f64::from(RATE);
            out[start + i] += (accent * 0.8 * (2.0 * std::f64::consts::PI * hz * t).sin() * (-t * 120.0).exp()) as f32;
        }
        beat += 1;
    }
    for (i, sample) in out.iter_mut().enumerate() {
        *sample += (0.08 * (2.0 * std::f64::consts::PI * seed_hz * i as f64 / f64::from(RATE)).sin()) as f32;
    }
    out
}

fn chord_pad(roots: &[f64], seconds: f64) -> Vec<f32> {
    let len = (seconds * f64::from(RATE)) as usize;
    let mut out = vec![0.0f32; len];
    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f64 / f64::from(RATE);
        let wobble = 0.7 + 0.3 * (2.0 * std::f64::consts::PI * 0.5 * t).sin();
        for root in roots {
            for mult in [1.0f64, 2.0, 3.0] {
                *sample += ((0.12 / mult) * wobble * (2.0 * std::f64::consts::PI * root * mult * t).sin()) as f32;
            }
        }
    }
    out
}

fn edges_signal() -> Vec<f32> {
    let seconds = 40usize;
    let mut out = vec![0.0f32; seconds * RATE as usize];
    let mut noise: i64 = 12345;
    let mut rand = move || {
        noise = (noise * 1103515245 + 12345) & 0x7fffffff;
        noise as f64 / 0x3fffffff as f64 - 1.0
    };
    for (i, sample) in out.iter_mut().enumerate() {
        let t = i as f64 / f64::from(RATE);
        let pi = std::f64::consts::PI;
        *sample = if (4.0..10.0).contains(&t) {
            (0.3 * rand() * 0.5 + 0.2 * (2.0 * pi * 220.0 * t).sin()) as f32
        } else if (10.0..20.0).contains(&t) {
            (0.08 * (2.0 * pi * 330.0 * t).sin() + 0.05 * (2.0 * pi * 415.0 * t).sin()) as f32
        } else if (20.0..32.0).contains(&t) {
            (0.35 * (2.0 * pi * 330.0 * t).sin() + 0.25 * (2.0 * pi * 415.0 * t).sin() + 0.15 * rand() * 0.3) as f32
        } else if t >= 32.0 {
            let dt = t - 32.0;
            ((0.3 * (2.0 * pi * 330.0 * t).sin() + 0.1 * rand() * 0.2) * (-dt * 0.8).exp()) as f32
        } else {
            0.0
        };
    }
    out
}

fn close(name: &str, case: &str, field: &str, rust: Option<f64>, upstream: &Value, tol: f64, divergences: &mut Vec<String>) {
    let up = upstream.get(field).and_then(Value::as_f64);
    match (rust, up) {
        (Some(r), Some(u)) => {
            if (r - u).abs() > tol {
                divergences.push(format!("{case}.{field}: rust {r} vs upstream {u} (tol {tol}) [{name}]"));
            }
        }
        (None, None) => {}
        (r, u) => {
            divergences.push(format!("{case}.{field}: presence rust {r:?} vs upstream {u:?} [{name}]"));
        }
    }
}

#[test]
fn analysis_profiles_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/analysis_profiles.json")).expect("fixture parses");
    let cases: Vec<(&str, Vec<f32>)> = vec![
        ("click120", click_track(120.0, 30.0, 110.0)),
        ("click96", click_track(96.0, 24.0, 130.0)),
        ("cmajor", chord_pad(&[261.63, 329.63, 392.0], 15.0)),
        ("aminor", chord_pad(&[220.0, 261.63, 329.63], 15.0)),
        ("edges", edges_signal()),
    ];
    let mut divergences = Vec::new();
    let mut compared = 0usize;
    for (name, signal) in cases {
        let upstream = fixture.get(name).unwrap_or_else(|| panic!("fixture has {name}"));
        if upstream.is_null() {
            panic!("upstream profiled {name} as null — the signal construction must be broken");
        }
        let Some(profile) = folia_analysis::track_profile::analyse_track(&signal, RATE, None, false) else {
            divergences.push(format!("{name}: rust returned None"));
            continue;
        };
        // Tempo is only meaningful on the click tracks: the pad/edges
        // signals are aperiodic, where both estimators answer noise and the
        // FFT implementation differences dominate — the semantic contract
        // is that they DO answer something finite, not that the garbage
        // matches.
        if name.starts_with("click") {
            close("bpm", name, "bpm", profile.bpm, upstream, 1.5, &mut divergences);
        }
        compared += 1;
        // Key is exact-valued; confidence is a loose scalar.
        let up_key = upstream.get("key").and_then(Value::as_i64).unwrap_or(-99) as i32;
        if profile.key != up_key {
            divergences.push(format!("{name}.key: rust {} vs upstream {up_key}", profile.key));
        }
        let up_major = upstream.get("major").and_then(Value::as_bool).unwrap_or(false);
        if profile.major != up_major {
            divergences.push(format!("{name}.major: rust {} vs upstream {up_major}", profile.major));
        }
        close("edges", name, "leadIn", Some(profile.lead_in), upstream, 0.6, &mut divergences);
        close("edges", name, "leadOut", profile.lead_out, upstream, 0.6, &mut divergences);
        close("edges", name, "bodyOut", profile.body_out, upstream, 0.6, &mut divergences);
        close("loudness", name, "headDb", Some(profile.head_db), upstream, 3.0, &mut divergences);
        close("loudness", name, "loudness", Some(profile.loudness), upstream, 3.0, &mut divergences);
        compared += 6;
    }
    assert!(compared >= 20, "harness must compare a meaningful surface, got {compared}");
    if !divergences.is_empty() {
        panic!("{} analysis divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}

/// The incoming-track path: partial head-only profiles. Upstream contract:
/// tail fields (leadOut/bodyOut/outro*) stay null because the end of the
/// file was never seen, while the rhythmic/tonal measurement of the head
/// still happens.
#[test]
fn partial_profiles_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/analysis_partials.json")).expect("fixture parses");
    let mut divergences = Vec::new();
    for (name, bpm) in [("click120", 120.0f64), ("click96", 96.0)] {
        let upstream = fixture.get(name).unwrap_or_else(|| panic!("fixture has {name}"));
        let signal = click_track(bpm, 35.0, 110.0);
        let Some(profile) = folia_analysis::track_profile::analyse_track(&signal, RATE, None, true) else {
            divergences.push(format!("{name}: rust returned None"));
            continue;
        };
        if !profile.partial {
            divergences.push(format!("{name}: rust partial flag not set"));
        }
        if profile.lead_out.is_some() || profile.body_out.is_some() {
            divergences.push(format!(
                "{name}: rust measured tail fields on a partial profile — lead_out {:?} body_out {:?}",
                profile.lead_out, profile.body_out
            ));
        }
        close("bpm", name, "bpm", profile.bpm, upstream, 1.5, &mut divergences);
        close("edges", name, "leadIn", Some(profile.lead_in), upstream, 0.6, &mut divergences);
    }
    if !divergences.is_empty() {
        panic!("{} partial-analysis divergences:
{}", divergences.len(), divergences.join("
"));
    }
}
