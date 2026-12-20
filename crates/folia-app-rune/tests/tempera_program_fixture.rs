//! Golden test: `compileTemperaProgram` dumped from the Electron original under node (vitest+jiti)
//! compared against the rust port. Covers paragraph drafting/gap threshold, shot slicing,
//! bridge shots, kind casting, camera keys, flow angle, seeded screentone decor and transitions.

use folia_core::{Line, Word};
use folia_visualizer::styles::tempera::program::compile;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Case {
    name: String,
    seed: String,
    program: ProgramOut,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgramOut {
    paragraph_gap_threshold: f64,
    paragraphs: Vec<ParagraphOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParagraphOut {
    kind: String,
    boundary: String,
    start_time: f64,
    end_time: f64,
    line_count: usize,
    shots: Vec<ShotOut>,
    transition_out: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShotOut {
    id: String,
    kind: String,
    start_time: f64,
    end_time: f64,
    lyric_end_time: f64,
    is_bridge: bool,
    slices: Vec<SliceOut>,
    camera: CamOut,
    camera_end: CamOut,
    flow_angle: f64,
    decor: DecorOut,
}

#[derive(Deserialize)]
struct CamOut {
    x: f64,
    y: f64,
    zoom: f64,
    rotation: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DecorOut {
    motif: String,
    hatch_angle: f64,
    cross_count: u32,
    scribble_seed: u32,
    fragments: Vec<Value>,
    watermark: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SliceOut {
    line_index: usize,
    segment_start: usize,
    segment_end: usize,
}

fn make_words(text: &str, start: f64, end: f64) -> Vec<Word> {
    let unit = (end - start) / text.chars().count() as f64;
    let mut cursor = 0usize;
    text.split(' ')
        .map(|token| {
            let t0 = start + unit * cursor as f64;
            cursor += token.chars().count();
            let t1 = start + unit * cursor as f64;
            cursor += 1;
            Word { text: token.to_string(), start: t0, end: t1, syllables: None }
        })
        .collect()
}

fn line(text: &str, start: f64, end: f64, song_part: Option<&str>, is_chorus: bool) -> Line {
    Line {
        text: text.to_string(),
        start,
        end,
        words: make_words(text, start, end),
        song_part: song_part.map(str::to_string),
        is_chorus,
        ..Default::default()
    }
}

fn inputs(name: &str) -> Vec<Line> {
    match name {
        "simple-verse" => vec![
            line("hello world again", 1.0, 3.0, None, false),
            line("second line here", 3.5, 5.5, None, false),
            line("third time now", 6.0, 8.0, None, false),
        ],
        "chorus-break-outro" => vec![
            line("quiet breath", 0.5, 2.0, Some("verse"), false),
            line("shout it loud!", 4.0, 6.5, Some("chorus"), true),
            line("shout again now!", 6.8, 9.0, Some("chorus"), true),
            line("softly the end", 12.0, 14.0, Some("outro"), false),
        ],
        "oversized-split" => (0..9)
            .map(|i| line(&format!("line number {i} goes here"), i as f64 * 2.0, i as f64 * 2.0 + 1.5, None, false))
            .collect(),
        "cjk-text" => vec![
            line("夜の街を歩く", 1.0, 3.0, None, false),
            line("副歌が始まるよ、そして続く", 5.0, 7.5, Some("副歌"), false),
        ],
        "long-gap-transition" => vec![
            line("first part done", 1.0, 2.5, None, false),
            line("after long silence", 9.0, 11.0, None, false),
        ],
        "instrumental" => vec![],
        other => panic!("unknown case {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn kebab(camel: &str) -> String {
    let mut out = String::new();
    for ch in camel.chars() {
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

#[test]
fn tempera_program_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_program.json")).unwrap();
    let cases: Vec<Case> = serde_json::from_str(&raw).unwrap();
    assert_eq!(cases.len(), 12);
    let mut errors: Vec<String> = Vec::new();
    for case in &cases {
        let base = case.name.split(':').next().unwrap();
        let lines = inputs(base);
        let program = compile(&lines, &case.seed, false);
        let want = &case.program;
        if !close(program.paragraph_gap_threshold, want.paragraph_gap_threshold) {
            errors.push(format!(
                "{}: gap threshold {} vs {}",
                case.name, program.paragraph_gap_threshold, want.paragraph_gap_threshold
            ));
        }
        if program.paragraphs.len() != want.paragraphs.len() {
            errors.push(format!("{}: paragraph count {} vs {}", case.name, program.paragraphs.len(), want.paragraphs.len()));
            continue;
        }
        for (pi, (got, exp)) in program.paragraphs.iter().zip(&want.paragraphs).enumerate() {
            let tag = format!("{} p{pi}", case.name);
            if kebab(&format!("{:?}", got.kind)) != exp.kind {
                errors.push(format!("{tag}: kind {:?} vs {}", got.kind, exp.kind));
            }
            if kebab(&format!("{:?}", got.boundary)) != exp.boundary {
                errors.push(format!("{tag}: boundary {:?} vs {}", got.boundary, exp.boundary));
            }
            for (label, a, b) in [("startTime", got.start_time, exp.start_time), ("endTime", got.end_time, exp.end_time)] {
                if !close(a, b) {
                    errors.push(format!("{tag}: {label} {a} vs {b}"));
                }
            }
            match (&got.transition_out, &exp.transition_out) {
                (Some(g), Some(e)) => {
                    let ek = e.get("kind").and_then(Value::as_str).unwrap_or("");
                    if kebab(&format!("{:?}", g.kind)) != ek {
                        errors.push(format!("{tag}: transition kind {:?} vs {ek}", g.kind));
                    }
                    let es = e.get("startTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                    let ee = e.get("endTime").and_then(Value::as_f64).unwrap_or(f64::NAN);
                    if !close(g.start_time, es) || !close(g.end_time, ee) {
                        errors.push(format!("{tag}: transition times {}..{} vs {es}..{ee}", g.start_time, g.end_time));
                    }
                }
                (None, None) => {}
                _ => errors.push(format!("{tag}: transitionOut presence mismatch")),
            }
            if got.shots.len() != exp.shots.len() {
                errors.push(format!("{tag}: shot count {} vs {}", got.shots.len(), exp.shots.len()));
                continue;
            }
            for (si, (g, e)) in got.shots.iter().zip(&exp.shots).enumerate() {
                let stag = format!("{tag} s{si}");
                if g.id != e.id {
                    errors.push(format!("{stag}: id {} vs {}", g.id, e.id));
                }
                if kebab(&format!("{:?}", g.kind)) != e.kind {
                    errors.push(format!("{stag}: kind {:?} vs {}", g.kind, e.kind));
                }
                if g.is_bridge != e.is_bridge {
                    errors.push(format!("{stag}: isBridge mismatch"));
                }
                for (label, a, b) in [
                    ("startTime", g.start_time, e.start_time),
                    ("endTime", g.end_time, e.end_time),
                    ("lyricEndTime", g.lyric_end_time, e.lyric_end_time),
                    ("flowAngle", g.flow_angle, e.flow_angle),
                ] {
                    if !close(a, b) {
                        errors.push(format!("{stag}: {label} {a} vs {b}"));
                    }
                }
                for (label, cam, exp_cam) in [("camera", g.camera, &e.camera), ("cameraEnd", g.camera_end, &e.camera_end)] {
                    for (axis, a, b) in [
                        ("x", cam.x, exp_cam.x),
                        ("y", cam.y, exp_cam.y),
                        ("zoom", cam.zoom, exp_cam.zoom),
                        ("rotation", cam.rotation, exp_cam.rotation),
                    ] {
                        if !close(a, b) {
                            errors.push(format!("{stag}: {label}.{axis} {a} vs {b}"));
                        }
                    }
                }
                if g.slices.len() != e.slices.len() {
                    errors.push(format!("{stag}: slice count {} vs {}", g.slices.len(), e.slices.len()));
                } else {
                    for (g2, e2) in g.slices.iter().zip(&e.slices) {
                        if g2.line_index != e2.line_index || g2.segment_start != e2.segment_start || g2.segment_end != e2.segment_end {
                            errors.push(format!(
                                "{stag}: slice {}:{}..{} vs {}:{}..{}",
                                g2.line_index, g2.segment_start, g2.segment_end, e2.line_index, e2.segment_start, e2.segment_end
                            ));
                        }
                    }
                }
                // decor
                if kebab(&format!("{:?}", g.decor.motif)) != e.decor.motif {
                    errors.push(format!("{stag}: decor motif {:?} vs {}", g.decor.motif, e.decor.motif));
                }
                if !close(g.decor.hatch_angle, e.decor.hatch_angle) {
                    errors.push(format!("{stag}: hatchAngle {} vs {}", g.decor.hatch_angle, e.decor.hatch_angle));
                }
                if g.decor.cross_count != e.decor.cross_count {
                    errors.push(format!("{stag}: crossCount {} vs {}", g.decor.cross_count, e.decor.cross_count));
                }
                if g.decor.scribble_seed != e.decor.scribble_seed {
                    errors.push(format!("{stag}: scribbleSeed {} vs {}", g.decor.scribble_seed, e.decor.scribble_seed));
                }
                if g.decor.fragments.len() != e.decor.fragments.len() {
                    errors.push(format!("{stag}: fragment count {} vs {}", g.decor.fragments.len(), e.decor.fragments.len()));
                } else {
                    for (fi, (gf, ef)) in g.decor.fragments.iter().zip(&e.decor.fragments).enumerate() {
                        let ftag = format!("{stag} f{fi}");
                        let echar = ef.get("char").and_then(Value::as_str).unwrap_or("");
                        if gf.char != echar {
                            errors.push(format!("{ftag}: char {:?} vs {echar:?}", gf.char));
                        }
                        for (axis, a) in [("x", gf.x), ("y", gf.y), ("rotation", gf.rotation), ("scale", gf.scale)] {
                            let b = ef.get(axis).and_then(Value::as_f64).unwrap_or(f64::NAN);
                            if !close(a, b) {
                                errors.push(format!("{ftag}: {axis} {a} vs {b}"));
                            }
                        }
                    }
                }
                match (&g.decor.watermark, &e.decor.watermark) {
                    (Some(gw), Some(ew)) => {
                        let etext = ew.get("text").and_then(Value::as_str).unwrap_or("");
                        if gw.text != etext {
                            errors.push(format!("{stag}: watermark text {:?} vs {etext:?}", gw.text));
                        }
                        for (axis, a) in [("x", gw.x), ("y", gw.y), ("rotation", gw.rotation), ("scale", gw.scale)] {
                            let b = ew.get(axis).and_then(Value::as_f64).unwrap_or(f64::NAN);
                            if !close(a, b) {
                                errors.push(format!("{stag}: watermark {axis} {a} vs {b}"));
                            }
                        }
                    }
                    (None, None) => {}
                    _ => errors.push(format!("{stag}: watermark presence mismatch")),
                }
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors[..errors.len().min(30)].join("\n"));
}
