//! Slice 3 validation: hex wall viewport geometry, MorphStore state machine,
//! flight spring, and shard/mosaic GPU compositing.
mod common;


use std::sync::Mutex;
use std::time::Instant;

use folia_ui_rune::bravais::{bake_dots, bake_duotone, mosaic_tile, shard_tile};
use folia_ui_rune::hexwall::{HexWall, card_rect, culled, hex_wall, render_limit};
use folia_ui_rune::morph::{
    self, Flight, HandoverKind, MorphCard, MorphPending, MorphPlan, MorphRect, MorphStore, artwork_of, cells_look_alike,
    cells_of_rgba, flight_progress, handover_kind, same_artwork,
};
use folia_ui_rune::wall::Dim;
use rune::tooling::HeadlessStepperConfig;
use rune::{Color, Cx, El, col, el};

static GPU: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// hexwall geometry
// ---------------------------------------------------------------------------

#[test]
fn card_rect_matches_production_centre_math() {
    // Viewport 1000×700, no offsets: index 0 sits centred at production size
    // (1000 < 1440 → card 220×330, scale at distance 0 is 1.1).
    let (x, y, w, h) = card_rect(0, (1000.0, 700.0), (0.0, 0.0));
    assert!((w - 242.0).abs() < 1e-4, "width {w}");
    assert!((h - 363.0).abs() < 1e-4, "height {h}");
    assert!((x - (500.0 - w / 2.0)).abs() < 1e-4);
    assert!((y - (350.0 - h / 2.0)).abs() < 1e-4);

    // Panning shifts the centre one-to-one: offsets are world-space.
    // Compare centres — the width also changes as the falloff scale moves.
    let (x2, y2, w2, h2) = card_rect(0, (1000.0, 700.0), (40.0, -25.0));
    assert!(((x2 + w2 / 2.0) - (x + w / 2.0) - 40.0).abs() < 1e-3);
    assert!(((y2 + h2 / 2.0) - (y + h / 2.0) + 25.0).abs() < 1e-3);
    // And the scale changes with the new distance: 40px out, scale shrinks.
    assert!(w2 < w);
}

#[test]
fn render_limit_bounds_visible_indexes() {
    // Production formula: ring covers viewport diagonal/2 + one pitch.
    let viewport = (1000.0, 700.0);
    let layout = folia_ui_rune::cover::grid_view_layout(1000.0);
    let view_radius = 1000.0f32.hypot(700.0) / 2.0 + layout.spacing_x.max(layout.spacing_y);
    let ring = (view_radius / layout.spacing_x.min(layout.spacing_y).max(1.0)).ceil() as usize + 2;
    let expect = 1 + 3 * ring * ring.saturating_sub(1);
    assert_eq!(render_limit(5000, viewport), expect);
    // Small libraries cap at count.
    assert_eq!(render_limit(3, viewport), 3);
}

#[test]
fn culled_cards_past_clip_radius() {
    // Electron truth (`computeHexCardFrame`): cards are visible while their
    // centre distance is within `clipRadius` (viewport corner radius + card
    // corner radius + 200px drag buffer) AND their centre sits inside the
    // viewport rect expanded by half the card box + 96px. Dragging the
    // centre card far enough off-canvas culls it — at any scale.
    assert!(!culled(0, (1000.0, 700.0), (0.0, 0.0)));
    // 400px left: inside the viewport rect + half card + 96px buffer (706px).
    assert!(!culled(0, (1000.0, 700.0), (-400.0, 0.0)));
    // 800px left: outside the 706px horizontal visibility band.
    assert!(culled(0, (1000.0, 700.0), (-800.0, 0.0)), " centres outside viewport+half-card+96 are display:none");
    assert!(culled(0, (1000.0, 700.0), (-100000.0, 0.0)), "far offscreen centres are display:none in production");
}

// ---------------------------------------------------------------------------
// MorphStore state machine
// ---------------------------------------------------------------------------

fn pending(depth: usize, url: Option<&str>) -> MorphPending {
    MorphPending {
        card: MorphCard {
            rect: MorphRect::new(10.0, 10.0, 100.0, 140.0),
            radius: 12.0,
            url: url.map(str::to_owned),
            proportions: 1.0,
            title: Some("title".to_owned()),
        },
        source_key: Some("src".to_owned()),
        was_open: false,
        depth,
        captured_at: Instant::now(),
    }
}

