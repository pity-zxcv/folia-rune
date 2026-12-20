//! Golden test: sonnetMotion.ts dumped from the Electron original under node (jiti harness),
//! compared bit-for-bit (1e-9) against the rust port — bezier/easing solvers, per-kind shot
//! motion frames, camera breath, breath ramp, timeline shake, focus weights, path progress.

use folia_visualizer::styles::sonnet::motion::{
    breath_weight, camera_breath, ease_elastic_out, ease_expo_out, focus_weights, resolve_cubic_bezier,
    shot_motion_frame, shot_path_progress, timeline_shake,
};
use folia_visualizer::styles::sonnet::types::ShotKind;
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    bezier: Vec<f64>,
    expo: Vec<f64>,
    elastic: Vec<f64>,
    motion: Vec<MotionOut>,
    breath: Vec<MotionOut>,
    #[serde(rename = "breathWeight")]
    breath_weight: Vec<f64>,
    shake: Vec<ShakeOut>,
    #[serde(rename = "focusWeights")]
    focus_weights: Vec<Vec<f64>>,
    #[serde(rename = "pathProgress")]
    path_progress: Vec<PathOut>,
}

#[derive(Deserialize)]
struct MotionOut {
    kind: Option<String>,
    p: Option<f64>,
    t: Option<f64>,
    x: f64,
    y: f64,
    scale: f64,
    rotation: f64,
}

#[derive(Deserialize)]
struct ShakeOut {
    x: f64,
    y: f64,
    rotation: f64,
}

#[derive(Deserialize)]
struct PathOut {
    kind: String,
    p: f64,
    v: f64,
}

fn kind(name: &str) -> ShotKind {
    match name {
        "editorial-column" => ShotKind::EditorialColumn,
        "type-impact" => ShotKind::TypeImpact,
        "fragment-collage" => ShotKind::FragmentCollage,
        "tracking-ribbon" => ShotKind::TrackingRibbon,
        "mask-reveal" => ShotKind::MaskReveal,
        "poster-blocks" => ShotKind::PosterBlocks,
        "quiet-tableau" => ShotKind::QuietTableau,
        other => panic!("unknown kind {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn sonnet_motion_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_motion.json")).unwrap();
    let fx: Fixture = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    for (i, v) in [0.0, 0.1, 0.25, 0.5, 0.77, 0.999, 1.0].iter().enumerate() {
        let got = resolve_cubic_bezier(0.65, 0.0, 0.35, 1.0, *v);
        if !close(got, fx.bezier[i]) {
            errors.push(format!("bezier({v}) {got} vs {}", fx.bezier[i]));
        }
    }
    for (i, v) in [0.0, 0.13, 0.5, 0.9, 1.0].iter().enumerate() {
        if !close(ease_expo_out(*v), fx.expo[i]) {
            errors.push(format!("expo({v}) {} vs {}", ease_expo_out(*v), fx.expo[i]));
        }
        if !close(ease_elastic_out(*v), fx.elastic[i]) {
            errors.push(format!("elastic({v}) {} vs {}", ease_elastic_out(*v), fx.elastic[i]));
        }
    }
    for m in &fx.motion {
        let got = shot_motion_frame(kind(m.kind.as_deref().unwrap()), m.p.unwrap());
        if !close(got.x, m.x) || !close(got.y, m.y) || !close(got.scale, m.scale) || !close(got.rotation, m.rotation) {
            errors.push(format!("motion {}@{:?} ({},{},{},{}) vs ({},{},{},{})", m.kind.as_deref().unwrap(), m.p, got.x, got.y, got.scale, got.rotation, m.x, m.y, m.scale, m.rotation));
        }
    }
    for b in &fx.breath {
        let got = camera_breath(b.t.unwrap(), 0.3);
        if !close(got.x, b.x) || !close(got.y, b.y) || !close(got.scale, b.scale) || !close(got.rotation, b.rotation) {
            errors.push(format!("breath t={} ({},{},{},{}) vs ({},{},{},{})", b.t.unwrap(), got.x, got.y, got.scale, got.rotation, b.x, b.y, b.scale, b.rotation));
        }
    }
    for (i, t) in [0.0, 0.6, 1.2, 2.0].iter().enumerate() {
        let got = breath_weight(*t, 1.0, 1.2);
        if !close(got, fx.breath_weight[i]) {
            errors.push(format!("breathWeight({t}) {got} vs {}", fx.breath_weight[i]));
        }
    }
    for (i, t) in [0.0, 0.37, 1.1].iter().enumerate() {
        let (x, y, r) = timeline_shake(*t, 0.8);
        let want = &fx.shake[i];
        if !close(x, want.x) || !close(y, want.y) || !close(r, want.rotation) {
            errors.push(format!("shake({t}) ({x},{y},{r}) vs ({},{},{})", want.x, want.y, want.rotation));
        }
    }
    let ranges = [(0.0, 2.0), (2.0, 4.0)];
    for (i, t) in [0.0, 1.5, 3.0].iter().enumerate() {
        let got = focus_weights(&ranges, *t, 0.5);
        if got.len() != fx.focus_weights[i].len() || got.iter().zip(fx.focus_weights[i].iter()).any(|(a, b)| !close(*a, *b)) {
            errors.push(format!("focusWeights({t}) {:?} vs {:?}", got, fx.focus_weights[i]));
        }
    }
    for p in &fx.path_progress {
        let got = shot_path_progress(kind(&p.kind), p.p);
        if !close(got, p.v) {
            errors.push(format!("pathProgress {}@{} {} vs {}", p.kind, p.p, got, p.v));
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.join("\n"));
}
