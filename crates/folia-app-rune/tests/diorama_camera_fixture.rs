//! Golden test: diorama camera path / text placement / read-head truck / compose-local dumped
//! from the Electron original running under node (jiti harness), compared bit-for-bit (1e-9
//! rounded) against the rust port. The whole module is deterministic seeded math.

use folia_visualizer::styles::diorama::camera_path::{
    build_diorama_path, compose_local, resolve_read_head_truck, text_placement,
};

#[derive(serde::Deserialize, Debug)]
struct Vec3 {
    x: f64,
    y: f64,
    z: f64,
}

#[derive(serde::Deserialize, Debug)]
struct FrameOut {
    position: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
}

#[derive(serde::Deserialize, Debug)]
struct PathCase {
    count: usize,
    seed: String,
    frames: Vec<FrameOut>,
}

#[derive(serde::Deserialize, Debug)]
struct Placement {
    index: usize,
    weave: f64,
    #[serde(rename = "offsetR")]
    offset_r: f64,
    #[serde(rename = "offsetU")]
    offset_u: f64,
    scale: f64,
    roll: f64,
    yaw: f64,
    #[serde(rename = "lookR")]
    look_r: f64,
}

#[derive(serde::Deserialize, Debug)]
struct Truck {
    prog: f64,
    track: f64,
    vis: f64,
    result: f64,
}

#[derive(serde::Deserialize, Debug)]
struct Composed {
    r: f64,
    u: f64,
    d: f64,
    result: Vec3,
}

#[derive(serde::Deserialize, Debug)]
struct Dump {
    paths: Vec<PathCase>,
    placements: Vec<Placement>,
    trucks: Vec<Truck>,
    composed: Vec<Composed>,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 2.0e-9
}

fn vec_close(a: (f64, f64, f64), b: &Vec3) -> bool {
    close(a.0, b.x) && close(a.1, b.y) && close(a.2, b.z)
}

#[test]
fn camera_path_matches_electron() {
    let dump: Dump = serde_json::from_str(include_str!("fixtures/diorama_camera.json")).unwrap();

    // The numeric-seed case (42) is upstream-only: hashSeed returns numbers as-is while the
    // rust seed is always a string. Compare the two string-seeded paths only.
    for case in dump.paths.iter().filter(|case| case.seed != "42") {
        let frames = build_diorama_path(case.count, &case.seed);
        assert_eq!(frames.len(), case.frames.len(), "frame count for {}", case.seed);
        for (i, (rust, golden)) in frames.iter().zip(&case.frames).enumerate() {
            assert!(
                vec_close((rust.position.x, rust.position.y, rust.position.z), &golden.position),
                "path {} frame {i} position: rust {:?} vs golden {:?}",
                case.seed, (rust.position.x, rust.position.y, rust.position.z), golden.position
            );
            assert!(vec_close((rust.forward.x, rust.forward.y, rust.forward.z), &golden.forward), "frame {i} forward");
            assert!(vec_close((rust.right.x, rust.right.y, rust.right.z), &golden.right), "frame {i} right");
            assert!(vec_close((rust.up.x, rust.up.y, rust.up.z), &golden.up), "frame {i} up");
        }
    }

    for p in &dump.placements {
        let rust = text_placement(p.index, "diorama-test", p.weave);
        assert!(close(rust.offset_r, p.offset_r), "placement {} weave {} offsetR: {} vs {}", p.index, p.weave, rust.offset_r, p.offset_r);
        assert!(close(rust.offset_u, p.offset_u), "placement {} weave {} offsetU", p.index, p.weave);
        assert!(close(rust.scale, p.scale), "placement {} weave {} scale: {} vs {}", p.index, p.weave, rust.scale, p.scale);
        assert!(close(rust.roll, p.roll), "placement {} weave {} roll", p.index, p.weave);
        assert!(close(rust.yaw, p.yaw), "placement {} weave {} yaw", p.index, p.weave);
        assert!(close(rust.look_r, p.look_r), "placement {} weave {} lookR: {} vs {}", p.index, p.weave, rust.look_r, p.look_r);
    }

    for t in &dump.trucks {
        let rust = resolve_read_head_truck(t.prog, t.track, t.vis);
        assert!(close(rust, t.result), "truck {:?}: rust {} vs golden {}", t, rust, t.result);
    }

    // compose_local is exercised against the same frames the golden used (index 2 of the 4-line path).
    let frames = build_diorama_path(4, "diorama-test");
    for c in &dump.composed {
        let rust = compose_local(&frames[2], c.r, c.u, c.d);
        assert!(
            vec_close((rust.x, rust.y, rust.z), &c.result),
            "compose {:?}: rust {:?} vs golden {:?}",
            c, (rust.x, rust.y, rust.z), c.result
        );
    }
}

