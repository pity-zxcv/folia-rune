//! Headless validation of the cover grid and glass panel ports: rune's
//! deterministic `HeadlessStepper`, no window, no surface. Covers painted-
//! pixel verification with real JPEG fixture decodes, numeric backdrop-blur
//! validation on a hard colour boundary, virtualization sanity, resize.
mod common;


use std::path::PathBuf;
use std::sync::Mutex;

use folia_ui_rune::cover::{CoverGridSpec, CoverLibrary, cover_grid, grid_view_layout};
use folia_ui_rune::glass::{GlassSpec, panel};
use rune::tooling::HeadlessStepperConfig;
use rune::{Color, Cx, El, col, el};

// GPU tests serialize: the adapter is shared process-wide.
static GPU: Mutex<()> = Mutex::new(());

fn fixtures() -> Vec<PathBuf> {
    (0..6)
        .map(|i| PathBuf::from(format!("{}/tests/fixtures/cover-{i:04}.jpg", env!("CARGO_MANIFEST_DIR"))))
        .collect()
}

// ---------------------------------------------------------------------------
// Unit: production breakpoint geometry (no GPU)
// ---------------------------------------------------------------------------

#[test]
fn grid_layout_matches_production_breakpoints() {
    // resolveGridViewCardBox verbatim: card width / spacing / max distance.
    let narrow = grid_view_layout(767.0);
    assert_eq!(narrow.card_width, 180.0);
    assert_eq!(narrow.spacing_x, 205.0);
    assert_eq!(narrow.max_distance, 420.0);

    let desktop = grid_view_layout(1000.0);
    assert_eq!(desktop.card_width, 220.0);
    assert_eq!(desktop.spacing_x, 250.0);

    let large = grid_view_layout(1600.0);
    assert_eq!(large.card_width, 250.0);
    assert_eq!(large.spacing_x, 285.0);

    let ultra = grid_view_layout(2100.0);
    assert_eq!(ultra.card_width, 280.0);
    assert_eq!(ultra.spacing_x, 320.0);

    // Boundary semantics: exact breakpoint values fall in the upper tier.
    assert_eq!(grid_view_layout(768.0).card_width, 220.0);
    assert_eq!(grid_view_layout(1440.0).card_width, 250.0);
    assert_eq!(grid_view_layout(2000.0).card_width, 280.0);
}

#[test]
fn cover_spec_derives_production_geometry() {
    let spec = CoverGridSpec::for_width(1600.0);
    assert_eq!(spec.cell, 250.0); // cover cell = card width
    assert_eq!(spec.gap, 35.0); // spacing − card width
    assert_eq!(spec.radius, 8.0);

    // Production cover radius: (8 × scale).max(2).
    assert_eq!(CoverGridSpec::radius_at(1.0), 8.0);
    assert_eq!(CoverGridSpec::radius_at(2.0), 16.0);
    assert_eq!(CoverGridSpec::radius_at(0.1), 2.0); // floor
}

#[test]
fn glass_specs_carry_production_alphas() {
    let ink = Color { r: 0.05, g: 0.05, b: 0.07, a: 1.0 };
    let dark = GlassSpec::palette(ink, false);
    assert_eq!(dark.radius, 24.0); // command palette radius
    assert_eq!(dark.blur, 24.0);
    assert!((dark.border.a - 0.12).abs() < 1e-6); // dark-theme hairline alpha
    assert_eq!(dark.border.r, ink.r); // hairline in the ink colour

    let daylight = GlassSpec::palette(ink, true);
    assert!((daylight.border.a - 0.10).abs() < 1e-6); // daylight hairline alpha

    let modal = GlassSpec::modal(Color { r: 0.11, g: 0.11, b: 0.13, a: 1.0 }, ink, false);
    assert_eq!(modal.radius, 16.0);
    assert_eq!(modal.blur, 32.0);
    assert!((modal.tint.a - 0.9).abs() < 1e-6); // near-opaque surface for readability

    let scrim = GlassSpec::scrim();
    assert!((scrim.tint.a - 0.4).abs() < 1e-6);
    assert_eq!(scrim.blur, 8.0);
}

// ---------------------------------------------------------------------------
// GPU: cover grid decode + paint
// ---------------------------------------------------------------------------

struct GridState {
    covers: Vec<PathBuf>,
    images: Option<rune::ImageCache>,
    spec: CoverGridSpec,
}

