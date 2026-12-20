//! Golden test: hanabi text layout (layoutText + wordScales) dumped from the Electron
//! original. All 9 layout types × 2 seeds with a mixed CJK/latin/punct/space line —
//! every placed glyph field compared at 1e-9 plus rows/fit/bounds.

use folia_visualizer::styles::hanabi::layout::{layout_text, word_scales, GlyphInput, LayoutParams, WordInput};
use folia_visualizer::styles::hanabi::types::TextLayout;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn layout_of(s: &str) -> TextLayout {
    match s {
        "center" => TextLayout::Center,
        "left" => TextLayout::Left,
        "right" => TextLayout::Right,
        "stagger" => TextLayout::Stagger,
        "diagonal" => TextLayout::Diagonal,
        "scatter" => TextLayout::Scatter,
        "vertical" => TextLayout::Vertical,
        "vertical-split" => TextLayout::VerticalSplit,
        "arc" => TextLayout::Arc,
        other => panic!("unknown layout {other}"),
    }
}

#[test]
fn hanabi_layout_matches_electron() {
    let raw = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hanabi_layout.json")).unwrap();
    let fixture: Value = serde_json::from_str(&raw).unwrap();
    let mut errors: Vec<String> = Vec::new();
    let mut compared = 0usize;

    for case in fixture["cases"].as_array().unwrap() {
        let label = case["seed"].as_str().unwrap().to_string();
        let glyphs: Vec<GlyphInput> = case["glyphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| GlyphInput {
                char: g["char"].as_str().unwrap().to_string(),
                advance: num(g, "advance"),
                blank: g["blank"].as_bool().unwrap(),
                upright: g["upright"].as_bool().unwrap(),
                word: g["word"].as_u64().unwrap() as usize,
            })
            .collect();
        let words: Vec<WordInput> = case["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| WordInput {
                start: w["start"].as_u64().unwrap() as usize,
                end: w["end"].as_u64().unwrap() as usize,
                blank: w["blank"].as_bool().unwrap(),
                space: w["space"].as_bool().unwrap(),
                scale: num(w, "scale"),
            })
            .collect();
        let p = &case["params"];
        let params = LayoutParams {
            layout: layout_of(p["layout"].as_str().unwrap()),
            region_width: num(p, "regionWidth"),
            region_height: num(p, "regionHeight"),
            font_px: num(p, "fontPx"),
            tilt: num(p, "tilt"),
            tracking: num(p, "tracking"),
            word_gap: num(p, "wordGap"),
            line_height: num(p, "lineHeight"),
            min_advance: num(p, "minAdvance"),
            stair_step: num(p, "stairStep"),
            padding: num(p, "padding"),
        };
        let placement = layout_text(&glyphs, &words, &params, &label);
        let up = &case["placement"];

        // Top-level invariants.
        if placement.glyphs.len() != up["glyphs"].as_array().unwrap().len() {
            errors.push(format!("{label}: glyph count {} vs upstream {}", placement.glyphs.len(), up["glyphs"].as_array().unwrap().len()));
            continue;
        }
        if !close(placement.font_px, num(up, "fontPx")) {
            errors.push(format!("{label}.fontPx: rust {} vs upstream {}", placement.font_px, num(up, "fontPx")));
        }
        if !close(placement.fit, num(up, "fit")) {
            errors.push(format!("{label}.fit: rust {} vs upstream {}", placement.fit, num(up, "fit")));
        }
        for (key, rv) in
            [("x", placement.bounds.x), ("y", placement.bounds.y), ("width", placement.bounds.width), ("height", placement.bounds.height)]
        {
            let uv = num(&up["bounds"], key);
            if !close(rv, uv) {
                errors.push(format!("{label}.bounds.{key}: rust {rv} vs upstream {uv}"));
            }
        }
        if placement.vertical != up["vertical"].as_bool().unwrap() {
            errors.push(format!("{label}.vertical mismatch"));
        }
        // Rows structure.
        let up_rows = up["rows"].as_array().unwrap();
        if placement.rows.len() != up_rows.len() {
            errors.push(format!("{label}: row count {} vs upstream {}", placement.rows.len(), up_rows.len()));
        } else {
            for (ri, (row, urow)) in placement.rows.iter().zip(up_rows.iter()).enumerate() {
                let uindices: Vec<u64> = urow.as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
                let rindices: Vec<u64> = row.iter().map(|i| *i as u64).collect();
                if rindices != uindices {
                    errors.push(format!("{label} row{ri}: rust {rindices:?} vs upstream {uindices:?}"));
                }
            }
        }
        // Glyphs.
        for (gi, (glyph, ug)) in placement.glyphs.iter().zip(up["glyphs"].as_array().unwrap().iter()).enumerate() {
            compared += 1;
            for (key, rv) in [
                ("x", glyph.x),
                ("y", glyph.y),
                ("size", glyph.size),
                ("advance", glyph.advance),
                ("angle", glyph.angle),
                ("rotation", glyph.rotation),
                ("boxW", glyph.box_w),
                ("boxH", glyph.box_h),
            ] {
                let uv = num(ug, key);
                if !close(rv, uv) {
                    errors.push(format!("{label} glyph{gi}.{key}: rust {rv} vs upstream {uv}"));
                }
            }
            if glyph.char != ug["char"].as_str().unwrap() {
                errors.push(format!("{label} glyph{gi}.char mismatch"));
            }
            if glyph.row as u64 != ug["row"].as_u64().unwrap() {
                errors.push(format!("{label} glyph{gi}.row: rust {} vs upstream {}", glyph.row, ug["row"]));
            }
            if glyph.blank != ug["blank"].as_bool().unwrap() {
                errors.push(format!("{label} glyph{gi}.blank mismatch"));
            }
        }
    }

    // wordScales.
    for case in fixture["scales"].as_array().unwrap() {
        let words: Vec<(String, bool, bool)> = case["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (w["text"].as_str().unwrap().to_string(), w["blank"].as_bool().unwrap(), w["space"].as_bool().unwrap()))
            .collect();
        let scales = word_scales(&words, num(case, "emphasis"), case["seed"].as_str().unwrap());
        let up: Vec<f64> = case["scales"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        if scales.len() != up.len() {
            errors.push(format!("wordScales {}: count mismatch", case["seed"]));
        } else {
            for (i, (r, u)) in scales.iter().zip(up.iter()).enumerate() {
                compared += 1;
                if !close(*r, *u) {
                    errors.push(format!("wordScales {}/{}[{i}]: rust {r} vs upstream {u}", case["seed"], num(case, "emphasis")));
                }
            }
        }
    }

    if !errors.is_empty() {
        let shown: Vec<String> = errors.iter().take(30).cloned().collect();
        panic!("{} divergences across {} glyphs:\n{}", errors.len(), compared, shown.join("\n"));
    }
    println!("hanabi layout: {} glyphs/scales, zero divergence", compared);
}
