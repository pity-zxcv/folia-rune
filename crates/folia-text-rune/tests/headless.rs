//! Headless GPU validation of the harmony overlay render path: the producer
//! runs inside `ShellCompositor` driven by rune's deterministic
//! `HeadlessStepper` — no window, no surface. Covers painted-pixel coverage
//! in the top harmony band, karaoke progression over position, resize, and
//! the release_gpu contract.
//!
//! These tests need a GPU that can run rune's uber shader. On hosts where
//! the device cannot be created or dies during warmup — notably WARP, which
//! refuses the pinned uber shader — every test skips explicitly with a
//! message instead of failing; the owner environment (real GPU) runs them
//! for real with a plain `cargo test`.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use folia_core::{BackgroundVocal, Line, Word};
use folia_shell_rune::ShellWindowState;
use folia_shell_rune::compositor::ShellCompositor;
use folia_shell_rune::shared::ShellShared;
use folia_text_rune::{KaraokeProducer, KaraokeState, MARK_KARAOKE};
use rune::tooling::HeadlessStepperConfig;
use rune::{Cx, El, el};

// GPU tests serialize: the adapter is shared process-wide and the warmup
// timing assumptions do not hold under parallel device creation.
static GPU: Mutex<()> = Mutex::new(());

/// One process-wide probe: a throwaway stepper stepping one frame. GPU
/// device loss is sticky process-wide, so the first contact decides for
/// every test — `Some(())` means the GPU path works, `None` means skip.
static GPU_PROBE: OnceLock<Option<()>> = OnceLock::new();

fn gpu_available() -> bool {
    GPU_PROBE
        .get_or_init(|| {
            let spec = rune::AppSpec::new("karaoke-probe", (320.0, 200.0), init, view);
            let app = rune::App::new(spec);
            let config = HeadlessStepperConfig::default().size(320.0, 200.0).scale(1.0);
            let probe = app
                .headless_stepper(config)
                .and_then(|mut stepper| stepper.step_frame().map(|_| stepper))
                .and_then(|mut stepper| stepper.read_rgba_buffer().map(|_| ()));
            match probe {
                Ok(()) => Some(()),
                Err(error) => {
                    eprintln!("SKIP: headless GPU unavailable for karaoke tests ({error})");
                    None
                }
            }
        })
        .is_some()
}

struct TestState {
    shared: Arc<ShellShared>,
    visible: bool,
    lines: Vec<Line>,
    position: f64,
}

impl ShellWindowState for TestState {
    fn shell_shared(&self) -> &Arc<ShellShared> {
        &self.shared
    }
    fn shell_set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }
}

impl KaraokeState for TestState {
    fn karaoke_lines(&self) -> &[Line] {
        &self.lines
    }
    fn karaoke_position(&self) -> f64 {
        self.position
    }
}

fn vocal(text: &str, start: f64, end: f64, translation: Option<&str>) -> BackgroundVocal {
    BackgroundVocal {
        text: text.to_owned(),
        start,
        end,
        translation: translation.map(str::to_owned),
        words: vec![Word { text: text.to_owned(), start, end, syllables: None }],
        ..BackgroundVocal::default()
    }
}

fn lyric_lines() -> Vec<Line> {
    // Main lines carry timed background vocals — the harmony overlay's input.
    vec![
        Line {
            start: 0.0,
            end: 4.0,
            background_vocals: vec![vocal("夜の闇を駆け抜けて", 0.0, 4.0, None)],
            ..Line::default()
        },
        Line {
            start: 4.0,
            end: 8.0,
            background_vocals: vec![vocal("光を探し続ける", 4.0, 8.0, None)],
            ..Line::default()
        },
    ]
}

fn view(_s: &TestState, _cx: &mut Cx<TestState>) -> El {
    el().key("lyrics").effect(MARK_KARAOKE).w_full().h_full()
}

fn init() -> TestState {
    TestState { shared: ShellShared::new(), visible: true, lines: lyric_lines(), position: 2.0 }
}

fn build(shared: Arc<ShellShared>) -> rune::App<TestState> {
    let spec = rune::AppSpec::new("karaoke-headless", (960.0, 600.0), init, view);
    rune::App::new(spec).compositor(ShellCompositor::new(shared, KaraokeProducer::new(MARK_KARAOKE)))
}

