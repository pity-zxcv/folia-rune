//! Windows taskbar thumbnail transport buttons — upstream Electron's
//! thumbar (`setThumbarButtons`): the taskbar preview carries previous /
//! play-pause / next. The primitive is `folia_render::windows_thumbbar`
//! (raster glyphs, ITaskbarList3 install with retry); the iced shell wires
//! it in lifecycle.rs + windows_media.rs. The rune shell cannot reuse the
//! iced message routing (native_frame.rs subclasses winit windows), so this
//! module installs its own small subclass on the rune window forwarding
//! THBN_CLICKED to the same primitive — and the handler applies through
//! `AppHandle::update`, the strict-zero-idle-proof path the SMTC bridge
//! (smtc.rs) already establishes.

#![cfg(windows)]
#![allow(unsafe_code)]

use std::sync::Mutex;

use folia_render::windows_thumbbar::{ThumbAction, ThumbBar, thumbnail_clicked};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass, THBN_CLICKED};
use windows_sys::Win32::UI::WindowsAndMessaging::WM_COMMAND;

use crate::state::AppState;

const SUBCLASS_ID: usize = 0x5448_554d; // "THUM"

/// The window-proc edge: taskbar thumbnail clicks arrive as WM_COMMAND with
/// THBN_CLICKED in the high word and the button index in the low word —
/// native_frame.rs's exact filter. Everything else passes down the chain.
unsafe extern "system" fn thumb_proc(
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    _subclass_id: usize,
    _ref_data: usize,
) -> isize {
    if message == WM_COMMAND && ((wparam >> 16) as u32) == THBN_CLICKED {
        thumbnail_clicked((wparam & 0xffff) as u32);
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn install_subclass(hwnd: isize) {
    use std::sync::OnceLock;
    static DONE: OnceLock<()> = OnceLock::new();
    if DONE.get().is_some() {
        return;
    }
    // SAFETY: subclassing the app's own main window; the proc only reads the
    // message fields and chains with DefSubclassProc.
    if unsafe { SetWindowSubclass(hwnd as HWND, Some(thumb_proc), SUBCLASS_ID, 0) } != 0 {
        let _ = DONE.set(());
    }
}

/// The primitive's handler edge: a thumbnail click is playback intent from
/// the shell chrome, applied on the UI thread through the debug server's
/// unconditional update path — hidden windows must answer exactly as the
// lock screen does.
fn apply(action: ThumbAction) {
    let Some(handle) = crate::debug_probe::handle() else { return };
    handle.update(move |state, _tx| {
        let state: &mut AppState = state;
        match action {
            ThumbAction::Previous => state.advance_queue(false),
            ThumbAction::Next => state.advance_queue(true),
            ThumbAction::Toggle => {
                if state.playback.status().state == folia_player::PlayerState::Playing {
                    state.pause_playback();
                } else {
                    state.resume_playback();
                }
            }
        }
    });
}

static BAR: Mutex<Option<ThumbBar>> = Mutex::new(None);

/// The per-tick installer — the iced shell's shape: retrying install with
/// the i18n tooltips, idempotent once the taskbar toolbar exists.
pub fn sync(state: &AppState) {
    let hwnd = state.shared.hwnd.load(std::sync::atomic::Ordering::Acquire);
    if hwnd == 0 {
        return;
    }
    install_subclass(hwnd);
    {
        static HANDLER: std::sync::Once = std::sync::Once::new();
        HANDLER.call_once(|| folia_render::windows_thumbbar::set_thumbnail_handler(apply));
    }
    let mut guard = BAR.lock().unwrap_or_else(|p| p.into_inner());
    let bar = guard.get_or_insert_with(ThumbBar::new);
    bar.install(
        hwnd,
        state.i18n.t("options.hotkeyPrevious"),
        state.i18n.t("options.hotkeyPlayPause"),
        state.i18n.t("options.hotkeyNext"),
    );
}
