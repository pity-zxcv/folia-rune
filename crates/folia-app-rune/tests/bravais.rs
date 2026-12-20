//! Bravais suite state & view integration tests (headless, no GPU required).

use folia_app_rune::state::{AppState, NavSurface};
use folia_shell_rune::shared::ShellShared;
use folia_ui_rune::bravais::{LibrarySuiteId, SeamLevel};
use folia_ui_rune::bravais_view::BravaisScreen;
use folia_ui_rune::collection::CollectionTrack;

fn make_tracks() -> Vec<CollectionTrack> {
    (0..6)
        .map(|i| CollectionTrack {
            liked: false,
            id: i as i64 + 1,
            title: format!("Song {i}"),
            artist: Some("Artist A".to_owned()),
            album: Some("Album X".to_owned()),
            duration: 200.0,
            file_path: Some(format!("/music/Album X/Song {i}.flac")),
            ..Default::default()
        })
        .collect()
}

#[test]
fn bravais_is_default_suite_and_switches_cleanly() {
    let mut s = AppState::new(ShellShared::new());
    assert_eq!(
        LibrarySuiteId::from_str_opt(&s.settings.home.library_suite),
        Some(LibrarySuiteId::Bravais)
    );
    assert_eq!(s.bravais_seam_level(), SeamLevel::Full);
    assert!(!s.bravais_panel_open());
    assert!(!s.bravais_in_collection());

    s.settings.home.library_suite = "grid".to_owned();
    assert_eq!(
        LibrarySuiteId::from_str_opt(&s.settings.home.library_suite),
        Some(LibrarySuiteId::Grid)
    );
    s.settings.home.library_suite = "bravais".to_owned();
    assert_eq!(
        LibrarySuiteId::from_str_opt(&s.settings.home.library_suite),
        Some(LibrarySuiteId::Bravais)
    );
}

#[test]
fn bravais_screen_builds_tree_for_home_and_collection() {
    let mut s = AppState::new(ShellShared::new());
    s.collection.viewport = (1280.0, 800.0);
    s.collection.tracks = make_tracks();
    s.open_collection();
    assert_eq!(s.nav, NavSurface::Collection);

    // Home mode renders a valid Rune El tree without panicking.
    let home_el = folia_ui_rune::bravais_view::bravais_screen::<AppState>("bravais", &s);
    let _ = home_el;

    // Collection mode (open panel + spine) also builds cleanly.
    s.bravais.ui.panel_for = Some("home".to_owned());
    let panel_el = folia_ui_rune::bravais_view::bravais_screen::<AppState>("bravais", &s);
    let _ = panel_el;

    s.bravais.ui.panel_for = None;
    s.bravais.seam.level = SeamLevel::Spine;
    let spine_el = folia_ui_rune::bravais_view::bravais_screen::<AppState>("bravais", &s);
    let _ = spine_el;

    s.bravais.seam.level = SeamLevel::Hidden;
    let hidden_el = folia_ui_rune::bravais_view::bravais_screen::<AppState>("bravais", &s);
    let _ = hidden_el;
}

#[test]
fn palette_library_suite_commands_switch_suite() {
    use folia_app_rune::palette::{self, PaletteCommandId};

    let mut s = AppState::new(ShellShared::new());
    assert_eq!(s.settings.home.library_suite, "bravais");
    assert!(palette::execute(&mut s, PaletteCommandId::LibrarySuiteGrid, ""));
    assert_eq!(s.settings.home.library_suite, "grid");
    assert!(palette::execute(&mut s, PaletteCommandId::LibrarySuitePicker, ""));
    assert_eq!(s.settings.home.library_suite, "bravais");
    assert!(palette::execute(&mut s, PaletteCommandId::LibrarySuitePicker, ""));
    assert_eq!(s.settings.home.library_suite, "grid");
    assert!(palette::execute(&mut s, PaletteCommandId::LibrarySuiteBravais, ""));
    assert_eq!(s.settings.home.library_suite, "bravais");
}
