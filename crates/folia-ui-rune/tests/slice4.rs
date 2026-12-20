//! Slice 4 validation: drag panning, flight overlay, entrance cascade, and
//! the collection screen assembly.
mod common;


use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use folia_ui_rune::collection::{CollectionScreen, CollectionTrack, cascade, collection_screen};
use folia_ui_rune::cover::CoverLibrary;
use folia_ui_rune::hexwall::{DragPan, HexWall};
use folia_ui_rune::morph::{Flight, MorphCard, MorphRect, flight_overlay};
use rune::tooling::HeadlessStepperConfig;
use rune::{Color, Cx, El, col};

static GPU: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// DragPan increment conversion
// ---------------------------------------------------------------------------

#[test]
fn drag_pan_converts_cumulative_to_incremental() {
    let mut pan = DragPan::default();
    // Down establishes the baseline without panning.
    assert_eq!(pan.update(rune::Phase::Down, 0.0, 0.0), None);
    // Each move yields only the delta since the previous event.
    assert_eq!(pan.update(rune::Phase::Move, 10.0, 4.0), Some((10.0, 4.0)));
    assert_eq!(pan.update(rune::Phase::Move, 25.0, 4.0), Some((15.0, 0.0)));
    assert_eq!(pan.update(rune::Phase::Move, 25.0, -8.0), Some((0.0, -12.0)));
    // Up clears; the next gesture starts fresh.
    assert_eq!(pan.update(rune::Phase::Up, 25.0, -8.0), None);
    assert_eq!(pan.update(rune::Phase::Down, 0.0, 0.0), None);
    assert_eq!(pan.update(rune::Phase::Move, 3.0, 2.0), Some((3.0, 2.0)));
    // A Move without a Down still increments from the first seen position.
    let mut pan = DragPan::default();
    assert_eq!(pan.update(rune::Phase::Move, 5.0, 5.0), Some((0.0, 0.0)));
    assert_eq!(pan.update(rune::Phase::Move, 8.0, 5.0), Some((3.0, 0.0)));
}

// ---------------------------------------------------------------------------
// cascade timing
// ---------------------------------------------------------------------------

#[test]
fn cascade_matches_electron_timing() {
    let viewport = (1000.0, 700.0);
    let spacing = 250.0;
    // No entrance: cards rest at zero offset, unit scale, full opacity.
    assert_eq!(cascade((100.0, 100.0), viewport, spacing, "k", None, false), (0.0, 0.0, 1.0, 1.0));

    // Reduced motion (Electron `useGridMorphPlan`: the plan is dropped
    // entirely) — cards appear at rest, no entrance of any kind.
    let entered = Instant::now();
    let (dx, dy, scale, opacity) = cascade((100.0, 100.0), viewport, spacing, "k", Some(entered), true);
    assert_eq!((dx, dy, scale, opacity), (0.0, 0.0, 1.0, 1.0));

    // Full motion at entry instant: cards are displaced outward, transparent
    // and at the 0.94 entrance scale (`FLY_IN_SCALE`).
    let (dx, dy, scale, opacity) = cascade((900.0, 100.0), viewport, spacing, "k", Some(Instant::now()), false);
    assert!(opacity < 0.05, "cascade starts transparent: {opacity}");
    assert!((scale - 0.94).abs() < 0.02, "cascade starts at scale 0.94: {scale}");
    assert!(dx.abs() + dy.abs() > 1.0, "cascade starts displaced: ({dx}, {dy})");
}

#[test]
fn entrance_easing_matches_css_cubic_bezier() {
    use folia_ui_rune::collection::entrance_easing;
    assert_eq!(entrance_easing(0.0), 0.0);
    assert_eq!(entrance_easing(1.0), 1.0);
    // cubic-bezier(0.32, 0.72, 0, 1) reference values, independently
    // bisection-evaluated: y(0.25)=0.7791, y(0.5)=0.9548, y(0.75)=0.9923.
    assert!((entrance_easing(0.5) - 0.9548).abs() < 0.002, "midpoint: {}", entrance_easing(0.5));
    assert!((entrance_easing(0.25) - 0.7791).abs() < 0.002, "quarter: {}", entrance_easing(0.25));
    assert!((entrance_easing(0.75) - 0.9923).abs() < 0.002, "three-quarter: {}", entrance_easing(0.75));
    let mut last = 0.0f32;
    for i in 0..=100 {
        let y = entrance_easing(i as f32 / 100.0);
        assert!(y >= last - 1e-6, "easing must be monotonic");
        last = y;
    }
}