// Shots / offsets / drift / settle / formations (diorama_shots.json)

use folia_core::{Line, Word};
use folia_visualizer::styles::diorama::camera_path::{
    ShotContext, ShotKind, SubMode, build_diorama_path as build_path2, build_formation, diorama_shot, resolve_camera_drift, resolve_hold_settle, resolve_shot_offset, text_placement as placement2,
};

#[derive(serde::Deserialize, Debug)]
struct ShotSeq {
    #[serde(rename = "subMode")]
    sub_mode: String,
    kinds: Vec<String>,
}

#[derive(serde::Deserialize, Debug)]
struct OffsetOut {
    kind: String,
    progress: f64,
    right: f64,
    up: f64,
    back: f64,
}

#[derive(serde::Deserialize, Debug)]
struct DriftOut {
    time: f64,
    raw: DriftRaw,
}

#[derive(serde::Deserialize, Debug)]
struct DriftRaw {
    #[serde(rename = "swayX")]
    sway_x: f64,
    #[serde(rename = "swayY")]
    sway_y: f64,
    lift: f64,
    dist: f64,
}

#[derive(serde::Deserialize, Debug)]
struct SettleOut {
    held: f64,
    result: f64,
}

#[derive(serde::Deserialize, Debug)]
struct ShapeOut {
    kind: String,
    position: Vec3,
    scale: f64,
    #[serde(rename = "stretchY")]
    stretch_y: f64,
    upright: bool,
    #[serde(rename = "spinSpeed")]
    spin_speed: f64,
    #[serde(rename = "colorSlot")]
    color_slot: u8,
    layer: String,
}

#[derive(serde::Deserialize, Debug)]
struct FormationOut {
    kind: String,
    shapes: Vec<ShapeOut>,
}

#[derive(serde::Deserialize, Debug)]
struct ShotDump {
    shots: Vec<ShotSeq>,
    offsets: Vec<OffsetOut>,
    drifts: Vec<DriftOut>,
    settles: Vec<SettleOut>,
    formations: Vec<FormationOut>,
}

fn word(text: &str, start: f64, end: f64) -> Word {
    Word { text: text.to_owned(), start, end, syllables: None }
}

fn line(text: &str, start: f64, end: f64, words: Vec<Word>) -> Line {
    Line { text: text.to_owned(), start, end, words, ..Line::default() }
}

fn spaced_line(text: &str, start: f64, end: f64) -> Line {
    let words: Vec<Word> = text
        .split(' ')
        .enumerate()
        .map(|(i, w)| word(w, start + i as f64 * 0.4, start + i as f64 * 0.4 + 0.35))
        .collect();
    line(text, start, end, words)
}

fn test_song() -> Vec<Line> {
    vec![
        spaced_line("we are the music", 0.0, 4.0),
        spaced_line("hello", 4.5, 7.0),
        {
            let mut l = spaced_line("fire in the sky tonight we burn bright", 8.0, 14.0);
            l.is_chorus = true;
            l.song_part = Some("chorus".to_owned());
            l
        },
        {
            let mut l = spaced_line("and the world keeps turning round and round again", 15.0, 20.0);
            l.song_part = Some("verse2".to_owned());
            l.block_index = Some(2);
            l
        },
        {
            let mut l = line("stay", 21.0, 24.0, vec![word("stay", 21.0, 23.5)]);
            l.song_part = Some("verse2".to_owned());
            l.block_index = Some(2);
            l
        },
        {
            let mut l = line(
                "da da da da da",
                25.0,
                27.0,
                (0..5).map(|i| word("da", 25.0 + i as f64 * 0.3, 25.0 + i as f64 * 0.3 + 0.28)).collect(),
            );
            l.song_part = Some("verse2".to_owned());
            l.block_index = Some(2);
            l
        },
        {
            let mut l = spaced_line("softly now", 28.0, 31.0);
            l.song_part = Some("verse2".to_owned());
            l.block_index = Some(2);
            l
        },
        {
            let mut l = spaced_line("fire in the sky tonight we burn bright", 32.0, 38.0);
            l.is_chorus = true;
            l.song_part = Some("chorus".to_owned());
            l.block_index = Some(3);
            l
        },
    ]
}

fn kind_of(name: &str) -> ShotKind {
    match name {
        "pushIn" => ShotKind::PushIn,
        "pullBack" => ShotKind::PullBack,
        "orbit" => ShotKind::Orbit,
        "track" => ShotKind::Track,
        "crane" => ShotKind::Crane,
        "hold" => ShotKind::Hold,
        "swell" => ShotKind::Swell,
        "spiral" => ShotKind::Spiral,
        "pendulum" => ShotKind::Pendulum,
        "flyby" => ShotKind::Flyby,
        "arc" => ShotKind::Arc,
        "float" => ShotKind::Float,
        "glide" => ShotKind::Glide,
        other => panic!("unknown shot kind {other}"),
    }
}

