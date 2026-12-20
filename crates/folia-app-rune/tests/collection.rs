//! Collection screen integration: the scene root hangs `collection_screen`
//! as a navigation surface — opened through real pointer input, panned by
//! the wheel, dismissed by the back disc. Validates the app-side trait
//! wiring (`HexWall`/`CoverLibrary`/`CollectionScreen` on `AppState`) and
//! the debug-layout anchors the matrix harness relies on.


mod common;
use std::path::PathBuf;
use std::sync::Mutex;

use folia_app_rune::build_test_app;
use folia_app_rune::state::NavSurface;
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::collection::CollectionTrack;
use rune::tooling::HeadlessStepperConfig;

static GPU: Mutex<()> = Mutex::new(());

type Stepper = rune::tooling::HeadlessStepper<folia_app_rune::state::AppState>;

fn click(stepper: &mut Stepper, key: &str) {
    // Navigation surfaces slide in from off-screen; Runtime::click settles the
    // transition and clicks the visible centre rather than a stale pre-slide point.
    stepper.runtime_mut().click(key);
}

fn fixture_tracks() -> Vec<CollectionTrack> {
    let cover = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../folia-ui-rune/tests/fixtures/cover-0000.jpg");
    (0..24)
        .map(|i| CollectionTrack {
            liked: false,
            id: i as i64 + 1,
            title: format!("Track {i}"),
            artist: Some("Artist".to_owned()),
            album: Some("Album".to_owned()),
            duration: 180.0 + i as f64,
            cover: if i % 2 == 0 && cover.exists() { Some(cover.clone()) } else { None },
            ..Default::default()
        })
        .collect()
}

