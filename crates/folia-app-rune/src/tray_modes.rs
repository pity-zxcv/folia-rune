//! The tray's app-owned rows — upstream refreshTrayMenu (main.cjs
//! 3415-3560): after the shell's show-hide/game-mode rows come the window
//! modes, each one click away with the checkbox following live state.
//! The remote-control rows sit first exactly as upstream places them after
//! the show/hide row the shell owns: the open checkbox, plus the conditional
//! unlock row while the window is click-through. The wallpaper rows are
//! absent (wallpaper mode is unported);
//! reset-window is absent (the port's placement persistence has no
//! upstream-style presentation reset yet). What remains maps exactly:
//! desktop lyric mode, transparent background, click-through, always on
//! top, hide taskbar.
//!
//! The modes are applied in raw win32 on the main window's hwnd — rune's
//! Tx carries no window-mode operations. Click-through/always-on-top/hide-
//! taskbar are tray-only surfaces upstream exactly as here (the settings
//! store keys exist; no settings rows upstream either).

#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, Ordering};
use std::sync::Mutex;

#[cfg(windows)]
use windows_sys::Win32::Foundation::HWND;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

use crate::state::AppState;

/// The tray-thread mirror: the menu provider cannot read AppState (it is
/// UI-thread state), so the tick mirrors the five booleans and the
/// interface language here — exactly the ShellShared atomics pattern the
/// shell crate itself uses for visibility and game mode.
pub static MIRROR_LYRICS: AtomicBool = AtomicBool::new(false);
pub static MIRROR_TRANSPARENT: AtomicBool = AtomicBool::new(false);
pub static MIRROR_CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
pub static MIRROR_ON_TOP: AtomicBool = AtomicBool::new(false);
pub static MIRROR_HIDE_TASKBAR: AtomicBool = AtomicBool::new(false);
pub static MIRROR_LANGUAGE: AtomicU8 = AtomicU8::new(0);
pub static MIRROR_REMOTE_OPEN: AtomicBool = AtomicBool::new(false);
pub static MIRROR_REMOTE_CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
pub static MIRROR_WALLPAPER_MODE: AtomicBool = AtomicBool::new(false);
/// `Some(id)` when a specific wallpaper display is chosen, `None` for automatic.
static MIRROR_WALLPAPER_CHOICE: AtomicI64 = AtomicI64::new(0);
/// Connected displays as (id, label, primary, chosen) — the tray thread's read model.
static MIRROR_WALLPAPER_DISPLAYS: Mutex<Vec<(i64, String, bool, bool)>> = Mutex::new(Vec::new());

/// Per-tick sync: mirror for the tray thread, apply the win32 modes when
/// they diverge. Cheap comparisons in the common case.
pub fn sync(state: &AppState) {
    let d = &state.settings.desktop;
    MIRROR_LYRICS.store(d.desktop_lyrics, Ordering::Release);
    MIRROR_TRANSPARENT.store(state.settings.theme.transparent_player_background, Ordering::Release);
    MIRROR_CLICK_THROUGH.store(d.main_click_through, Ordering::Release);
    MIRROR_ON_TOP.store(d.main_always_on_top, Ordering::Release);
    MIRROR_HIDE_TASKBAR.store(d.hide_taskbar_icon, Ordering::Release);
    MIRROR_LANGUAGE.store(language_code(state), Ordering::Release);
    MIRROR_REMOTE_OPEN.store(state.remote_window_open, Ordering::Release);
    MIRROR_REMOTE_CLICK_THROUGH.store(state.settings.remote.click_through, Ordering::Release);
    MIRROR_WALLPAPER_MODE.store(state.settings.desktop.wallpaper_mode, Ordering::Release);
    let chosen_id = state.settings.desktop.wallpaper_display.as_ref().map(|choice| choice.id).unwrap_or(0);
    MIRROR_WALLPAPER_CHOICE.store(chosen_id, Ordering::Release);
    if let Ok(mut displays) = MIRROR_WALLPAPER_DISPLAYS.lock() {
        *displays = state
            .wallpaper_displays
            .iter()
            .map(|display| (display.id, display.label.clone(), display.primary, chosen_id != 0 && chosen_id == display.id))
            .collect();
    }
    let hwnd = state.shared.hwnd.load(Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    apply_click_through(hwnd, d.main_click_through);
    apply_always_on_top(hwnd, d.main_always_on_top || state.settings.remote.main_pin);
    apply_skip_taskbar(hwnd, d.hide_taskbar_icon);
}

fn language_code(state: &AppState) -> u8 {
    match state.i18n.language() {
        folia_core::Language::En => 0,
        folia_core::Language::ZhCn => 1,
        folia_core::Language::ZhTw => 2,
        folia_core::Language::In => 3,
        folia_core::Language::Vi => 4,
        folia_core::Language::Ja => 5,
    }
}

/// The tray thread's i18n: reconstructed from the mirrored language — I18n
/// construction is a pointer copy, so this is cheaper than mirroring strings.
fn tray_i18n() -> folia_i18n::I18n {
    let language = match MIRROR_LANGUAGE.load(Ordering::Acquire) {
        1 => folia_core::Language::ZhCn,
        2 => folia_core::Language::ZhTw,
        3 => folia_core::Language::In,
        4 => folia_core::Language::Vi,
        5 => folia_core::Language::Ja,
        _ => folia_core::Language::En,
    };
    match folia_i18n::I18n::new(language) {
        Ok(i18n) => i18n,
        // English is compiled in like every locale; this only fails if the
        // locale tables themselves are broken, in which case the empty-key
        // fallback text is the least confusing menu.
        Err(_) => folia_i18n::I18n::new(folia_core::Language::En).unwrap_or_else(|_| unreachable!("en locale is compiled in")),
    }
}

#[cfg(windows)]
fn exstyle(hwnd: isize) -> isize {
    unsafe { GetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE) }
}

