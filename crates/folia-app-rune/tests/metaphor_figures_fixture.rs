//! Golden test: `planMetaphorFigures` output dumped from the Electron original running under
//! node (jiti harness), compared bit-for-bit (1e-9 rounded) against the rust port. Covers the
//! seeded RNG stream, the cell placement and all nineteen procedural figure kinds at once.

// (feature gate removed: folia-app-rune enables style-metaphor)

use folia_visualizer::styles::metaphor::Rng;
use folia_visualizer::styles::metaphor::figures::{Kind, draw_figure, plan_backdrop, plan_figures};
use folia_visualizer::styles::metaphor::shapes::{plan_collisions, write_collisions, write_shapes};
use folia_visualizer::styles::metaphor::program::{Options, compile_program};
use folia_core::{Line, Word};
use folia_visualizer::styles::metaphor::layout::Rect;

#[derive(serde::Deserialize)]
struct Input {
    seed: String,
    bounds: Bounds,
    amount: f64,
    interlude: bool,
    aspect: f64,
}

#[derive(serde::Deserialize)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

#[derive(serde::Deserialize)]
struct ShapeOut {
    shape: f32,
    x: f64,
    y: f64,
    sx: f64,
    sy: f64,
    param: f64,
    born: f64,
    rot: f64,
    ink: f64,
    tone: f64,
    accent: f64,
    #[serde(rename = "ampX")]
    amp_x: f64,
    #[serde(rename = "ampY")]
    amp_y: f64,
    w1: f64,
    w2: f64,
    p1: f64,
    p2: f64,
    parent: i32,
    orbit: f64,
    #[serde(rename = "orbitSpeed")]
    orbit_speed: f64,
    steady: bool,
    pulse: f64,
}

#[derive(serde::Deserialize)]
struct NoteOut {
    text: String,
    x: f64,
    y: f64,
    size: f64,
    rot: f64,
    align: f64,
    born: f64,
}

#[derive(serde::Deserialize)]
struct Case {
    input: Input,
    shapes: Vec<ShapeOut>,
    notes: Vec<NoteOut>,
}

fn close(a: f64, b: f64) -> bool {
    // fixture values are rounded to 1e-9; compare within 2e-9.
    // Infinity serializes as the 1e18 marker in the fixtures.
    let a_inf = a.is_infinite() || a.abs() >= 1e17;
    let b_inf = b.is_infinite() || b.abs() >= 1e17;
    if a_inf || b_inf {
        return a_inf == b_inf && (a.signum() == b.signum() || a == b);
    }
    (a - b).abs() <= 2e-9
}

#[test]
fn plan_figures_matches_electron() {
    let raw = include_str!("fixtures/metaphor_figures.json");
    let cases: Vec<Case> = serde_json::from_str(raw).expect("fixture parses");
    for case in &cases {
        let mut rng = Rng::seeded(&case.input.seed);
        let bounds = Rect { x0: case.input.bounds.x0, y0: case.input.bounds.y0, x1: case.input.bounds.x1, y1: case.input.bounds.y1 };
        let planned = plan_figures(bounds, &mut rng, case.input.amount, case.input.interlude, case.input.aspect);
        assert_eq!(
            planned.shapes.len(),
            case.shapes.len(),
            "shape count for seed {}",
            case.input.seed
        );
        let mut mismatches = 0;
        for (index, (got, want)) in planned.shapes.iter().zip(case.shapes.iter()).enumerate() {
            let bad = !close(got.x, want.x)
                || !close(got.y, want.y)
                || !close(got.sx, want.sx)
                || !close(got.sy, want.sy)
                || !close(got.rot, want.rot)
                || !close(got.born, want.born)
                || !close(got.param, want.param)
                || !close(got.ink, want.ink)
                || !close(got.tone, want.tone)
                || !close(got.accent, want.accent)
                || !close(got.amp_x, want.amp_x)
                || !close(got.amp_y, want.amp_y)
                || !close(got.w1, want.w1)
                || !close(got.w2, want.w2)
                || !close(got.p1, want.p1)
                || !close(got.p2, want.p2)
                || !close(got.orbit, want.orbit)
                || !close(got.orbit_speed, want.orbit_speed)
                || !close(got.pulse, want.pulse)
                || got.parent != want.parent
                || got.steady != want.steady
                || (got.shape - want.shape).abs() > 0.01;
            if bad {
                mismatches += 1;
                if mismatches <= 3 {
                    eprintln!(
                        "seed {} shape {} mismatch: got x={} y={} sx={} sy={} rot={} born={} param={} parent={} shape={} | want x={} y={} sx={} sy={} rot={} born={} param={} parent={} shape={}",
                        case.input.seed, index, got.x, got.y, got.sx, got.sy, got.rot, got.born, got.param, got.parent, got.shape,
                        want.x, want.y, want.sx, want.sy, want.rot, want.born, want.param, want.parent, want.shape
                    );
                }
            }
        }
        assert_eq!(mismatches, 0, "seed {}: {}/{} shapes mismatch", case.input.seed, mismatches, case.shapes.len());
        assert_eq!(planned.notes.len(), case.notes.len(), "note count for seed {}", case.input.seed);
        for (index, (got, want)) in planned.notes.iter().zip(case.notes.iter()).enumerate() {
            assert_eq!(got.text, want.text, "seed {} note {} text", case.input.seed, index);
            assert!(
                close(got.x, want.x) && close(got.y, want.y) && close(got.size, want.size) && close(got.rot, want.rot) && close(got.born, want.born) && close(got.align, want.align),
                "seed {} note {} placement: got ({}, {}, size {}, rot {}, born {}) want ({}, {}, size {}, rot {}, born {})",
                case.input.seed, index, got.x, got.y, got.size, got.rot, got.born, want.x, want.y, want.size, want.rot, want.born
            );
        }
    }
}

