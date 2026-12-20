//! The smart transition planner against upstream truth: synthetic
//! TransitionTrack pairs through rust `plan_transition` vs the fixture
//! captured from upstream `planTransition` executing in node. Pure
//! arithmetic on identical inputs — the comparison is exact for enums and
//! reason strings, and near-exact (1e-9) for the float fields.

use folia_player::automix::chooser::{KeyRelation, TransitionStyle};
use folia_player::automix::musical_time::TempoRelation;
use folia_player::automix::planner::{TransitionKind, TransitionTrack, plan_transition};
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

fn partial(over: impl Fn(&mut TrackProfile)) -> TrackProfile {
    full(|profile| {
        profile.partial = true;
        profile.lead_out = None;
        profile.body_out = None;
        profile.ends_hot = None;
        profile.outro_slope = None;
        profile.outro_bpm = None;
        profile.outro_tone = None;
        profile.tail_db = None;
        profile.outro_key = None;
        profile.program_loudness = None;
        profile.peak = None;
        over(profile);
    })
}

fn track(duration: f64, profile: Option<TrackProfile>, has_lyrics: bool, lyric_last_sung: Option<f64>) -> TransitionTrack {
    let mut track = TransitionTrack::new(duration, profile);
    track.has_lyrics = has_lyrics;
    track.lyric_last_sung = lyric_last_sung;
    track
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

struct Case {
    from: TransitionTrack,
    to: TransitionTrack,
    bpm: Option<f64>,
    at: f64,
}

#[allow(clippy::too_many_lines)]
fn cases() -> Vec<(&'static str, Case)> {
    let a = || full(|_| {});
    let hot = |p: &mut TrackProfile| {
        p.starts_hot = true;
        p.ends_hot = Some(true);
        p.lead_in = 0.2;
        p.lead_out = Some(1.0);
        p.body_out = Some(0.5);
    };
    vec![
        ("same-tempo-major", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(a()), false, None), bpm: Some(120.0), at: 0.0 }),
        ("tempo-close", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(full(|p| p.bpm = Some(124.0))), false, None), bpm: Some(120.0), at: 0.0 }),
        ("tempo-far", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(full(|p| p.bpm = Some(174.0))), false, None), bpm: Some(120.0), at: 0.0 }),
        ("minor-incoming", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(full(|p| { p.key = 9; p.major = false; })), false, None), bpm: Some(120.0), at: 0.0 }),
        ("no-outgoing-profile", Case { from: track(240.0, None, false, None), to: track(235.0, Some(a()), false, None), bpm: None, at: 0.0 }),
        ("no-either-profile", Case { from: track(240.0, None, false, None), to: track(235.0, None, false, None), bpm: None, at: 0.0 }),
        ("partial-incoming", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(partial(|_| {})), false, None), bpm: Some(120.0), at: 0.0 }),
        ("hot-pair", Case { from: track(240.0, Some(full(hot)), false, None), to: track(235.0, Some(full(hot)), false, None), bpm: Some(120.0), at: 0.0 }),
        ("headless-incoming", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(full(|p| p.lead_in = 0.0)), false, None), bpm: Some(120.0), at: 0.0 }),
        ("late-look", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(a()), false, None), bpm: Some(120.0), at: 235.0 }),
        ("mid-look", Case { from: track(240.0, Some(a()), false, None), to: track(235.0, Some(a()), false, None), bpm: Some(120.0), at: 200.0 }),
        ("with-lyrics", Case { from: track(240.0, Some(a()), true, Some(228.0)), to: track(235.0, Some(a()), false, None), bpm: Some(120.0), at: 0.0 }),
        ("slow-ballad", Case { from: track(240.0, Some(full(|p| p.bpm = Some(70.0))), false, None), to: track(235.0, Some(full(|p| p.bpm = Some(70.0))), false, None), bpm: Some(70.0), at: 0.0 }),
        ("key-clash", Case { from: track(240.0, Some(full(|p| p.key = 0)), false, None), to: track(235.0, Some(full(|p| p.key = 6)), false, None), bpm: Some(120.0), at: 0.0 }),
        ("no-bpm-outgoing", Case { from: track(240.0, Some(full(|p| p.bpm = None)), false, None), to: track(235.0, Some(a()), false, None), bpm: None, at: 0.0 }),
        ("short-track", Case { from: track(30.0, Some(full(|p| p.duration = 30.0)), false, None), to: track(235.0, Some(a()), false, None), bpm: Some(120.0), at: 0.0 }),
    ]
}

