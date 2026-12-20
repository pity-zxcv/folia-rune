//! Headless validation of the Stage 3 skeleton: playback state changes must
//! be visible in the visualizer's rendered output, end to end through the
//! shell compositor — no window.


mod common;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_app_rune::playback::PlaybackView;
use folia_core::{Line, Lyrics, Track};
use folia_player::{PlayerState, Status};
use folia_shell_rune::shared::ShellShared;
use rune::tooling::HeadlessStepperConfig;

static GPU: Mutex<()> = Mutex::new(());

fn fixture_track() -> Track {
    Track {
        id: 42,
        title: "长歌行".into(),
        artist: Some("folia".into()),
        album: Some("rune".into()),
        duration: 8.0,
        ..Track::default()
    }
}

fn fixture_lyrics() -> Lyrics {
    // Classic draws per-word glyphs: lines need timed `words` or nothing
    // renders. Word timings split the line span evenly.
    let line = |start: f64, end: f64, text: &str| {
        let parts: Vec<&str> = text.split(' ').collect();
        let span = (end - start) / parts.len() as f64;
        let words = parts
            .iter()
            .enumerate()
            .map(|(i, w)| folia_core::Word {
                text: (*w).to_owned(),
                start: start + span * i as f64,
                end: start + span * (i + 1) as f64,
                syllables: None,
            })
            .collect();
        Line { start, end, text: text.to_owned(), words, ..Line::default() }
    };
    Lyrics {
        lines: vec![
            line(0.0, 2.0, "first line of the song"),
            line(2.0, 4.0, "second line is different"),
            line(4.0, 6.0, "third line keeps going"),
            line(6.0, 8.0, "final line resolves"),
        ],
        ..Lyrics::default()
    }
}

fn playing_status(position: f64) -> Status {
    Status { state: PlayerState::Playing, position, duration: 8.0 }
}

fn install_playback(view: &mut PlaybackView, position: f64) {
    view.set_track(Some(fixture_track()));
    view.set_lyrics(Some(fixture_lyrics()));
    view.apply_status(playing_status(position));
}

fn wait_gpu_builds() {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while folia_render::gpu_builds().0 > 0 {
        assert!(std::time::Instant::now() < deadline, "GPU pipeline build timed out");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "frame size mismatch");
    if a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
}

fn luminance_coverage(bytes: &[u8]) -> usize {
    bytes.chunks_exact(4).filter(|px| px[0] as u32 + px[1] as u32 + px[2] as u32 > 8).count()
}

#[test]
fn playback_state_changes_reach_visualizer_pixels() {
    if !common::gpu_viable() { return; }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(960.0, 600.0).scale(1.0);
    let mut stepper = match app.headless_stepper(config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("headless stepper unavailable (no GPU?): {e}");
            return;
        }
    };

    // Install playback: mid-first-line, playing.
    install_playback(&mut stepper.state_mut().playback, 0.5);
    wait_gpu_builds();
    for _ in 0..3 {
        stepper.step_frame().expect("warmup frame");
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    wait_gpu_builds();
    stepper.step_frame().expect("warm frame");

    // Sanity: the visualizer paints a substantial share of the window.
    let base = stepper.read_rgba_buffer().expect("base readback");
    let total = (base.width * base.height) as usize;
    let covered = luminance_coverage(&base.bytes);
    assert!(covered > total / 4, "visualizer painted only {covered}/{total} pixels");

    // Advance playback across a lyric-line boundary (line 1 -> line 3): the
    // text content must change pixels. Freeze the clock between the two
    // captures so every differing pixel is attributable to the state push.
    let before = stepper.read_rgba_buffer().expect("before readback").bytes;
    let state = stepper.state_mut();
    state.playback.apply_status(playing_status(4.5));
    stepper.step_frame().expect("line transition frame");
    let after = stepper.read_rgba_buffer().expect("after readback").bytes;
    let diff = mean_abs_diff(&before, &after);
    assert!(diff > 0.5, "lyric line transition changed almost nothing (mean abs diff {diff:.3})");

    // Playing motion: advancing the playback clock moves pixels (word glow
    // and springs follow scene time). This is the playback→render loop the
    // skeleton exists to prove.
    let before_motion = stepper.read_rgba_buffer().expect("motion base").bytes;
    for _ in 0..6 {
        stepper.state_mut().playback.tick(0.05);
        stepper.step_frame().expect("motion frame");
    }
    let motion = stepper.read_rgba_buffer().expect("motion readback").bytes;
    let diff = mean_abs_diff(&before_motion, &motion);
    assert!(diff > 0.5, "advancing playback moved almost nothing (mean abs diff {diff:.3})");

    // Pause: playback-driven content freezes and the animating signal the
    // shell consumes flips off. Upstream Latent deliberately keeps wall-clock
    // background motion while paused, so isolate the playback-driven half on
    // Common's static no-cover background.
    let state = stepper.state_mut();
    assert!(folia_visualizer_rune::VisualizerState::visualizer_animating(state));
    state.set_background_mode("common");
    state.playback.apply_status(Status { state: PlayerState::Paused, position: 4.5, duration: 8.0 });
    assert!(!folia_visualizer_rune::VisualizerState::visualizer_animating(state));
    // Let the pause and background transitions settle, then verify true freeze.
    stepper.runtime_mut().settle_all();
    stepper.step_frame().expect("settle frame");
    let paused_base = stepper.read_rgba_buffer().expect("paused base").bytes;
    for _ in 0..4 {
        stepper.step_frame().expect("paused frame");
    }
    let paused = stepper.read_rgba_buffer().expect("paused readback").bytes;
    let frozen = mean_abs_diff(&paused_base, &paused);
    assert!(frozen < 0.01, "paused playback still moved pixels (mean abs diff {frozen:.3})");
}