// ---------------------------------------------------------------------------
// flight overlay
// ---------------------------------------------------------------------------

#[test]
fn flight_overlay_vanishes_when_spent() {
    let flight = Flight::new(
        MorphCard { rect: MorphRect::new(0.0, 0.0, 100.0, 100.0), radius: 12.0, url: None, proportions: 1.0, title: Some("t".to_owned()) },
        MorphRect::new(200.0, 200.0, 300.0, 300.0),
        false,
        true, // reduced motion: never alive
    );
    let ink = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    assert!(flight_overlay("ov", &flight, Instant::now(), None, None, ink).is_none());
}

#[test]
fn flight_overlay_paints_during_flight() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());

    struct OverlayState {
        started: Instant,
    }
    fn view(s: &OverlayState, _cx: &mut Cx<OverlayState>) -> El {
        let flight = Flight::new(
            MorphCard {
                rect: MorphRect::new(100.0, 100.0, 120.0, 120.0),
                radius: 12.0,
                url: None,
                proportions: 1.0,
                title: Some("flight title".to_owned()),
            },
            MorphRect::new(300.0, 300.0, 200.0, 200.0),
            false,
            false,
        );
        // Pin the flight to the frame's instant: mid-flight geometry is not
        // what matters, the piece structure is.
        let ink = Color { r: 0.9, g: 0.9, b: 0.95, a: 1.0 };
        let mut root = col().key("root").w_full().h_full().fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 });
        if let Some(overlay) = flight_overlay("flight", &flight, s.started, None, None, ink) {
            root = root.child(overlay);
        }
        root
    }
    let spec = rune::AppSpec::new("flight-headless", (600.0, 500.0), || OverlayState { started: Instant::now() }, view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(600.0, 500.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };
    for _ in 0..3 {
        stepper.step_frame().expect("step frame");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");
    // At the flight's start instant the carrier sits at the source rect
    // (100,100,120,120): the shell inflates it to (90,88,140,144). Its fill
    // is ink at 48% over near-black paper — clearly above the paper darkness.
    let offset = ((110 * frame.width + 110) * 4) as usize;
    let px = &frame.bytes[offset..offset + 4];
    let lum = px[0] as u32 + px[1] as u32 + px[2] as u32;
    assert!(lum > 40, "flight carrier did not paint at the source rect: lum {lum}");
}

// ---------------------------------------------------------------------------
// collection screen assembly
// ---------------------------------------------------------------------------

struct CollectionState {
    offsets: (f32, f32),
    tracks: Vec<CollectionTrack>,
    images: Option<rune::ImageCache>,
    viewport: (f32, f32),
    entered_at: Option<Instant>,
    back_pressed: bool,
    info_open: bool,
    list_open: bool,
}

impl HexWall for CollectionState {
    fn wall_offsets(&self) -> (f32, f32) {
        self.offsets
    }
    fn wall_pan(&mut self, dx: f32, dy: f32) {
        self.offsets.0 += dx;
        self.offsets.1 += dy;
    }
}

impl CoverLibrary for CollectionState {
    fn covers(&self) -> &[PathBuf] {
        &[]
    }
    fn image_cache(&self) -> Option<&rune::ImageCache> {
        self.images.as_ref()
    }
}

impl CollectionScreen for CollectionState {
    fn collection_tracks(&self) -> &[CollectionTrack] {
        &self.tracks
    }
    fn collection_viewport(&self) -> (f32, f32) {
        self.viewport
    }
    fn collection_entered_at(&self) -> Option<Instant> {
        self.entered_at
    }
    fn collection_focus(&self) -> usize {
        0
    }
    fn collection_name(&self) -> &str {
        "Midnight Drive"
    }
    fn collection_meta(&self) -> &str {
        "fixture 48 tracks"
    }
    fn collection_back(&mut self, _tx: &mut rune::Tx) {
        self.back_pressed = true;
    }
    fn collection_toggle_info(&mut self, _tx: &mut rune::Tx) {
        self.info_open = !self.info_open;
    }
    fn collection_toggle_list(&mut self, _tx: &mut rune::Tx) {
        self.list_open = !self.list_open;
    }
}

fn tracks() -> Vec<CollectionTrack> {
    let fixture = PathBuf::from(format!("{}/tests/fixtures/cover-0000.jpg", env!("CARGO_MANIFEST_DIR")));
    (0..24)
        .map(|i| CollectionTrack {
            liked: false,
            id: i as i64 + 1,
            title: format!("Track {i}"),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            duration: 180.0 + i as f64,
            cover: if i % 2 == 0 { Some(fixture.clone()) } else { None },
            ..Default::default()
        })
        .collect()
}

fn collection_view(s: &CollectionState, _cx: &mut Cx<CollectionState>) -> El {
    col().key("root").w_full().h_full().child(collection_screen::<CollectionState>("collection", s))
}

#[test]
fn collection_screen_assembles_wall_and_chrome() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let setup: fn(&mut CollectionState, rune::Waker) = |s, waker| s.images = Some(rune::ImageCache::new(waker));
    let spec = rune::AppSpec {
        setup: Some(setup),
        ..rune::AppSpec::new("collection-headless", (1000.0, 700.0), || CollectionState {
            offsets: (0.0, 0.0),
            tracks: tracks(),
            images: None,
            viewport: (1000.0, 700.0),
            entered_at: None,
            back_pressed: false,
            info_open: false,
            list_open: false,
        }, collection_view)
    };
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(1000.0, 700.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };
    // Let cover decodes land.
    for _ in 0..30 {
        stepper.step_frame().expect("step frame");
        std::thread::sleep(std::time::Duration::from_millis(16));
        stepper.update(|_s, _tx| ());
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    let px = |x: u32, y: u32| {
        let offset = ((y * frame.width + x) * 4) as usize;
        [frame.bytes[offset], frame.bytes[offset + 1], frame.bytes[offset + 2]]
    };
    let lum = |p: [u8; 3]| p[0] as u32 + p[1] as u32 + p[2] as u32;

    // Card 0 sits centred: the wall painted a card face there — the card
    // face (0.035 dark) is just above the paper, but its cover square and
    // text rows carry real luminance. Check the cover band.
    let mut cover_lit = 0usize;
    for y in 220..380u32 {
        for x in 420..580u32 {
            if lum(px(x, y)) > 60 {
                cover_lit += 1;
            }
        }
    }
    assert!(cover_lit > 400, "central card face/cover thinly painted: {cover_lit}");

    // The back disc at (24,22) is a 42px circle of ink 0.10 over paper:
    // its centre is distinctly above the paper darkness.
    let disc = lum(px(24 + 21, 22 + 21));
    let paper = lum(px(10, 700 - 10));
    assert!(disc > paper + 8, "back disc not visible: disc {disc} paper {paper}");

    // The pill is centred at top y=22: ink fill 0.09 plus white-ish text —
    // scan the top-centre band for lit pixels.
    let mut pill_lit = 0usize;
    for y in 24..80u32 {
        for x in 400..600u32 {
            if lum(px(x, y)) > 30 {
                pill_lit += 1;
            }
        }
    }
    assert!(pill_lit > 50, "title pill region thinly painted: {pill_lit}");

    // The tools discs anchor right 24 / bottom 24 off the viewport edges
    // (upstream .lattice-tools): the bottom-right region carries disc ink.
    let tools = lum(px(1000 - 60, 700 - 100));
    assert!(tools > paper + 4, "tools discs not visible: {tools} vs paper {paper}");
}

#[test]
fn info_panel_entrance_matches_framer_tween() {
    use folia_ui_rune::infopanel::{PANEL_MS, panel_entrance, panel_easing};
    // No clock: fully entered.
    assert_eq!(panel_entrance(None), (0.0, 1.0, 1.0));
    // Just opened: at the first keyframe — x −60, scale 0.95, transparent.
    let (x, scale, opacity) = panel_entrance(Some(Instant::now()));
    assert!(x < -55.0, "starts pushed left: {x}");
    assert!((scale - 0.95).abs() < 0.02, "starts at 0.95: {scale}");
    assert!(opacity < 0.05, "starts transparent: {opacity}");
    // cubic-bezier(0.16, 1, 0.3, 1): overshooting ease-out, y(0.5) well above 1's asymptote start.
    let mid = panel_easing(0.5);
    assert!(mid > 0.9, "panel easing is a fast ease-out: {mid}");
    let _ = PANEL_MS;
}
