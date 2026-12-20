//! Golden test: tempera enter frames + glyph motion, dumped from the Electron original.
//! All 7 enter styles x progress series plus independent travel/linear combos, and the
//! full glyph-motion pipeline (entrance + emphasis + release + echo) over time series.

use folia_visualizer::styles::tempera::layout::EnterStyle;
use folia_visualizer::styles::tempera::motion::{enter_frame, glyph_motion, EnterInput, GlyphMotion};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn style_of(s: &str) -> EnterStyle {
    match s {
        "slide" => EnterStyle::Slide,
        "from-left" => EnterStyle::FromLeft,
        "from-right" => EnterStyle::FromRight,
        "from-above" => EnterStyle::FromAbove,
        "from-below" => EnterStyle::FromBelow,
        "swing" => EnterStyle::Swing,
        "stamp" => EnterStyle::Stamp,
        other => panic!("unknown style {other}"),
    }
}

#[test]
fn tempera_motion_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_motion.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    // Enter frames: two input shapes mirroring the generator.
    let inputs = [
        EnterInput { enter_x: -34.0, enter_y: 18.0, enter_rotation: 0.35, enter_scale: 0.6 },
        EnterInput { enter_x: 51.0, enter_y: -8.0, enter_rotation: -0.2, enter_scale: 0.85 },
    ];
    for case in fixture["enter"].as_array().unwrap() {
        let style = style_of(case["style"].as_str().unwrap());
        for (si, sample) in case["series"].as_array().unwrap().iter().enumerate() {
            compared += 1;
            let linear = num(sample, "linear");
            // The first 7 samples used travel = 1 - linear on input0; the rest carry explicit travel on input1.
            let (travel, input) = if si < 7 { (1.0 - linear, &inputs[0]) } else { (num(sample, "travel"), &inputs[1]) };
            let frame = enter_frame(style, input, travel, linear);
            let up = &sample["result"];
            let label = format!("enter/{}/s{si}", case["style"].as_str().unwrap());
            for (key, rv) in
                [("x", frame.x), ("y", frame.y), ("rotation", frame.rotation), ("scaleX", frame.scale_x), ("scaleY", frame.scale_y), ("echo", frame.echo)]
            {
                let uv = num(up, key);
                if !close(rv, uv) {
                    errors.push(format!("{label}.{key}: rust {rv} vs upstream {uv}"));
                }
            }
        }
    }

    // Glyph motion.
    let glyphs = [
        (1.0, 1.6, 2.4, 0.1, EnterStyle::FromLeft, 4.0, 12.0, -3.0, &inputs[0]),
        (0.5, 2.0, 0.9, -0.15, EnterStyle::Stamp, 3.0, -8.0, 5.0, &inputs[1]),
        (2.0, 2.05, 2.05, 0.0, EnterStyle::Swing, 2.6, 0.0, 0.0, &inputs[0]),
    ];
    let input3 = EnterInput { enter_x: 10.0, enter_y: 40.0, enter_rotation: 0.5, enter_scale: 0.4 };
    for case in fixture["motion"].as_array().unwrap() {
        let gi = case["glyph"].as_u64().unwrap() as usize;
        let (start, settle, end, rotation, style, release, tx, ty, _) = glyphs[gi];
        let input = if gi == 2 { &input3 } else { glyphs[gi].8 };
        let glyph = GlyphMotion {
            start_time: start,
            settle_time: settle,
            end_time: end,
            rotation,
            enter_style: style,
            release_time: release,
            tracking_x: tx,
            tracking_y: ty,
            input,
        };
        let motion_amt = num(case, "motion");
        for sample in case["series"].as_array().unwrap() {
            compared += 1;
            let t = num(sample, "t");
            let frame = glyph_motion(&glyph, t, motion_amt);
            let up = &sample["result"];
            let label = format!("motion/g{gi}/m{motion_amt}/t{t}");
            for (key, rv) in [
                ("alpha", frame.alpha),
                ("x", frame.x),
                ("y", frame.y),
                ("rotation", frame.rotation),
                ("scaleX", frame.scale_x),
                ("scaleY", frame.scale_y),
                ("echoX", frame.echo_x),
                ("echoY", frame.echo_y),
                ("echoAlpha", frame.echo_alpha),
            ] {
                let uv = num(up, key);
                if !close(rv, uv) {
                    errors.push(format!("{label}.{key}: rust {rv} vs upstream {uv}"));
                }
            }
            if frame.visible != up["visible"].as_bool().unwrap() {
                errors.push(format!("{label}.visible: rust {} vs upstream {}", frame.visible, up["visible"]));
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} samples:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("tempera motion: {} samples, zero divergence", compared);
}
