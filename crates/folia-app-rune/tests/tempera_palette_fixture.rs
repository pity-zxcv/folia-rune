//! Golden test: tempera palette resolution dumped from the Electron original. Upstream
//! computes through css strings (rounding at intermediate serializations); the port keeps
//! numeric precision, so channels compare within +-1 with exact-match counting.

use folia_core::{Rgb, Theme};
use folia_visualizer::styles::tempera::palette::{resolve_palette, ColorMode};
use serde_json::Value;

fn parse_css(s: &str) -> (Rgb, f64) {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16).unwrap();
        return (Rgb::hex(v), 1.0);
    }
    let inner = s.trim_start_matches("rgba(").trim_start_matches("rgb(").trim_end_matches(')');
    let parts: Vec<f64> = inner.split(',').map(|p| p.trim().parse().unwrap()).collect();
    (Rgb { r: parts[0] as u8, g: parts[1] as u8, b: parts[2] as u8 }, if parts.len() > 3 { parts[3] } else { 1.0 })
}

fn hex_color(s: &str) -> Rgb {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap();
    Rgb::hex(v)
}

fn channel_close(a: u8, b: u8) -> bool {
    (a as i32 - b as i32).abs() <= 1
}

#[test]
fn tempera_palette_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tempera_palette.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;
    let mut exact = 0usize;

    for case in fixture["cases"].as_array().unwrap() {
        let td = &case["themeData"];
        let theme = Theme {
            name: "fixture".into(),
            background: hex_color(td["backgroundColor"].as_str().unwrap()),
            primary: hex_color(td["primaryColor"].as_str().unwrap()),
            accent: hex_color(td["accentColor"].as_str().unwrap()),
            secondary: hex_color(td["secondaryColor"].as_str().unwrap()),
            ..Theme::MIDNIGHT
        };
        let mode = match case["colorMode"].as_str().unwrap() {
            "mono" => ColorMode::Mono,
            "duo" => ColorMode::Duo,
            "gradient" => ColorMode::Gradient,
            other => panic!("unknown mode {other}"),
        };
        let cover: Vec<Rgb> = case["cover"].as_array().unwrap().iter().map(|c| hex_color(c.as_str().unwrap())).collect();
        let palette = resolve_palette(&theme, mode, &cover);
        let up = &case["result"];
        let label = format!("theme{}/{}", case["theme"], case["colorMode"].as_str().unwrap());

        let check = |key: &str, rust: Rgb, errors: &mut Vec<String>, exact: &mut usize, compared: &mut usize| {
            if up.get(key).is_none() || up[key].is_null() {
                return;
            }
            *compared += 1;
            let (uc, _) = parse_css(up[key].as_str().unwrap());
            if rust == uc {
                *exact += 1;
            } else if !(channel_close(rust.r, uc.r) && channel_close(rust.g, uc.g) && channel_close(rust.b, uc.b)) {
                errors.push(format!("{label}.{key}: rust ({},{},{}) vs upstream ({},{},{})", rust.r, rust.g, rust.b, uc.r, uc.g, uc.b));
            }
        };
        check("paper", palette.paper, &mut errors, &mut exact, &mut compared);
        check("ink", palette.ink, &mut errors, &mut exact, &mut compared);
        check("blockA", palette.block_a, &mut errors, &mut exact, &mut compared);
        check("blockB", palette.block_b, &mut errors, &mut exact, &mut compared);
        check("blockC", palette.block_c, &mut errors, &mut exact, &mut compared);
        check("accent", palette.accent, &mut errors, &mut exact, &mut compared);
        check("tone1", palette.tone1, &mut errors, &mut exact, &mut compared);
        check("tone2", palette.tone2, &mut errors, &mut exact, &mut compared);
        check("tone3", palette.tone3, &mut errors, &mut exact, &mut compared);
        check("tone4", palette.tone4, &mut errors, &mut exact, &mut compared);
        // line/shadow carry alpha.
        for (key, rust) in [("line", palette.line), ("shadow", palette.shadow)] {
            if up.get(key).is_none() || up[key].is_null() {
                continue;
            }
            compared += 1;
            let (uc, ua) = parse_css(up[key].as_str().unwrap());
            if rust.0 == uc && (rust.1 - ua).abs() < 1e-9 {
                exact += 1;
            } else if !(channel_close(rust.0.r, uc.r) && channel_close(rust.0.g, uc.g) && channel_close(rust.0.b, uc.b)) {
                errors.push(format!("{label}.{key}: rust ({},{},{}) vs upstream ({},{},{})", rust.0.r, rust.0.g, rust.0.b, uc.r, uc.g, uc.b));
            } else if (rust.1 - ua).abs() > 1e-9 {
                errors.push(format!("{label}.{key}.alpha: rust {} vs upstream {ua}", rust.1));
            }
        }
        // gradient ramps.
        for (key, ramp) in [("gradient", &palette.gradient), ("textGradient", &palette.text_gradient)] {
            match (ramp, up.get(key).map(|v| v.is_null())) {
                (Some(r), Some(false)) => {
                    let uarr = up[key].as_array().unwrap();
                    if r.len() != uarr.len() {
                        errors.push(format!("{label}.{key}: len {} vs {}", r.len(), uarr.len()));
                    } else {
                        for (i, (rc, uv)) in r.iter().zip(uarr.iter()).enumerate() {
                            compared += 1;
                            let (uc, _) = parse_css(uv.as_str().unwrap());
                            if *rc == uc {
                                exact += 1;
                            } else if !(channel_close(rc.r, uc.r) && channel_close(rc.g, uc.g) && channel_close(rc.b, uc.b)) {
                                errors.push(format!("{label}.{key}[{i}]: rust ({},{},{}) vs upstream ({},{},{})", rc.r, rc.g, rc.b, uc.r, uc.g, uc.b));
                            }
                        }
                    }
                }
                (None, Some(true)) | (None, None) => {}
                (Some(_), _) => errors.push(format!("{label}.{key}: rust has ramp, upstream none")),
                (None, Some(false)) => errors.push(format!("{label}.{key}: upstream has ramp, rust none")),
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} channels ({} exact):\n{}", errors.len(), compared, exact, shown.join("\n"));
    }
    println!("tempera palette: {} channels compared, {} exactly equal, rest within +-1", compared, exact);
}