#[test]
fn morph_store_capture_plan_consume_cycle() {
    let mut store = MorphStore::default();
    // No capture: opening cascades.
    assert_eq!(store.plan_for_opening(), MorphPlan::Cascade);

    store.capture(pending(1, Some("https://x/c.jpg")));
    // Capture present: opening morphs with the card's art.
    assert_eq!(
        store.plan_for_opening(),
        MorphPlan::Morph { cover_url: Some("https://x/c.jpg".to_owned()), title: Some("title".to_owned()) }
    );

    // Commit a plan at depth 1: visible at depth 1, not depth 2.
    store.commit_plan(MorphPlan::Cascade, 1);
    assert!(store.plan_for_depth(1, Instant::now()).is_some());
    assert!(store.plan_for_depth(2, Instant::now()).is_none());

    // Forward consume keeps last_home but drops the pending capture.
    store.set_last_home(pending(1, None), "root-a".to_owned());
    store.consume();
    assert!(store.pending.is_none());
    assert!(store.last_home.is_some());
}

#[test]
fn morph_store_exit_arming_rules() {
    let mut store = MorphStore::default();
    let card = pending(1, None).card;

    // No last_home: exit cannot arm.
    assert!(!store.arm_exit(card.clone(), Some("root-a"), 1));

    store.set_last_home(pending(1, None), "root-a".to_owned());
    // Wrong root: not armed.
    assert!(!store.arm_exit(card.clone(), Some("root-b"), 1));
    // Matching root: armed, plan cleared.
    store.commit_plan(MorphPlan::Cascade, 1);
    assert!(store.arm_exit(card.clone(), Some("root-a"), 1));
    assert!(store.exit.is_some());
    assert!(store.plan.is_none());

    // Back consume releases the source leg.
    store.set_last_source(pending(2, None), 2, 1);
    store.consume();
    assert!(store.last_source.is_none());
    assert!(store.exit.is_none());
}

#[test]
fn morph_store_nested_exit_lands_on_depth_source() {
    let mut store = MorphStore::default();
    let mut source = pending(2, Some("https://x/deep.jpg"));
    source.card.title = Some("deep".to_owned());
    store.set_last_source(source, 2, 1);
    let card = pending(2, None).card;
    store.arm_nested_exit(card, 2, 1);
    // The target page (depth − 1) receives the source card's art.
    assert_eq!(
        store.plan,
        Some(MorphPlan::Morph { cover_url: Some("https://x/deep.jpg".to_owned()), title: Some("deep".to_owned()) })
    );
    assert_eq!(store.plan_depth, 1);
}

// ---------------------------------------------------------------------------
// flight spring + artwork identity + likeness
// ---------------------------------------------------------------------------

#[test]
fn flight_spring_endpoints_and_shape() {
    assert_eq!(flight_progress(0.0), 0.0);
    assert_eq!(flight_progress(1.0), 1.0);
    assert_eq!(flight_progress(-1.0), 0.0);
    assert_eq!(flight_progress(2.0), 1.0);
    // The spring at the midpoint must be well advanced (RESPONSE .36,
    // DAMPING .86 overshoots past 1 near the end).
    let mid = flight_progress(0.5);
    assert!(mid > 0.5, "midpoint {mid} too slow for the production spring");
    // Overshoot: the damped spring exceeds 1.0 somewhere in (0.5, 1).
    let peak = (50..100).map(|i| flight_progress(i as f32 / 100.0)).fold(0.0f32, f32::max);
    assert!(peak > 1.0, "production spring overshoots: peak {peak}");

    // Flight rect interpolation follows the progress curve.
    let flight = Flight::new(
        MorphCard { rect: MorphRect::new(0.0, 0.0, 100.0, 100.0), radius: 12.0, url: None, proportions: 1.0, title: None },
        MorphRect::new(200.0, 200.0, 300.0, 300.0),
        false,
        false,
    );
    let now = flight.started;
    let rect = flight.rect(now);
    assert!((rect.x - 0.0).abs() < 1e-4);
    // Reduced motion: instantly at target and never alive.
    let reduced = Flight::new(
        MorphCard { rect: MorphRect::new(0.0, 0.0, 100.0, 100.0), radius: 12.0, url: None, proportions: 1.0, title: None },
        MorphRect::new(200.0, 200.0, 300.0, 300.0),
        false,
        true,
    );
    assert_eq!(reduced.progress(now), 1.0);
    assert!(!reduced.alive(now));
}