#[test]
fn collection_opens_pans_and_closes_through_real_input() {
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
    stepper.step_frame().expect("warmup");
    stepper.step_frame().expect("warmup");

    // Load the library seam: tracks arrive through the same feed field the
    // library adapter writes, then build the upstream home groups.
    stepper.update(|s, _tx| {
        // Pin grid suite for the grid-collection surface test (upstream
        // VITE_LIBRARY_INITIAL_SUITE=grid).
        s.settings.home.library_suite = "grid".to_owned();
        s.library_rows = fixture_tracks();
        s.library_rebuild_groups();
    });
    stepper.step_frame().expect("load frame");

    // The player surface is the default: no collection anchors in the tree.
    assert_eq!(stepper.state().nav, NavSurface::Player);
    assert!(stepper.runtime().find("collection_wall").is_none());

    // Open through the nav chrome — upstream lands on the sectioned home
    // root first, not directly on a track wall.
    click(&mut stepper, "nav_library");
    stepper.step_frame().expect("open frame");
    assert_eq!(stepper.state().nav, NavSurface::Collection);
    assert!(stepper.runtime().find("collection_home").is_some());
    assert!(stepper.runtime().find("collection_wall").is_none());
    // The surface slide is app-owned spring motion, outside rune's animation
    // registry: Runtime::click cannot settle it, so let it reach the window.
    for _ in 0..30 {
        stepper.step_frame().expect("nav slide frame");
    }

    // Open the first home card through its real press path; the detail wall
    // is the collection layer upstream pushes from home.
    click(&mut stepper, "home_card_0");
    stepper.step_frame().expect("detail frame");
    assert!(stepper.state().library_nav.in_collection(), "home card click did not push a collection layer (depth {}, groups {}/{}/{})", stepper.state().library_nav.depth(), stepper.state().library_nav.folders.len(), stepper.state().library_nav.albums.len(), stepper.state().library_nav.artists.len());
    assert!(stepper.state().collection.entered_at.is_some(), "opening must arm the entrance cascade");

    // The screen's anchors are all present for /api/debug/layout.
    for _ in 0..5 {
        stepper.step_frame().expect("post-open frame");
    }
    for key in [
        "collection",
        "collection_wall",
        "collection_back",
        "collection_pill",
        "collection_tools",
        "collection_tools_list",
    ] {
        let present = if key == "collection" {
            // The root is fully covered by its full-screen body and may have no
            // painted rect of its own; the debug layout still lists the element.
            stepper.runtime().elements().iter().any(|e| e.key.as_deref() == Some(key))
        } else {
            stepper.runtime().find(key).is_some()
        };
        assert!(present, "anchor {key} missing from the layout tree");
    }

    // The viewport tracker has written the laid-out window content size.
    let viewport = stepper.state().collection.viewport;
    assert!((viewport.0 - 960.0).abs() < 1.0 && (viewport.1 - 600.0).abs() < 1.0, "viewport {viewport:?}");

    // Wheel over the wall pans the offsets — production pan semantics.
    let before = stepper.state().collection.offsets;
    let (_, wy) = stepper.runtime().find("collection_wall").unwrap_or((480.0, 300.0));
    let _ = wy;
    stepper.runtime_mut().wheel_event(rune::WheelEvent::new(0.0, -120.0).at(480.0, 300.0));
    stepper.step_frame().expect("wheel frame");
    let after = stepper.state().collection.offsets;
    assert!(after != before, "wheel did not pan the wall: {before:?} -> {after:?}");

    // The wall keeps painting cards: central region carries card/cover
    // luminance after the cascade settles.
    for _ in 0..40 {
        stepper.step_frame().expect("cascade frame");
        std::thread::sleep(std::time::Duration::from_millis(16));
        stepper.update(|_s, _tx| ());
    }
    let frame = stepper.read_rgba_buffer().expect("readback");
    let lum = |x: u32, y: u32| {
        let offset = ((y * frame.width + x) * 4) as usize;
        frame.bytes[offset] as u32 + frame.bytes[offset + 1] as u32 + frame.bytes[offset + 2] as u32
    };
    let mut lit = 0usize;
    for y in 180..400u32 {
        for x in 380..580u32 {
            if lum(x, y) > 50 {
                lit += 1;
            }
        }
    }
    assert!(lit > 200, "collection cards thinly painted: {lit}");

    // Back inside a collection pops to the home root first; only back at the
    // home root leaves the library surface (upstream navigation-stack truth).
    click(&mut stepper, "collection_back");
    stepper.step_frame().expect("home-back frame");
    assert_eq!(stepper.state().nav, NavSurface::Collection);
    assert!(stepper.runtime().find("collection_home").is_some());
    assert!(stepper.runtime().find("collection_wall").is_none());

    // Reopening the card mounts a fresh detail grid upstream: the pan resets
    // and the entrance cascade restarts.
    click(&mut stepper, "home_card_0");
    stepper.step_frame().expect("reopen frame");
    assert_eq!(stepper.state().collection.offsets, (0.0, 0.0), "a fresh detail grid must reset wall pan");

    click(&mut stepper, "collection_back");
    stepper.step_frame().expect("home frame");
    click(&mut stepper, "collection_back");
    stepper.step_frame().expect("player-back frame");
    assert_eq!(stepper.state().nav, NavSurface::Player);
    assert!(stepper.runtime().find("collection_wall").is_none());
}

#[test]
fn collection_toggle_actions_flip_info_and_list() {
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
    stepper.step_frame().expect("warmup");
    stepper.update(|s, _tx| {
        s.settings.home.library_suite = "grid".to_owned();
        s.library_rows = fixture_tracks();
        s.library_rebuild_groups();
    });
    click(&mut stepper, "nav_library");
    stepper.step_frame().expect("open frame");
    for _ in 0..30 {
        stepper.step_frame().expect("nav slide frame");
    }
    click(&mut stepper, "home_card_0");
    stepper.step_frame().expect("detail frame");
    stepper.step_frame().expect("settle frame");

    // The list tool flips the list-open flag — the panel itself is the UI
    // surface slice; the flag is the integration seam it reads.
    assert!(!stepper.state().collection.list_open);
    click(&mut stepper, "collection_tools_list");
    stepper.step_frame().expect("list frame");
    assert!(stepper.state().collection.list_open);

    // The pill toggles the info surface the same way.
    assert!(!stepper.state().collection.info_open);
    click(&mut stepper, "collection_pill");
    stepper.step_frame().expect("info frame");
    assert!(stepper.state().collection.info_open);
}
