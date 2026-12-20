//! The automix execution layer against upstream truth: chooser, shapeBlend,
//! crossfade/band curves and the misc signal-analysis helpers, fixture-captured
//! from upstream TypeScript executing in node. Enums and reason strings exact,
//! floats at 1e-9 (transcendentals may differ in the last ulp across the two
//! math libraries; nothing here accumulates).

use folia_player::automix::chooser::{BlendShapeRequest, KeyRelation, TransitionStyle, choose_transition_style, shape_blend};
use folia_player::automix::curves::{
    BlendShapeInput, build_band_curves, build_crossfade_curves, crossover_for, plan_blend_shape, tone_tilt,
    trim_for_balance,
};
use folia_player::automix::musical_time::TempoRelation;
use folia_player::automix::profile::{KeyEstimate, TrackProfile};
use serde_json::Value;

fn full(over: impl Fn(&mut TrackProfile)) -> TrackProfile {
    let mut profile = TrackProfile {
        partial: false,
        duration: 240.0,
        lead_in: 1.5,
        vocal_start: Some(12.0),
        section_start: Some(30.0),
        sections: vec![30.0, 60.0, 90.0, 120.0, 150.0, 180.0],
        lead_out: Some(8.0),
        body_out: Some(5.0),
        starts_hot: false,
        ends_hot: Some(false),
        intro_slope: 0.4,
        outro_slope: Some(-0.5),
        loudness: -14.0,
        program_loudness: Some(-14.0),
        peak: Some(-1.0),
        head_db: -20.0,
        tail_db: Some(-30.0),
        intro_tone: [0.3, 0.4, 0.3],
        outro_tone: Some([0.3, 0.4, 0.3]),
        bpm: Some(120.0),
        outro_bpm: None,
        beat_offset: 0.3,
        downbeat_offset: Some(0.3),
        head_downbeat_offset: Some(0.3),
        beats_per_bar: 4,
        key: 0,
        major: true,
        key_confidence: 0.8,
        intro_key: KeyEstimate { key: 0, major: true, confidence: 0.7 },
        outro_key: Some(KeyEstimate { key: 0, major: true, confidence: 0.7 }),
    };
    over(&mut profile);
    profile
}

fn style_name(style: TransitionStyle) -> &'static str {
    match style {
        TransitionStyle::BeatCut => "beatCut",
        TransitionStyle::BassSwap => "bassSwap",
        TransitionStyle::TailRide => "tailRide",
        TransitionStyle::PlainBlend => "plainBlend",
    }
}

fn relation_name(relation: KeyRelation) -> &'static str {
    match relation {
        KeyRelation::Compatible => "compatible",
        KeyRelation::Adjacent => "adjacent",
        KeyRelation::Neutral => "neutral",
        KeyRelation::Clashing => "clashing",
        KeyRelation::Unknown => "unknown",
    }
}

fn tempo_name(tempo: TempoRelation) -> &'static str {
    match tempo {
        TempoRelation::Locked => "locked",
        TempoRelation::Near => "near",
        TempoRelation::Stretchable => "stretchable",
        TempoRelation::Drifting => "drifting",
        TempoRelation::Far => "far",
        TempoRelation::Unknown => "unknown",
    }
}

fn close(scope: &str, field: &str, rust: f64, up: f64, divergences: &mut Vec<String>) {
    if (rust - up).abs() > 1e-9 {
        divergences.push(format!("{scope}.{field}: rust {rust} vs upstream {up}"));
    }
}

fn close_tol(scope: &str, field: &str, rust: f64, up: f64, tol: f64, divergences: &mut Vec<String>) {
    if (rust - up).abs() > tol {
        divergences.push(format!("{scope}.{field}: rust {rust} vs upstream {up}"));
    }
}

