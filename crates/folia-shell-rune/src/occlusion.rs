//! Occlusion restore watcher (Windows).
//!
//! Rune re-checks `platform::win32::occlusion::look` only while a frame draws;
//! the shell's `animating()` gate stops frames entirely while covered so the
//! check never runs and the latch would hold until input (`sighted`). This
//! thread repeats the same Chromium-style z-order walk and, on a covered ->
//! uncovered transition, kicks the runtime so it wakes, draws one frame, sees
//! the window uncovered, and resumes presents.
//!
//! Two mechanisms keep a covered window cheap *and* quick to come back:
//!
//! - A `SetWinEventHook` (out-of-context) on z-order relevant events —
//!   reorder, location change, show/hide, minimize start/end, foreground and
//!   move/size — wakes the walk the moment the covering window changes, so
//!   restore doesn't wait out a poll interval. An 80ms fallback wait still
//!   re-checks for changes WinEvents don't announce (cloaking, DWM-only
//!   state).
//! - Any frame asked for while covered still draws once (`CoveredDraw`), so a
//!   single misread "uncovered" costs a present. The kick therefore requires
//!   `seen` to hold for `CONFIRM` across two evaluations, and the queued
//!   update re-runs `look` at commit time: a flicker that resolves by then
//!   returns false and draws no frame at all.
//!
//! Ported verbatim-in-design from the machine-verified spike
//! (`spike-2026-12/arms/arm-c-rune/src/occlusion.rs`); see its REPORT.md for
//! the measured present suppression and restore-latency analysis.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    COMPLEXREGION, CombineRgn, CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, GetWindowRgn, HDC,
    HGDIOBJ, HMONITOR, HRGN, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, RGN_DIFF, RGN_OR, RectInRegion,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EnumWindows, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetLayeredWindowAttributes,
    GetWindowLongW, GetWindowPlacement, IsIconic, IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA,
    LWA_COLORKEY, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW,
    QS_ALLINPUT, SW_MAXIMIZE, TranslateMessage, WINDOWPLACEMENT, WM_MOUSEMOVE, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::BOOL;

use crate::shared::ShellShared;

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Not in the `windows` crate: `SetWinEventHook` flags (user32 headers).
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;

/// Longest a covered window waits between z-order walks when no WinEvent
/// wakes it first (keeps restore under the 250ms gate even for changes no
/// event announces).
const FALLBACK: Duration = Duration::from_millis(80);
/// How long an "uncovered" reading must hold before the runtime is kicked;
/// filters single-sample z-order flickers that would each cost a present.
/// 20ms is safe here because the queued update re-runs `look` at commit on the
/// UI thread — a flicker that resolves in between draws nothing at all.
const CONFIRM: Duration = Duration::from_millis(20);

/// The hook proc does nothing itself: an out-of-context notification queues
/// on this thread's message queue, which is all the wait below needs to wake
/// and re-walk the z-order. Bursts drain through one `PeekMessage` pump and
/// one evaluation.
unsafe extern "system" fn winevent(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
}

/// Spawn the occlusion watcher. Generic over the app's rune state type; the
/// watcher never touches it — every gate reads the [`ShellShared`] atomics,
/// which the UI thread keeps current from `on_visibility`.
pub fn spawn<S: Send + 'static>(state: Arc<ShellShared>, handle: rune::AppHandle<S>) {
    std::thread::Builder::new()
        .name("folia-occlusion".into())
        .spawn(move || {
            watch(state, handle);
        })
        .map_err(|e| tracing::warn!("occlusion watcher failed to spawn: {e}"))
        .ok();
}

fn watch<S: Send + 'static>(state: Arc<ShellShared>, handle: rune::AppHandle<S>) {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    // Out-of-context hooks deliver on this thread while it pumps messages,
    // so the same thread owns both the hooks and the wait/pump loop.
    let hooks = unsafe {
        (
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_MINIMIZEEND,
                None,
                Some(winevent),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_LOCATIONCHANGE,
                None,
                Some(winevent),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ),
        )
    };
    let mut covered = false;
    let mut seen_since: Option<Instant> = None;
    loop {
        if GENERATION.load(Ordering::Acquire) != generation {
            break;
        }
        unsafe {
            // Wakes on any queued input — including hook notifications —
            // or after `FALLBACK` as the eventless safety net.
            let _ = MsgWaitForMultipleObjectsEx(None, FALLBACK.as_millis() as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // While the window is seen by rune's own tracking there is nothing
        // to restore; skip the walk entirely.
        if state.visible.load(Ordering::Acquire) {
            covered = false;
            seen_since = None;
            continue;
        }
        let hwnd = HWND(state.hwnd.load(Ordering::Acquire) as _);
        if hwnd.is_invalid() {
            continue;
        }
        let seen = look(hwnd);
        if !seen {
            covered = true;
            seen_since = None;
            continue;
        }
        if !covered || state.game_mode.load(Ordering::Acquire) {
            continue;
        }
        match seen_since {
            None => seen_since = Some(Instant::now()),
            Some(t) if t.elapsed() >= CONFIRM => {
                covered = false;
                seen_since = None;
                // `update_if` re-verifies on the UI thread at commit: if the
                // uncover flickered away it changes nothing and — returning
                // false — draws no frame and presents nothing.
                //
                // Still unseen: post a `WM_MOUSEMOVE`. winit delivers it as
                // `CursorMoved`, and rune's host maps any cursor event to
                // `sighted()` — "the pointer reached the window, so some of
                // it shows" — which clears `Cover::Windows` and requests a
                // redraw *without* waiting out `CoveredDraw`'s 250ms quiet
                // (a frame asked while covered would otherwise be the only
                // way back, costing ~250ms on top of detection).
                //
                // Returning `true` still asks a frame: if the posted event
                // never lands, that frame sits in `CoveredDraw` and
                // restores the slow way (~250ms) exactly like before — so
                // the fast path can only ever improve on the old one.
                let addr = hwnd.0 as isize;
                let st = state.clone();
                handle.update_if(move |_s, _tx| {
                    if st.visible.load(Ordering::Acquire) || !look(HWND(addr as _)) {
                        return false;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(addr as _)),
                            WM_MOUSEMOVE,
                            WPARAM(0),
                            LPARAM(0x0001_0001), // x=1, y=1
                        );
                    }
                    true
                });
            }
            _ => {}
        }
    }
    unsafe {
        let _ = UnhookWinEvent(hooks.0);
        let _ = UnhookWinEvent(hooks.1);
    }
}