#[derive(serde::Deserialize)]
struct KindCase {
    kind: String,
    seed: String,
    toned: bool,
    shapes: Vec<ShapeOut>,
    notes: Vec<NoteOut>,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "orbit" => Kind::Orbit,
        "starmap" => Kind::Starmap,
        "lattice" => Kind::Lattice,
        "cell" => Kind::Cell,
        "molecule" => Kind::Molecule,
        "detector" => Kind::Detector,
        "feynman" => Kind::Feynman,
        "paths" => Kind::Paths,
        "draft" => Kind::Draft,
        "shower" => Kind::Shower,
        "decay" => Kind::Decay,
        "bubble" => Kind::Bubble,
        "spectrum" => Kind::Spectrum,
        "penguin" => Kind::Penguin,
        "box" => Kind::Box,
        "collider" => Kind::Collider,
        "potential" => Kind::Potential,
        "running" => Kind::Running,
        "cherenkov" => Kind::Cherenkov,
        other => panic!("unknown kind {other}"),
    }
}

/// Every one of the nineteen figure kinds, two seeds apiece, plain and toned: the full
/// procedural drawing surface compared bit-for-bit against the Electron original.
#[test]
fn draw_figure_matches_electron() {
    let raw = include_str!("fixtures/metaphor_figure_kinds.json");
    let cases: Vec<KindCase> = serde_json::from_str(raw).expect("fixture parses");
    assert_eq!(cases.len(), 76);
    for case in &cases {
        let mut rng = Rng::seeded(&format!("{}:{}", case.seed, case.kind));
        let drawn = draw_figure(kind_of(&case.kind), &mut rng, 1.5, -0.5, 1.3, 0.2, 0.7, case.toned);
        assert_eq!(
            drawn.shapes.len(),
            case.shapes.len(),
            "{} {} toned={} shape count",
            case.kind, case.seed, case.toned
        );
        let mut mismatches = 0;
        for (index, (got, want)) in drawn.shapes.iter().zip(case.shapes.iter()).enumerate() {
            let bad = !close(got.x, want.x)
                || !close(got.y, want.y)
                || !close(got.sx, want.sx)
                || !close(got.sy, want.sy)
                || !close(got.rot, want.rot)
                || !close(got.born, want.born)
                || !close(got.param, want.param)
                || !close(got.ink, want.ink)
                || !close(got.tone, want.tone)
                || !close(got.accent, want.accent)
                || !close(got.amp_x, want.amp_x)
                || !close(got.amp_y, want.amp_y)
                || got.parent != want.parent
                || got.steady != want.steady
                || (got.shape - want.shape).abs() > 0.01;
            if bad {
                mismatches += 1;
                if mismatches <= 2 {
                    eprintln!(
                        "{} shape {} mismatch: got x={} y={} sx={} sy={} rot={} born={} param={} shape={} | want x={} y={} sx={} sy={} rot={} born={} param={} shape={}",
                        case.kind, index, got.x, got.y, got.sx, got.sy, got.rot, got.born, got.param, got.shape,
                        want.x, want.y, want.sx, want.sy, want.rot, want.born, want.param, want.shape
                    );
                }
            }
        }
        assert_eq!(mismatches, 0, "{} {} toned={}: {} shape mismatches", case.kind, case.seed, case.toned, mismatches);
        if !case.toned {
            assert_eq!(drawn.notes.len(), case.notes.len(), "{} {} note count", case.kind, case.seed);
            for (index, (got, want)) in drawn.notes.iter().zip(case.notes.iter()).enumerate() {
                assert_eq!(got.text, want.text, "{} note {} text", case.kind, index);
                assert!(
                    close(got.x, want.x) && close(got.y, want.y) && close(got.size, want.size) && close(got.rot, want.rot) && close(got.born, want.born) && close(got.align, want.align),
                    "{} note {} placement: got ({}, {}, {}, {}, {}) want ({}, {}, {}, {}, {})",
                    case.kind, index, got.x, got.y, got.size, got.rot, got.born, want.x, want.y, want.size, want.rot, want.born
                );
            }
        } else {
            assert!(drawn.notes.is_empty(), "toned drops notes");
        }
    }
}

