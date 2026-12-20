//! The stem gesture against upstream truth: synthetic vocal/mix envelopes
//! through findSustain/planVocalExit/lastVocalMoment/singsInWindow/
//! planStemHandover/rise/fall, fixture-captured from upstream stemGesture.ts
//! executing in node. Same deterministic inputs both sides — compared at 1e-4
//! (fixture rounds to 1e-6 and envelopes quantize to f32).

use folia_player::automix::stem_gesture::{
    IncomingHints, VocalExitKind, find_sustain, last_vocal_moment, plan_stem_handover, plan_vocal_exit, rise, fall,
    sings_in_window,
};
use serde_json::Value;

const TOL: f64 = 1e-4;

fn cells(n: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
    (0..n).map(f).collect()
}

fn mix(n: usize) -> Vec<f32> {
    vec![0.5; n]
}

fn scenarios() -> Vec<(&'static str, Vec<f32>, Vec<f32>)> {
    vec![
        ("verse-then-outro", cells(400, |i| if i < 100 { 0.4 + 0.05 * (i as f32).sin() } else { 0.0001 }), mix(400)),
        ("sings-throughout", cells(400, |i| 0.4 + 0.05 * (i as f32 * 0.7).sin()), mix(400)),
        ("bleed-only", cells(400, |i| 0.001 * (1.0 + 0.1 * (i as f32 * 2.3).sin())), mix(400)),
        ("syllables-then-held-note", cells(400, |i| {
            if i >= 260 {
                0.35
            } else if (i / 12) % 2 == 0 {
                0.4
            } else {
                0.0005
            }
        }), mix(400)),
        ("late-rest", cells(400, |i| if (300..320).contains(&i) { 0.0002 } else { 0.4 }), mix(400)),
        ("note-from-mid", cells(400, |i| if i < 200 { 0.0003 } else { 0.38 }), mix(400)),
    ]
}

fn close(scope: &str, rust: f64, upstream: &Value, divergences: &mut Vec<String>) {
    let Some(up) = upstream.as_f64() else {
        divergences.push(format!("{scope}: upstream missing/non-numeric ({upstream})"));
        return;
    };
    if (rust - up).abs() > TOL {
        divergences.push(format!("{scope}: rust {rust} vs upstream {up}"));
    }
}

fn compare_sustain(scope: &str, rust: Option<folia_player::automix::stem_gesture::VocalSustain>, upstream: &Value, divergences: &mut Vec<String>) {
    if upstream.is_null() {
        if rust.is_some() {
            divergences.push(format!("{scope}: rust Some vs upstream null"));
        }
        return;
    }
    let Some(held) = rust else {
        divergences.push(format!("{scope}: rust None vs upstream {upstream}"));
        return;
    };
    close(&format!("{scope}.from"), held.from, upstream.get("from").expect("from"), divergences);
    close(&format!("{scope}.to"), held.to, upstream.get("to").expect("to"), divergences);
    close(&format!("{scope}.holdDb"), held.hold_db, upstream.get("holdDb").expect("holdDb"), divergences);
}

fn compare_exit(scope: &str, rust: &folia_player::automix::stem_gesture::VocalExit, upstream: &Value, divergences: &mut Vec<String>) {
    close(&format!("{scope}.from"), rust.from, upstream.get("from").expect("from"), divergences);
    close(&format!("{scope}.to"), rust.to, upstream.get("to").expect("to"), divergences);
    close(&format!("{scope}.loudDb"), rust.loud_db, upstream.get("loudDb").expect("loudDb"), divergences);
    let up_kind = upstream.get("kind").and_then(Value::as_str).unwrap_or("<missing>");
    let rust_kind = match rust.kind {
        VocalExitKind::Rest => "rest",
        VocalExitKind::Recede => "recede",
        VocalExitKind::Release => "release",
    };
    if rust_kind != up_kind {
        divergences.push(format!("{scope}.kind: rust {rust_kind} vs upstream {up_kind}"));
    }
    compare_sustain(&format!("{scope}.held"), rust.held, upstream.get("held").unwrap_or(&Value::Null), divergences);
}