fn close(case: &str, field: &str, rust: f64, upstream: &Value, divergences: &mut Vec<String>) {
    let Some(up) = upstream.get(field).and_then(Value::as_f64) else {
        divergences.push(format!("{case}.{field}: upstream missing/non-numeric"));
        return;
    };
    if (rust - up).abs() > 1e-9 {
        divergences.push(format!("{case}.{field}: rust {rust} vs upstream {up}"));
    }
}

#[test]
fn transition_plans_match_upstream() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/automix_plans.json")).expect("fixture parses");
    let mut divergences = Vec::new();
    let mut compared = 0usize;
    for (name, case) in cases() {
        let upstream = fixture.get(name).unwrap_or_else(|| panic!("fixture has {name}"));
        let plan = plan_transition(&case.from, &case.to, case.bpm, case.at);
        let up_kind = upstream.get("kind").and_then(Value::as_str).unwrap_or("");
        let rust_kind = match plan.kind {
            TransitionKind::HardCut => "hardCut",
            TransitionKind::Fade => "fade",
        };
        if rust_kind != up_kind {
            divergences.push(format!("{name}.kind: rust {rust_kind} vs upstream {up_kind}"));
        }
        for (field, rust_name) in [
            ("style", style_name(plan.style)),
            ("relation", relation_name(plan.relation)),
            ("tempo", tempo_name(plan.tempo)),
        ] {
            let up = upstream.get(field).and_then(Value::as_str).unwrap_or("<missing>");
            if rust_name != up {
                divergences.push(format!("{name}.{field}: rust {rust_name} vs upstream {up}"));
            }
            compared += 1;
        }
        close(name, "stretch", plan.stretch, upstream, &mut divergences);
        close(name, "outStart", plan.out_start, upstream, &mut divergences);
        close(name, "inStart", plan.in_start, upstream, &mut divergences);
        close(name, "overlap", plan.overlap, upstream, &mut divergences);
        close(name, "minOverlap", plan.min_overlap, upstream, &mut divergences);
        compared += 5;
        // Reason strings exact — the strongest check: they embed every
        // rounded number the planner computed.
        let up_reason = upstream.get("reason").and_then(Value::as_str).unwrap_or("<missing>");
        if plan.reason != up_reason {
            divergences.push(format!("{name}.reason:\n  rust     {}\n  upstream {}", plan.reason, up_reason));
        }
        compared += 1;
        let up_echo = upstream.get("echoThrow").and_then(Value::as_bool).unwrap_or(false);
        if plan.echo_throw != up_echo {
            divergences.push(format!("{name}.echoThrow: rust {} vs upstream {up_echo}", plan.echo_throw));
        }
        if let Some(tilt) = upstream.get("tiltDb").and_then(Value::as_array) {
            let up: Vec<f64> = tilt.iter().filter_map(Value::as_f64).collect();
            if up.len() == 2 && ((plan.tilt_db[0] - up[0]).abs() > 1e-9 || (plan.tilt_db[1] - up[1]).abs() > 1e-9) {
                divergences.push(format!("{name}.tiltDb: rust {:?} vs upstream {:?}", plan.tilt_db, up));
            }
        }
        compared += 2;
    }
    assert!(compared >= 100, "harness must compare a meaningful surface, got {compared}");
    if !divergences.is_empty() {
        panic!("{} planner divergences:\n{}", divergences.len(), divergences.join("\n"));
    }
}