#[derive(serde::Deserialize)]
struct BackdropInput {
    seed: String,
    bounds: Bounds,
    amount: f64,
    interlude: bool,
    index: usize,
    time: f64,
}

#[derive(serde::Deserialize)]
struct BackdropCase {
    input: BackdropInput,
    shapes: Vec<ShapeOut>,
    notes: Vec<NoteOut>,
}

#[test]
fn plan_backdrop_matches_electron() {
    let raw = include_str!("fixtures/metaphor_backdrop.json");
    let cases: Vec<BackdropCase> = serde_json::from_str(raw).expect("fixture parses");
    for case in &cases {
        let mut rng = Rng::seeded(&case.input.seed);
        let bounds = Rect {
            x0: case.input.bounds.x0,
            y0: case.input.bounds.y0,
            x1: case.input.bounds.x1,
            y1: case.input.bounds.y1,
        };
        let planned = plan_backdrop(bounds, &mut rng, case.input.amount, case.input.interlude, case.input.index, case.input.time);
        assert_eq!(planned.shapes.len(), case.shapes.len(), "{} shape count", case.input.seed);
        let mut mismatches = 0;
        for (index, (got, want)) in planned.shapes.iter().zip(case.shapes.iter()).enumerate() {
            let bad = !close(got.x, want.x)
                || !close(got.y, want.y)
                || !close(got.sx, want.sx)
                || !close(got.sy, want.sy)
                || !close(got.rot, want.rot)
                || !close(got.born, want.born)
                || !close(got.param, want.param)
                || (got.shape - want.shape).abs() > 0.01;
            if bad {
                mismatches += 1;
                if mismatches <= 2 {
                    eprintln!(
                        "{} shape {} mismatch: got x={} y={} sx={} sy={} rot={} param={} shape={} | want x={} y={} sx={} sy={} rot={} param={} shape={}",
                        case.input.seed, index, got.x, got.y, got.sx, got.sy, got.rot, got.param, got.shape,
                        want.x, want.y, want.sx, want.sy, want.rot, want.param, want.shape
                    );
                }
            }
        }
        assert_eq!(mismatches, 0, "{}: {} backdrop shape mismatches", case.input.seed, mismatches);
        assert_eq!(planned.notes.len(), case.notes.len(), "{} note count", case.input.seed);
        for (index, (got, want)) in planned.notes.iter().zip(case.notes.iter()).enumerate() {
            assert_eq!(got.text, want.text, "{} note {} text", case.input.seed, index);
            assert!(
                close(got.x, want.x) && close(got.y, want.y) && close(got.size, want.size) && close(got.rot, want.rot),
                "{} note {} placement", case.input.seed, index
            );
        }
    }
}

#[derive(serde::Deserialize)]
struct WriteCase {
    time: f64,
    audio: f64,
    flow: f64,
    count: usize,
    floats: Vec<f64>,
}

#[derive(serde::Deserialize)]
struct CollisionPlan {
    time: f64,
    x: f64,
    y: f64,
    angle: f64,
    unit: f64,
}

#[derive(serde::Deserialize)]
struct CollisionFrame {
    time: f64,
    count: usize,
    floats: Vec<f64>,
}

#[derive(serde::Deserialize)]
struct CollisionCases {
    planned: Vec<CollisionPlan>,
    frames: Vec<CollisionFrame>,
}

#[derive(serde::Deserialize)]
struct WriteEval {
    #[serde(rename = "writeCases")]
    write_cases: Vec<WriteCase>,
    #[serde(rename = "collCases")]
    coll_cases: CollisionCases,
}