impl CoverLibrary for GridState {
    fn covers(&self) -> &[PathBuf] {
        &self.covers
    }
    fn image_cache(&self) -> Option<&rune::ImageCache> {
        self.images.as_ref()
    }
}

fn grid_view(s: &GridState, _cx: &mut Cx<GridState>) -> El {
    col().key("root").w_full().h_full().fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 }).child(cover_grid::<GridState>("covers", s.spec, s.covers.len()))
}

fn grid_stepper() -> Option<rune::tooling::HeadlessStepper<GridState>> {
    let setup: fn(&mut GridState, rune::Waker) = |s, waker| s.images = Some(rune::ImageCache::new(waker));
    let spec = rune::AppSpec {
        setup: Some(setup),
        ..rune::AppSpec::new("cover-grid-headless", (700.0, 500.0), || GridState {
            covers: fixtures(),
            images: None,
            spec: CoverGridSpec::dense(),
        }, grid_view)
    };
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(700.0, 500.0).scale(1.0);
    match app.headless_stepper(config) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("headless stepper unavailable (no GPU?): {e}");
            None
        }
    }
}

fn px(frame: &rune::tooling::RgbaFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.bytes[offset..offset + 4].try_into().unwrap_or([0, 0, 0, 0])
}

/// Mean luminance of a rectangle, in physical pixels.
fn region_mean(frame: &rune::tooling::RgbaFrame, x0: u32, y0: u32, x1: u32, y1: u32) -> f64 {
    let mut sum = 0f64;
    let mut count = 0u64;
    for y in y0..y1.min(frame.height) {
        for x in x0..x1.min(frame.width) {
            let p = px(frame, x, y);
            sum += p[0] as f64 + p[1] as f64 + p[2] as f64;
            count += 1;
        }
    }
    sum / count.max(1) as f64
}

/// Colour variance of a rectangle — decoded JPEG art is noisy, a placeholder
/// fill is flat.
fn region_spread(frame: &rune::tooling::RgbaFrame, x0: u32, y0: u32, x1: u32, y1: u32) -> f64 {
    let mean = region_mean(frame, x0, y0, x1, y1);
    let mut var = 0f64;
    let mut count = 0u64;
    for y in y0..y1.min(frame.height) {
        for x in x0..x1.min(frame.width) {
            let p = px(frame, x, y);
            let lum = p[0] as f64 + p[1] as f64 + p[2] as f64;
            var += (lum - mean).powi(2);
            count += 1;
        }
    }
    (var / count.max(1) as f64).sqrt()
}

#[test]
fn cover_grid_decodes_and_paints_cover_art() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut stepper) = grid_stepper() else { return };

    // Decode is asynchronous off the UI thread: step frames until the first
    // cell carries painted art or we run out of patience.
    let mut spread = 0f64;
    for _ in 0..60 {
        stepper.step_frame().expect("step frame");
        std::thread::sleep(std::time::Duration::from_millis(16));
        stepper.update(|_s, _tx| ());
        let frame = stepper.read_rgba_buffer().expect("readback");
        // First dense-spec cell: 96×96 at the top-left of the scrollport,
        // sample its centre avoiding the rounded corners.
        spread = region_spread(&frame, 16, 16, 80, 80);
        if spread > 3.0 {
            break;
        }
    }
    assert!(spread > 3.0, "cover art never painted: cell spread {spread} (a flat placeholder is ~0)");
}

#[test]
fn cover_grid_virtualizes_large_libraries() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    // 5,000 covers as in the spike: only 6 fixture files exist, so reuse them
    // cyclically — virtualization is about the count, not the files.
    let setup: fn(&mut GridState, rune::Waker) = |s, waker| s.images = Some(rune::ImageCache::new(waker));
    let spec = rune::AppSpec {
        setup: Some(setup),
        ..rune::AppSpec::new("cover-grid-virtual", (700.0, 500.0), || GridState {
            covers: (0..5000).map(|i| fixtures()[i % 6].clone()).collect(),
            images: None,
            spec: CoverGridSpec::dense(),
        }, grid_view)
    };
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(700.0, 500.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else { return };

    // The frame must build and paint promptly — building 5,000 cells eagerly
    // would blow the frame budget by orders of magnitude.
    let start = std::time::Instant::now();
    for _ in 0..3 {
        stepper.step_frame().expect("step frame");
    }
    let elapsed = start.elapsed();
    assert!(elapsed < std::time::Duration::from_secs(10), "virtualized grid too slow: {elapsed:?}");
}

