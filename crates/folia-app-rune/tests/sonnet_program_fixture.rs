//! Golden test: `compileSonnetProgram` output dumped from the Electron original running under
//! node (jiti harness), compared bit-for-bit (1e-9 rounded) against the rust port. Covers the
//! render-hints tail extension, the paragraph gap threshold, oversized-draft splitting, the
//! paragraph classifier, shot grouping/kind selection with no-repeat, camera byte extraction,
//! cue construction and transition selection/timing — plus the semantic-segment chain feeding
//! it (word segmentation, sticky punctuation, grapheme timing).

use folia_core::{Line, Word};
use folia_visualizer::styles::sonnet::program::compile;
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
    lines: Vec<LineOut>,
    shots: Vec<ShotOut>,
    transition_out: Option<TransitionOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LineOut {
    render_end_time: f64,
    segments: Vec<SegmentOut>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SegmentOut {
    text: String,
    start_time: f64,
    end_time: f64,
    is_word_like: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ShotOut {
    id: String,
    kind: String,
    start_time: f64,
    end_time: f64,
    line_indices: Vec<usize>,
    cues: Vec<CueOut>,
    camera: CameraOut,
}

#[derive(Deserialize)]
struct CueOut {
    at: f64,
    duration: f64,
    kind: String,
    #[serde(rename = "segmentStart")]
    segment_start: usize,
}

#[derive(Deserialize, Debug)]
struct CameraOut {
    x: f64,
    y: f64,
    zoom: f64,
    rotation: f64,
}

#[derive(Deserialize)]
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
        other => panic!("unknown case {other}"),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 || (a.is_nan() && b.is_nan())
}

fn kind_name(kind: folia_visualizer::styles::sonnet::types::ParagraphKind) -> &'static str {
    use folia_visualizer::styles::sonnet::types::ParagraphKind::*;
    match kind {
        Chorus => "chorus",
        Break => "break",
        Outro => "outro",
        Breath => "breath",
        Lift => "lift",
        Verse => "verse",
    }
}

fn boundary_name(boundary: folia_visualizer::styles::sonnet::types::ParagraphBoundary) -> &'static str {
    use folia_visualizer::styles::sonnet::types::ParagraphBoundary::*;
    match boundary {
        SongStart => "song-start",
        Metadata => "metadata",
        TimeGap => "time-gap",
        LineCap => "line-cap",
        DurationCap => "duration-cap",
    }
}

fn shot_name(kind: folia_visualizer::styles::sonnet::types::ShotKind) -> &'static str {
    use folia_visualizer::styles::sonnet::types::ShotKind::*;
    match kind {
        EditorialColumn => "editorial-column",
        TypeImpact => "type-impact",
        FragmentCollage => "fragment-collage",
        TrackingRibbon => "tracking-ribbon",
        MaskReveal => "mask-reveal",
        PosterBlocks => "poster-blocks",
        QuietTableau => "quiet-tableau",
    }
}