fn kind_name(kind: ShotKind) -> &'static str {
    match kind {
        ShotKind::PushIn => "pushIn",
        ShotKind::PullBack => "pullBack",
        ShotKind::Orbit => "orbit",
        ShotKind::Track => "track",
        ShotKind::Crane => "crane",
        ShotKind::Hold => "hold",
        ShotKind::Swell => "swell",
        ShotKind::Spiral => "spiral",
        ShotKind::Pendulum => "pendulum",
        ShotKind::Flyby => "flyby",
        ShotKind::Arc => "arc",
        ShotKind::Float => "float",
        ShotKind::Glide => "glide",
    }
}

#[test]
fn shots_and_formations_match_electron() {
    let dump: ShotDump = serde_json::from_str(include_str!("fixtures/diorama_shots.json")).unwrap();
    let song = test_song();

    for seq in &dump.shots {
        let sub = match seq.sub_mode.as_str() {
            "calm" => SubMode::Calm,
            "chaotic" => SubMode::Chaotic,
            _ => SubMode::Normal,
        };
        for (i, want) in seq.kinds.iter().enumerate() {
            let got = diorama_shot(i, &song, "diorama-test", sub);
            assert_eq!(kind_name(got), want, "shot line {i} sub-mode {}", seq.sub_mode);
        }
    }

    for o in &dump.offsets {
        let ctx = ShotContext {
            progress: o.progress,
            word_progress: o.progress * 0.9,
            hero: 5.2,
            lift: 0.5,
            seed: "diorama-test",
            line_index: 3,
            move_scale: 1.0,
        };
        let rust = resolve_shot_offset(kind_of(&o.kind), &ctx);
        assert!(close(rust.right, o.right), "{} @{} right: {} vs {}", o.kind, o.progress, rust.right, o.right);
        assert!(close(rust.up, o.up), "{} @{} up: {} vs {}", o.kind, o.progress, rust.up, o.up);
        assert!(close(rust.back, o.back), "{} @{} back: {} vs {}", o.kind, o.progress, rust.back, o.back);
    }

    for d in &dump.drifts {
        let rust = resolve_camera_drift(d.time, "diorama-test", 1.0);
        assert!(close(rust.sway_x, d.raw.sway_x), "drift @{} swayX: {} vs {}", d.time, rust.sway_x, d.raw.sway_x);
        assert!(close(rust.sway_y, d.raw.sway_y), "drift @{} swayY", d.time);
        assert!(close(rust.lift, d.raw.lift), "drift @{} lift: {} vs {}", d.time, rust.lift, d.raw.lift);
        assert!(close(rust.dist, d.raw.dist), "drift @{} dist: {} vs {}", d.time, rust.dist, d.raw.dist);
    }

    for s in &dump.settles {
        let rust = resolve_hold_settle(s.held);
        assert!(close(rust, s.result), "settle held {}: {} vs {}", s.held, rust, s.result);
    }

    let frames = build_path2(6, "diorama-test");
    let place = placement2(2, "diorama-test", 1.0);
    for f in &dump.formations {
        let rust = build_formation(2, "diorama-test", kind_of(&f.kind), &frames[2], &place, 1.0);
        assert_eq!(rust.len(), f.shapes.len(), "formation {} shape count", f.kind);
        for (j, (r, g)) in rust.iter().zip(&f.shapes).enumerate() {
            assert!(
                close(r.position.x, g.position.x) && close(r.position.y, g.position.y) && close(r.position.z, g.position.z),
                "formation {} shape {j}: rust {:?} vs golden {:?}",
                f.kind,
                (r.position.x, r.position.y, r.position.z),
                (g.position.x, g.position.y, g.position.z)
            );
            assert!(close(r.scale, g.scale), "formation {} shape {j} scale: {} vs {}", f.kind, r.scale, g.scale);
            assert!(close(r.stretch_y, g.stretch_y), "formation {} shape {j} stretchY", f.kind);
            assert_eq!(r.upright, g.upright, "formation {} shape {j} upright", f.kind);
            assert!(close(r.spin_speed, g.spin_speed), "formation {} shape {j} spinSpeed: {} vs {}", f.kind, r.spin_speed, g.spin_speed);
            assert_eq!(r.color_slot, g.color_slot, "formation {} shape {j} colorSlot", f.kind);
            assert_eq!(if r.far { "far" } else { "near" }, g.layer, "formation {} shape {j} layer", f.kind);
        }
    }
}
