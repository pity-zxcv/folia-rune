//! Behavior tests for the app presentation builders, derived from the upstream
//! module contracts (`components/app/presentation/*.ts` file headers encode the
//! rules; these scenarios exercise every branch).

use folia_ui_rune::app_presentation::*;

#[test]
fn player_view_flags_matrix() {
    let flags = build_player_view_flags(
        "player", true, true, true, true, false,
        false, false, true, 0.0, false, false, false,
    );
    assert!(flags.is_player_view);
    // hide flags only apply on the player view
    assert!(flags.should_hide_player_progress_bar);
    assert!(flags.should_hide_player_translation_subtitle);
    assert!(flags.should_hide_player_right_panel_button);
    // pause-visualizer only OFF the player view
    assert!(!flags.should_pause_visualizer_background);
    let home = build_player_view_flags("home", true, true, true, true, false, false, false, false, 0.0, false, false, false);
    assert!(home.should_pause_visualizer_background);
    assert!(!home.should_hide_player_progress_bar);
    // toggle availability chains
    assert!(flags.can_toggle_current_playback); // audioSrc present
    let no_src = build_player_view_flags("player", false, false, false, false, false, false, false, false, 0.0, false, false, false);
    assert!(!no_src.can_toggle_current_playback);
    // hifi route with a track
    let hifi = build_player_view_flags("player", false, false, false, false, false, false, false, false, 0.0, true, true, false);
    assert!(hifi.can_toggle_current_playback);
    // hifi route without a track does not count
    let hifi_none = build_player_view_flags("player", false, false, false, false, false, false, false, false, 0.0, true, false, false);
    assert!(!hifi_none.can_toggle_current_playback);
    // external song counts regardless of route (restored-paused case)
    let external = build_player_view_flags("player", false, false, false, false, false, false, false, false, 0.0, false, false, true);
    assert!(external.can_toggle_current_playback);
    // stage lyrics entry with duration
    let stage = build_player_view_flags("player", false, false, false, false, false, true, true, false, 100.0, false, false, false);
    assert!(stage.can_toggle_current_playback);
    let stage_zero = build_player_view_flags("player", false, false, false, false, false, true, true, false, 0.0, false, false, false);
    assert!(!stage_zero.can_toggle_current_playback);
    // master disable wins over everything
    let disabled = build_player_view_flags("player", false, false, false, false, true, false, false, true, 0.0, false, false, true);
    assert!(!disabled.can_toggle_current_playback);
}

#[test]
fn home_surface_three_independent_values() {
    // plain home: all three
    let home = build_home_surface_presentation("home", false, false, false);
    assert!(home.should_keep_home_mounted && home.should_show_home_surface && home.should_reveal_home_surface);
    // settings modal over home: still mounted and revealed, not interactive
    let modal = build_home_surface_presentation("home", true, false, false);
    assert!(modal.should_keep_home_mounted);
    assert!(modal.should_reveal_home_surface);
    assert!(!modal.should_show_home_surface);
    // panel over home: mounted but neither revealed nor interactive
    let panel = build_home_surface_presentation("home", false, true, false);
    assert!(panel.should_keep_home_mounted);
    assert!(!panel.should_reveal_home_surface);
    assert!(!panel.should_show_home_surface);
    // player view: unmounted entirely — overlays must not remount it
    let player = build_home_surface_presentation("player", false, false, false);
    assert!(!player.should_keep_home_mounted && !player.should_reveal_home_surface && !player.should_show_home_surface);
    // handoff into lattice: kept mounted and revealed, never interactive
    let handoff = build_home_surface_presentation("lattice", false, false, true);
    assert!(handoff.should_keep_home_mounted);
    assert!(handoff.should_reveal_home_surface);
    assert!(!handoff.should_show_home_surface);
}

#[test]
fn visualizer_text_and_blur_rules() {
    // player: shown unless the settings modal covers it
    assert!(resolve_visualizer_show_text("player", false, false, false));
    assert!(!resolve_visualizer_show_text("player", true, false, false));
    // home: only with the backdrop report, panel closed — modal does NOT matter
    assert!(resolve_visualizer_show_text("home", true, false, true));
    assert!(!resolve_visualizer_show_text("home", false, true, true));
    assert!(!resolve_visualizer_show_text("home", false, false, false));
    // blur: revealed home surface AND the stage report
    assert!(resolve_visualizer_backdrop_blur(true, true));
    assert!(!resolve_visualizer_backdrop_blur(true, false));
    assert!(!resolve_visualizer_backdrop_blur(false, true));
    assert_eq!(LIBRARY_BACKDROP_BLUR_PX, 24.0);
    assert!(visualizer_backdrop_style(true).contains("blur(24px)"));
    assert!(!visualizer_backdrop_style(false).contains("blur"));
}

#[test]
fn visualizer_mount_occlusion_rules() {
    // lattice: unmounted until exited
    assert!(!should_mount_player_visualizer("lattice", true, false, false, false, false));
    assert!(!should_mount_player_visualizer("home", false, false, false, false, false));
    // full occlusion needs all three: revealed + reported + settled
    assert!(!should_mount_player_visualizer("home", true, true, true, true, false));
    assert!(should_mount_player_visualizer("home", true, true, true, false, false));
    assert!(should_mount_player_visualizer("home", true, true, false, true, false));
    assert!(should_mount_player_visualizer("home", true, false, true, true, false));
    // handoff overrides everything
    assert!(should_mount_player_visualizer("lattice", false, true, true, true, true));
}

#[test]
fn text_on_accent_picks_higher_contrast() {
    // white-on-white: background wins (strict > fails)
    assert_eq!(resolve_text_on_accent("#f4f4f5", "#09090b", "#f4f4f5"), "#09090b");
    // dark text on light accent: primary wins when it contrasts more
    assert_eq!(resolve_text_on_accent("#f4f4f5", "#ffffff", "#111111"), "#111111");
}

#[test]
fn app_style_background_modes() {
    assert_eq!(app_style_background_color(true, true, "theme", "day", "default"), "day");
    assert_eq!(app_style_background_color(true, false, "theme", "day", "default"), "default");
    assert_eq!(app_style_background_color(false, true, "theme", "day", "default"), "theme");
}

#[test]
fn visualizer_theme_derivation() {
    let (visualizer, subtitle) = build_visualizer_theme(
        Some("bgvar"), "themebg", "serif", Some(600.0), Some("Custom".to_owned()), None,
        None, None, None, None, None,
    );
    assert_eq!(visualizer.font_style, "serif");
    assert_eq!(visualizer.background_color, "bgvar");
    // inherits by default
    assert_eq!(subtitle, visualizer);
    // app-style bg missing: theme color
    let (visualizer, _) = build_visualizer_theme(None, "themebg", "serif", None, None, None, None, None, None, None, None);
    assert_eq!(visualizer.background_color, "themebg");
    // explicit non-inherit: subtitle uses its own, fontStyle defaulting to sans
    let (_, subtitle) = build_visualizer_theme(
        None, "themebg", "serif", None, None, None,
        Some(false), None, Some(300.0), None, None,
    );
    assert_eq!(subtitle.font_style, "sans");
    assert_eq!(subtitle.font_weight, Some(300.0));
    assert_eq!(visualizer_geometry_seed(Some("song-9"), "wave"), "song-9");
    assert_eq!(visualizer_geometry_seed(None, "wave"), "geometry-wave");
}
