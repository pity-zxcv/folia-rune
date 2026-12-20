//! Pure player keyboard rules from Electron
//! `components/app/playback/bridges/usePlaybackInteractionBridge.ts`.
//!
//! These are only the host-independent decisions. Text-entry, open-sheet,
//! effective-key and slider-target rejection stay at the host input boundary,
//! exactly as upstream's guards do.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerEscapeAction {
    Ignore,
    AllowFullscreenExit,
    ClosePanel,
    NavigateBack,
}

/// Upstream `resolvePlayerEscapeAction` verbatim.
pub fn resolve_player_escape_action(
    current_view: &str,
    has_blocking_window: bool,
    is_fullscreen: bool,
    is_panel_open: bool,
    is_repeat: bool,
) -> PlayerEscapeAction {
    if current_view != "player" || has_blocking_window || is_repeat {
        return PlayerEscapeAction::Ignore;
    }
    if is_fullscreen {
        return PlayerEscapeAction::AllowFullscreenExit;
    }
    if is_panel_open { PlayerEscapeAction::ClosePanel } else { PlayerEscapeAction::NavigateBack }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerPanelKeyAction {
    Ignore,
    TogglePanel,
    CycleChromeVisibility,
}

/// Upstream `KeyP` / `KeyH` decision after text-entry and open-sheet guards.
/// Shift is deliberately not rejected because upstream checks only ctrl/alt/meta;
/// KeyP also deliberately toggles on auto-repeat because upstream does.
pub fn resolve_player_panel_key(
    key_code: &str,
    current_view: &str,
    is_panel_open: bool,
    has_blocking_window: bool,
    ctrl_key: bool,
    alt_key: bool,
    meta_key: bool,
) -> PlayerPanelKeyAction {
    if current_view != "player" || has_blocking_window || ctrl_key || alt_key || meta_key {
        return PlayerPanelKeyAction::Ignore;
    }
    match key_code {
        "KeyP" => PlayerPanelKeyAction::TogglePanel,
        "KeyH" if !is_panel_open => PlayerPanelKeyAction::CycleChromeVisibility,
        _ => PlayerPanelKeyAction::Ignore,
    }
}

/// Upstream Ctrl+Arrow / Cmd+Arrow transport modifier test. On macOS meta is
/// the command key; elsewhere ctrl is. All other modifiers must be absent.
pub fn is_track_navigation_modifier(is_mac: bool, ctrl_key: bool, meta_key: bool, alt_key: bool, shift_key: bool) -> bool {
    if alt_key || shift_key {
        return false;
    }
    if is_mac { meta_key && !ctrl_key } else { ctrl_key && !meta_key }
}

/// Upstream arrow-key seek endpoints: left clamps at zero (or the stage lyric
/// start supplied by the host), right at the displayed duration.
pub fn player_arrow_seek_time(current_time: f64, duration: f64, direction: i32, minimum: f64) -> f64 {
    if direction < 0 {
        (current_time - 5.0).max(minimum.max(0.0))
    } else {
        (current_time + 5.0).min(duration.max(0.0))
    }
}
