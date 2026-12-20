//! Fixture verification of the lyric lifecycle machine against upstream's
//! createLatticeLyricRuntime executing with mocked pixi/scene/raster but
//! the real layout chain, the real springs and the real clock script.

use std::collections::HashMap;

use folia_core::{Line, Word};
use folia_ui_rune::lattice_lyrics::*;
use serde_json::Value;

fn fixtures() -> Value {
    serde_json::from_str(include_str!("lattice_lifecycle_fixtures.json")).expect("fixture json parses")
}

fn assert_f64_eq(actual: f64, expected: f64, ctx: &str) {
    if actual.to_bits() == expected.to_bits() {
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

#[test]
fn lifecycle_matches_upstream() {
    let json = fixtures();
    let lines: Vec<Line> = json["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| Line {
            text: line["text"].as_str().expect("text").to_owned(),
            start: line["start"].as_f64().expect("start"),
            end: line["end"].as_f64().expect("end"),
            words: line["words"]
                .as_array()
                .expect("words")
                .iter()
                .map(|w| Word {
                    text: w["text"].as_str().expect("wt").to_owned(),
                    start: w["start"].as_f64().expect("ws"),
                    end: w["end"].as_f64().expect("we"),
                    syllables: None,
                })
                .collect(),
            ..Line::default()
        })
        .collect();
    let width = json["width"].as_f64().expect("width");
    let height = json["height"].as_f64().expect("height");
    let delta = json["delta"].as_f64().expect("delta");
    // The runtime's input: showSubtitleTranslation false — no translation
    // track; weight 600/500 with any family (the synthetic measure keys on
    // size only, and the font key format matches upstream's).
    let typography = resolve_typography(
        width, height, false, 600, "sans", 500, "sans", &synthetic_measure as &dyn Fn(&str, &str) -> (f64, f64),
    );
    // The layout cache: one per entry key, exactly as refreshEntries
    // computes them once at spawn. Translation empty (showTranslation
    // false); latin fixture text is ltr.
    let mut layouts: HashMap<String, LineLayout> = HashMap::new();

    let mut timeline = LatticeTimeline::new(&lines);
    let mut lifecycle = LyricLifecycle::new();

    // Reindex the upstream log by frame.
    let mut upstream: HashMap<u64, Vec<&Value>> = HashMap::new();
    for record in json["frames"].as_array().expect("frames") {
        upstream
            .entry(record["frame"].as_u64().expect("frame"))
            .or_default()
            .push(record);
    }

    let mut frame_index: u64 = 0;
    let mut mismatches = 0;
    for segment in json["script"].as_array().expect("script") {
        let base = segment["time"].as_f64().expect("time");
        let steps = segment["steps"].as_u64().expect("steps");
        for step in 0..steps {
            let time = base + step as f64 * delta;
            let entries: Vec<VisibleEntry> = timeline.entries_at(&lines, time).to_vec();
            let version = timeline.version;
            // Layouts for any new keys.
            for entry in &entries {
                let line = &lines[entry.index];
                if !layouts.contains_key(&entry.key) {
                    let tokens = display_tokens(line);
                    let layout = layout_line(
                        &tokens,
                        false,
                        "",
                        false,
                        &typography,
                        (width - typography.padding * 2.0).max(1.0),
                        &synthetic_measure as &dyn Fn(&str, &str) -> (f64, f64),
                    );
                    layouts.insert(entry.key.clone(), layout);
                }
            }
            let heights = |key: &str| {
                layouts
                    .get(key)
                    .map(|layout| (layout.height, layout.text_height))
                    .unwrap_or((0.0, 0.0))
            };
            let room = typography.line_height.max(height - typography.padding * 2.0);
            let long_line = |key: &str| {
                layouts
                    .get(key)
                    .map(|layout| resolve_long_line_offset(layout, time, room, typography.line_height))
                    .unwrap_or(0.0)
            };
            let (_moving, frames) = lifecycle.step(
                delta, time, false, height, &typography, &entries, version, &heights, &long_line,
            );
            // Compare against upstream's records for this frame: the same
            // keys in the same iteration order, every number bit-close.
            let want: Vec<&&Value> = upstream
                .get(&frame_index)
                .map(|records| records.iter().filter(|r| r["destroyed"].is_null() || r.get("destroyed").is_none()).collect())
                .unwrap_or_default();
            let want_updates: Vec<&&Value> = want.iter().filter(|r| r["y"].is_f64()).copied().collect();
            if frames.len() != want_updates.len() {
                mismatches += 1;
                eprintln!("frame {frame_index} time {time}: track count {} vs {}", frames.len(), want_updates.len());
            } else {
                for (got, want) in frames.iter().zip(want_updates.iter()) {
                    let wkey = want["key"].as_str().expect("key");
                    if got.key != wkey {
                        mismatches += 1;
                        eprintln!("frame {frame_index}: key {} vs {wkey}", got.key);
                        continue;
                    }
                    let ctx = format!("frame {frame_index} key {wkey}");
                    assert_f64_eq(got.y, want["y"].as_f64().expect("y"), &ctx);
                    assert_f64_eq(got.scale, want["scale"].as_f64().expect("scale"), &ctx);
                    assert_f64_eq(got.alpha, want["alpha"].as_f64().expect("alpha"), &ctx);
                    assert_f64_eq(got.blur, want["blurStrength"].as_f64().expect("blur"), &ctx);
                    assert_eq!(got.blur_enabled, want["blurEnabled"].as_bool().expect("be"), "{ctx} blur_enabled");
                    assert_eq!(got.z_index, want["zIndex"].as_i64().expect("z") as i32, "{ctx} z");
                    assert_f64_eq(got.base_alpha, want["baseAlpha"].as_f64().expect("ba"), &ctx);
                    assert_eq!(got.status, want["status"].as_str().expect("st"), "{ctx} status");
                }
            }
            frame_index += 1;
        }
    }
    assert_eq!(mismatches, 0, "{mismatches} lifecycle mismatches");
}
