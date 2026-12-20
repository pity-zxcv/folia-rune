//! Golden test: hanabi color logic (ensureContrast contrast-correction sweep, backdrop
//! selection, glyph color resolution) and catalog burst presets, dumped from the
//! Electron original. Exact u32 equality on colors, 1e-9 on spec numerics.

use folia_visualizer::styles::hanabi::catalog::burst_preset;
use folia_visualizer::styles::hanabi::color::{ensure_contrast, hanabi_backdrop_of, resolve_glyph_colors, HanabiPalette};
use folia_visualizer::styles::hanabi::types::BurstKind;
use serde_json::Value;

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn hex(v: &Value) -> u32 {
    v.as_u64().unwrap() as u32
}

fn palette_of(v: &Value) -> HanabiPalette {
    HanabiPalette {
        ink: hex(&v["ink"]),
        paper: hex(&v["paper"]),
        blocks: vec![],
        sparks: v["sparks"].as_array().unwrap().iter().map(hex).collect(),
        accent: hex(&v["accent"]),
        glow: hex(&v["glow"]),
    }
}

fn burst_kind(s: &str) -> BurstKind {
    match s {
        "kiku" => BurstKind::Kiku,
        "botan" => BurstKind::Botan,
        "yanagi" => BurstKind::Yanagi,
        "kamuro" => BurstKind::Kamuro,
        "senrin" => BurstKind::Senrin,
        "ring" => BurstKind::Ring,
        "heart" => BurstKind::Heart,
        "star" => BurstKind::Star,
        "palm" => BurstKind::Palm,
        "crossette" => BurstKind::Crossette,
        "strobe" => BurstKind::Strobe,
        "hachi" => BurstKind::Hachi,
        "willow-ring" => BurstKind::WillowRing,
        "mine" => BurstKind::Mine,
        other => panic!("unknown burst kind {other}"),
    }
}

#[test]
fn hanabi_color_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_color.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    for case in fixture["contrasts"].as_array().unwrap() {
        compared += 1;
        let (c, a, min) = (hex(&case["color"]), hex(&case["against"]), num(case, "min"));
        let rust = ensure_contrast(c, a, min);
        let up = hex(&case["result"]);
        if rust != up {
            errors.push(format!("ensureContrast({c:#x}, {a:#x}, {min}): rust {rust:#x} vs upstream {up:#x}"));
        }
    }
    for case in fixture["backdrops"].as_array().unwrap() {
        compared += 1;
        let rust = hanabi_backdrop_of(&palette_of(&case["palette"]));
        let up = hex(&case["backdrop"]);
        if rust != up {
            errors.push(format!("backdrop: rust {rust:#x} vs upstream {up:#x}"));
        }
    }
    for case in fixture["glyphs"].as_array().unwrap() {
        compared += 1;
        let colors = resolve_glyph_colors(&palette_of(&case["palette"]), hex(&case["base"]), hex(&case["under"]));
        let up = &case["result"];
        for (key, rv) in [("ink", colors.ink), ("sung", colors.sung), ("flash", colors.flash), ("back", colors.back)] {
            let uv = hex(&up[key]);
            if rv != uv {
                errors.push(format!("glyphColors.{key} (base {:#x} under {:#x}): rust {rv:#x} vs upstream {uv:#x}", hex(&case["base"]), hex(&case["under"])));
            }
        }
    }
    for case in fixture["presets"].as_array().unwrap() {
        let kind_s = case["kind"].as_str().unwrap();
        for (suffix, colors) in [("spec", vec![0, 1, 2]), ("specColors", vec![5, 2, 9])] {
            compared += 1;
            let spec = burst_preset(burst_kind(kind_s), colors.clone());
            let up = &case[suffix];
            let label = format!("preset/{kind_s}/{suffix}");
            for (key, rv) in
                [("count", spec.count as f64), ("radius", spec.radius), ("duration", spec.duration), ("trail", spec.trail), ("twinkle", spec.twinkle)]
            {
                let uv = num(up, key);
                if (rv - uv).abs() > 1e-9 {
                    errors.push(format!("{label}.{key}: rust {rv} vs upstream {uv}"));
                }
            }
            let up_colors: Vec<u64> = up["colors"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
            let rust_colors: Vec<u64> = spec.colors.iter().map(|c| *c as u64).collect();
            if rust_colors != up_colors {
                errors.push(format!("{label}.colors: rust {rust_colors:?} vs upstream {up_colors:?}"));
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} cases:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("hanabi color: {} cases, zero divergence", compared);
}
