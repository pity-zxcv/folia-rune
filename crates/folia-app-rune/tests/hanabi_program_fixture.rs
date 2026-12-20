//! Golden test: `compileHanabiProgram` dumped from the Electron original under node (vitest+jiti)
//! compared against the rust port. Covers paragraph planning (intro/interlude paragraphs,
//! instrumental tiling), shot slicing/bridging (closeTail, splitLongBridges), kind casting with
//! the no-repeat chain, and transition selection/timing.

use folia_core::{Line, Word};
use folia_visualizer::styles::hanabi::program::{Params, compile};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    name: String,
    seed: String,
    program: ProgramOut,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProgramOut {
    duration: f64,
    lyric_end_time: Option<f64>,
    instrumental: bool,
    paragraphs: Vec<ParagraphOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParagraphOut {
    kind: String,
    start_time: f64,
    end_time: f64,
    lyric_end_time: f64,
    line_indices: Vec<usize>,
    shots: Vec<ShotOut>,
    transition_out: Option<TransitionOut>,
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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SliceOut {
    line_index: usize,
    start: Option<usize>,
    end: Option<usize>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct TransitionOut {
    kind: String,
    start_time: f64,
    end_time: f64,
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
            line("副歌が始まるよ", 5.0, 7.5, Some("副歌"), false),
        ],
        "long-gap-transition" => vec![
            line("first part done", 1.0, 2.5, None, false),
            line("after long silence", 9.0, 11.0, None, false),
        ],
        "instrumental" => vec![],
        other => panic!("unknown case {other}"),
    }
}

fn case_seed(case: &Case) -> String {
    case.seed.clone()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn hanabi_program_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_program.json")).unwrap();
    let cases: Vec<Case> = serde_json::from_str(&raw).unwrap();
    assert_eq!(cases.len(), 12);
    let mut errors: Vec<String> = Vec::new();
    for case in &cases {
        let base = case.name.split(':').next().unwrap();
        let lines = inputs(base);
        let program = compile(&lines, &case_seed(case), &folia_visualizer::styles::hanabi::program::DEFAULT_PARAMS, Some(40.0));
        let want = &case.program;
        if !close(program.duration, want.duration) {
            errors.push(format!("{}: duration {} vs {}", case.name, program.duration, want.duration));
        }
        if program.instrumental != want.instrumental {
            errors.push(format!("{}: instrumental mismatch", case.name));
        }
        match (program.lyric_end_time, want.lyric_end_time) {
            (Some(a), Some(b)) if close(a, b) => {}
            (None, None) => {}
            (a, b) => errors.push(format!("{}: lyricEndTime {a:?} vs {b:?}", case.name)),
        }
        if program.paragraphs.len() != want.paragraphs.len() {
            errors.push(format!("{}: paragraph count {} vs {}", case.name, program.paragraphs.len(), want.paragraphs.len()));
            continue;
        }
        for (pi, (got, exp)) in program.paragraphs.iter().zip(&want.paragraphs).enumerate() {
            let tag = format!("{} p{pi}", case.name);
            let kind = format!("{:?}", got.kind).to_lowercase();
            if kind != exp.kind {
                errors.push(format!("{tag}: kind {kind} vs {}", exp.kind));
            }
            for (label, a, b) in [
                ("startTime", got.start_time, exp.start_time),
                ("endTime", got.end_time, exp.end_time),
                ("lyricEndTime", got.lyric_end_time, exp.lyric_end_time),
            ] {
                if !close(a, b) {
                    errors.push(format!("{tag}: {label} {a} vs {b}"));
                }
            }
            if got.line_indices != exp.line_indices {
                errors.push(format!("{tag}: lineIndices {:?} vs {:?}", got.line_indices, exp.line_indices));
            }
            match (&got.transition_out, &exp.transition_out) {
                (Some(g), Some(e)) => {
                    let gk = format!("{:?}", g.kind);
                    let mut snake = String::new();
                    for ch in gk.chars() {
                        if ch.is_uppercase() {
                            if !snake.is_empty() {
                                snake.push('-');
                            }
                            snake.push(ch.to_ascii_lowercase());
                        } else {
                            snake.push(ch);
                        }
                    }
                    if snake != e.kind {
                        errors.push(format!("{tag}: transition kind {snake} vs {}", e.kind));
                    }
                    if !close(g.start_time, e.start_time) || !close(g.end_time, e.end_time) {
                        errors.push(format!("{tag}: transition times {}..{} vs {}..{}", g.start_time, g.end_time, e.start_time, e.end_time));
                    }
                }
                (None, None) => {}
                (g, e) => errors.push(format!("{tag}: transitionOut presence {g:?} vs {e:?}")),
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
                if g.kind != e.kind {
                    errors.push(format!("{stag}: kind {} vs {}", g.kind, e.kind));
                }
                if g.is_bridge != e.is_bridge {
                    errors.push(format!("{stag}: isBridge mismatch"));
                }
                for (label, a, b) in [
                    ("startTime", g.start_time, e.start_time),
                    ("endTime", g.end_time, e.end_time),
                    ("lyricEndTime", g.lyric_end_time, e.lyric_end_time),
                ] {
                    if !close(a, b) {
                        errors.push(format!("{stag}: {label} {a} vs {b}"));
                    }
                }
                if g.slices.len() != e.slices.len() {
                    errors.push(format!("{stag}: slice count {} vs {}", g.slices.len(), e.slices.len()));
                    continue;
                }
                for (g2, e2) in g.slices.iter().zip(&e.slices) {
                    if g2.line_index != e2.line_index {
                        errors.push(format!("{stag}: slice lineIndex {} vs {}", g2.line_index, e2.line_index));
                    }
                    if let (Some(es), Some(ee)) = (e2.start, e2.end) {
                        if g2.start_offset != es || g2.end_offset != ee {
                            errors.push(format!("{stag}: slice offsets {}..{} vs {}..{}", g2.start_offset, g2.end_offset, es, ee));
                        }
                    }
                }
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:
{}", errors.len(), errors[..errors.len().min(30)].join("
"));
}
