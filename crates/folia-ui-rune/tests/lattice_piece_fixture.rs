//! Fixture verification of the per-piece update chain (latticeLyricScene
//! update()) against upstream executing with fake pixi primitives and a
//! deterministic raster mirrored here.

use folia_ui_rune::lattice_lyrics::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("lattice_piece_fixtures.json")).expect("fixture json parses")
}

fn f(v: &Value) -> f64 {
    v.as_f64().expect("number")
}

fn assert_f64_eq(actual: f64, expected: f64, ctx: &str) {
    if actual.to_bits() == expected.to_bits() {
        return;
    }
    if actual.is_nan() && expected.is_nan() {
        return;
    }
    let ulps = (actual.to_bits() as i128 - expected.to_bits() as i128).abs();
    assert!(ulps <= 2, "bit mismatch at {ctx}: {actual} vs {expected} ({ulps} ulps)");
}

fn synthetic_measure(text: &str, font: &str) -> (f64, f64) {
    let size = font
        .split("px")
        .next()
        .and_then(|head| head.split_whitespace().last())
        .and_then(|px| px.parse::<f64>().ok())
        .unwrap_or(16.0);
    let mut width = 0.0;
    for ch in text.chars() {
        let cp = ch as u32;
        width += size * (0.4 + (cp % 13) as f64 * 0.05);
    }
    let first = text.chars().next().map(|ch| ch as u32).unwrap_or(0);
    (width, size * 1.02 + (first % 3) as f64)
}

/// The generator's deterministic fake rasterize, mirrored.
fn fake_rasterize(text: &str, font: &str, font_px: f64) -> (f64, f64, f64) {
    let (text_width, _) = synthetic_measure(text, font);
    let pad = (font_px * 0.5).max(2.0).ceil();
    let width = (text_width + pad * 2.0).ceil().max(1.0);
    let height = (font_px * 1.3 + pad * 2.0).ceil();
    (width, height, pad)
}

