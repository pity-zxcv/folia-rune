//! Manual shell-path frame-cost probe (`--ignored`). Unlike the direct core
//! probe this drives HeadlessStepper -> ShellCompositor -> VisualizerProducer,
//! so its CPU stage timings include the same integration path as the windowed
//! player. GPU timestamps are unavailable inside the compositor branch of
//! rune's stepper; wall-step and CPU-stage timings are the useful signals here.

mod common;

use folia_app_rune::build_test_app;
use folia_core::{Line, Lyrics, Word};
use folia_player::{PlayerState, Status};
use folia_shell_rune::shared::ShellShared;
use folia_visualizer::Style;
use rune::tooling::HeadlessStepperConfig;

const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 800.0;
const WARM_FRAMES: usize = 12;
const MEASURE_FRAMES: usize = 48;

fn lyrics() -> Lyrics {
    let mut lines = Vec::new();
    for index in 0..15 {
        let start = index as f64 * 4.0;
        let end = start + 3.7;
        let text = if index % 2 == 0 {
            "the moonlit harbor answers every singing wave tonight"
        } else {
            "花火の声が夜の海へ届いてゆく"
        };
        let count = text.chars().count().max(1) as f64;
        let step = (end - start) / count;
        let words = text
            .chars()
            .enumerate()
            .map(|(word_index, ch)| Word {
                text: ch.to_string(),
                start: start + step * word_index as f64,
                end: start + step * (word_index + 1) as f64,
                syllables: None,
            })
            .collect();
        lines.push(Line { start, end, text: text.to_owned(), words, ..Line::default() });
    }
    Lyrics { lines, word_timed: true, ..Lyrics::default() }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

#[test]
#[ignore = "manual performance diagnostic; not a regression gate"]
fn shell_visualizer_frame_cost_probe() {
    if !common::gpu_viable() { return; }
    let filter = std::env::var("FOLIA_SHELL_PERF").unwrap_or_default();
    let lyrics = lyrics();
    let mut output = String::new();
    for style in Style::ALL {
        if !filter.is_empty() && !filter.split(',').any(|name| name.trim() == style.id()) {
            continue;
        }
        let shared = ShellShared::new();
        let app = build_test_app(shared);
        let config = HeadlessStepperConfig::default().size(WIDTH, HEIGHT).scale(1.0);
        let mut stepper = match app.headless_stepper(config) {
            Ok(stepper) => stepper,
            Err(error) => {
                eprintln!("shell-perf: headless stepper unavailable: {error}");
                return;
            }
        };
        {
            let state = stepper.state_mut();
            state.set_background_mode("common");
            state.config.style = style;
            state.playback.set_track(Some(folia_core::Track {
                id: 42,
                title: "夜の歌".into(),
                artist: Some("Folia Ensemble".into()),
                duration: 60.0,
                ..folia_core::Track::default()
            }));
            state.playback.set_lyrics(Some(lyrics.clone()));
        }
        let mut rows = Vec::new();
        for frame in 0..(WARM_FRAMES + MEASURE_FRAMES) {
            let position = 12.0 + frame as f64 / 60.0;
            stepper.update(|state, _tx| {
                state.playback.apply_status(Status { state: PlayerState::Playing, position, duration: 60.0 });
            });
            let started = std::time::Instant::now();
            let timings = stepper.step_frame().expect("shell perf frame");
            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
            if frame >= WARM_FRAMES {
                let draw_ms = timings
                    .passes
                    .iter()
                    .find(|pass| pass.name == "compositor" || pass.name == "frame")
                    .map(|pass| pass.cpu_ms)
                    .unwrap_or(0.0);
                rows.push(serde_json::json!({
                    "update_ms": timings.update_ms,
                    "layout_ms": timings.layout_ms,
                    "paint_ms": timings.paint_ms,
                    "encode_ms": timings.encode_ms,
                    "draw_cpu_ms": draw_ms,
                    "wall_ms": wall_ms,
                    "extra_passes": timings.extra_passes,
                    "layer_allocations": timings.layer_allocations,
                    "cache_hits": timings.cache_hits,
                    "cache_misses": timings.cache_misses,
                }));
            }
        }
        let series = |key: &str| {
            let mut values: Vec<f64> = rows.iter().filter_map(|row| row[key].as_f64()).collect();
            values.sort_by(f64::total_cmp);
            values
        };
        let update = series("update_ms");
        let layout = series("layout_ms");
        let paint = series("paint_ms");
        let encode = series("encode_ms");
        let draw = series("draw_cpu_ms");
        let wall = series("wall_ms");
        let extra_passes: Vec<u64> = rows.iter().filter_map(|row| row["extra_passes"].as_u64()).collect();
        let layer_allocations: Vec<u64> =
            rows.iter().filter_map(|row| row["layer_allocations"].as_u64()).collect();
        let line = serde_json::json!({
            "style": style.id(),
            "update_mean_ms": mean(&update),
            "layout_mean_ms": mean(&layout),
            "paint_mean_ms": mean(&paint),
            "encode_mean_ms": mean(&encode),
            "draw_cpu_mean_ms": mean(&draw),
            "draw_cpu_p50_ms": percentile(&draw, 0.5),
            "draw_cpu_p95_ms": percentile(&draw, 0.95),
            "wall_mean_ms": mean(&wall),
            "wall_p50_ms": percentile(&wall, 0.5),
            "wall_p95_ms": percentile(&wall, 0.95),
            "extra_passes_mean": extra_passes.iter().sum::<u64>() as f64 / extra_passes.len().max(1) as f64,
            "layer_allocations_total": layer_allocations.iter().sum::<u64>(),
        })
        .to_string();
        println!("shell-perf {line}");
        output.push_str(&line);
        output.push('\n');
    }
    if let Ok(path) = std::env::var("FOLIA_SHELL_PERF_OUT") {
        std::fs::write(path, &output).expect("write shell perf output");
    }
}
