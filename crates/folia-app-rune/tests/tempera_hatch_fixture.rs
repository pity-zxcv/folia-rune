//! Golden test: temperaHatch.ts pure geometry builders dumped from the Electron original,
//! compared bit-for-bit against the rust port — hatch spec seeding, polygon builders, hatch
//! line clipping, scribble/wavy paths, cross/dot rows, dot grid, crossing lines.

use folia_visualizer::styles::tempera::hatch::{
    circle_polygon, cross_row, crossing_lines, diamond_polygon, dot_grid, dot_row, hatch_lines, hatch_spec, rect_polygon,
    scribble_path, wavy_path,
};
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    // The port stores geometry as f32 (GPU vertex precision); upstream computes in f64.
    // f32 machine epsilon at coordinate magnitudes of a few hundred is ~3e-5, so 1e-4 is
    // exact-match modulo storage precision — a genuine mathematical divergence of even
    // 1e-3 (sub-pixel) would still fail.
    (a - b).abs() <= 1e-4
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

fn check_pairs(tag: &str, got: &[(f32, f32)], flat: &[f64], errors: &mut Vec<String>) {
    if got.len() * 2 != flat.len() {
        errors.push(format!("{tag}: length {} vs {}", got.len(), flat.len() / 2));
        return;
    }
    for (i, (x, y)) in got.iter().enumerate() {
        if !close(f64::from(*x), flat[i * 2]) || !close(f64::from(*y), flat[i * 2 + 1]) {
            errors.push(format!("{tag}: point {i} ({x},{y}) vs ({},{})", flat[i * 2], flat[i * 2 + 1]));
            return;
        }
    }
}

fn check_marks(tag: &str, got: &[folia_visualizer::styles::tempera::hatch::DecorMark], want: &[Value], errors: &mut Vec<String>) {
    if got.len() != want.len() {
        errors.push(format!("{tag}: count {} vs {}", got.len(), want.len()));
        return;
    }
    for (i, m) in got.iter().enumerate() {
        let w = &want[i];
        for (key, a) in [("x", m.x), ("y", m.y), ("size", m.size), ("rotation", m.rotation)] {
            let b = w.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
            if !close(a, b) {
                errors.push(format!("{tag}: mark {i} {key} {a} vs {b}"));
                return;
            }
        }
    }
}

fn check_lines(tag: &str, got: &[((f32, f32), (f32, f32))], want: &[Value], errors: &mut Vec<String>) {
    if got.len() != want.len() {
        errors.push(format!("{tag}: count {} vs {}", got.len(), want.len()));
        return;
    }
    for (i, ((x1, y1), (x2, y2))) in got.iter().enumerate() {
        let w = &want[i];
        for (key, a) in [("x1", f64::from(*x1)), ("y1", f64::from(*y1)), ("x2", f64::from(*x2)), ("y2", f64::from(*y2))] {
            let b = w.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
            if !close(a, b) {
                errors.push(format!("{tag}: line {i} {key} {a} vs {b}"));
                return;
            }
        }
    }
}

#[test]
fn tempera_hatch_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_hatch.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    for entry in fixture.get("hatchSpecs").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = hatch_spec(args[0] as u32, args[1] as u32, args[2]);
        let want = entry.get("result").unwrap();
        for key in ["angle", "spacing", "width"] {
            let b = want.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
            let a = match key {
                "angle" => got.angle,
                "spacing" => got.spacing,
                _ => got.width,
            };
            if !close(a, b) {
                errors.push(format!("hatchSpec {:?}: {key} {a} vs {b}", args));
            }
        }
    }

    for entry in fixture.get("polygons").unwrap().as_array().unwrap() {
        let kind = entry.get("kind").unwrap().as_str().unwrap();
        let flat = nums(&entry.get("result").unwrap());
        match kind {
            "rect" => check_pairs("rect", &rect_polygon(3.0, 5.0, 100.0, 60.0), &flat, &mut errors),
            "circle" => {
                let seg = entry.get("segments").unwrap().as_u64().unwrap() as usize;
                check_pairs("circle", &circle_polygon(50.0, 40.0, 30.0, seg), &flat, &mut errors);
            }
            _ => check_pairs("diamond", &diamond_polygon(50.0, 40.0, 30.0, 20.0), &flat, &mut errors),
        }
    }

    let poly = rect_polygon(0.0, 0.0, 200.0, 120.0);
    for entry in fixture.get("hatchLines").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let spec = hatch_spec(args[0] as u32, args[1] as u32, 1.0);
        let got = hatch_lines(&poly, spec, args[2]);
        let want = entry.get("result").unwrap().as_array().unwrap();
        check_lines(&format!("hatchLines {args:?}"), &got, want, &mut errors);
    }

    for entry in fixture.get("scribbles").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = scribble_path(args[0] as u32, args[1] as u32, args[2], args[3], args[4], args[5] as u32);
        check_pairs(&format!("scribble {args:?}"), &got, &nums(&entry.get("result").unwrap()), &mut errors);
    }

    for entry in fixture.get("wavys").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = wavy_path(args[0] as u32, args[1] as u32, args[2], args[3], args[4], args[5], args[6] as u32);
        check_pairs(&format!("wavy {args:?}"), &got, &nums(&entry.get("result").unwrap()), &mut errors);
    }

    for entry in fixture.get("crossRows").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = cross_row(args[0] as u32, args[1] as u32, args[2], args[3], args[4] as u32, args[5], args[6], args[7]);
        check_marks(&format!("crossRow {args:?}"), &got, entry.get("result").unwrap().as_array().unwrap(), &mut errors);
    }

    for entry in fixture.get("dotRows").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = dot_row(args[0] as u32, args[1] as u32, args[2], args[3], args[4] as u32, args[5], args[6], args[7]);
        check_marks(&format!("dotRow {args:?}"), &got, entry.get("result").unwrap().as_array().unwrap(), &mut errors);
    }

    for entry in fixture.get("dotGrids").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = dot_grid(args[0], args[1], args[2], args[3]);
        check_marks("dotGrid", &got, entry.get("result").unwrap().as_array().unwrap(), &mut errors);
    }

    for entry in fixture.get("crossingLines").unwrap().as_array().unwrap() {
        let args = nums(&entry.get("args").unwrap());
        let got = crossing_lines(args[0] as u32, args[1] as u32, args[2], args[3], args[4] as u32);
        check_lines(&format!("crossing {args:?}"), &got, entry.get("result").unwrap().as_array().unwrap(), &mut errors);
    }

    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors[..errors.len().min(30)].join("\n"));
}
