//! Player keyboard rule verification against Electron
//! `usePlaybackInteractionBridge.ts` and its upstream vitest coverage.

use folia_ui_rune::playback_keys::*;

#[test]
fn player_escape_ladder_exact() {
    assert_eq!(resolve_player_escape_action("player", false, true, false, false), PlayerEscapeAction::AllowFullscreenExit);
    assert_eq!(resolve_player_escape_action("player", false, false, true, false), PlayerEscapeAction::ClosePanel);
    assert_eq!(resolve_player_escape_action("player", false, false, false, false), PlayerEscapeAction::NavigateBack);
    assert_eq!(resolve_player_escape_action("home", false, false, false, false), PlayerEscapeAction::Ignore);
    assert_eq!(resolve_player_escape_action("player", true, false, false, false), PlayerEscapeAction::Ignore);
    assert_eq!(resolve_player_escape_action("player", false, false, false, true), PlayerEscapeAction::Ignore);
}

#[test]
fn player_panel_keys_exact() {
    assert_eq!(resolve_player_panel_key("KeyP", "player", false, false, false, false, false), PlayerPanelKeyAction::TogglePanel);
    assert_eq!(resolve_player_panel_key("KeyP", "player", true, false, false, false, false), PlayerPanelKeyAction::TogglePanel);
    assert_eq!(resolve_player_panel_key("KeyP", "home", false, false, false, false, false), PlayerPanelKeyAction::Ignore);
    assert_eq!(resolve_player_panel_key("KeyP", "player", false, true, false, false, false), PlayerPanelKeyAction::Ignore);
    assert_eq!(resolve_player_panel_key("KeyP", "player", false, false, true, false, false), PlayerPanelKeyAction::Ignore);
    assert_eq!(resolve_player_panel_key("KeyP", "player", false, false, false, false, true), PlayerPanelKeyAction::Ignore);
    // Shift is not a rejection upstream.
    assert_eq!(resolve_player_panel_key("KeyP", "player", false, false, false, false, false), PlayerPanelKeyAction::TogglePanel);
    assert_eq!(resolve_player_panel_key("KeyH", "player", false, false, false, false, false), PlayerPanelKeyAction::CycleChromeVisibility);
    assert_eq!(resolve_player_panel_key("KeyH", "player", true, false, false, false, false), PlayerPanelKeyAction::Ignore);
}

#[test]
fn player_transport_key_math_exact() {
    assert!(is_track_navigation_modifier(false, true, false, false, false));
    assert!(!is_track_navigation_modifier(false, false, true, false, false));
    assert!(is_track_navigation_modifier(true, false, true, false, false));
    assert!(!is_track_navigation_modifier(true, true, true, false, false));
    assert!(!is_track_navigation_modifier(false, true, false, true, false));
    assert!(!is_track_navigation_modifier(false, true, false, false, true));
    assert_eq!(player_arrow_seek_time(96.6, 200.0, -1, 0.0), 91.6);
    assert_eq!(player_arrow_seek_time(2.0, 200.0, -1, 0.0), 0.0);
    assert_eq!(player_arrow_seek_time(196.0, 200.0, 1, 0.0), 200.0);
    assert_eq!(player_arrow_seek_time(20.0, 200.0, -1, 18.0), 18.0);
}