/// The per-frame instance evaluation: drift, orbits, audio pulse, the born-progress culling,
/// collision approach/impact/fragment math — the exact float stream written to the instance
/// buffer, compared against the Electron original.
#[test]
fn write_evaluation_matches_electron() {
    let raw = include_str!("fixtures/metaphor_write_eval.json");
    let eval: WriteEval = serde_json::from_str(raw).expect("fixture parses");

    let mut rng = Rng::seeded("write-eval");
    let bounds = Rect { x0: -4.0, y0: -1.5, x1: 4.0, y1: 1.5 };
    let planned = plan_figures(bounds, &mut rng, 1.0, false, 1.6);
    for case in &eval.write_cases {
        let mut out = vec![0.0_f32; 1024 * 10];
        let count = write_shapes(&planned.shapes, case.time, case.audio, case.flow, &mut out, f64::INFINITY, 1024 - 384);
        assert_eq!(count, case.count, "write count at t={}", case.time);
        for (index, want) in case.floats.iter().enumerate() {
            let got = out[index] as f64;
            assert!(
                close(got, *want),
                "write t={} float {} (shape {} channel {}): got {} want {}",
                case.time, index, index / 10, index % 10, got, want
            );
        }
    }

    let mut rng2 = Rng::seeded("coll-eval");
    let collisions = plan_collisions(&bounds, &mut rng2, &[5.0, 12.0, 20.0], 1.0, false);
    assert_eq!(collisions.len(), eval.coll_cases.planned.len());
    for (got, want) in collisions.iter().zip(eval.coll_cases.planned.iter()) {
        assert!(
            close(got.time, want.time) && close(got.x, want.x) && close(got.y, want.y) && close(got.angle, want.angle) && close(got.unit, want.unit),
            "collision plan: got ({}, {}, {}, {}, {}) want ({}, {}, {}, {}, {})",
            got.time, got.x, got.y, got.angle, got.unit, want.time, want.x, want.y, want.angle, want.unit
        );
    }
    for frame in &eval.coll_cases.frames {
        let mut out = vec![0.0_f32; 1024 * 10];
        let count = write_collisions(&collisions, frame.time, &mut out, 0);
        assert_eq!(count, frame.count, "collision write count at t={}", frame.time);
        for (index, want) in frame.floats.iter().enumerate() {
            let got = out[index] as f64;
            assert!(
                close(got, *want),
                "collision t={} float {} (shape {} channel {}): got {} want {}",
                frame.time, index, index / 10, index % 10, got, want
            );
        }
    }
}

#[derive(serde::Deserialize)]
struct ShotOut {
    start: f64,
    end: f64,
    kind: String,
    roll: f64,
    #[serde(rename = "offsetX")]
    offset_x: f64,
    #[serde(rename = "offsetY")]
    offset_y: f64,
    invert: bool,
    #[serde(rename = "screenAngle")]
    screen_angle: f64,
    seed: f64,
}

#[derive(serde::Deserialize)]
struct CueOut {
    #[serde(rename = "lineIndex")]
    line_index: i32,
    start: f64,
    end: f64,
    #[serde(rename = "singStart")]
    sing_start: f64,
    #[serde(rename = "singEnd")]
    sing_end: f64,
    composition: String,
    transition: String,
    chorus: bool,
    text: String,
    #[serde(rename = "loop")]
    loop_seconds: f64,
    shots: Vec<ShotOut>,
}

#[derive(serde::Deserialize)]
struct ProgramCase {
    seed: String,
    intensity: String,
    negative: bool,
    cues: Vec<CueOut>,
}

fn word(text: &str, start: f64, end: f64) -> Word {
    Word { text: text.to_owned(), start, end, syllables: None }
}

fn line(text: &str, start: f64, end: f64, words: Vec<Word>, chorus: bool) -> Line {
    Line { text: text.to_owned(), start, end, words, is_chorus: chorus, ..Line::default() }
}