#[test]
fn sonnet_program_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sonnet_program.json")).unwrap();
    let cases: Vec<Case> = serde_json::from_str(&raw).unwrap();
    assert_eq!(cases.len(), 5);
    let mut errors: Vec<String> = Vec::new();
    for case in &cases {
        let lines = inputs(&case.name);
        let program = compile(&lines, &case.seed);
        let expect = &case.program;
        let ctx = |what: &str| format!("{}: {what}", case.name);
        if !close(program.paragraph_gap_threshold, expect.paragraph_gap_threshold) {
            errors.push(ctx(&format!("threshold {} vs {}", program.paragraph_gap_threshold, expect.paragraph_gap_threshold)));
        }
        if program.paragraphs.len() != expect.paragraphs.len() {
            errors.push(ctx(&format!("paragraph count {} vs {}", program.paragraphs.len(), expect.paragraphs.len())));
            continue;
        }
        for (pi, (got, want)) in program.paragraphs.iter().zip(expect.paragraphs.iter()).enumerate() {
            let pctx = |what: String| format!("{} p{pi}: {what}", case.name);
            if kind_name(got.kind) != want.kind {
                errors.push(pctx(format!("kind {} vs {}", kind_name(got.kind), want.kind)));
            }
            if boundary_name(got.boundary) != want.boundary {
                errors.push(pctx(format!("boundary {} vs {}", boundary_name(got.boundary), want.boundary)));
            }
            if !close(got.start_time, want.start_time) || !close(got.end_time, want.end_time) {
                errors.push(pctx(format!("times {}/{} vs {}/{}", got.start_time, got.end_time, want.start_time, want.end_time)));
            }
            if got.lines.len() != want.lines.len() {
                errors.push(pctx(format!("line count {} vs {}", got.lines.len(), want.lines.len())));
                continue;
            }
            for (li, (gline, wline)) in got.lines.iter().zip(want.lines.iter()).enumerate() {
                if !close(gline.render_end_time, wline.render_end_time) {
                    errors.push(pctx(format!("l{li} renderEnd {} vs {}", gline.render_end_time, wline.render_end_time)));
                }
                if gline.segments.len() != wline.segments.len() {
                    errors.push(pctx(format!("l{li} segment count {} vs {}", gline.segments.len(), wline.segments.len())));
                    continue;
                }
                for (si, (gseg, wseg)) in gline.segments.iter().zip(wline.segments.iter()).enumerate() {
                    if gseg.text != wseg.text || gseg.is_word_like != wseg.is_word_like {
                        errors.push(pctx(format!("l{li} s{si} text {:?}/{} vs {:?}/{}", gseg.text, gseg.is_word_like, wseg.text, wseg.is_word_like)));
                    }
                    if !close(gseg.start_time, wseg.start_time) || !close(gseg.end_time, wseg.end_time) {
                        errors.push(pctx(format!("l{li} s{si} times {}/{} vs {}/{}", gseg.start_time, gseg.end_time, wseg.start_time, wseg.end_time)));
                    }
                }
            }
            if got.shots.len() != want.shots.len() {
                errors.push(pctx(format!("shot count {} vs {}", got.shots.len(), want.shots.len())));
                continue;
            }
            for (si, (gshot, wshot)) in got.shots.iter().zip(want.shots.iter()).enumerate() {
                if gshot.id != wshot.id || shot_name(gshot.kind) != wshot.kind {
                    errors.push(pctx(format!("s{si} kind {}/{} vs {}/{}", gshot.id, shot_name(gshot.kind), wshot.id, wshot.kind)));
                }
                if !close(gshot.start_time, wshot.start_time) || !close(gshot.end_time, wshot.end_time) {
                    errors.push(pctx(format!("s{si} times {}/{} vs {}/{}", gshot.start_time, gshot.end_time, wshot.start_time, wshot.end_time)));
                }
                if gshot.line_indices != wshot.line_indices {
                    errors.push(pctx(format!("s{si} indices {:?} vs {:?}", gshot.line_indices, wshot.line_indices)));
                }
                let cam = &gshot.camera;
                if !close(cam.x, wshot.camera.x) || !close(cam.y, wshot.camera.y) || !close(cam.zoom, wshot.camera.zoom) || !close(cam.rotation, wshot.camera.rotation) {
                    errors.push(pctx(format!("s{si} camera {:?} vs {:?}", cam, wshot.camera)));
                }
                if gshot.cues.len() != wshot.cues.len() {
                    errors.push(pctx(format!("s{si} cue count {} vs {}", gshot.cues.len(), wshot.cues.len())));
                } else {
                    for (ci, (gcue, wcue)) in gshot.cues.iter().zip(wshot.cues.iter()).enumerate() {
                        let gkind = match gcue.kind {
                            folia_visualizer::styles::sonnet::types::CueKind::Accent => "accent",
                            folia_visualizer::styles::sonnet::types::CueKind::Enter => "enter",
                            _ => "other",
                        };
                        if gkind != wcue.kind || gcue.segment_start != wcue.segment_start || !close(gcue.at, wcue.at) || !close(gcue.duration, wcue.duration) {
                            errors.push(pctx(format!("s{si} c{ci} cue {}/{}/{}/{} vs {}/{}/{}/{}", gkind, gcue.segment_start, gcue.at, gcue.duration, wcue.kind, wcue.segment_start, wcue.at, wcue.duration)));
                        }
                    }
                }
            }
            match (&got.transition_out, &want.transition_out) {
                (None, None) => {}
                (Some(g), Some(w)) => {
                    if !close(g.start_time, w.start_time) || !close(g.end_time, w.end_time) {
                        errors.push(pctx(format!("transition times {}/{} vs {}/{}", g.start_time, g.end_time, w.start_time, w.end_time)));
                    }
                }
                (g, w) => errors.push(pctx(format!("transition presence {:?} vs {:?}", g.is_some(), w.is_some()))),
            }
        }
    }
    assert!(errors.is_empty(), "{} divergences:
{}", errors.len(), errors.iter().take(30).cloned().collect::<Vec<_>>().join("
"));
}