#[test]
fn stem_gesture_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/stem_gesture.json")).expect("fixture parses");
    let mut divergences = Vec::new();

    for (name, vocals, mixv) in scenarios() {
        if let Some(up) = fixture.get("sustain").and_then(|s| s.get(name)) {
            compare_sustain(&format!("sustain.{name}"), find_sustain(&vocals, &mixv, 0.05), up, &mut divergences);
        }
        if let Some(up) = fixture.get("lastVocal").and_then(|s| s.get(name)) {
            match (last_vocal_moment(&vocals, &mixv, 0.05), up.as_f64()) {
                (Some(rust), Some(up)) if (rust - up).abs() <= TOL => {}
                (None, None) => {}
                (rust, up) => divergences.push(format!("lastVocal.{name}: rust {rust:?} vs upstream {up:?}")),
            }
        }
        if let Some(up) = fixture.get("sings").and_then(|s| s.get(name)).and_then(Value::as_bool) {
            let rust = sings_in_window(&vocals, &mixv);
            if rust != up {
                divergences.push(format!("sings.{name}: rust {rust} vs upstream {up}"));
            }
        }
        for (label, hard_end, recede_from, may_ride) in [("wide", 18.0, 4.0, true), ("tight", 8.0, 1.0, true), ("clash", 18.0, 4.0, false)] {
            let key = format!("{name}|{label}");
            if let Some(up) = fixture.get("exit").and_then(|s| s.get(&key)) {
                compare_exit(&format!("exit.{key}"), &plan_vocal_exit(&vocals, &mixv, hard_end, recede_from, 0.05, may_ride), up, &mut divergences);
            }
        }
    }

    let downbeats = |start: f64, bar: f64, end: f64| -> Vec<f64> {
        let mut beats = Vec::new();
        let mut at = start;
        while at <= end {
            beats.push((at * 1000.0).round() / 1000.0);
            at += bar;
        }
        beats
    };
    let handover_cases: Vec<(&str, f64, Option<f64>, Option<f64>, Vec<f64>, &str, IncomingHints)> = vec![
        ("standard", 14.0, Some(2.0), Some(2.0), downbeats(0.3, 2.0, 14.0), "verse-then-outro", IncomingHints::default()),
        ("no-downbeats", 14.0, Some(2.0), Some(2.0), vec![], "verse-then-outro", IncomingHints::default()),
        ("short-window", 6.5, Some(2.0), Some(2.0), downbeats(0.3, 2.0, 6.5), "syllables-then-held-note", IncomingHints::default()),
        ("no-sing-incoming", 14.0, Some(2.0), Some(2.0), downbeats(0.3, 2.0, 14.0), "verse-then-outro", IncomingHints { keys_clash: false, sings: Some(false) }),
        ("keys-clash", 14.0, Some(2.0), Some(2.0), downbeats(0.3, 2.0, 14.0), "syllables-then-held-note", IncomingHints { keys_clash: true, sings: None }),
        ("no-bars", 14.0, None, None, downbeats(0.3, 2.0, 14.0), "late-rest", IncomingHints::default()),
        ("fast-tempo", 10.0, Some(1.6), Some(1.6), downbeats(0.2, 1.6, 10.0), "note-from-mid", IncomingHints::default()),
    ];
    let scenarios_map: Vec<(&str, Vec<f32>, Vec<f32>)> = scenarios();
    for (name, window, out_bar, in_bar, beats, scenario, hints) in handover_cases {
        let Some(up) = fixture.get("handover").and_then(|s| s.get(name)) else { continue };
        let (_, vocals, mixv) = scenarios_map.iter().find(|(n, ..)| *n == scenario).expect("scenario");
        let plan = plan_stem_handover(window, out_bar, in_bar, &beats, vocals, mixv, &hints, 0.05);
        close(&format!("handover.{name}.swap"), plan.swap, up.get("swap").expect("swap"), &mut divergences);
        close(&format!("handover.{name}.bassAt"), plan.bass_at, up.get("bassAt").expect("bassAt"), &mut divergences);
        close(&format!("handover.{name}.vocalIn"), plan.vocal_in, up.get("vocalIn").expect("vocalIn"), &mut divergences);
        close(&format!("handover.{name}.dueAt"), plan.due_at, up.get("dueAt").expect("dueAt"), &mut divergences);
        compare_exit(&format!("handover.{name}.exit"), &plan.exit, up.get("exit").expect("exit"), &mut divergences);
    }

    for (key, is_rise, from, to, at) in [
        ("rise-mid", true, 2.0, 6.0, 4.0),
        ("rise-before", true, 2.0, 6.0, 1.0),
        ("rise-after", true, 2.0, 6.0, 7.0),
        ("rise-degenerate", true, 3.0, 3.0, 3.0),
        ("fall-mid", false, 2.0, 6.0, 4.0),
        ("fall-before", false, 2.0, 6.0, 1.0),
        ("fall-after", false, 2.0, 6.0, 7.0),
    ] {
        if let Some(up) = fixture.get("shapes").and_then(|s| s.get(key)).and_then(Value::as_f64) {
            let rust = if is_rise { rise(from, to, at) } else { fall(from, to, at) };
            if (rust - up).abs() > TOL {
                divergences.push(format!("shapes.{key}: rust {rust} vs upstream {up}"));
            }
        }
    }

    if !divergences.is_empty() {
        panic!("{} stem gesture divergences:
{}", divergences.len(), divergences.join("
"));
    }
}