#[test]
fn cover_grid_repaints_after_resize() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut stepper) = grid_stepper() else { return };

    for _ in 0..10 {
        stepper.step_frame().expect("warm frame");
        std::thread::sleep(std::time::Duration::from_millis(16));
        stepper.update(|_s, _tx| ());
    }
    stepper.resize((1000.0, 700.0), 1.0).expect("resize");
    stepper.step_frame().expect("post-resize frame");
    stepper.step_frame().expect("settle");

    let frame = stepper.read_rgba_buffer().expect("readback");
    assert_eq!((frame.width, frame.height), (1000, 700));
    // virtual_grid reflows columns to the wider viewport; the first cell is
    // still top-left, and its decoded art must repaint.
    let spread = region_spread(&frame, 16, 16, 80, 80);
    assert!(spread > 3.0, "cover art did not repaint after resize: spread {spread}");
}

// ---------------------------------------------------------------------------
// GPU: glass panels — numeric backdrop blur validation
// ---------------------------------------------------------------------------

struct GlassState;

fn glass_view(_s: &GlassState, _cx: &mut Cx<GlassState>) -> El {
    // Hard colour boundary: pure red left half, pure blue right half. The
    // glass panel covers the boundary: inside it, the blur must mix red and
    // blue — the numeric signature of real backdrop readback, not tint-only
    // fakery.
    let red = el().key("red").w(350.0).h_full().fill(Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 });
    let blue = el().key("blue").w(350.0).h_full().fill(Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 });
    col()
        .key("root")
        .w_full()
        .h_full()
        .child(rune::row().key("bg").w_full().h_full().children([red, blue]))
        .child(
            panel("glass", GlassSpec::palette(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, false))
                .absolute(200.0, 100.0)
                .w(300.0)
                .h(300.0),
        )
}

#[test]
fn glass_panel_backdrop_blur_mixes_across_boundaries() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let spec = rune::AppSpec::new("glass-headless", (700.0, 500.0), || GlassState, glass_view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(700.0, 500.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };

    for _ in 0..4 {
        stepper.step_frame().expect("step frame");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    // Panel spans x 200..500, y 100..300. The red/blue boundary is at x=350.
    // Deep inside the red side of the panel (x≈250, far from the edge but
    // inside the blur kernel's reach of only red), red must dominate.
    let red_side = px(&frame, 250, 200);
    assert!(red_side[0] > red_side[2], "red side of panel is not red-dominant: {red_side:?}");

    // At the boundary inside the panel (x≈350): the blur kernel (sigma 24pt)
    // reads both sides — the blue channel must be massively lifted compared
    // to pure red, and red compared to pure blue. Un-blurred red is (255,0,0)
    // modulo the 8% white tint; blurred boundary has substantial blue.
    let boundary = px(&frame, 350, 200);
    assert!(
        boundary[2] > 60 && boundary[0] > 60,
        "no cross-boundary mixing inside the panel — backdrop blur is not reading the backdrop: {boundary:?}"
    );

    // Control: outside the panel, the boundary is a hard step. x=349 (red,
    // no blur) must have near-zero blue.
    let outside_red = px(&frame, 340, 420);
    assert!(outside_red[2] < 30, "red region outside panel is contaminated: {outside_red:?}");
    let outside_blue = px(&frame, 360, 420);
    assert!(outside_blue[0] < 30, "blue region outside panel is contaminated: {outside_blue:?}");

    // Tint signature: inside the panel the white 8% tint lifts pure red
    // slightly in green/blue even far from the boundary.
    assert!(red_side[1] > 5, "white tint not visible over red: {red_side:?}");
}

#[test]
fn glass_panel_survives_resize_and_motion() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let spec = rune::AppSpec::new("glass-resize", (700.0, 500.0), || GlassState, glass_view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(700.0, 500.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else { return };

    for _ in 0..3 {
        stepper.step_frame().expect("warm");
    }
    // Resize hammer: backdrop readback must re-key per surface size.
    for size in [(640.0, 400.0), (900.0, 600.0), (700.0, 500.0)] {
        stepper.resize(size, 1.0).expect("resize");
        stepper.step_frame().expect("post-resize");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");
    let boundary = px(&frame, 350, 200);
    assert!(boundary[2] > 60 && boundary[0] > 60, "backdrop blur broke after resize hammer: {boundary:?}");
}