/// The remaining playback surfaces: artwork and smart-beat analysis must
/// reach pixels through the same scene wiring. Monet draws the portrait in
/// its right column (visible at 960px wide); Pendolo's drumhead wave follows
/// `smart_beat.drums`.
#[test]
fn artwork_and_analysis_reach_visualizer_pixels() {
    if !common::gpu_viable() { return; }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build_test_app(shared);
    let config = HeadlessStepperConfig::default().size(960.0, 600.0).scale(1.0);
    let mut stepper = match app.headless_stepper(config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("headless stepper unavailable (no GPU?): {e}");
            return;
        }
    };

    install_playback(&mut stepper.state_mut().playback, 3.0);
    wait_gpu_builds();

    // --- Portrait through Monet ---
    stepper.state_mut().config.style = folia_visualizer::Style::Monet;
    for _ in 0..30 {
        stepper.step_frame().expect("monet warmup");
    }
    // Freeze motion so the comparison isolates the artwork: pause settles
    // physics, then both captures happen at the same scene time.
    stepper.state_mut().playback.apply_status(Status {
        state: PlayerState::Paused,
        position: 3.0,
        duration: 8.0,
    });
    for _ in 0..12 {
        stepper.step_frame().expect("monet settle");
    }
    let without_art = stepper.read_rgba_buffer().expect("no-art readback").bytes;

    // A flat saturated-red square is unmistakable wherever Monet paints it.
    let mut rgba = vec![0u8; 64 * 64 * 4];
    for px in rgba.chunks_exact_mut(4) {
        px[0] = 220;
        px[1] = 30;
        px[2] = 30;
        px[3] = 255;
    }
    stepper.state_mut().playback.set_portrait(Some(folia_app_rune::playback::PortraitPixels {
        width: 64,
        height: 64,
        rgba: std::sync::Arc::from(rgba),
    }));
    for _ in 0..30 {
        stepper.step_frame().expect("portrait intro frames");
    }
    let with_art = stepper.read_rgba_buffer().expect("art readback").bytes;
    let diff = mean_abs_diff(&without_art, &with_art);
    assert!(diff > 0.5, "portrait artwork changed almost nothing in Monet (mean abs diff {diff:.3})");

    // --- Drum analysis through Pendolo ---
    // The drumhead effect runs only while playing (wall-clock escapement),
    // so this half cannot use the pause-freeze trick. Instead: measure the
    // baseline frame-to-frame motion first, then fire a drum hit and require
    // the change to dwarf that baseline. The effect is settings-gated in
    // production, exactly as the iced shell wires it.
    stepper.state_mut().playback.set_portrait(None);
    stepper.state_mut().config.style = folia_visualizer::Style::Pendolo;
    stepper.state_mut().config.smart_beat.mode = folia_store::SmartBeatMode::On;
    stepper.state_mut().config.smart_beat.set_enabled(folia_store::PENDOLO_DRUMHEAD, true);
    stepper.state_mut().playback.apply_status(playing_status(3.0));
    for _ in 0..30 {
        stepper.step_frame().expect("pendolo warmup");
    }
    wait_gpu_builds();
    stepper.step_frame().expect("pendolo warm frame");

    // Baseline motion across two adjacent frames, no drums anywhere.
    let base_a = stepper.read_rgba_buffer().expect("baseline a").bytes;
    stepper.state_mut().playback.tick(0.016);
    stepper.step_frame().expect("baseline frame");
    let base_b = stepper.read_rgba_buffer().expect("baseline b").bytes;
    let baseline = mean_abs_diff(&base_a, &base_b);

    // Plant a kick just ahead of the playback clock so the next tick crosses
    // it: drum_frame fires it at full strength on that frame.
    let now = stepper.state().playback.status().position;
    let drums = folia_core::DrumHits {
        times: vec![now + 0.008],
        strengths: vec![1.0],
        kinds: vec![0],
        until: None,
    };
    stepper.state_mut().playback.set_analysis(
        None,
        Some(std::sync::Arc::new(drums)),
        None,
    );
    // Let the analysis cursor position itself on a hitless frame first.
    stepper.step_frame().expect("cursor frame");
    let before_hit = stepper.read_rgba_buffer().expect("pre-hit").bytes;
    stepper.state_mut().playback.tick(0.016);
    stepper.step_frame().expect("hit frame");
    let hit = stepper.read_rgba_buffer().expect("hit readback").bytes;
    let diff = mean_abs_diff(&before_hit, &hit);
    let floor = 0.1f64.max(baseline * 3.0);
    assert!(
        diff > floor,
        "drum analysis changed almost nothing in Pendolo (hit diff {diff:.3}, baseline motion {baseline:.3})"
    );
}