#[test]
fn piece_chain_matches_upstream() {
    let json = fixtures();
    let typo = &json["typography"];
    let font_px = f(&typo["fontPx"]);
    let line_height = f(&typo["lineHeight"]);
    let translation_line_height = f(&typo["translationLineHeight"]);
    let font = typo["font"].as_str().expect("font");
    let translation_font = typo["translationFont"].as_str().expect("translationFont");
    let translation_px = f(&typo["translationPx"]);
    // The theme primary #fffaee in 0-1 channels (the fake Color parse).
    let base_rgb = [1.0, 250.0 / 255.0, 238.0 / 255.0];
    let subtitle_rgb = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0];
    let accent_rgb = [136.0 / 255.0, 204.0 / 255.0, 1.0];
    let mut mismatches = 0;

    for scenario in json["scenarios"].as_array().expect("scenarios") {
        let label = scenario["label"].as_str().expect("label");
        let chorus = label == "chorus-active";
        // accent: chorus mixes primary into the accent colour at 0.48;
        // otherwise colorWithAlpha only changes alpha — channels identical.
        let word_main: [f64; 3] = if chorus {
            [
                (1.0 + (accent_rgb[0] - 1.0) * 0.48),
                (250.0 / 255.0 + (accent_rgb[1] - 250.0 / 255.0) * 0.48),
                (238.0 / 255.0 + (accent_rgb[2] - 238.0 / 255.0) * 0.48),
            ]
        } else {
            base_rgb
        };
        let rows = scenario["rows"].as_u64().expect("rows") as u32;
        let text_height = f(&scenario["textHeight"]);
        let pieces = scenario["layoutPieces"].as_array().expect("pieces");
        for frame in scenario["frames"].as_array().expect("frames") {
            let time = f(&frame["time"]);
            let top = f(&frame["top"]);
            let scale = f(&frame["scale"]);
            let status = scenario["label"].as_str().expect("status");
            let status = if status == "chorus-active" { "active" } else { status };
            let want_pieces = frame["pieces"].as_array().expect("frame pieces");
            // Compute the visible pieces in layout order — creation order upstream.
            let mut visible_index = 0usize;
            let mut compared = 0usize;
            for piece in pieces {
                let translation = piece["translation"].as_bool().expect("translation");
                let timed = piece["timed"].as_bool().expect("timed");
                let use_font = if translation { translation_font } else { font };
                let px = if translation { translation_px } else { font_px };
                let text = piece["text"].as_str().expect("text");
                let (raster_width, raster_height, pad) = fake_rasterize(text, use_font, px);
                let word_rgb = if translation { subtitle_rgb } else { word_main };
                let timings: Vec<(f64, f64)> = piece["graphemeTimings"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .map(|t| (f(&t["startTime"]), f(&t["endTime"])))
                            .collect()
                    })
                    .unwrap_or_default();
                let offsets: Vec<f64> = piece["offsets"].as_array().expect("offsets").iter().map(f).collect();
                let start = piece["startTime"].as_f64().unwrap_or(f64::INFINITY);
                let end = piece["endTime"].as_f64().unwrap_or(f64::INFINITY);
                // The line's render end: normal line 1.0-4.5 — computed by
                // the verified hints derivation.
                let line_render_end = folia_lyrics::RenderHints::of(&folia_core::Line {
                    text: "hello wide world".to_owned(),
                    start: 1.0,
                    end: 4.5,
                    words: vec![
                        folia_core::Word { text: "hello ".to_owned(), start: 1.0, end: 2.0, syllables: None },
                        folia_core::Word { text: "wide ".to_owned(), start: 2.0, end: 3.0, syllables: None },
                        folia_core::Word { text: "world".to_owned(), start: 3.0, end: 4.5, syllables: None },
                    ],
                    ..folia_core::Line::default()
                }).render_end;
                let result = update_piece_frame(
                    piece["row"].as_u64().expect("row") as u32,
                    f(&piece["y"]),
                    translation,
                    timed,
                    start,
                    end,
                    &offsets,
                    &timings,
                    f(&piece["tokenOffset"]),
                    time,
                    status,
                    line_height,
                    translation_line_height,
                    font_px,
                    text_height,
                    rows,
                    300.0,
                    top,
                    scale,
                    false,
                    raster_width,
                    raster_height,
                    pad,
                    chorus,
                    base_rgb,
                    word_rgb,
                    line_render_end,
                );
                if result.is_none() {
                    continue;
                }
                let got = result.expect("visible");
                if visible_index >= want_pieces.len() {
                    mismatches += 1;
                    eprintln!("{label} time {time} top {top}: extra visible piece {visible_index}");
                    break;
                }
                let want = &want_pieces[visible_index];
                let ctx = format!("{label} t{time} top{top} piece{visible_index}");
                assert_f64_eq(got.progress, f(&want["uProgress"]), &ctx);
                assert_eq!(got.passed, want["uPassed"].as_f64().expect("passed") == 1.0, "{ctx} passed");
                assert_f64_eq(got.front_norm, f(&want["uFront"]), &ctx);
                assert_f64_eq(got.softness_norm, f(&want["uSoftness"]), &ctx);
                assert_f64_eq(got.vertical_fade.0, f(&want["uVerticalFade"][0]), &ctx);
                assert_f64_eq(got.vertical_fade.1, f(&want["uVerticalFade"][1]), &ctx);
                // meshY = y - pad.
                assert_f64_eq(got.y - pad, f(&want["meshY"]), &ctx);
                // uBase alpha: 0.68 translation, else the passed baseAlpha 0.34.
                let want_base_alpha = f(&want["uBase"][3]);
                if translation {
                    assert_f64_eq(0.68, want_base_alpha, &ctx);
                } else {
                    assert_f64_eq(0.34, want_base_alpha, &ctx);
                }
                // Glow: alpha and tint channels.
                let glow = &want["glow"][0];
                assert_f64_eq(got.glow_alpha, f(&glow["alpha"]), &ctx);
                let want_tint = glow["tint"].as_u64().expect("tint") as u32;
                let got_tint = ((got.glow_rgb.0 as u32) << 16) | ((got.glow_rgb.1 as u32) << 8) | got.glow_rgb.2 as u32;
                assert_eq!(got_tint, want_tint, "{ctx} tint");
                visible_index += 1;
                compared += 1;
            }
            if compared != want_pieces.len() {
                mismatches += 1;
                eprintln!("{label} time {time} top {top}: compared {compared} vs {} upstream pieces", want_pieces.len());
            }
        }
    }
    assert_eq!(mismatches, 0, "{mismatches} piece-chain mismatches");
}
