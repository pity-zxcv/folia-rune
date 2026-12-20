// balanceRules fixture comparison — upstream volumeBalance/balanceRules.ts
// executed in node; rust folia_player::balance must match exactly.

use std::fs;
use folia_player::balance::*;

#[test]
fn balance_rules_match_upstream() {
    let fixture: serde_json::Value = serde_json::from_str(&fs::read_to_string("tests/fixtures/balance_rules.json").unwrap()).unwrap();
    let mut failures = Vec::new();

    // chooseBalance cases — inputs reconstructed in the same order as the generator.
    let file = MeasuredLoudness { loudness: -20.0, peak: Some(0.5) };
    let played = MeasuredLoudness { loudness: -10.0, peak: Some(0.9) };
    let profile = MeasuredLoudness { loudness: -30.0, peak: Some(0.1) };
    let silent = MeasuredLoudness { loudness: -90.0, peak: Some(0.0) };
    let choose_inputs: Vec<Inputs> = vec![
        Inputs { file: Some(file), played: Some(played), typical_db: -5.0, ..Default::default() },
        Inputs { played: Some(played), profile: Some(profile), typical_db: -5.0, ..Default::default() },
        Inputs { profile: Some(profile), tag: Some((-6.0, Some(0.8))), typical_db: -5.0, ..Default::default() },
        Inputs { file: Some(silent), played: Some(played), typical_db: -5.0, ..Default::default() },
        Inputs { tag: Some((-6.0, Some(0.8))), typical_db: -5.0, ..Default::default() },
        Inputs { tag: Some((3.0, None)), typical_db: -5.0, ..Default::default() },
        Inputs { head: Some(-8.0), platform_db: Some(-2.0), live: Some(-12.0), typical_db: -5.0, ..Default::default() },
        Inputs { platform_db: Some(-2.0), live: Some(-12.0), typical_db: -5.0, ..Default::default() },
        Inputs { live: Some(-12.0), typical_db: -5.0, ..Default::default() },
        Inputs { typical_db: -4.5, ..Default::default() },
        Inputs { typical_db: -5.0, ..Default::default() },
        Inputs { file: Some(MeasuredLoudness { loudness: -20.0, peak: None }), typical_db: -5.0, ..Default::default() },
        Inputs { file: Some(MeasuredLoudness { loudness: -40.0, peak: Some(0.01) }), typical_db: -5.0, ..Default::default() },
    ];
    for (index, inputs) in choose_inputs.iter().enumerate() {
        let want = &fixture["choose"][index];
        let got = choose_balance(inputs);
        if got.reading.name() != want["reading"].as_str().unwrap() {
            failures.push(format!("choose {index}: reading {} vs upstream {}", got.reading.name(), want["reading"]));
        }
        for (field, value) in [("gainDb", got.gain_db), ("effectiveGainDb", got.effective_gain_db)] {
            let want_value = want[field].as_f64().unwrap();
            if (value - want_value).abs() > 1e-9 {
                failures.push(format!("choose {index}: {field} {value} vs upstream {want_value}"));
            }
        }
        if got.estimated != want["estimated"].as_bool().unwrap() {
            failures.push(format!("choose {index}: estimated {} vs upstream {}", got.estimated, want["estimated"]));
        }
    }

    // typicalGainDb
    let typical_inputs: Vec<Vec<f64>> = vec![
        vec![],
        vec![-3.0],
        vec![-3.0, -5.0],
        vec![-1.0, -9.0, -4.0, -6.0, -2.0],
        vec![-1.0, -9.0, -4.0, -6.0],
        (0..25).map(|i| -(i as f64)).collect(),
        vec![2.0, -4.0, -6.0],
    ];
    for (index, gains) in typical_inputs.iter().enumerate() {
        let want = fixture["typical"][index].as_f64().unwrap();
        let got = typical_gain_db(gains);
        if (got - want).abs() > 1e-9 {
            failures.push(format!("typical {index}: {got} vs upstream {want}"));
        }
    }

    // planBalanceMove
    for entry in fixture["moves"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        let (play_sec, moved, current_db, next_db, blend) = match name {
            "same" => (5.0, false, -3.0, -3.01, false),
            "before-start" => (0.0, false, -3.0, -6.0, false),
            "early-up" => (5.0, false, -6.0, -2.0, false),
            "early-down" => (5.0, false, -2.0, -6.0, false),
            "early-blend" => (5.0, false, -2.0, -6.0, true),
            "late-small-cut" => (20.0, false, -2.0, -4.0, false),
            "late-big-cut" => (20.0, false, -2.0, -6.0, false),
            "late-lift" => (20.0, false, -6.0, -2.0, false),
            "late-blend" => (20.0, false, -2.0, -6.0, true),
            "after-late" => (35.0, false, -2.0, -8.0, false),
            "already-moved" => (5.0, true, -2.0, -6.0, false),
            _ => panic!("unmapped {name}"),
        };
        let got = plan_balance_move(&MoveQuestion { play_sec, moved, current_db, next_db, blend_audible: blend });
        let want = &entry["result"];
        let matches = match (&got, want) {
            (None, serde_json::Value::Null) => true,
            (Some(Move::Set), serde_json::Value::String(s)) => s == "set",
            (Some(Move::Hold), serde_json::Value::String(s)) => s == "hold",
            (Some(Move::Ramp(ramp)), serde_json::Value::Object(map)) => {
                map.get("rampSec").and_then(|v| v.as_f64()) == Some(*ramp)
            }
            _ => false,
        };
        if !matches {
            failures.push(format!("move {name}: {got:?} vs upstream {want}"));
        }
    }

    // whyNotWholePlay
    for entry in fixture["whole"].as_array().unwrap() {
        let name = entry["name"].as_str().unwrap();
        let base = MeteredPlay { loudness: -14.0, peak: 0.9, heard_sec: 200.0, from_sec: 0.0, to_sec: 200.0, broken: None };
        let (play, duration, lead_in, clip) = match name {
            "whole" => (base, 202.0, None, None),
            "seek-broken" => (MeteredPlay { broken: Some(BrokenPlay::Seek), ..base }, 202.0, None, None),
            "gap-broken" => (MeteredPlay { broken: Some(BrokenPlay::Gap), ..base }, 202.0, None, None),
            "clip" => (base, 202.0, None, Some("radio edit".to_owned())),
            "length-unknown" => (base, 0.0, None, None),
            "late-start" => (MeteredPlay { from_sec: 30.0, ..base }, 202.0, None, None),
            "leadin-start" => (MeteredPlay { from_sec: 5.0, ..base }, 202.0, Some(4.0), None),
            "stopped-early" => (MeteredPlay { to_sec: 190.0, ..base }, 202.0, None, None),
            "silence" => (MeteredPlay { loudness: -90.0, ..base }, 202.0, None, None),
            "edge-miss" => (MeteredPlay { to_sec: 200.5, ..base }, 202.0, None, None),
            _ => panic!("unmapped {name}"),
        };
        let got = why_not_whole_play(&play, &WholePlayQuestion { duration, lead_in_sec: lead_in, clip });
        let want = match &entry["result"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) => Some(s.clone()),
            other => panic!("unexpected {other}"),
        };
        if got != want {
            failures.push(format!("whole {name}: {got:?} vs upstream {want:?}"));
        }
    }

    // liftWithinPeak
    for entry in fixture["lift"].as_array().unwrap() {
        let gain = entry["gain"].as_f64().unwrap();
        let peak = entry["peak"].as_f64();
        let want = entry["result"].as_f64().unwrap();
        let got = lift_within_peak(gain, peak);
        if (got - want).abs() > 1e-9 {
            failures.push(format!("lift {gain}/{peak:?}: {got} vs upstream {want}"));
        }
    }

    assert!(failures.is_empty(), "{} divergences:
{}", failures.len(), failures.join("
"));
}