#[test]
fn chooser_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_execution.json")).expect("fixture parses");
    let chooser = fixture.get("chooser").expect("chooser section");
    let a = || full(|_| {});
    let cases: Vec<(&str, Option<TrackProfile>, Option<TrackProfile>)> = vec![
        ("both-null", None, None),
        ("from-only", Some(a()), None),
        ("to-only", None, Some(a())),
        ("locked-compatible", Some(a()), Some(a())),
        ("starts-hot-cut", Some(a()), Some(full(|p| { p.starts_hot = true; p.lead_in = 1.0; }))),
        ("starts-hot-short", Some(a()), Some(full(|p| { p.starts_hot = true; p.lead_in = 0.2; }))),
        ("tempo-far-cut", Some(a()), Some(full(|p| p.bpm = Some(174.0)))),
        ("tempo-far-no-room", Some(a()), Some(full(|p| { p.bpm = Some(174.0); p.lead_in = 0.1; }))),
        ("fade-out", Some(full(|p| p.outro_slope = Some(-3.0))), Some(a())),
        ("ends-hot-false", Some(a()), Some(full(|p| p.lead_in = 4.0))),
        ("ends-hot-false-cold-open", Some(a()), Some(full(|p| { p.lead_in = 0.1; p.starts_hot = false; }))),
        ("key-clash", Some(a()), Some(full(|p| p.key = 6))),
        ("minor-relative", Some(a()), Some(full(|p| { p.key = 9; p.major = false; }))),
        ("outro-bpm-diverges", Some(full(|p| p.outro_bpm = Some(128.0))), Some(full(|p| p.bpm = Some(128.0)))),
        ("no-bpm", Some(full(|p| p.bpm = None)), Some(a())),
        ("energy-step", Some(full(|p| p.tail_db = Some(-8.0))), Some(full(|p| p.head_db = -34.0))),
        ("tone-tilt-bright", Some(full(|p| p.outro_tone = Some([0.2, 0.3, 0.5]))), Some(full(|p| p.intro_tone = [0.5, 0.3, 0.2]))),
        ("partial-from", Some(full(|p| {
            p.partial = true;
            p.ends_hot = None;
            p.outro_slope = None;
            p.tail_db = None;
            p.outro_tone = None;
            p.outro_key = None;
        })), Some(a())),
        ("drifting", Some(a()), Some(full(|p| p.bpm = Some(135.0)))),
        ("stretchable", Some(a()), Some(full(|p| p.bpm = Some(129.0)))),
    ];
    let mut divergences = Vec::new();
    for (name, from, to) in cases {
        let upstream = chooser.get(name).unwrap_or_else(|| panic!("fixture has chooser.{name}"));
        let choice = choose_transition_style(from.as_ref(), to.as_ref());
        let up_style = upstream.get("style").and_then(Value::as_str).unwrap_or("<missing>");
        if style_name(choice.style) != up_style {
            divergences.push(format!("chooser.{name}.style: rust {} vs upstream {up_style}", style_name(choice.style)));
        }
        let up_relation = upstream.get("relation").and_then(Value::as_str).unwrap_or("<missing>");
        if relation_name(choice.relation) != up_relation {
            divergences.push(format!("chooser.{name}.relation: rust {} vs upstream {up_relation}", relation_name(choice.relation)));
        }
        let tempo = upstream.get("tempo").expect("tempo object");
        let up_tempo = tempo.get("relation").and_then(Value::as_str).unwrap_or("<missing>");
        if tempo_name(choice.tempo.relation) != up_tempo {
            divergences.push(format!("chooser.{name}.tempo: rust {} vs upstream {up_tempo}", tempo_name(choice.tempo.relation)));
        }
        close("chooser", &format!("{name}.tempo.stretch"), choice.tempo.stretch, tempo.get("stretch").and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        close("chooser", &format!("{name}.tempo.ratio"), choice.tempo.ratio, tempo.get("ratio").and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        close("chooser", &format!("{name}.lengthScale"), choice.length_scale, upstream.get("lengthScale").and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        if let Some(tilt) = upstream.get("tiltDb").and_then(Value::as_array) {
            let up: Vec<f64> = tilt.iter().filter_map(Value::as_f64).collect();
            if up.len() == 2 {
                close("chooser", &format!("{name}.tiltDb[0]"), choice.tilt_db[0], up[0], &mut divergences);
                close("chooser", &format!("{name}.tiltDb[1]"), choice.tilt_db[1], up[1], &mut divergences);
            }
        }
        let up_echo = upstream.get("echoThrow").and_then(Value::as_bool).unwrap_or(false);
        if choice.echo_throw != up_echo {
            divergences.push(format!("chooser.{name}.echoThrow: rust {} vs upstream {up_echo}", choice.echo_throw));
        }
        let up_reason = upstream.get("reason").and_then(Value::as_str).unwrap_or("<missing>");
        if choice.reason != up_reason {
            divergences.push(format!("chooser.{name}.reason:\n  rust     {}\n  upstream {}", choice.reason, up_reason));
        }
    }
    if !divergences.is_empty() {
        panic!("{} chooser divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}

#[test]
fn shape_blend_matches_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_execution.json")).expect("fixture parses");
    let shape = fixture.get("shape").expect("shape section");
    let case = |style: TransitionStyle, room: f64, overlap: f64, crossover: f64, next: Option<f64>, period: Option<f64>, lead: Option<f64>| BlendShapeRequest {
        style, room, overlap, crossover, next_beat_in: next, period_sec: period, incoming_lead_in: lead,
    };
    let cases: Vec<(&str, BlendShapeRequest)> = vec![
        ("beatcut-grid", case(TransitionStyle::BeatCut, 1.4, 0.04, 0.5, Some(0.3), Some(0.5), Some(1.2))),
        ("beatcut-no-grid", case(TransitionStyle::BeatCut, 1.4, 0.04, 0.5, None, None, Some(1.2))),
        ("beatcut-tight-room", case(TransitionStyle::BeatCut, 0.3, 0.04, 0.5, Some(0.2), Some(0.5), Some(0.2))),
        ("beatcut-no-lead", case(TransitionStyle::BeatCut, 1.4, 0.04, 0.5, Some(0.3), Some(0.5), None)),
        ("bassswap", case(TransitionStyle::BassSwap, 20.0, 12.0, 0.5, None, None, Some(1.5))),
        ("tailride", case(TransitionStyle::TailRide, 30.0, 24.0, 0.4, None, None, Some(1.5))),
        ("plainblend", case(TransitionStyle::PlainBlend, 10.0, 5.0, 0.5, None, None, Some(1.5))),
    ];
    let mut divergences = Vec::new();
    for (name, request) in cases {
        let upstream = shape.get(name).unwrap_or_else(|| panic!("fixture has shape.{name}"));
        let blend = shape_blend(request);
        for (field, rust) in [
            ("hold", blend.hold),
            ("overlap", blend.overlap),
            ("crossover", blend.crossover),
            ("together", blend.together),
        ] {
            close("shape", &format!("{name}.{field}"), rust, upstream.get(field).and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        }
        for (field, rust) in [("shapeBands", blend.shape_bands), ("sweepOut", blend.sweep_out)] {
            let up = upstream.get(field).and_then(Value::as_bool).unwrap_or(false);
            if rust != up {
                divergences.push(format!("shape.{name}.{field}: rust {rust} vs upstream {up}"));
            }
        }
    }
    if !divergences.is_empty() {
        panic!("{} shape divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}

fn compare_arrays(scope: &str, rust: &[f32], upstream: &Value, divergences: &mut Vec<String>) {
    let up: Vec<f64> = upstream.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    if rust.len() != up.len() {
        divergences.push(format!("{scope}: length rust {} vs upstream {}", rust.len(), up.len()));
        return;
    }
    // f32 quantization plus transcendental last-ulp: 1e-6 absolute.
    for (index, (&r, &u)) in rust.iter().zip(up.iter()).enumerate() {
        if (f64::from(r) - u).abs() > 1e-6 {
            divergences.push(format!("{scope}[{index}]: rust {r} vs upstream {u}"));
            return;
        }
    }
}

#[test]
fn curves_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_execution.json")).expect("fixture parses");
    let curves = fixture.get("curves").expect("curves section");
    let cases: Vec<(&str, f64, f64)> = vec![
        ("plain", 0.5, 0.0),
        ("early", 0.35, 0.0),
        ("late-held", 0.55, 0.5),
        ("extreme-low", 0.05, 0.0),
        ("extreme-high", 0.95, 0.8),
        ("over-held", 0.5, 1.0),
    ];
    let mut divergences = Vec::new();
    for (name, crossover, together) in cases {
        let upstream = curves.get(name).unwrap_or_else(|| panic!("fixture has curves.{name}"));
        let rust = build_crossfade_curves(crossover, together, 64);
        compare_arrays(&format!("curves.{name}.out"), &rust.out, upstream.get("out").expect("out"), &mut divergences);
        compare_arrays(&format!("curves.{name}.in"), &rust.incoming, upstream.get("in").expect("in"), &mut divergences);
    }
    if !divergences.is_empty() {
        panic!("{} curve divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}

#[test]
fn band_curves_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_execution.json")).expect("fixture parses");
    let bands = fixture.get("bands").expect("bands section");
    let cases: Vec<(&str, f64, bool, bool, [f64; 2])> = vec![
        ("swap-sweep-tilt", 0.5, true, true, [2.5, -1.5]),
        ("no-flags", 0.5, false, false, [0.0, 0.0]),
        ("swap-only", 0.35, true, false, [0.0, 0.0]),
        ("tilt-clamped", 0.55, true, true, [9.0, -9.0]),
    ];
    let mut divergences = Vec::new();
    for (name, crossover, swap, sweep, tilt) in cases {
        let upstream = bands.get(name).unwrap_or_else(|| panic!("fixture has bands.{name}"));
        let rust = build_band_curves(crossover, swap, sweep, tilt, 64);
        for band in 0..3 {
            compare_arrays(
                &format!("bands.{name}.out[{band}]"),
                &rust.out[band],
                upstream.get("out").and_then(|o| o.get(band)).expect("out band"),
                &mut divergences,
            );
            compare_arrays(
                &format!("bands.{name}.in[{band}]"),
                &rust.incoming[band],
                upstream.get("in").and_then(|o| o.get(band)).expect("in band"),
                &mut divergences,
            );
        }
    }
    if !divergences.is_empty() {
        panic!("{} band divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}

#[test]
fn misc_helpers_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_execution.json")).expect("fixture parses");
    let misc = fixture.get("misc").expect("misc section");
    let mut divergences = Vec::new();

    let tilt = misc.get("toneTilt").expect("toneTilt");
    let tilt_cases: Vec<(&str, Option<[f64; 3]>, Option<[f64; 3]>)> = vec![
        ("bright-to-dull", Some([0.2, 0.3, 0.5]), Some([0.5, 0.3, 0.2])),
        ("equal", Some([0.3, 0.4, 0.3]), Some([0.3, 0.4, 0.3])),
        ("null-out", None, Some([0.3, 0.4, 0.3])),
        ("zero-band", Some([0.3, 0.0, 0.3]), Some([0.3, 0.4, 0.3])),
        ("clamped", Some([0.9, 0.09, 0.01]), Some([0.01, 0.09, 0.9])),
    ];
    for (name, outgoing, incoming) in tilt_cases {
        let up: Vec<f64> = tilt.get(name).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let rust = tone_tilt(outgoing.as_ref(), incoming.as_ref());
        if up.len() == 2 {
            close_tol("misc", &format!("toneTilt.{name}[0]"), rust[0], up[0], 1e-9, &mut divergences);
            close_tol("misc", &format!("toneTilt.{name}[1]"), rust[1], up[1], 1e-9, &mut divergences);
        }
    }

    let cross = misc.get("crossoverFor").expect("crossoverFor");
    for (name, db) in [("null", None), ("hot", Some(-6.0)), ("quiet", Some(-40.0)), ("mid", Some(-20.0))] {
        close("misc", &format!("crossoverFor.{name}"), crossover_for(db), cross.get(name).and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
    }

    let trim = misc.get("trimForBalance").expect("trimForBalance");
    for (name, out_db, in_db) in [("even", -14.0, -14.0), ("step-up", -20.0, -8.0), ("step-down", -8.0, -20.0), ("clamped", -40.0, -2.0)] {
        close("misc", &format!("trimForBalance.{name}"), trim_for_balance(out_db, in_db), trim.get(name).and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
    }

    let blend = misc.get("planBlendShape").expect("planBlendShape");
    for (name, input) in [
        ("no-grid", BlendShapeInput { overlap: 12.0, outgoing_db: Some(-20.0), next_beat_in: None, period_sec: None, min_overlap: 0.8, max_overlap: 25.0 }),
        ("snappable", BlendShapeInput { overlap: 12.0, outgoing_db: Some(-20.0), next_beat_in: Some(0.3), period_sec: Some(0.5), min_overlap: 0.8, max_overlap: 25.0 }),
        ("unsnappable-tight", BlendShapeInput { overlap: 1.0, outgoing_db: Some(-14.0), next_beat_in: Some(0.3), period_sec: Some(2.0), min_overlap: 0.8, max_overlap: 25.0 }),
        ("beat-before-zero", BlendShapeInput { overlap: 12.0, outgoing_db: None, next_beat_in: Some(-4.0), period_sec: Some(0.5), min_overlap: 0.8, max_overlap: 25.0 }),
        ("silent-tail", BlendShapeInput { overlap: 10.0, outgoing_db: Some(-50.0), next_beat_in: Some(0.2), period_sec: Some(0.5), min_overlap: 0.8, max_overlap: 25.0 }),
    ] {
        let entry = blend.get(name).unwrap_or_else(|| panic!("fixture has planBlendShape.{name}"));
        let result = entry.get("result").expect("result");
        let shape = plan_blend_shape(input);
        close("misc", &format!("planBlendShape.{name}.overlap"), shape.overlap, result.get("overlap").and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        close("misc", &format!("planBlendShape.{name}.crossover"), shape.crossover, result.get("crossover").and_then(Value::as_f64).unwrap_or(f64::NAN), &mut divergences);
        let up_snapped = result.get("snappedToBeat").and_then(Value::as_bool).unwrap_or(false);
        if shape.snapped_to_beat != up_snapped {
            divergences.push(format!("misc.planBlendShape.{name}.snappedToBeat: rust {} vs upstream {up_snapped}", shape.snapped_to_beat));
        }
    }

    if !divergences.is_empty() {
        panic!("{} misc divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}
