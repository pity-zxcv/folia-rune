// Playing-page chrome preferences: how far the bottom bar and everything on its baseline is lifted.

use serde::{Deserialize, Serialize};

use crate::Domain;

/// `PLAYER_BOTTOM_BAR_BASE_OFFSET_PX`, the default and least bottom offset.
pub const BOTTOM_BAR_BASE: f32 = 32.0;

/// Upstream `playerChromeVisibilityMode` — the three-state chrome visibility
/// the H key cycles. The older `auto_hide_player_chrome` boolean maps onto it
/// at read time: explicit mode wins, otherwise auto-hide=true reads AutoHide
/// and false reads AlwaysVisible (upstream's legacy migration).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChromeVisibilityMode {
    AlwaysHidden,
    AlwaysVisible,
    AutoHide,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerSettings {
    /// `playerBottomBarOffset`: the bar's `bottom` in pixels, at least `BOTTOM_BAR_BASE`.
    pub bottom_bar_offset: f32,
    /// `auto_hide_player_chrome` upstream, default false.
    pub auto_hide_chrome: bool,
    /// `progress_bar_chorus_marker` upstream, default TRUE — the container-level
    /// serde default falls back to the Default impl, so a missing key reads true.
    pub chorus_marker: bool,
    /// `hide_player_progress_bar` upstream, default false.
    pub hide_progress_bar: bool,
    #[serde(default = "default_true")]
    pub auto_hide_cursor_with_chrome: bool,
    #[serde(default)]
    pub hide_cursor_when_idle: bool,
    /// The control layout (types/playerControlSlots.ts PlayerControlLayout):
    /// two slot occupants plus the ordered island, stored as the action ids.
    /// Missing/empty falls back to the upstream defaults at read time.
    pub slot_primary: Option<String>,
    #[serde(default)]
    pub slot_secondary: Option<String>,
    /// None = never customized (upstream's missing key → defaults); Some([]) is
    /// a real user choice — upstream keeps an emptied island empty.
    #[serde(default)]
    pub capsule_island: Option<Vec<String>>,
    /// `playerChromeVisibilityMode` — None until the H key first cycles; the
    /// boolean above is the legacy fallback (see the enum's doc).
    #[serde(default)]
    pub chrome_visibility_mode: Option<ChromeVisibilityMode>,
    /// `always_show_player_back_button` upstream, default false.
    #[serde(default)]
    pub always_show_back_button: bool,
    /// `always_show_track_switch_buttons` upstream, default false.
    #[serde(default)]
    pub always_show_track_switch_buttons: bool,
    /// `always_show_main_window_titlebar` upstream, default false.
    #[serde(default)]
    pub always_show_main_window_titlebar: bool,
    /// `player_header_blur` upstream, default false.
    #[serde(default)]
    pub header_blur: bool,
}

impl PlayerSettings {
    /// The effective chrome mode: explicit tri-state when written, else the
    /// boolean's legacy mapping.
    pub fn chrome_mode(&self) -> ChromeVisibilityMode {
        self.chrome_visibility_mode.unwrap_or(if self.auto_hide_chrome {
            ChromeVisibilityMode::AutoHide
        } else {
            ChromeVisibilityMode::AlwaysVisible
        })
    }
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            bottom_bar_offset: BOTTOM_BAR_BASE,
            auto_hide_chrome: false,
            chorus_marker: true,
            hide_progress_bar: false,
            auto_hide_cursor_with_chrome: true,
            hide_cursor_when_idle: false,
            slot_primary: None,
            slot_secondary: None,
            capsule_island: None,
            chrome_visibility_mode: None,
            always_show_back_button: false,
            always_show_track_switch_buttons: false,
            always_show_main_window_titlebar: false,
            header_blur: false,
        }
    }
}

impl Domain for PlayerSettings {
    const FILE: &'static str = "player.toml";
    const SCHEMA_VERSION: u32 = 1;
}

/// `resolvePlayerBottomBarMaxOffset`: the expanded bar (132px) must not rise past half the window.
pub fn bottom_bar_max_offset(window_height: f32) -> f32 {
    if !window_height.is_finite() || window_height <= 0.0 {
        return BOTTOM_BAR_BASE;
    }
    (window_height * 0.5 - 132.0).round().max(BOTTOM_BAR_BASE)
}

/// `clampPlayerBottomBarOffset`: rounded into the base and the window's limit.
pub fn clamp_bottom_bar_offset(offset: f32, window_height: f32) -> f32 {
    if !offset.is_finite() {
        return BOTTOM_BAR_BASE;
    }
    offset.round().clamp(BOTTOM_BAR_BASE, bottom_bar_max_offset(window_height))
}
