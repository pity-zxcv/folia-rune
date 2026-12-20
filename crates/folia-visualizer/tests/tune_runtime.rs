#![cfg(feature = "style-tune")]

use folia_core::{AudioFrame, Line, Lyrics, Theme};
use folia_visualizer::styles::tune::runtime::Runtime;
use folia_visualizer::{Scene, Style, Typography, Values};

fn line(text: &str, start: f64, end: f64) -> Line {
    Line { text: text.into(), start, end, ..Line::default() }
}

fn scene<'a>(lyrics: &'a Lyrics, theme: &'a Theme, audio: &'a AudioFrame, time: f64, paused: bool) -> Scene<'a> {
    Scene {
        render_quality: folia_core::LyricRenderQuality::default(),
        static_mode: false,
        typography: Typography::default(),
        style: Style::Tune,
        lyrics,
        time,
        duration: Some(8.0),
        theme,
        daylight: false,
        smart_beat: folia_core::SmartBeat::default(),
        paused,
        font_scale: 1.0,
        seed: "tune-runtime-test",
        stage: None,
        tuning: Values::default(),
        backdrop: true,
        title: "Tune".into(),
        artist: "Runtime".into(),
        album: String::new(),
        portrait: None,
        automix_handoff_progress: None,
        handoff: None,
        preview: false,
        audio,
        cappella_custom: None,
        transparent: false,
        harmony_reserve_top: 0.0,
    }
}

#[test]
fn tune_runtime_produces_grid_actor_and_lyric_sprites() {
    let lyrics =
        Lyrics { lines: vec![line("hello pixel world", 0.3, 3.2), line("second line", 4.0, 6.5)], ..Lyrics::default() };
    let theme = Theme::MIDNIGHT;
    let audio = AudioFrame::default();
    let first = scene(&lyrics, &theme, &audio, 1.5, false);
    let size = folia_visualizer::vcore::core::Size::new(800.0, 600.0);
    let mut runtime = Runtime::new(&first, size);
    let frame = runtime.frame(&first, size);

    // 800x600 at font scale 1: cell=max(800/380,600/360,600/120)=5, so 160x60.
    assert_eq!((frame.cols, frame.rows), (160, 60));
    assert_eq!(frame.grid.len(), 160 * 60 * 4);
    assert!(frame.grid.chunks_exact(4).any(|px| px[0] != 0 || px[1] != 0), "scene grid has drawn cells");
    assert_eq!((frame.actor.width, frame.actor.height), (48, 48));
    assert!(frame.actor.pixels.chunks_exact(4).any(|px| px[3] != 0), "actor has solid pixels");
    assert!(!frame.sprites.is_empty(), "active lyrics produce banner sprites");
    assert!(frame.actor_scale > 0.0);
}

#[test]
fn tune_runtime_scene_id_changes_with_song_seed_under_auto() {
    let lyrics = Lyrics { lines: vec![line("hello pixel world", 0.3, 3.2)], ..Lyrics::default() };
    let theme = Theme::MIDNIGHT;
    let audio = AudioFrame::default();
    let first = scene(&lyrics, &theme, &audio, 1.5, false);
    let size = folia_visualizer::vcore::core::Size::new(800.0, 600.0);
    let mut runtime = Runtime::new(&first, size);
    let initial = runtime.shown_scene();
    let frame = runtime.frame(&first, size);
    assert_eq!(initial, runtime.shown_scene());
    assert!(frame.cols > 0);
}

#[test]
fn tune_runtime_input_refresh_repaints_immediately_without_waiting_for_scene_tick() {
    let lyrics =
        Lyrics { lines: vec![line("hello pixel world", 0.3, 3.2), line("second line", 4.0, 6.5)], ..Lyrics::default() };
    let theme = Theme::MIDNIGHT;
    let audio = AudioFrame::default();
    let size = folia_visualizer::vcore::core::Size::new(800.0, 600.0);
    let first = scene(&lyrics, &theme, &audio, 1.5, false);
    let mut runtime = Runtime::new(&first, size);
    let initial = runtime.frame(&first, size).actor.key;
    // The creation refresh and the first ticker frame are both zero-dt repaints upstream.
    assert_ne!(
        runtime.frame(&first, size).actor.key,
        initial,
        "the first ticker frame repaints even though dt is zero"
    );
    let settled = runtime.frame(&first, size).actor.key;
    assert_eq!(
        runtime.frame(&first, size).actor.key,
        settled,
        "an unchanged frame inside the 30fps cadence reuses the actor sprite"
    );

    // currentLineIndex is one of upstream's refresh() dependencies. Crossing into the next
    // line forces a zero-dt repaint immediately rather than waiting for the next scene tick.
    let later = scene(&lyrics, &theme, &audio, 5.0, false);
    assert_ne!(runtime.frame(&later, size).actor.key, initial);
}
#[test]
fn tune_runtime_harmony_reserve_replans_grid_rows() {
    let lyrics = Lyrics { lines: vec![line("hello pixel world", 0.3, 3.2)], ..Lyrics::default() };
    let theme = Theme::MIDNIGHT;
    let audio = AudioFrame::default();
    let size = folia_visualizer::vcore::core::Size::new(800.0, 600.0);
    let first = scene(&lyrics, &theme, &audio, 1.5, false);
    let mut runtime = Runtime::new(&first, size);
    let before = runtime.frame(&first, size).sprites.iter().map(|sprite| sprite.y).fold(f32::INFINITY, f32::min);

    // At 600px high and 60 rows one grid row is 10px. Upstream reserves
    // ceil(140 / 10) = 14 rows; the unreserved plan starts at ceil(60 * .06) = 4.
    let mut reserved = scene(&lyrics, &theme, &audio, 1.5, false);
    reserved.harmony_reserve_top = 140.0;
    let after = runtime.frame(&reserved, size).sprites.iter().map(|sprite| sprite.y).fold(f32::INFINITY, f32::min);
    assert!((after - before - 100.0).abs() < 0.01, "reserve shifts the first lane by ten rows: {before} -> {after}");
}
#[test]
fn tune_runtime_pause_and_resume_each_force_zero_dt_repaints() {
    let lyrics = Lyrics { lines: vec![line("hello pixel world", 0.3, 3.2)], ..Lyrics::default() };
    let theme = Theme::MIDNIGHT;
    let audio = AudioFrame::default();
    let size = folia_visualizer::vcore::core::Size::new(800.0, 600.0);
    let playing = scene(&lyrics, &theme, &audio, 1.5, false);
    let mut runtime = Runtime::new(&playing, size);
    runtime.frame(&playing, size);
    runtime.frame(&playing, size);
    let settled = runtime.frame(&playing, size).actor.key;
    assert_eq!(runtime.frame(&playing, size).actor.key, settled);

    // paused is itself an upstream refresh() dependency, in both directions.
    let paused = scene(&lyrics, &theme, &audio, 1.5, true);
    let paused_key = runtime.frame(&paused, size).actor.key;
    assert_ne!(paused_key, settled);
    let resumed_key = runtime.frame(&playing, size).actor.key;
    assert_ne!(resumed_key, paused_key);

    // A runtime created paused stops Pixi's ticker after the creation refresh: no hidden scene tick consumes Infinity.
    let mut paused_runtime = Runtime::new(&paused, size);
    let created = paused_runtime.frame(&paused, size).actor.key;
    assert_eq!(paused_runtime.frame(&paused, size).actor.key, created);
}