/// Click-through: WS_EX_TRANSPARENT makes the window click-transparent where
/// it is layered — upstream's setIgnoreMouseEvents semantic exactly.
#[cfg(windows)]
fn apply_click_through(hwnd: isize, on: bool) {
    let style = exstyle(hwnd);
    let has = style as u32 & WS_EX_TRANSPARENT != 0;
    if has == on {
        return;
    }
    // Ensure LAYERED so the transparent bit bites; never strip it here —
    // the window may rely on it for transparency.
    let next = if on {
        (style as u32 | WS_EX_TRANSPARENT | WS_EX_LAYERED) as isize
    } else {
        (style as u32 & !WS_EX_TRANSPARENT) as isize
    };
    unsafe {
        SetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE, next);
        SetWindowPos(hwnd as HWND, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    }
    tracing::info!(on, "[tray] main-window click-through applied");
}

#[cfg(windows)]
fn apply_always_on_top(hwnd: isize, on: bool) {
    // Z-order state has no reliable query; track what we applied and only
    // re-assert on change.
    use std::sync::Mutex;
    static APPLIED: Mutex<Option<bool>> = Mutex::new(None);
    let mut guard = APPLIED.lock().unwrap_or_else(|p| p.into_inner());
    if *guard == Some(on) {
        return;
    }
    let insert_after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        SetWindowPos(hwnd as HWND, insert_after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    *guard = Some(on);
}

/// Hide-taskbar: WS_EX_TOOLWINDOW windows don't show in the taskbar. The
/// hide/set/show dance is the documented way to make the taskbar
/// re-evaluate without a flash — needed only on transition, and only when
/// the window is visible.
#[cfg(windows)]
fn apply_skip_taskbar(hwnd: isize, hide: bool) {
    use std::sync::Mutex;
    static APPLIED: Mutex<Option<bool>> = Mutex::new(None);
    let style = exstyle(hwnd);
    let has = style as u32 & WS_EX_TOOLWINDOW != 0;
    let mut guard = APPLIED.lock().unwrap_or_else(|p| p.into_inner());
    if has == hide {
        if guard.is_none() {
            *guard = Some(hide);
        }
        return;
    }
    *guard = Some(hide);
    let next = if hide { (style as u32 | WS_EX_TOOLWINDOW) as isize } else { (style as u32 & !WS_EX_TOOLWINDOW) as isize };
    unsafe {
        let visible = IsWindowVisible(hwnd as HWND) != 0;
        if visible {
            ShowWindow(hwnd as HWND, SW_HIDE);
        }
        SetWindowLongPtrW(hwnd as HWND, GWL_EXSTYLE, next);
        if visible {
            ShowWindow(hwnd as HWND, SW_SHOW);
        }
    }
    tracing::info!(hide, "[tray] skip-taskbar applied");
}

#[cfg(not(windows))]
fn apply_click_through(_hwnd: isize, _on: bool) {}
#[cfg(not(windows))]
fn apply_always_on_top(_hwnd: isize, _on: bool) {}
#[cfg(not(windows))]
fn apply_skip_taskbar(_hwnd: isize, _hide: bool) {}

/// The menu-id vocabulary the tray provider and the click dispatch share.
pub const ID_LYRICS: &str = "app_desktop_lyrics";
pub const ID_TRANSPARENT: &str = "app_transparent_bg";
pub const ID_CLICK_THROUGH: &str = "app_click_through";
pub const ID_ON_TOP: &str = "app_always_on_top";
pub const ID_HIDE_TASKBAR: &str = "app_hide_taskbar";
pub const ID_REMOTE_OPEN: &str = "app_remote_open";
pub const ID_REMOTE_UNLOCK: &str = "app_remote_unlock";
pub const ID_WALLPAPER: &str = "app_wallpaper_mode";
pub const ID_WALLPAPER_DISPLAY_AUTO: &str = "app_wallpaper_display:auto";
pub const ID_WALLPAPER_DISPLAY_PREFIX: &str = "app_wallpaper_display:";
pub const ID_RESET_WINDOW: &str = "app_reset_window";

/// Upstream `canResetPresentation`: the tray's Reset Window row only has
/// something to undo while one of the whole-window presentation switches is
/// on (click-through, always-on-top, transparent background, skip taskbar).
pub fn can_reset_presentation(state: &AppState) -> bool {
    let d = &state.settings.desktop;
    d.main_click_through || d.main_always_on_top || d.hide_taskbar_icon || state.settings.theme.transparent_player_background
}

/// Upstream `resetMainWindowPresentation` = `setDesktopLyricMode(false)`:
/// every presentation switch returns to the default window; the position and
/// the rest of the desktop settings stay untouched.
pub fn reset_presentation(state: &mut AppState) {
    state.settings.desktop.main_click_through = false;
    state.settings.desktop.main_always_on_top = false;
    state.settings.remote.main_pin = false;
    state.settings.save_remote();
    state.settings.desktop.hide_taskbar_icon = false;
    state.settings.theme.transparent_player_background = false;
    state.settings.save_desktop();
    state.settings.save_theme();
    state.apply_settings_to_config();
}

/// The provider the shell calls on every menu open — upstream's flat level
/// grouped by separators: the whole-window modes together.
pub fn menu_items() -> Vec<rune::TrayItem> {
    let i18n = tray_i18n();
    let check = |id: &str, label: &str, on: bool| rune::TrayItem::Check {
        id: id.into(),
        label: label.into(),
        enabled: true,
        checked: on,
    };
    let mut items = vec![
        check(ID_REMOTE_OPEN, i18n.t("tray.openRemote"), MIRROR_REMOTE_OPEN.load(Ordering::Acquire)),
    ];
    // Upstream shouldShowRemoteUnlockTrayItem: the unlock row exists only
    // while the window is open AND click-through — the escape of last resort
    // when the × button cannot be pressed.
    if MIRROR_REMOTE_OPEN.load(Ordering::Acquire) && MIRROR_REMOTE_CLICK_THROUGH.load(Ordering::Acquire) {
        items.push(rune::TrayItem::Action {
            id: ID_REMOTE_UNLOCK.into(),
            label: i18n.t("tray.unlockRemote").into(),
            enabled: true,
        });
    }
    let wallpaper_items = {
        let mut wallpaper = vec![check(
            ID_WALLPAPER,
            i18n.t("tray.toggleWallpaperMode"),
            MIRROR_WALLPAPER_MODE.load(Ordering::Acquire),
        )];
        let displays = MIRROR_WALLPAPER_DISPLAYS.lock().map(|guard| guard.clone()).unwrap_or_default();
        if displays.len() > 1 {
            let chosen = MIRROR_WALLPAPER_CHOICE.load(Ordering::Acquire);
            let primary_label = i18n.t("tray.wallpaperDisplayPrimary");
            let mut submenu = vec![check(
                ID_WALLPAPER_DISPLAY_AUTO,
                i18n.t("tray.wallpaperDisplayAuto"),
                chosen == 0,
            )];
            for (id, label, primary, selected) in displays {
                let label = if primary { format!("{label} ({primary_label})") } else { label };
                submenu.push(check(&format!("{ID_WALLPAPER_DISPLAY_PREFIX}{id}"), &label, selected));
            }
            wallpaper.push(rune::TrayItem::Submenu {
                label: i18n.t("tray.wallpaperDisplay").into(),
                enabled: true,
                items: submenu,
            });
        }
        wallpaper
    };
    items.extend(vec![
        rune::TrayItem::Separator,
        check(ID_LYRICS, i18n.t("tray.desktopLyricMode"), MIRROR_LYRICS.load(Ordering::Acquire)),
        rune::TrayItem::Separator,
    ]);
    items.extend(wallpaper_items);
    items.extend(vec![
        check(ID_TRANSPARENT, i18n.t("tray.transparentBackground"), MIRROR_TRANSPARENT.load(Ordering::Acquire)),
        check(ID_CLICK_THROUGH, i18n.t("tray.toggleClickThrough"), MIRROR_CLICK_THROUGH.load(Ordering::Acquire)),
        check(ID_ON_TOP, i18n.t("tray.alwaysOnTop"), MIRROR_ON_TOP.load(Ordering::Acquire)),
        check(ID_HIDE_TASKBAR, i18n.t("tray.hideTaskbar"), MIRROR_HIDE_TASKBAR.load(Ordering::Acquire)),
        rune::TrayItem::Separator,
        rune::TrayItem::Action {
            id: ID_RESET_WINDOW.into(),
            label: i18n.t("tray.resetWindow").into(),
            enabled: MIRROR_CLICK_THROUGH.load(Ordering::Acquire)
                || MIRROR_ON_TOP.load(Ordering::Acquire)
                || MIRROR_TRANSPARENT.load(Ordering::Acquire)
                || MIRROR_HIDE_TASKBAR.load(Ordering::Acquire),
        },
    ]);
    items
}

/// The click dispatch — every row flips its setting and saves, exactly like
/// the settings UI toggles; the tick's sync applies the win32 modes. Routed
/// through the AppHandle because the tray callback is its own thread.
pub fn on_menu(id: &str) {
    let owned = id.to_owned();
    let Some(handle) = crate::debug_probe::handle() else { return };
    handle.update(move |state: &mut AppState, _tx| {
        match owned.as_str() {
            ID_LYRICS => {
                state.settings.desktop.desktop_lyrics = !state.settings.desktop.desktop_lyrics;
                state.settings.save_desktop();
            }
            ID_TRANSPARENT => {
                state.settings.theme.transparent_player_background = !state.settings.theme.transparent_player_background;
                state.settings.save_theme();
                state.apply_settings_to_config();
            }
            ID_CLICK_THROUGH => {
                state.settings.desktop.main_click_through = !state.settings.desktop.main_click_through;
                state.settings.save_desktop();
            }
            ID_ON_TOP => {
                state.settings.desktop.main_always_on_top = !state.settings.desktop.main_always_on_top;
                state.settings.save_desktop();
            }
            ID_HIDE_TASKBAR => {
                state.settings.desktop.hide_taskbar_icon = !state.settings.desktop.hide_taskbar_icon;
                state.settings.save_desktop();
            }
            ID_REMOTE_OPEN => {
                state.remote_window_open = !state.remote_window_open;
            }
            ID_REMOTE_UNLOCK => {
                state.settings.remote.click_through = false;
                state.settings.save_remote();
            }
            ID_WALLPAPER => {
                state.toggle_wallpaper_mode();
            }
            ID_WALLPAPER_DISPLAY_AUTO => state.set_wallpaper_display_choice(None),
            other if other.starts_with(ID_WALLPAPER_DISPLAY_PREFIX) => {
                if let Some(id) = other.strip_prefix(ID_WALLPAPER_DISPLAY_PREFIX).and_then(|raw| raw.parse::<i64>().ok())
                    && let Some(display) = state.wallpaper_displays.iter().find(|display| display.id == id).cloned()
                {
                    state.set_wallpaper_display_choice(Some(display.to_choice()));
                }
            }
            ID_RESET_WINDOW => reset_presentation(state),
            _ => {}
        }
    });
}