#[test]
fn artwork_identity_follows_host_rules() {
    // ytimg video identity.
    assert_eq!(artwork_of("https://i.ytimg.com/vi/abc123/hqdefault.jpg"), "ytimg:abc123");
    assert_eq!(artwork_of("https://i.ytimg.com/vi_webp/abc123/maxres.webp"), "ytimg:abc123");
    // NetEase folds onto the canonical host, but the query string stays
    // exactly as it is — upstream never rewrites NetEase sizes (no covers@1
    // rule exists for it), so two size params are two different identities.
    assert_eq!(
        artwork_of("https://p1.music.126.net/abc/def.jpg?param=180y180"),
        "https://p.music.126.net/abc/def.jpg?param=180y180"
    );
    // googleusercontent strips size endings.
    assert_eq!(artwork_of("https://lh3.googleusercontent.com/xyz=w200"), "https://lh3.googleusercontent.com/xyz");
    // Same picture across hosts is the same artwork; different size params
    // are not (upstream fixture-verified behavior).
    assert!(same_artwork(
        Some("https://p1.music.126.net/a.jpg"),
        Some("http://p2.music.126.net/a.jpg")
    ));
    assert!(!same_artwork(
        Some("https://p1.music.126.net/a.jpg?param=180y180"),
        Some("https://p2.music.126.net/a.jpg?param=640y640")
    ));
    assert!(!same_artwork(Some("https://x/a.jpg"), Some("https://x/b.jpg")));
}

#[test]
fn handover_kind_distance_and_picture_rules() {
    let stand_in = MorphRect::new(0.0, 0.0, 100.0, 100.0);
    // No hero: the carrier fades alone.
    assert_eq!(handover_kind(stand_in, None, false), HandoverKind::Alone);
    // Same place, different picture: the turn.
    let same_place = MorphRect::new(2.0, 2.0, 100.0, 100.0);
    assert_eq!(handover_kind(stand_in, Some(same_place), false), HandoverKind::Turn);
    // Same picture never turns.
    assert_eq!(handover_kind(stand_in, Some(same_place), true), HandoverKind::Plain);
    // Apart past 8px: plain handover.
    let apart = MorphRect::new(50.0, 0.0, 100.0, 100.0);
    assert_eq!(handover_kind(stand_in, Some(apart), false), HandoverKind::Plain);
}

#[test]
fn likeness_cells_compare_middle_squares() {
    // Two identical flat images look alike.
    let flat = vec![100u8; 16 * 16 * 4];
    let cells = cells_of_rgba(16, 16, &flat).expect("cells");
    assert_eq!(cells.len(), morph::CELLS * morph::CELLS * 3);
    assert!(cells_look_alike(&cells, &cells));
    // A very different image does not.
    let bright = vec![250u8; 16 * 16 * 4];
    let other = cells_of_rgba(16, 16, &bright).expect("cells");
    assert!(!cells_look_alike(&cells, &other));
    // Degenerate inputs yield None.
    assert!(cells_of_rgba(0, 16, &flat).is_none());
    // turn_squeeze: past edge-on the carrier must not draw.
    assert!(morph::turn_squeeze(0.25).is_some());
    assert!(morph::turn_squeeze(0.5).is_none());
}

// ---------------------------------------------------------------------------
// GPU: shard/mosaic compositing
// ---------------------------------------------------------------------------

struct BravaisState;

fn bravais_view(_s: &BravaisState, _cx: &mut Cx<BravaisState>) -> El {
    // A two-tone source cover: left half bright red, right half black — the
    // duotone maps it into accent/block space deterministically.
    let side = 64u32;
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        for x in 0..side {
            let offset = ((y * side + x) * 4) as usize;
            if x < side / 2 {
                rgba[offset] = 255; // white half — duotone shapes to full accent
                rgba[offset + 1] = 255;
                rgba[offset + 2] = 255;
            }
            rgba[offset + 3] = 255;
        }
    }
    let accent = Color { r: 0.9, g: 0.3, b: 0.5, a: 1.0 };
    let block = Color { r: 0.05, g: 0.05, b: 0.08, a: 1.0 };
    let duotone = bake_duotone(&rgba, side, accent, block);
    let dots = bake_dots();

    let tile = Dim::new(120.0, 120.0);
    col().key("root").w_full().h_full().fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 }).child(
        shard_tile("shard".to_owned(), &duotone, &dots, &[(0.5, 0.5)], "song-1", tile, 12.0).absolute(20.0, 20.0),
    )
}

fn px(frame: &rune::tooling::RgbaFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.bytes[offset..offset + 4].try_into().unwrap_or([0, 0, 0, 0])
}

