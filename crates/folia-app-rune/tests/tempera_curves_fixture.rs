//! Golden test: temperaCurves.ts polygon builders + temperaMotion paced duration dumped from
//! the Electron original, compared against the rust port (f32 vertex storage tolerance).

use folia_visualizer::styles::tempera::curves::{
    arc_ribbon_polygon, disc_field, ellipse_polygon, heart_polygon, lobed_polygon, rounded_rect_polygon,
    scallop_band_polygon, star_polygon,
};
use folia_visualizer::styles::tempera::hatch::{annular_sector_polygon, rotate_polygon};
use folia_visualizer::styles::tempera::motion::shot_paced_duration;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

fn check(tag: &str, got: &[(f32, f32)], flat: &[f64], errors: &mut Vec<String>) {
    if got.len() * 2 != flat.len() {
        errors.push(format!("{tag}: length {} vs {}", got.len(), flat.len() / 2));
        return;
    }
    for (i, (x, y)) in got.iter().enumerate() {
        if !close(f64::from(*x), flat[i * 2]) || !close(f64::from(*y), flat[i * 2 + 1]) {
            errors.push(format!("{tag}: point {i}/{} ({x},{y}) vs ({},{})", got.len(), flat[i * 2], flat[i * 2 + 1]));
            return;
        }
    }
}

#[test]
fn tempera_curves_match_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_curves.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();

    check("ellipse", &ellipse_polygon(100.0, 80.0, 60.0, 30.0, 32), &nums(&fixture["ellipse"]), &mut errors);
    check("roundedRect", &rounded_rect_polygon(10.0, 20.0, 200.0, 100.0, 16.0, 6), &nums(&fixture["roundedRect"]), &mut errors);
    let base = ellipse_polygon(0.0, 0.0, 50.0, 20.0, 8);
    check("rotated", &rotate_polygon(&base, 30.0, 40.0, 0.7), &nums(&fixture["rotated"]), &mut errors);
    check("lobed", &lobed_polygon(100.0, 100.0, 70.0, 50.0, 5, 0.3, 96), &nums(&fixture["lobed"]), &mut errors);
    check("scallop", &scallop_band_polygon(0.0, 300.0, 50.0, 90.0, 4, 10), &nums(&fixture["scallop"]), &mut errors);
    check("heart", &heart_polygon(100.0, 100.0, 60.0, 55.0, 64), &nums(&fixture["heart"]), &mut errors);
    check("annular", &annular_sector_polygon(100.0, 100.0, 30.0, 60.0, 0.2, 2.4, 10), &nums(&fixture["annular"]), &mut errors);
    check("star", &star_polygon(100.0, 100.0, 50.0, 22.0, 5, 0.3), &nums(&fixture["star"]), &mut errors);
    check("arcRibbon", &arc_ribbon_polygon(0.0, 300.0, 80.0, 12.0, 30.0, 28), &nums(&fixture["arcRibbon"]), &mut errors);

    let discs = disc_field(42, 7, 400.0, 300.0, 8, 18.0);
    let want_discs = fixture["discs"].as_array().unwrap();
    if discs.len() != want_discs.len() {
        errors.push(format!("discs: count {} vs {}", discs.len(), want_discs.len()));
    } else {
        for (i, d) in discs.iter().enumerate() {
            let w = &want_discs[i];
            for (key, a) in [("x", d.x), ("y", d.y), ("radius", d.radius)] {
                let b = w.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
                if !close(a, b) {
                    errors.push(format!("discs: disc {i} {key} {a} vs {b}"));
                    break;
                }
            }
        }
    }

    let paced = fixture["paced"].as_array().unwrap();
    for (i, f) in [0.2, 0.5, 1.0].iter().enumerate() {
        let got = shot_paced_duration(6.0, *f, 0.4, 2.4);
        let want = paced[i].as_f64().unwrap();
        if !close(got, want) {
            errors.push(format!("paced {f}: {got} vs {want}"));
        }
    }

    assert!(errors.is_empty(), "{} divergences:\n{}", errors.len(), errors.join("\n"));
}