fn test_lines() -> Vec<Line> {
    vec![
        line("hello world tonight", 8.0, 11.5, vec![
            word("hello", 8.0, 8.8), word(" ", 8.8, 8.9), word("world", 8.9, 9.8), word(" ", 9.8, 9.9), word("tonight", 9.9, 11.5),
        ], false),
        line("we are the music", 11.8, 14.0, vec![
            word("we", 11.8, 12.2), word(" ", 12.2, 12.3), word("are", 12.3, 12.7), word(" ", 12.7, 12.8), word("the", 12.8, 13.1), word(" ", 13.1, 13.2), word("music", 13.2, 14.0),
        ], false),
        line("makers of dreams", 14.2, 17.0, vec![
            word("makers", 14.2, 15.0), word(" ", 15.0, 15.1), word("of", 15.1, 15.4), word(" ", 15.4, 15.5), word("dreams", 15.5, 17.0),
        ], false),
        line("fire in the sky", 40.0, 43.0, vec![
            word("fire", 40.0, 40.7), word(" ", 40.7, 40.8), word("in", 40.8, 41.0), word(" ", 41.0, 41.1), word("the", 41.1, 41.4), word(" ", 41.4, 41.5), word("sky", 41.5, 43.0),
        ], true),
        line("burning bright for us", 43.5, 46.0, vec![
            word("burning", 43.5, 44.2), word(" ", 44.2, 44.3), word("bright", 44.3, 44.9), word(" ", 44.9, 45.0), word("for", 45.0, 45.3), word(" ", 45.3, 45.4), word("us", 45.4, 46.0),
        ], true),
    ]
}

fn kind_name(kind: folia_visualizer::styles::metaphor::program::ShotKind) -> &'static str {
    use folia_visualizer::styles::metaphor::program::ShotKind as K;
    match kind {
        K::Wide => "wide",
        K::Close => "close",
        K::Follow => "follow",
        K::Macro => "macro",
        K::Dutch => "dutch",
        K::Void => "void",
        K::Pullback => "pullback",
        K::Pushin => "pushin",
    }
}

/// The whole program choreography: cue boundaries, interlude splitting, transitions,
/// composition picks and every shot of every cue — the directing layer, against Electron.
#[test]
fn compile_program_matches_electron() {
    let raw = include_str!("fixtures/metaphor_program.json");
    let cases: Vec<ProgramCase> = serde_json::from_str(raw).expect("fixture parses");
    let lines = test_lines();
    for case in &cases {
        let intensity = match case.intensity.as_str() {
            "calm" => 0,
            "chaotic" => 2,
            _ => 1,
        };
        let options = Options {
            seed: &case.seed,
            title: "The Test Song",
            cut_pace: 1.0,
            negative: case.negative,
            transitions: true,
            intensity,
        };
        let program = compile_program(&lines, &options);
        assert_eq!(program.cues.len(), case.cues.len(), "{} cue count", case.seed);
        for (ci, (got, want)) in program.cues.iter().zip(case.cues.iter()).enumerate() {
            let label = format!("{} cue {}", case.seed, ci);
            assert_eq!(got.line_index, want.line_index, "{label} line_index");
            assert!(close(got.start, want.start) && close(got.end, want.end), "{label} bounds: got {}..{} want {}..{}", got.start, got.end, want.start, want.end);
            assert!(close(got.sing_start, want.sing_start) && close(got.sing_end, want.sing_end), "{label} sing times");
            assert_eq!(format!("{:?}", got.composition).to_lowercase(), want.composition, "{label} composition");
            assert_eq!(format!("{:?}", got.transition).to_lowercase(), want.transition, "{label} transition");
            assert_eq!(got.chorus, want.chorus, "{label} chorus");
            assert_eq!(&got.text, &want.text, "{label} text");
            assert!(close(got.loop_seconds, want.loop_seconds), "{label} loop: got {} want {}", got.loop_seconds, want.loop_seconds);
            assert_eq!(got.shots.len(), want.shots.len(), "{label} shot count");
            for (si, (gshot, wshot)) in got.shots.iter().zip(want.shots.iter()).enumerate() {
                let slabel = format!("{label} shot {si}");
                assert!(close(gshot.start, wshot.start) && close(gshot.end, wshot.end), "{slabel} times: got {}..{} want {}..{}", gshot.start, gshot.end, wshot.start, wshot.end);
                assert_eq!(kind_name(gshot.kind), wshot.kind, "{slabel} kind");
                assert!(close(gshot.roll, wshot.roll), "{slabel} roll: got {} want {}", gshot.roll, wshot.roll);
                assert!(close(gshot.offset_x, wshot.offset_x) && close(gshot.offset_y, wshot.offset_y), "{slabel} offsets");
                assert_eq!(gshot.invert, wshot.invert, "{slabel} invert");
                assert!(close(gshot.screen_angle, wshot.screen_angle), "{slabel} screen angle");
                assert!(close(gshot.seed, wshot.seed), "{slabel} seed: got {} want {}", gshot.seed, wshot.seed);
            }
        }
    }
}