/// Whether `hwnd`'s window can be seen now: the same rules rune's
/// `occlusion::look` applies, with hidden/iconic/cloaked counted as covered
/// (a hidden window should stay suppressed; rune's `Life` handles it).
fn look(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
        if cloaked(hwnd).is_some_and(|c| c != 0) {
            return false;
        }
    }
    walk(hwnd)
}

/// Walk the z-order top-down, subtracting each opaque window's rect from the
/// union of monitor rects; `target` shows if anything remains where it is.
fn walk(target: HWND) -> bool {
    struct Walk {
        target: HWND,
        left: HRGN,
        found: Option<bool>,
    }
    unsafe extern "system" fn monitor(_m: HMONITOR, _dc: HDC, rect: *mut RECT, data: LPARAM) -> BOOL {
        unsafe {
            let left = HRGN(data.0 as _);
            let r = &*rect;
            let screen = CreateRectRgn(r.left, r.top, r.right, r.bottom);
            let _ = CombineRgn(Some(left), Some(left), Some(screen), RGN_OR);
            let _ = DeleteObject(HGDIOBJ(screen.0 as _));
            BOOL(1)
        }
    }
    unsafe extern "system" fn window(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let walk = &mut *(data.0 as *mut Walk);
            if hwnd == walk.target {
                let shows = bounds(hwnd).is_none_or(|r| RectInRegion(walk.left, &r).as_bool());
                walk.found = Some(shows);
                return BOOL(0);
            }
            if let Some(r) = opaque_rect(hwnd) {
                let rgn = CreateRectRgn(r.left, r.top, r.right, r.bottom);
                let _ = CombineRgn(Some(walk.left), Some(walk.left), Some(rgn), RGN_DIFF);
                let _ = DeleteObject(HGDIOBJ(rgn.0 as _));
            }
            BOOL(1)
        }
    }
    unsafe {
        let left = CreateRectRgn(0, 0, 0, 0);
        let _ = EnumDisplayMonitors(None, None, Some(monitor), LPARAM(left.0 as _));
        let mut walk = Walk { target, left, found: None };
        let _ = EnumWindows(Some(window), LPARAM(&raw mut walk as _));
        let _ = DeleteObject(HGDIOBJ(left.0 as _));
        // Not reached (window destroyed meanwhile): treat as seen so a real
        // frame decides.
        walk.found.unwrap_or(true)
    }
}

/// The rect an opaque top-level window covers, or `None` when it may let
/// what's beneath show (Chromium's `IsWindowVisibleAndFullyOpaque` rules).
fn opaque_rect(hwnd: HWND) -> Option<RECT> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TRANSPARENT.0 != 0 {
            return None;
        }
        if (ex & WS_EX_TOOLWINDOW.0 != 0 || GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_POPUP.0 != 0) && !taskbar(hwnd)
        {
            return None;
        }
        if ex & WS_EX_LAYERED.0 != 0 {
            let (mut key, mut alpha, mut flags) =
                (windows::Win32::Foundation::COLORREF(0), 0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
            if GetLayeredWindowAttributes(hwnd, Some(&mut key), Some(&mut alpha), Some(&mut flags)).is_err() {
                return None;
            }
            if flags.0 & LWA_COLORKEY.0 != 0 || (flags.0 & LWA_ALPHA.0 != 0 && alpha < 255) {
                return None;
            }
        }
        let rgn = CreateRectRgn(0, 0, 0, 0);
        let shape = GetWindowRgn(hwnd, rgn);
        let _ = DeleteObject(HGDIOBJ(rgn.0 as _));
        if shape == COMPLEXREGION {
            return None;
        }
        if cloaked(hwnd).is_some_and(|c| c != 0) {
            return None;
        }
        let mut r = bounds(hwnd)?;
        if r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        let mut placement = WINDOWPLACEMENT::default();
        placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(hwnd, &mut placement).is_ok() && placement.showCmd == SW_MAXIMIZE.0 as u32 {
            let mut info = MONITORINFO::default();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                let w = info.rcWork;
                r = RECT {
                    left: r.left.max(w.left),
                    top: r.top.max(w.top),
                    right: r.right.min(w.right),
                    bottom: r.bottom.min(w.bottom),
                };
            }
        }
        Some(r)
    }
}

/// The rect DWM draws a window in, without its invisible resize borders.
fn bounds(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    hr.is_ok().then_some(r)
}

/// `DWMWA_CLOAKED` reason mask, if readable.
fn cloaked(hwnd: HWND) -> Option<u32> {
    let mut why = 0u32;
    let hr = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut why as *mut u32 as *mut _, 4) };
    hr.is_ok().then_some(why)
}

fn taskbar(hwnd: HWND) -> bool {
    let mut class = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    n > 0 && String::from_utf16_lossy(&class[..n as usize]) == "Shell_TrayWnd"
}
