//! Golden test: hanabi scene frames (layer stacking through transitions) and chorus
//! bloom (span merging, weight ramps, strength), dumped from the Electron original.

use folia_core::Line;
use folia_visualizer::styles::hanabi::bloom::{chorus_spans, chorus_weight, screen_bloom_strength};
use folia_visualizer::styles::hanabi::program::{Paragraph, Program, Transition};
use folia_visualizer::styles::hanabi::scene_frames::resolve_scene_frames;
use folia_visualizer::styles::hanabi::transitions::TransitionKind;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn kind_of(s: &str) -> TransitionKind {
    match s {
        "ascend" => TransitionKind::Ascend,
        "flash" => TransitionKind::Flash,
        "bloom" => TransitionKind::Bloom,
        other => panic!("unknown kind {other}"),
    }
}

fn program_of(v: &Value) -> Program {
    Program {
        seed: "fixture".into(),
        instrumental: false,
        duration: 30.0,
        lyric_end_time: Some(30.0),
        chorus: Vec::new(),
        paragraphs: v["paragraphs"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, p)| Paragraph {
                id: format!("p{i}"),
                index: i,
                kind: folia_lyrics::ParagraphKind::Verse,
                start_time: num(p, "startTime"),
                end_time: num(p, "endTime"),
                lyric_end_time: num(p, "endTime"),
                line_indices: vec![],
                shots: vec![],
                transition_out: if p["transitionOut"].is_null() {
                    None
                } else {
                    Some(Transition {
                        kind: kind_of(p["transitionOut"]["kind"].as_str().unwrap()),
                        start_time: num(&p["transitionOut"], "startTime"),
                        end_time: num(&p["transitionOut"], "endTime"),
                    })
                },
            })
            .collect(),
    }
}

#[test]
fn hanabi_frames_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_frames.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    for case in fixture["frames"].as_array().unwrap() {
        let program = program_of(&case["program"]);
        let enabled = case["enabled"].as_bool().unwrap();
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let t = num(sample, "t");
            let frames = resolve_scene_frames(&program, t, enabled);
            let up = &sample["result"];
            let label = format!("frames/en{enabled}/t{t}");
            if frames.active_index as i64 != up["activeIndex"].as_i64().unwrap() {
                errors.push(format!("{label}.activeIndex: rust {} vs upstream {}", frames.active_index, up["activeIndex"]));
            }
            let ulayers = up["layers"].as_array().unwrap();
            if frames.layers.len() != ulayers.len() {
                errors.push(format!("{label}: layer count {} vs upstream {}", frames.layers.len(), ulayers.len()));
                continue;
            }
            for (li, (layer, ulayer)) in frames.layers.iter().zip(ulayers.iter()).enumerate() {
                if layer.index as u64 != ulayer["index"].as_u64().unwrap() {
                    errors.push(format!("{label} layer{li}.index: rust {} vs upstream {}", layer.index, ulayer["index"]));
                }
                for (key, rv) in
                    [("alpha", layer.frame.alpha), ("scale", layer.frame.scale), ("blur", layer.frame.blur), ("y", layer.frame.y), ("rotation", layer.frame.rotation)]
                {
                    let uv = num(ulayer, key);
                    if !close(rv, uv) {
                        errors.push(format!("{label} layer{li}.{key}: rust {rv} vs upstream {uv}"));
                    }
                }
            }
        }
    }

    // Chorus spans + weights.
    for case in fixture["chorus"].as_array().unwrap() {
        let lines: Vec<Line> = case["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| Line {
                start: num(l, "startTime"),
                end: num(l, "endTime"),
                is_chorus: l["isChorus"].as_bool().unwrap(),
                ..Default::default()
            })
            .collect();
        let spans = chorus_spans(&lines);
        let usspans = case["spans"].as_array().unwrap();
        if spans.len() != usspans.len() {
            errors.push(format!("chorus: span count {} vs upstream {}", spans.len(), usspans.len()));
        } else {
            for (si, (span, uspan)) in spans.iter().zip(usspans.iter()).enumerate() {
                compared += 1;
                if !close(span.start_time, num(uspan, "startTime")) || !close(span.end_time, num(uspan, "endTime")) {
                    errors.push(format!("chorus span{si}: rust ({}, {}) vs upstream ({}, {})", span.start_time, span.end_time, num(uspan, "startTime"), num(uspan, "endTime")));
                }
            }
        }
        for sample in case["weights"].as_array().unwrap() {
            compared += 1;
            let w = chorus_weight(&spans, num(sample, "t"));
            let uw = num(sample, "weight");
            if !close(w, uw) {
                errors.push(format!("chorus weight@{}: rust {w} vs upstream {uw}", num(sample, "t")));
            }
        }
    }

    // Bloom strength.
    for case in fixture["bloom"].as_array().unwrap() {
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let strength = screen_bloom_strength(num(case, "bloom"), num(case, "chorusBloom"), num(sample, "weight"));
            let us = num(sample, "strength");
            if !close(strength, us) {
                errors.push(format!("bloom b{}/cb{} w{}: rust {strength} vs upstream {us}", num(case, "bloom"), num(case, "chorusBloom"), num(sample, "weight")));
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} samples:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("hanabi frames: {} samples, zero divergence", compared);
}