fn stepper(app: rune::App<TestState>) -> Option<rune::tooling::HeadlessStepper<TestState>> {
    if !gpu_available() {
        return None;
    }
    let config = HeadlessStepperConfig::default().size(960.0, 600.0).scale(1.0);
    match app.headless_stepper(config) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("SKIP: headless stepper unavailable ({e})");
            None
        }
    }
}

/// Count pixels in a vertical band of the frame whose luminance clearly
/// exceeds the transparent background.
fn lit_pixels(frame: &rune::tooling::RgbaFrame, band: (f32, f32)) -> usize {
    let (top, bottom) = band;
    let mut lit = 0usize;
    let y0 = (frame.height as f32 * top) as u32;
    let y1 = (frame.height as f32 * bottom) as u32;
    for y in y0..y1.min(frame.height) {
        for x in 0..frame.width {
            let offset = ((y * frame.width + x) * 4) as usize;
            let px = &frame.bytes[offset..offset + 4];
            if px[0] as u32 + px[1] as u32 + px[2] as u32 > 24 {
                lit += 1;
            }
        }
    }
    lit
}

/// The harmony band: the overlay sits at HARMONY_TOP_PX (76 px) below the
/// slot top — for a 600 px frame that is the 0.10–0.32 vertical slice.
const HARMONY_BAND: (f32, f32) = (0.10, 0.32);
/// Where the pre-refactor unified rasterizer drew the main line; the harmony
/// overlay must leave it empty.
const MAIN_BAND: (f32, f32) = (0.30, 0.55);

#[test]
fn harmony_text_paints_through_shell_compositor() {
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build(shared.clone());
    let Some(mut stepper) = stepper(app) else { return };

    for _ in 0..3 {
        if stepper.step_frame().is_err() {
            eprintln!("SKIP: GPU device lost during warmup");
            return;
        }
    }

    let frames = shared.frame_count.load(Ordering::Acquire);
    assert!(frames >= 2, "shell compositor drew {frames} frames");

    let frame = stepper.read_rgba_buffer().expect("readback");
    let lit = lit_pixels(&frame, HARMONY_BAND);
    assert!(lit > 200, "harmony vocal painted only {lit} pixels in the top band");
    // The unified main-line rasterizer is gone: upstream renders main lyrics
    // per visualizer style, never in this overlay.
    let main = lit_pixels(&frame, (0.40, 0.60));
    assert_eq!(main, 0, "main-line pixels found at the slot centre — the unified overlay is back?");
}

#[test]
fn harmony_progress_increases_sung_coverage() {
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build(shared.clone());
    let Some(mut stepper) = stepper(app) else { return };

    // Sung graphemes paint at full alpha over the dimmed base: total
    // luminance of the harmony band grows as position advances through the
    // vocal. Compare the mean luminance early vs late — no exact-pixel
    // goldens, just the progression invariant the sweep exists for.
    fn band_mean(frame: &rune::tooling::RgbaFrame) -> f64 {
        let mut sum = 0f64;
        let mut count = 0u64;
        let y0 = (frame.height as f32 * HARMONY_BAND.0) as u32;
        let y1 = (frame.height as f32 * HARMONY_BAND.1) as u32;
        for y in y0..y1.min(frame.height) {
            for x in 0..frame.width {
                let offset = ((y * frame.width + x) * 4) as usize;
                let px = &frame.bytes[offset..offset + 4];
                sum += px[0] as f64 + px[1] as f64 + px[2] as f64;
                count += 1;
            }
        }
        sum / count.max(1) as f64
    }

    stepper.update(|state: &mut TestState, _tx| state.position = 0.2);
    if stepper.step_frame().is_err() {
        eprintln!("SKIP: GPU device lost at early position");
        return;
    }
    let early = band_mean(&stepper.read_rgba_buffer().expect("readback early"));

    stepper.update(|state: &mut TestState, _tx| state.position = 3.9);
    stepper.step_frame().expect("step at late position");
    stepper.step_frame().expect("settle");
    let late = band_mean(&stepper.read_rgba_buffer().expect("readback late"));

    assert!(late > early * 1.2, "sung coverage did not grow with position: early {early}, late {late}");
}

