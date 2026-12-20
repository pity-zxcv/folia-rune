//! Golden test: hanabi glyph animation poses (enterPose/exitPose/singPose + duration and
//! arrival tables) dumped from the Electron original. All 17 enter FX × 3 contexts × 9
//! progress samples, 7 exit FX × 3 × 8, 9 sing FX × 5 parameter sets — bitwise 1e-9.

use folia_visualizer::styles::hanabi::animations::{
    enter_arrival, enter_duration, enter_pose, exit_pose, sing_pose, FxContext,
};
use folia_visualizer::styles::hanabi::types::{EnterFx, ExitFx, SingFx};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn enter_fx(s: &str) -> EnterFx {
    match s {
        "pop" => EnterFx::Pop,
        "drop" => EnterFx::Drop,
        "rise" => EnterFx::Rise,
        "spin" => EnterFx::Spin,
        "wipe" => EnterFx::Wipe,
        "type" => EnterFx::Type,
        "scramble" => EnterFx::Scramble,
        "stretch" => EnterFx::Stretch,
        "elastic" => EnterFx::Elastic,
        "split" => EnterFx::Split,
        "spiral" => EnterFx::Spiral,
        "flip" => EnterFx::Flip,
        "glitch" => EnterFx::Glitch,
        "stamp" => EnterFx::Stamp,
        "wave" => EnterFx::Wave,
        "zoom" => EnterFx::Zoom,
        "burst" => EnterFx::Burst,
        other => panic!("unknown enter fx {other}"),
    }
}

fn exit_fx(s: &str) -> ExitFx {
    match s {
        "ascend" => ExitFx::Ascend,
        "scatter" => ExitFx::Scatter,
        "shrink" => ExitFx::Shrink,
        "slide" => ExitFx::Slide,
        "dissolve" => ExitFx::Dissolve,
        "fall" => ExitFx::Fall,
        "blink" => ExitFx::Blink,
        other => panic!("unknown exit fx {other}"),
    }
}

fn sing_fx(s: &str) -> SingFx {
    match s {
        "none" => SingFx::None,
        "bounce" => SingFx::Bounce,
        "flash" => SingFx::Flash,
        "swell" => SingFx::Swell,
        "shake" => SingFx::Shake,
        "jump" => SingFx::Jump,
        "glow" => SingFx::Glow,
        "underline" => SingFx::Underline,
        "color" => SingFx::Color,
        other => panic!("unknown sing fx {other}"),
    }
}

fn contexts() -> [FxContext; 3] {
    [
        FxContext {
            index: 0,
            count: 5,
            rand: [0.13, 0.57, 0.81, 0.42],
            to_center_x: -1.4,
            to_center_y: 0.3,
            dir_x: 1.0,
            dir_y: 0.0,
            time: 0.35,
            motion: 1.0,
            slide_distance: 7.0,
        },
        FxContext {
            index: 2,
            count: 5,
            rand: [0.66, 0.21, 0.09, 0.95],
            to_center_x: 0.2,
            to_center_y: -0.1,
            dir_x: 0.98,
            dir_y: 0.2,
            time: 1.2,
            motion: 0.7,
            slide_distance: 7.0,
        },
        FxContext {
            index: 4,
            count: 8,
            rand: [0.38, 0.9, 0.44, 0.02],
            to_center_x: 2.2,
            to_center_y: 0.0,
            dir_x: 0.7,
            dir_y: -0.7,
            time: 2.5,
            motion: 1.3,
            slide_distance: 7.0,
        },
    ]
}

#[test]
fn hanabi_anim_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_anim.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let ctxs = contexts();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    // Duration and arrival tables.
    for (fx, dur) in fixture["durations"].as_object().unwrap() {
        let rust = enter_duration(enter_fx(fx));
        if !close(rust, dur.as_f64().unwrap()) {
            errors.push(format!("enterDuration.{fx}: rust {rust} vs upstream {}", dur));
        }
    }
    for (fx, arr) in fixture["arrivals"].as_object().unwrap() {
        let rust = enter_arrival(enter_fx(fx));
        if !close(rust, arr.as_f64().unwrap()) {
            errors.push(format!("enterArrival.{fx}: rust {rust} vs upstream {}", arr));
        }
    }

    // Enter/exit pose series.
    for (section, is_enter) in [("enter", true), ("exit", false)] {
        for case in fixture[section].as_array().unwrap() {
            let fxname = case["fx"].as_str().unwrap();
            let ctx = &ctxs[case["ctx"].as_u64().unwrap() as usize];
            for sample in case["series"].as_array().unwrap() {
                compared += 1;
                let p = num(sample, "p");
                let pose = if is_enter { enter_pose(enter_fx(fxname), p, ctx) } else { exit_pose(exit_fx(fxname), p, ctx) };
                let label = format!("{section}/{fxname}/ctx{}/p{p}", case["ctx"]);
                for (key, rust_val) in [
                    ("dx", pose.dx),
                    ("dy", pose.dy),
                    ("scaleX", pose.scale_x),
                    ("scaleY", pose.scale_y),
                    ("rotation", pose.rotation),
                    ("alpha", pose.alpha),
                    ("skew", pose.skew),
                    ("scramble", pose.scramble),
                    ("rgbSplit", pose.rgb_split),
                    ("blur", pose.blur),
                    ("split", pose.split),
                    ("reveal", pose.reveal),
                ] {
                    let uv = num(sample, key);
                    if !close(rust_val, uv) {
                        errors.push(format!("{label}.{key}: rust {rust_val} vs upstream {uv}"));
                    }
                }
                let uv = sample["backside"].as_bool().unwrap_or(false);
                if pose.backside != uv {
                    errors.push(format!("{label}.backside: rust {} vs upstream {}", pose.backside, uv));
                }
            }
        }
    }

    // Sing poses.
    for case in fixture["sing"].as_array().unwrap() {
        compared += 1;
        let fxname = case["fx"].as_str().unwrap();
        let pose = sing_pose(sing_fx(fxname), num(case, "u"), num(case, "dur"), num(case, "rand"), num(case, "motion"));
        let up = &case["pose"];
        let label = format!("sing/{fxname}/u{}", num(case, "u"));
        for (key, rust_val) in [
            ("dx", pose.dx),
            ("dy", pose.dy),
            ("scale", pose.scale),
            ("scaleX", pose.scale_x),
            ("scaleY", pose.scale_y),
            ("rotation", pose.rotation),
            ("flash", pose.flash),
            ("glow", pose.glow),
            ("color", pose.color),
        ] {
            let uv = num(up, key);
            if !close(rust_val, uv) {
                errors.push(format!("{label}.{key}: rust {rust_val} vs upstream {uv}"));
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} samples:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("hanabi animations: {} samples, zero divergence", compared);
}
