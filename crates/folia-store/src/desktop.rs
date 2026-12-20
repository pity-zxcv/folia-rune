// Desktop integration settings: tray behavior, notifications, global hotkeys and Windows/macOS-only controls.

use serde::{Deserialize, Serialize};

use crate::Domain;

fn default_true() -> bool { true }
fn default_smtc_cover_size() -> String { "1024".to_owned() }

/// System-wide media shortcuts as `global-hotkey` strings (`shift+alt+KeyP`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBindings {
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub volume_up: String,
    pub volume_down: String,
    /// Empty until the listener picks one: recognition is newer than the media defaults.
    pub recognize: String,
}

impl Default for HotkeyBindings {
    fn default() -> Self {
        let key = |key: &str| format!("shift+alt+{key}");
        Self {
            play_pause: key("KeyP"),
            next: key("KeyN"),
            previous: key("KeyB"),
            volume_up: key("Equal"),
            volume_down: key("Minus"),
            recognize: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperDisplayBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The stored wallpaper display choice: id plus geometry so a changed id can still resolve by bounds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperDisplayChoice {
    pub id: i64,
    pub bounds: WallpaperDisplayBounds,
    pub label: String,
}

/// The persisted main-window frame: position and content size in physical
/// desktop pixels plus the scale they were captured at, mirroring the fields
/// Electron's window-state keeper writes. `restore` is the system's own
/// restore frame while maximized or minimized, so reopening never takes the
/// off-screen minimized position verbatim.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindowPlacement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub maximized: bool,
    pub full_screen: bool,
    pub restore: Option<((i32, i32), (u32, u32))>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitlebarSide {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopSettings {
    /// 最小化到托盘 (minimizeToTray)
    pub minimize_to_tray: bool,
    /// 关闭时最小化到托盘 (closeToTray)
    pub close_to_tray: bool,
    /// 歌曲通知 (songNotifications) - 仅在有系统通知权限时有效
    pub song_notifications: bool,
    /// 播放时保持屏幕常亮（Electron 主进程拥有，渲染进程只读）
    pub keep_screen_awake: bool,
    pub hotkeys: HotkeyBindings,
    /// 即使主窗口开着也不在任务栏显示 (`hideTaskbarIcon`).
    pub hide_taskbar_icon: bool,
    /// `mainWindowClickThrough`: desktop clicks pass through the main window until the unlock hotspot.
    pub main_click_through: bool,
    /// `MAIN_WINDOW_ALWAYS_ON_TOP`: pin the main window above ordinary windows.
    pub main_always_on_top: bool,
    /// `uiZoomEnabled`; off means 100%.
    pub ui_zoom_enabled: bool,
    /// `uiZoomStep`, one of the original fixed percentages. The default step is 80.
    pub ui_zoom_step: u16,
    /// `titlebarSide`: window controls on the right or left.
    pub titlebar_side: TitlebarSide,
    /// `hideFullscreenButton`.
    pub hide_fullscreen_button: bool,
    /// macOS-only `useNativeMacFullscreenButton`.
    pub use_native_mac_fullscreen_button: bool,
    /// macOS-only `useNativeMacTrafficLights`.
    pub use_native_mac_traffic_lights: bool,
    /// `wallpaperMode` is transient in the original; persisting it here lets the desktop shell restore the user's last mode.
    pub wallpaper_mode: bool,
    /// `wallpaperModeEntryConfirmed`.
    pub wallpaper_entry_confirmed: bool,
    /// Native SMTC bridge toggle on Windows (default on, matching the always-on bridge).
    #[serde(default = "default_true")]
    pub native_smtc_enabled: bool,
    /// Native SMTC cover size: `original`, `1024`, `512` or `300`.
    #[serde(default = "default_smtc_cover_size")]
    pub native_smtc_cover_size: String,
    /// `wallpaperDisplay`: the original numeric monitor id; `None` follows the primary monitor.
    pub wallpaper_display: Option<WallpaperDisplayChoice>,
    /// `wallpaperForwardMouse`: helper-forwarded wallpaper clicks.
    pub wallpaper_forward_mouse: bool,
    /// `wallpaperZguard`: helper keeps the wallpaper window on top of the WorkerW stack.
    pub wallpaper_zguard: bool,
    /// `wallpaperWindowsFailureCount`: consecutive helper attach failures before degradation.
    pub wallpaper_windows_failure_count: u32,
    /// `wallpaperWindowsAttachMode`: the last WorkerW architecture reported by the helper.
    /// Classic desktop wallpaper cannot present transparency; raised-desktop wallpaper can.
    pub wallpaper_windows_attach_mode: String,
    /// macOS-only `macWallpaperAutohideDock`.
    pub wallpaper_mac_autohide_dock: bool,
    /// The last window frame, restored on the next launch. Electron keeps it
    /// in window-state.json; here it rides the desktop settings document.
    pub window_placement: Option<SavedWindowPlacement>,
    /// `openPlayerOnLaunch`; off opens Home instead.
    pub open_player_on_launch: bool,
    /// `voiceInputPause`: pause while voice input or another app uses the microphone.
    pub voice_input_pause: bool,
    /// `enableModSystem`. There is no mod loader in this port yet; the key is stored for parity.
    pub mod_system_enabled: bool,
    /// `enableCommunityMods` in the original Electron main settings.
    pub mod_community_enabled: bool,
    /// The dedicated desktop lyric window (documented enhancement deviation:
    /// upstream applies click-through/always-on-top/transparent/skip-taskbar to
    /// the main window itself; this port dedicates a shared secondary window so
    /// the main window stays usable — see lyric_window.rs).
    pub desktop_lyrics: bool,
    /// The lyric window's own click-through: desktop clicks pass through it.
    pub desktop_lyrics_click_through: bool,
    /// Where the user dragged the lyric window (physical desktop coordinates).
    pub desktop_lyrics_position: Option<(i32, i32)>,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            minimize_to_tray: false,
            close_to_tray: false,
            song_notifications: true,
            keep_screen_awake: false,
            hotkeys: HotkeyBindings::default(),
            hide_taskbar_icon: false,
            main_click_through: false,
            main_always_on_top: false,
            ui_zoom_enabled: false,
            ui_zoom_step: 80,
            titlebar_side: TitlebarSide::Right,
            hide_fullscreen_button: false,
            use_native_mac_fullscreen_button: false,
            use_native_mac_traffic_lights: false,
            wallpaper_mode: false,
            window_placement: None,
            wallpaper_entry_confirmed: false,
            native_smtc_enabled: true,
            native_smtc_cover_size: default_smtc_cover_size(),
            wallpaper_display: None,
            wallpaper_forward_mouse: true,
            wallpaper_zguard: true,
            wallpaper_windows_failure_count: 0,
            wallpaper_windows_attach_mode: "classic".to_owned(),
            wallpaper_mac_autohide_dock: true,
            open_player_on_launch: false,
            voice_input_pause: false,
            mod_system_enabled: true,
            mod_community_enabled: false,
            desktop_lyrics: false,
            desktop_lyrics_click_through: false,
            desktop_lyrics_position: None,
        }
    }
}

impl DesktopSettings {
    pub fn normalized(mut self) -> Self {
        if !matches!(self.ui_zoom_step, 50 | 67 | 75 | 80 | 90 | 100 | 110 | 125 | 150) {
            self.ui_zoom_step = 80;
        }
        if self.wallpaper_windows_attach_mode != "raised" {
            self.wallpaper_windows_attach_mode = "classic".to_owned();
        }
        self
    }
}

impl Domain for DesktopSettings {
    const FILE: &'static str = "desktop.toml";
    const SCHEMA_VERSION: u32 = 3;
}

impl DesktopSettings {
    pub fn load(store: &crate::Store) -> Result<Self, crate::StoreError> {
        match store.load::<Self>() {
            Err(crate::StoreError::SchemaVersion { found: 1 | 2, .. }) => {
                let path = store.dir().join(Self::FILE);
                let text = std::fs::read_to_string(&path)
                    .map_err(|source| crate::StoreError::Io { path: path.clone(), source })?;
                let parsed: Self =
                    toml::from_str(&text).map_err(|source| crate::StoreError::Parse { path: path.clone(), source })?;
                let mut settings = parsed.normalized();
                // The Rust port temporarily kept the main-window pin in remote.toml; desktop.toml is
                // now its canonical home. Missing or unreadable remote settings migrate as the default.
                settings.main_always_on_top =
                    store.load::<crate::RemoteSettings>().map(|remote| remote.main_pin).unwrap_or(false);
                store.save(&settings)?;
                Ok(settings)
            }
            result => result.map(Self::normalized),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_behavior_is_opt_in() {
        assert!(!DesktopSettings::default().minimize_to_tray);
        assert!(!DesktopSettings::default().close_to_tray);
    }

    #[test]
    fn missing_fields_decode_as_opt_in_defaults() {
        let settings: DesktopSettings = toml::from_str(
            "minimize_to_tray = true
",
        )
        .unwrap();
        assert!(settings.minimize_to_tray);
        assert!(!settings.close_to_tray);
        assert!(settings.song_notifications);
        assert!(!settings.keep_screen_awake);
        assert_eq!(settings.hotkeys, HotkeyBindings::default());
    }

    #[test]
    fn default_media_shortcuts_are_safe_and_distinct() {
        let bindings = HotkeyBindings::default();
        let values =
            [&bindings.play_pause, &bindings.next, &bindings.previous, &bindings.volume_up, &bindings.volume_down];
        assert!(values.iter().all(|binding| binding.starts_with("shift+alt+")));
        assert_eq!(values.iter().collect::<std::collections::BTreeSet<_>>().len(), values.len());
        assert!(bindings.recognize.is_empty());
    }

    #[test]
    fn wallpaper_attach_mode_normalizes_to_classic() {
        let mut settings = DesktopSettings::default();
        settings.wallpaper_windows_attach_mode = "bogus".to_owned();
        assert_eq!(settings.normalized().wallpaper_windows_attach_mode, "classic");
    }
}