#[test]
fn resize_and_recreate_do_not_break_the_text_path() {
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = build(shared.clone());
    let Some(mut stepper) = stepper(app) else { return };

    for _ in 0..2 {
        if stepper.step_frame().is_err() {
            eprintln!("SKIP: GPU device lost during warmup");
            return;
        }
    }
    stepper.resize((640.0, 400.0), 1.0).expect("resize");
    stepper.step_frame().expect("post-resize frame");
    stepper.step_frame().expect("post-resize frame 2");

    let frame = stepper.read_rgba_buffer().expect("readback");
    assert_eq!((frame.width, frame.height), (640, 400));
    // After resizing to 400 px tall the harmony band is the same fraction.
    let lit = lit_pixels(&frame, HARMONY_BAND);
    assert!(lit > 100, "harmony text did not repaint after resize ({lit} lit)");

    // HiDPI rescale: rasterization scale changes, the glyph atlas re-keys.
    stepper.resize((640.0, 400.0), 2.0).expect("rescale");
    stepper.step_frame().expect("post-rescale frame");
    let frame = stepper.read_rgba_buffer().expect("readback scaled");
    assert_eq!((frame.width, frame.height), (1280, 800));
    let lit = lit_pixels(&frame, HARMONY_BAND);
    assert!(lit > 100, "harmony text did not repaint after rescale ({lit} lit)");
}

/// A long vocal wraps within the 896 px cap and its translation row paints
/// beneath it, both through the GPU path.
#[test]
fn wrapped_vocal_and_alternate_row_paint() {
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = {
        let spec = rune::AppSpec::new("karaoke-wrap", (960.0, 600.0), || TestState {
            shared: ShellShared::new(),
            visible: true,
            lines: vec![Line {
                start: 0.0,
                end: 6.0,
                background_vocals: vec![vocal(
                    "A very long harmony vocal line of lyric text that must wrap at least twice within the width we give it, and a second equally long sentence so the 896px cap really wraps it",
                    0.0,
                    6.0,
                    Some("とても長いハーモニー"),
                )],
                ..Line::default()
            }],
            position: 3.0,
        }, view);
        rune::App::new(spec).compositor(ShellCompositor::new(shared.clone(), KaraokeProducer::new(MARK_KARAOKE)))
    };
    let Some(mut stepper) = stepper(app) else { return };

    for _ in 0..3 {
        if stepper.step_frame().is_err() {
            eprintln!("SKIP: GPU device lost during warmup");
            return;
        }
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    // The vocal wraps across rows starting at 76 px; the translation row's
    // ink sits just under the two-row block (roughly 126–147 px here). Keep
    // the lower band narrow so the main rows cannot satisfy it by themselves.
    let main = lit_pixels(&frame, (0.10, 0.30));
    let sub = lit_pixels(&frame, (0.21, 0.245));
    assert!(main > 200, "wrapped harmony vocal painted only {main} pixels");
    assert!(sub > 20, "translation row painted only {sub} pixels");
}

/// No active vocal at the position — the overlay paints nothing anywhere.
#[test]
fn no_active_vocal_paints_nothing() {
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let shared = ShellShared::new();
    let app = {
        let spec = rune::AppSpec::new("karaoke-silent", (960.0, 600.0), || TestState {
            shared: ShellShared::new(),
            visible: true,
            lines: lyric_lines(),
            // Between the two vocals' coverage plus tail: nothing active.
            position: 40.0,
        }, view);
        rune::App::new(spec).compositor(ShellCompositor::new(shared.clone(), KaraokeProducer::new(MARK_KARAOKE)))
    };
    let Some(mut stepper) = stepper(app) else { return };

    for _ in 0..3 {
        if stepper.step_frame().is_err() {
            eprintln!("SKIP: GPU device lost during warmup");
            return;
        }
    }
    let frame = stepper.read_rgba_buffer().expect("readback");
    let lit = lit_pixels(&frame, (0.0, 1.0));
    assert_eq!(lit, 0, "harmony overlay painted {lit} pixels with no active vocal");
    let _ = MAIN_BAND;
}
