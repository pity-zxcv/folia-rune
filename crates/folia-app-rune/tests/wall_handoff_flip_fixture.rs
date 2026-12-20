//! Wall-handoff flip wave: end-to-end evidence that the collection↔lattice
//! transition runs upstream's rotateY wave — the machine reaches `flipping`,
//! the arriving wall holds edge-on, and per-tile angles follow the upstream
//! timetable (150ms out on OUT_EASE, 210ms in on IN_EASE, 18ms/cell stagger,
//! direction by side of the origin).

use folia_app_rune::state::{AppState, NavSurface};
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::bravais_view::BravaisScreen;
use folia_ui_rune::lattice::LatticeScreen;
use folia_ui_rune::wall_handoff::{
    self as wh, FlipRender, WallHandoffMode, WallHandoffPhase, WallHandoffRect, WallHandoffRole,
};

const DEG: f64 = std::f64::consts::PI / 180.0;

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

fn centre_tile(viewport: (f64, f64)) -> WallHandoffRect {
    WallHandoffRect { x: viewport.0 / 2.0 - 100.0, y: viewport.1 / 2.0 - 100.0, width: 200.0, height: 200.0 }
}

#[test]
fn handoff_to_lattice_flips_on_upstream_timetable() {
    let mut s = AppState::new(ShellShared::new());
    s.collection.viewport = (1280.0, 800.0);
    assert!(!s.settings.graphics.motion.lattice, "default is full motion (the flag is positive-true reduction)");

    // Open the lattice from the collection surface: the session begins.
    s.nav = NavSurface::Collection;
    s.open_lattice();
    let session = s.wall_handoff.clone().expect("session begins");
    assert_eq!(session.mode, WallHandoffMode::Flip, "flip unless reduced motion");

    // Roles resolve per wall through the view traits.
    let lattice_view = s.lattice_wall_handoff().expect("lattice view data");
    let home_view = s.bravais_wall_handoff().expect("home view data");
    assert_eq!(lattice_view.role, WallHandoffRole::In);
    assert_eq!(home_view.role, WallHandoffRole::Out);

    // Before the wave starts the arriving wall's tiles hold edge-on
    // (upstream initial={{ rotateY: -90 }}), the leaving wall is upright.
    let viewport = (1280.0, 800.0);
    let tile = centre_tile(viewport);
    let t0 = now_ms();
    assert_eq!(
        wh::poster_flip_in_wave(&lattice_view, &tile, 220.0, viewport, t0),
        FlipRender::Hold
    );
    assert_eq!(
        wh::poster_flip_in_wave(&home_view, &tile, 220.0, viewport, t0),
        FlipRender::Upright
    );

    // Pump until the wave starts (the port's peers answer synchronously).
    for _ in 0..10 {
        s.pump_wall_handoff();
        if s.wall_handoff.as_ref().map(|h| h.phase) == Some(WallHandoffPhase::Flipping) {
            break;
        }
    }
    let session = s.wall_handoff.clone().expect("session live");
    assert_eq!(session.phase, WallHandoffPhase::Flipping, "wave started: {:?}", session.phase);
    let started = session.started_at.expect("started_at set");
    let origin = session.origin.expect("origin set");
    assert!(
        (origin.0 - viewport.0 / 2.0).abs() < 1.0 && (origin.1 - viewport.1 / 2.0).abs() < 1.0,
        "origin falls back to the viewport centre: {origin:?}"
    );

    let lattice_view = s.lattice_wall_handoff().unwrap();
    let home_view = s.bravais_wall_handoff().unwrap();

    // The centre tile sits ON the origin: zero stagger delay.
    // Out wall: upright at the start, edge-on at 150ms (OUT_EASE end).
    let upright = wh::poster_flip_in_wave(&home_view, &tile, 220.0, viewport, started + 1.0);
    match upright {
        FlipRender::Angle(a) => assert!(a.abs() < 5.0 * DEG, "near-upright at start: {a}"),
        other => panic!("out wall evaluates an angle once started: {other:?}"),
    }
    let out_end = wh::poster_flip_in_wave(&home_view, &tile, 220.0, viewport, started + 150.0);
    match out_end {
        FlipRender::Angle(a) => assert!((a - 90.0 * DEG).abs() < 1e-6, "edge-on at 150ms: {}", a / DEG),
        other => panic!("{other:?}"),
    }
    // Mid-flip strongly ease-in weighted (upstream OUT_EASE): at 75ms the
    // turn is far below linear (45deg).
    let mid = wh::poster_flip_in_wave(&home_view, &tile, 220.0, viewport, started + 75.0);
    match mid {
        FlipRender::Angle(a) => assert!(a / DEG > 2.0 && a / DEG < 45.0, "ease-in mid: {}", a / DEG),
        other => panic!("{other:?}"),
    }

    // In wall: edge-on until its in_at (= out_at + 150ms), upright at +360ms.
    let in_held = wh::poster_flip_in_wave(&lattice_view, &tile, 220.0, viewport, started + 100.0);
    match in_held {
        FlipRender::Angle(a) => assert!((a + 90.0 * DEG).abs() < 1e-6, "held edge-on: {}", a / DEG),
        other => panic!("{other:?}"),
    }
    let in_end = wh::poster_flip_in_wave(&lattice_view, &tile, 220.0, viewport, started + 150.0 + 210.0);
    match in_end {
        FlipRender::Angle(a) => assert!(a.abs() < 1e-9, "landed upright: {}", a / DEG),
        other => panic!("{other:?}"),
    }

    // The stagger: a tile half the viewport away starts measurably later —
    // upstream 18ms per pitch-cell of screen distance, capped at 420ms.
    let far_tile = WallHandoffRect { x: 0.0, y: 0.0, width: 200.0, height: 200.0 };
    let far_spot = wh::get_wall_handoff_spot(&far_tile, origin, 220.0);
    let centre_spot = wh::get_wall_handoff_spot(&tile, origin, 220.0);
    assert!(far_spot.out_at > centre_spot.out_at + 10.0, "stagger {} vs {}", far_spot.out_at, centre_spot.out_at);
    // Direction: the far tile is LEFT of the origin — turns -1, the centre
    // tile (centre exactly on origin x) turns +1.
    assert_eq!(far_spot.direction, -1);
    assert_eq!(centre_spot.direction, 1);
    // Negative direction mirrors the out angle.
    let far_end = wh::poster_flip_in_wave(&home_view, &far_tile, 220.0, viewport, started + far_spot.out_at + 150.0);
    match far_end {
        FlipRender::Angle(a) => assert!((a + 90.0 * DEG).abs() < 1e-6, "mirrored: {}", a / DEG),
        other => panic!("{other:?}"),
    }
}

#[test]
fn reduced_motion_keeps_the_fade() {
    let mut s = AppState::new(ShellShared::new());
    s.collection.viewport = (1280.0, 800.0);
    s.settings.graphics.motion.lattice = true;
    s.nav = NavSurface::Collection;
    s.open_lattice();
    let session = s.wall_handoff.clone().expect("session begins");
    assert_eq!(session.mode, WallHandoffMode::Fade, "reduced motion fades");
    // Fade mode never engages the flip evaluation.
    let view = s.lattice_wall_handoff().unwrap();
    assert_eq!(
        wh::poster_flip_in_wave(&view, &centre_tile((1280.0, 800.0)), 220.0, (1280.0, 800.0), now_ms()),
        FlipRender::Upright
    );
}