#[test]
fn shard_tile_paints_duotone_and_dots() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let spec = rune::AppSpec::new("bravais-headless", (400.0, 300.0), || BravaisState, bravais_view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(400.0, 300.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };
    for _ in 0..4 {
        stepper.step_frame().expect("step frame");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    // The shard tile spans x 20..140, y 20..140. Its pixels must not be the
    // paper colour — the zoomed cover always covers, since placement clamps
    // keep the cover past every edge.
    let centre = px(&frame, 80, 80);
    let paperish = centre[0] < 12 && centre[1] < 12 && centre[2] < 16;
    assert!(!paperish, "shard centre is unpainted paper: {centre:?}");

    // The dots screen darkens pixels at 24% in a 6px lattice of circular
    // dots: scan a horizontal run ON a lattice row centre. Tile local coords
    // start at y=20; local y%6 ∈ {2,3} is a dot row (dy small), so y=82
    // (local 62, 62%6=2) crosses dot cores; x picks the same phase.
    let mut alphas = Vec::new();
    for x in 60..72u32 {
        let p = px(&frame, x, 82);
        alphas.push(p[0] as i32 + p[1] as i32 + p[2] as i32);
    }
    let max = alphas.iter().max().copied().unwrap_or(0);
    let min = alphas.iter().min().copied().unwrap_or(0);
    assert!(max - min > 2, "no dot modulation across the lattice: range {min}..{max}");
}

#[test]
fn mosaic_tile_paints_centred_square() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    struct MosaicState;
    fn view(_s: &MosaicState, _cx: &mut Cx<MosaicState>) -> El {
        // Flat white cover: mosaic placement is what matters.
        let cover = rune::Pixels::from_rgba(8, 8, vec![255u8; 8 * 8 * 4]);
        col().key("root").w_full().h_full().fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }).child(
            mosaic_tile("mosaic".to_owned(), &cover, 0, 0, Dim::new(200.0, 120.0), Dim::new(200.0, 120.0))
                .absolute(30.0, 30.0),
        )
    }
    let spec = rune::AppSpec::new("mosaic-headless", (400.0, 300.0), || MosaicState, view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(400.0, 300.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else { return };
    for _ in 0..3 {
        stepper.step_frame().expect("step frame");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    // mosaic_square(0,0, 200×120, pitch 200×120): side = 200, x = 0,
    // y = (120−200)/2 = −40 — the square reaches past the block, clipped to
    // it. Inside the block (offset 30,30): white cover.
    let inside = px(&frame, 30 + 100, 30 + 60);
    assert!(inside[0] > 200, "mosaic centre not covered: {inside:?}");
    // Outside the tile (below it): paper black.
    let outside = px(&frame, 30 + 100, 30 + 160);
    assert!(outside[0] < 20, "mosaic bled outside its block: {outside:?}");
}

// ---------------------------------------------------------------------------
// GPU: the hex wall viewport
// ---------------------------------------------------------------------------

struct WallState {
    offsets: (f32, f32),
}

impl folia_ui_rune::hexwall::HexWall for WallState {
    fn wall_offsets(&self) -> (f32, f32) {
        self.offsets
    }
    fn wall_pan(&mut self, dx: f32, dy: f32) {
        self.offsets.0 += dx;
        self.offsets.1 += dy;
    }
}

fn wall_view(s: &WallState, _cx: &mut Cx<WallState>) -> El {
    col().key("root").w_full().h_full().fill(Color { r: 0.02, g: 0.02, b: 0.03, a: 1.0 }).child(hex_wall::<WallState>(
        "wall",
        48,
        (1000.0, 700.0),
        s.offsets,
        s.hex_card_falloff(),
        |index, width, height, scale, opacity| {
            // Minimal card: a filled rounded rect at the falloff size — the
            // viewport contract is geometry, not card content.
            let hue = (index % 360) as f32;
            el().key(format!("wall_card_{index}"))
                .w(width)
                .h(height)
                .radius((12.0 * scale).max(3.0))
                .fill(folia_ui_rune::card::fallback_color(hue, false, opacity))
        },
    ))
}

#[test]
fn hex_wall_paints_cards_and_repans() {
    if !common::gpu_viable() {
        return;
    }
    let _guard = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let spec = rune::AppSpec::new("hexwall-headless", (1000.0, 700.0), || WallState { offsets: (0.0, 0.0) }, wall_view);
    let app = rune::App::new(spec);
    let config = HeadlessStepperConfig::default().size(1000.0, 700.0).scale(1.0);
    let Ok(mut stepper) = app.headless_stepper(config) else {
        eprintln!("headless stepper unavailable (no GPU?)");
        return;
    };
    for _ in 0..3 {
        stepper.step_frame().expect("step frame");
    }
    let frame = stepper.read_rgba_buffer().expect("readback");

    // Card 0 centres on the viewport: its middle must be painted.
    let centre = px(&frame, 500, 350);
    let paperish = centre[0] < 12 && centre[1] < 12 && centre[2] < 16;
    assert!(!paperish, "wall centre unpainted: {centre:?}");

    // Pan the world far left: the centre pixel must change.
    stepper.update(|s: &mut WallState, _tx| s.wall_pan(-400.0, 0.0));
    stepper.step_frame().expect("pan frame");
    stepper.step_frame().expect("settle");
    let panned = stepper.read_rgba_buffer().expect("readback");
    let centre_after = px(&panned, 500, 350);
    assert!(centre_after != centre, "pan did not change the viewport centre");
}
