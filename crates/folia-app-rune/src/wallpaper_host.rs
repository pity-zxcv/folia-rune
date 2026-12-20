//! Desktop wallpaper mode controller: Windows WorkerW attach through the
//! workspace-internal `folia-wallpaper-helper` crate (in-process embedded session),
//! helper mouse-report forwarding via posted Win32 mouse messages, the tray
//! wallpaper display submenu, entry confirmation, and display targeting.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{Color, El, TextStyle, col, el, row, text};

use folia_store::{WallpaperDisplayBounds, WallpaperDisplayChoice};

use crate::state::AppState;

/// One connected display as wallpaper mode sees it (physical desktop pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct WallpaperDisplayInfo {
    pub id: i64,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
    pub label: String,
}

impl WallpaperDisplayInfo {
    pub fn bounds_tuple(&self) -> (i32, i32, u32, u32, f64) {
        (self.x, self.y, self.width, self.height, self.scale)
    }

    pub fn to_choice(&self) -> WallpaperDisplayChoice {
        WallpaperDisplayChoice {
            id: self.id,
            bounds: WallpaperDisplayBounds { x: self.x, y: self.y, width: self.width as i32, height: self.height as i32 },
            label: self.label.clone(),
        }
    }
}

/// Validate a stored display choice: non-empty positive geometry. Invalid
/// hand-edited values count as no choice (automatic).
pub fn normalize_display_choice(choice: &WallpaperDisplayChoice) -> Option<WallpaperDisplayChoice> {
    if choice.bounds.width <= 0 || choice.bounds.height <= 0 {
        return None;
    }
    if choice.bounds.x == i32::MIN || choice.bounds.y == i32::MIN {
        return None;
    }
    let mut normalized = choice.clone();
    if normalized.id < 0 {
        normalized.id = 0;
    }
    Some(normalized)
}

fn choice_bounds(choice: &WallpaperDisplayChoice) -> (i32, i32, u32, u32) {
    (choice.bounds.x, choice.bounds.y, choice.bounds.width.max(0) as u32, choice.bounds.height.max(0) as u32)
}

fn same_geometry(display: &WallpaperDisplayInfo, choice: &WallpaperDisplayChoice) -> bool {
    display.x == choice.bounds.x
        && display.y == choice.bounds.y
        && display.width == choice.bounds.width.max(0) as u32
        && display.height == choice.bounds.height.max(0) as u32
}

/// Upstream `resolveWallpaperDisplay`: by usable id first, then exact geometry.
pub fn resolve_wallpaper_display(displays: &[WallpaperDisplayInfo], choice: Option<&WallpaperDisplayChoice>) -> Option<WallpaperDisplayInfo> {
    let choice = normalize_display_choice(choice?)?;
    if choice.id > 0 {
        if let Some(found) = displays.iter().find(|display| display.id == choice.id) {
            return Some(found.clone());
        }
    }
    displays.iter().find(|display| same_geometry(display, &choice)).cloned()
}

fn is_same_display(a: &WallpaperDisplayInfo, b: &WallpaperDisplayInfo) -> bool {
    (a.id > 0 && a.id == b.id) || (a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height)
}

/// Upstream `shouldMoveWallpaper`: a chosen display that is connected and
/// differs from where the wallpaper sits, or the chosen display that just went
/// away while the wallpaper was there. No choice = automatic, never moves.
pub fn should_move_wallpaper(displays: &[WallpaperDisplayInfo], choice: Option<&WallpaperDisplayChoice>, current: Option<&WallpaperDisplayInfo>) -> bool {
    let (Some(choice), Some(current)) = (choice, current) else { return false };
    if displays.is_empty() {
        return false;
    }
    if let Some(chosen) = resolve_wallpaper_display(displays, Some(choice)) {
        return !is_same_display(&chosen, current);
    }
    let mut as_display = WallpaperDisplayInfo {
        id: choice.id,
        x: choice.bounds.x,
        y: choice.bounds.y,
        width: choice.bounds.width.max(0) as u32,
        height: choice.bounds.height.max(0) as u32,
        scale: 1.0,
        primary: false,
        label: choice.label.clone(),
    };
    if as_display.id <= 0 {
        as_display.id = 0;
    }
    is_same_display(&as_display, current)
}

/// The connected displays from rune (physical desktop pixels); a deterministic
/// single-display fallback keeps headless tests/tray logic safe.
pub fn live_displays() -> Vec<WallpaperDisplayInfo> {
    let mut out: Vec<WallpaperDisplayInfo> = rune::displays()
        .into_iter()
        .enumerate()
        .map(|(index, display)| {
            #[cfg(windows)]
            let id = match display.native_id() {
                Some(rune::NativeDisplayId::Windows(handle)) if handle > 0 => handle as i64,
                _ => (index + 1) as i64,
            };
            #[cfg(not(windows))]
            let id = (index + 1) as i64;
            WallpaperDisplayInfo {
                id,
                x: display.position.0,
                y: display.position.1,
                width: display.size.0,
                height: display.size.1,
                scale: if display.scale.is_finite() && display.scale > 0.0 { display.scale } else { 1.0 },
                primary: display.primary,
                label: display.name.unwrap_or_else(|| format!("Display {}", index + 1)),
            }
        })
        .collect();
    if out.is_empty() {
        out.push(WallpaperDisplayInfo {
            id: 1,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
            primary: true,
            label: "Display 1".to_owned(),
        });
    }
    out
}

/// The display the current normal window sits on (used by automatic mode).
#[cfg(windows)]
fn current_window_display(displays: &[WallpaperDisplayInfo], hwnd_value: isize) -> Option<WallpaperDisplayInfo> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    if hwnd_value == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_value as _);
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let RECT { left, top, right, bottom } = info.rcMonitor;
        let width = (right - left).max(0) as u32;
        let height = (bottom - top).max(0) as u32;
        displays
            .iter()
            .find(|display| display.x == left && display.y == top && display.width == width && display.height == height)
            .cloned()
    }
}

#[cfg(not(windows))]
fn current_window_display(_displays: &[WallpaperDisplayInfo], _hwnd_value: isize) -> Option<WallpaperDisplayInfo> {
    None
}

/// Target display for a wallpaper session: chosen connected display, else
/// the display the app window is on, else the primary display.
pub fn target_display(state: &AppState) -> Option<WallpaperDisplayInfo> {
    let displays: Vec<WallpaperDisplayInfo> =
        if state.wallpaper_displays.is_empty() { live_displays() } else { state.wallpaper_displays.clone() };
    if let Some(choice) = state.settings.desktop.wallpaper_display.as_ref()
        && let Some(found) = resolve_wallpaper_display(&displays, Some(choice))
    {
        return Some(found);
    }
    let hwnd = state.shared.hwnd.load(Ordering::Acquire);
    if let Some(found) = current_window_display(&displays, hwnd) {
        return Some(found);
    }
    displays.iter().find(|display| display.primary).or_else(|| displays.first()).cloned()
}

// --- controller state -------------------------------------------------------

static HANDLE: OnceLock<rune::AppHandle<AppState>> = OnceLock::new();
static HELPER_THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
static HELPER_ATTACHED: AtomicBool = AtomicBool::new(false);
static ORIGIN: OnceLock<Instant> = OnceLock::new();
static LAST_EVENT_MS: AtomicU64 = AtomicU64::new(0);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static PRIMARY_HELD: AtomicBool = AtomicBool::new(false);
static LAST_DISPLAY_POLL: Mutex<Option<Instant>> = Mutex::new(None);

pub fn store_handle(handle: rune::AppHandle<AppState>) {
    let _ = HANDLE.set(handle);
}

fn now_ms() -> u64 {
    ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn lock_thread() -> std::sync::MutexGuard<'static, Option<std::thread::JoinHandle<()>>> {
    HELPER_THREAD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// True while an embedded helper session is running; finished threads are reaped.
pub fn helper_is_active() -> bool {
    let mut guard = lock_thread();
    if let Some(thread) = guard.as_ref() {
        if thread.is_finished() {
            if let Some(thread) = guard.take() {
                let _ = thread.join();
            }
            HELPER_ATTACHED.store(false, Ordering::Release);
            return false;
        }
        return true;
    }
    false
}

fn saved_from_placement(placement: rune::WindowPlacement) -> folia_store::SavedWindowPlacement {
    folia_store::SavedWindowPlacement {
        x: placement.position.0,
        y: placement.position.1,
        width: placement.content_size.0,
        height: placement.content_size.1,
        scale: placement.scale,
        maximized: placement.maximized,
        full_screen: placement.full_screen,
        restore: placement.restore,
    }
}

fn apply_geometry(state: &mut AppState, display: &WallpaperDisplayInfo) -> bool {
    let Some(handle) = state.shared.window.get().cloned() else { return false };
    if state.wallpaper_restore_placement.is_none() {
        let current = state
            .pending_window_placement
            .map(|(placement, _)| placement)
            .or_else(|| handle.placement());
        state.wallpaper_restore_placement = Some(
            current
                .map(saved_from_placement)
                .or_else(|| state.settings.desktop.window_placement)
                .unwrap_or_default(),
        );
    }
    let scale = if display.scale.is_finite() && display.scale > 0.0 { display.scale } else { 1.0 };
    let width = (display.width as f64 / scale) as f32;
    let height = (display.height as f64 / scale) as f32;
    handle.set_position((display.x, display.y));
    handle.resize_instant((width.max(1.0), height.max(1.0)));
    state.pending_window_placement = None;
    true
}

fn restore_normal_window(state: &mut AppState) {
    let Some(handle) = state.shared.window.get().cloned() else { return };
    let Some(saved) = state.wallpaper_restore_placement.take().or_else(|| state.settings.desktop.window_placement) else {
        return;
    };
    let scale = if saved.scale.is_finite() && saved.scale > 0.0 { saved.scale as f32 } else { 1.0 };
    handle.set_position((saved.x, saved.y));
    handle.resize_instant(((saved.width as f32 / scale).max(1.0), (saved.height as f32 / scale).max(1.0)));
    state.pending_window_placement = None;
}

fn bump_failure(state: &mut AppState, fatal: bool) {
    let count = state.settings.desktop.wallpaper_windows_failure_count.saturating_add(1);
    state.settings.desktop.wallpaper_windows_failure_count = count;
    if fatal || count >= 3 {
        state.settings.desktop.wallpaper_mode = false;
        state.wallpaper_confirm_open = false;
        state.wallpaper_pending_attach_at = None;
        tracing::warn!(count, "wallpaper mode degraded after helper failures");
    }
    state.settings.save_desktop();
}

fn start_helper(state: &mut AppState) -> bool {
    if helper_is_active() {
        return false;
    }
    let hwnd = state.shared.hwnd.load(Ordering::Acquire);
    if hwnd == 0 {
        return false;
    }
    MAIN_HWND.store(hwnd, Ordering::Release);
    HELPER_ATTACHED.store(false, Ordering::Release);
    LAST_EVENT_MS.store(now_ms(), Ordering::Release);
    let forward_mouse = state.settings.desktop.wallpaper_forward_mouse;
    let zguard = state.settings.desktop.wallpaper_zguard;
    let sink = |event: &folia_wallpaper_helper::events::Event| on_helper_event(event.clone());
    match folia_wallpaper_helper::spawn_embedded(hwnd, forward_mouse, zguard, sink) {
        Ok(thread) => {
            *lock_thread() = Some(thread);
            state.wallpaper_pending_attach_at = None;
            state.wallpaper_last_error = None;
            tracing::info!(hwnd, forward_mouse, zguard, "wallpaper helper session started");
            true
        }
        Err(error) => {
            state.wallpaper_last_error = Some(error.clone());
            tracing::warn!(%error, "wallpaper helper failed to start");
            bump_failure(state, false);
            false
        }
    }
}

/// Event callback from the embedded helper thread. Mouse reports are posted
/// straight to the main window; lifecycle events wake the UI thread.
fn on_helper_event(event: folia_wallpaper_helper::events::Event) {
    use folia_wallpaper_helper::events::Event;
    LAST_EVENT_MS.store(now_ms(), Ordering::Release);
    match &event {
        Event::MouseMove { x, y } => {
            #[cfg(windows)]
            post_mouse_move(*x, *y);
        }
        Event::MouseButtonDown { x, y } => {
            #[cfg(windows)]
            post_mouse_down(*x, *y);
        }
        Event::MouseButtonUp { x, y } => {
            #[cfg(windows)]
            post_mouse_up(*x, *y);
        }
        Event::MouseWheel { x, y, delta_x, delta_y } => {
            #[cfg(windows)]
            post_mouse_wheel(*x, *y, *delta_x, *delta_y);
        }
        Event::Heartbeat | Event::Refreshed => {}
        Event::Attached { .. }
        | Event::Detached { .. }
        | Event::WorkerwDestroyed { .. }
        | Event::ExplorerRestarted
        | Event::Reasserted { .. }
        | Event::Moved { .. }
        | Event::Error { .. } => {
            let Some(handle) = HANDLE.get().cloned() else { return };
            handle.update(move |state: &mut AppState, tx: &mut rune::Tx| {
                apply_helper_event(state, event, tx);
            });
        }
    }
}

fn apply_helper_event(state: &mut AppState, event: folia_wallpaper_helper::events::Event, tx: &mut rune::Tx) {
    use folia_wallpaper_helper::events::{ERR_KIND_WINDOW_DESTROYED, Event};
    match event {
        Event::Attached { mode, .. } => {
            state.wallpaper_attached = true;
            HELPER_ATTACHED.store(true, Ordering::Release);
            state.wallpaper_last_error = None;
            if state.settings.desktop.wallpaper_windows_attach_mode != mode {
                state.settings.desktop.wallpaper_windows_attach_mode = mode.to_owned();
            }
            if state.settings.desktop.wallpaper_windows_failure_count != 0 {
                state.settings.desktop.wallpaper_windows_failure_count = 0;
            }
            state.settings.save_desktop();
            tracing::info!(mode, "wallpaper window attached to WorkerW");
        }
        Event::Detached { .. } => {
            state.wallpaper_attached = false;
            HELPER_ATTACHED.store(false, Ordering::Release);
            tracing::info!("wallpaper window detached from WorkerW");
        }
        Event::WorkerwDestroyed { .. } => {
            state.wallpaper_attached = false;
            HELPER_ATTACHED.store(false, Ordering::Release);
            tracing::warn!("WorkerW lost; wallpaper helper is re-attaching");
        }
        Event::ExplorerRestarted => {
            state.wallpaper_attached = false;
            HELPER_ATTACHED.store(false, Ordering::Release);
            tracing::warn!("explorer restarted; wallpaper helper is re-attaching");
        }
        Event::Error { message, kind } => {
            state.wallpaper_last_error = Some(message.clone());
            tracing::warn!(%message, ?kind, "wallpaper helper reported an error");
            state.wallpaper_attached = false;
            HELPER_ATTACHED.store(false, Ordering::Release);
            let fatal = kind == Some(ERR_KIND_WINDOW_DESTROYED);
            bump_failure(state, fatal);
            if state.settings.desktop.wallpaper_mode && state.wallpaper_pending_attach_at.is_none() {
                state.wallpaper_pending_attach_at = Some(Instant::now() + Duration::from_millis(2000));
                tx.wake_after(Duration::from_millis(2000));
            }
        }
        Event::Reasserted { .. } | Event::Moved { .. } | Event::Refreshed => {}
        _ => {}
    }
}

/// Per-tick controller: drive geometry, detach/attach, and helper health.
pub fn sync(state: &mut AppState, tx: &mut rune::Tx) {
    #[cfg(not(windows))]
    {
        let _ = (state, tx);
    }
    #[cfg(windows)]
    {
        let hwnd = state.shared.hwnd.load(Ordering::Acquire);
        MAIN_HWND.store(hwnd, Ordering::Release);
        let now = Instant::now();
        let poll_displays = {
            let mut last = LAST_DISPLAY_POLL.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let due = state.wallpaper_displays.is_empty() || last.is_none_or(|at| now.duration_since(at) >= Duration::from_secs(2));
            if due {
                *last = Some(now);
            }
            due
        };
        if poll_displays {
            state.wallpaper_displays = live_displays();
        }
        let active = helper_is_active();
        let want = state.settings.desktop.wallpaper_mode;

        // Heartbeat watchdog: a resident helper emits every 5s; silence for 15s
        // means the session is wedged and wallpaper mode degrades to normal.
        if want
            && active
            && state.wallpaper_attached
            && now_ms().saturating_sub(LAST_EVENT_MS.load(Ordering::Acquire)) > 15_000
        {
            tracing::warn!("wallpaper helper heartbeat timed out");
            folia_wallpaper_helper::request_detach();
            state.wallpaper_attached = false;
            HELPER_ATTACHED.store(false, Ordering::Release);
            let count = state.settings.desktop.wallpaper_windows_failure_count.saturating_add(1);
            state.settings.desktop.wallpaper_windows_failure_count = count;
            state.settings.desktop.wallpaper_mode = false;
            state.settings.save_desktop();
        }

        if state.settings.desktop.wallpaper_mode {
            let Some(display) = target_display(state) else {
                tx.wake_after(Duration::from_millis(250));
                return;
            };
            let bounds = display.bounds_tuple();
            let geometry_matches = state.wallpaper_applied_bounds == Some(bounds);
            if !geometry_matches {
                if active || state.wallpaper_attached {
                    // Detach before moving the window out of the WorkerW hierarchy.
                    folia_wallpaper_helper::request_detach();
                    state.wallpaper_attached = false;
                    HELPER_ATTACHED.store(false, Ordering::Release);
                    state.wallpaper_pending_attach_at = None;
                    state.wallpaper_applied_bounds = None;
                    tx.wake_after(Duration::from_millis(100));
                    return;
                }
                if hwnd == 0 {
                    tx.wake_after(Duration::from_millis(100));
                    return;
                }
                if apply_geometry(state, &display) {
                    state.wallpaper_applied_bounds = Some(bounds);
                    state.wallpaper_pending_attach_at = Some(Instant::now() + Duration::from_millis(180));
                    tx.wake_after(Duration::from_millis(180));
                } else {
                    tx.wake_after(Duration::from_millis(100));
                }
                return;
            }
            if !active && !state.wallpaper_attached {
                let due = state.wallpaper_pending_attach_at.unwrap_or_else(|| Instant::now() + Duration::from_millis(100));
                if Instant::now() >= due {
                    if hwnd != 0 {
                        if !start_helper(state) {
                            state.wallpaper_pending_attach_at = Some(Instant::now() + Duration::from_millis(2000));
                            tx.wake_after(Duration::from_millis(2000));
                        }
                    } else {
                        state.wallpaper_pending_attach_at = Some(Instant::now() + Duration::from_millis(100));
                        tx.wake_after(Duration::from_millis(100));
                    }
                } else {
                    state.wallpaper_pending_attach_at = Some(due);
                    tx.wake_after(due.saturating_duration_since(Instant::now()));
                }
            }
        } else {
            state.wallpaper_pending_attach_at = None;
            if active || state.wallpaper_attached {
                folia_wallpaper_helper::request_detach();
                state.wallpaper_attached = false;
                HELPER_ATTACHED.store(false, Ordering::Release);
                tx.wake_after(Duration::from_millis(100));
            }
            if !helper_is_active() && state.wallpaper_applied_bounds.take().is_some() {
                restore_normal_window(state);
            }
        }
    }
}

// --- message posting for forwarded helper mouse input -----------------------

#[cfg(windows)]
fn packed_lparam(x: i32, y: i32) -> isize {
    (((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)) as isize
}

#[cfg(windows)]
fn client_point(hwnd_value: isize, x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    if hwnd_value == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_value as _);
    let mut pt = POINT { x, y };
    unsafe {
        if ScreenToClient(hwnd, &mut pt).as_bool() == false {
            return None;
        }
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect).is_err() {
            return None;
        }
        Some((pt.x, pt.y, rect.right, rect.bottom))
    }
}

#[cfg(windows)]
fn inside_client(point: (i32, i32, i32, i32)) -> bool {
    point.0 >= 0 && point.1 >= 0 && point.0 < point.2 && point.1 < point.3
}

#[cfg(windows)]
fn post_mouse_move(x: i32, y: i32) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEMOVE};
    let hwnd_value = MAIN_HWND.load(Ordering::Acquire);
    let Some(point) = client_point(hwnd_value, x, y) else { return };
    if !inside_client(point) {
        return;
    }
    let wparam = if PRIMARY_HELD.load(Ordering::Acquire) { WPARAM(0x0001) } else { WPARAM(0) };
    unsafe {
        let _ = PostMessageW(Some(windows::Win32::Foundation::HWND(hwnd_value as _)), WM_MOUSEMOVE, wparam, LPARAM(packed_lparam(point.0, point.1)));
    }
}

#[cfg(windows)]
fn post_mouse_down(x: i32, y: i32) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN};
    let hwnd_value = MAIN_HWND.load(Ordering::Acquire);
    let Some(point) = client_point(hwnd_value, x, y) else { return };
    if !inside_client(point) {
        return;
    }
    PRIMARY_HELD.store(true, Ordering::Release);
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_value as _)), WM_LBUTTONDOWN, WPARAM(0x0001), LPARAM(packed_lparam(point.0, point.1)));
    }
}

#[cfg(windows)]
fn post_mouse_up(x: i32, y: i32) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
    let hwnd_value = MAIN_HWND.load(Ordering::Acquire);
    let was_held = PRIMARY_HELD.swap(false, Ordering::AcqRel);
    let Some(point) = client_point(hwnd_value, x, y) else { return };
    if !was_held {
        return;
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_value as _)), WM_LBUTTONUP, WPARAM(0), LPARAM(packed_lparam(point.0, point.1)));
    }
}

#[cfg(windows)]
fn post_mouse_wheel(x: i32, y: i32, delta_x: i16, delta_y: i16) {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEHWHEEL, WM_MOUSEWHEEL};
    let hwnd_value = MAIN_HWND.load(Ordering::Acquire);
    let Some(point) = client_point(hwnd_value, x, y) else { return };
    if !inside_client(point) {
        return;
    }
    let mut screen = POINT { x: point.0, y: point.1 };
    unsafe {
        let _ = ClientToScreen(HWND(hwnd_value as _), &mut screen);
    }
    if delta_y != 0 {
        let wparam = WPARAM(((delta_y as i16 as u16 as u32) << 16) as usize);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_value as _)), WM_MOUSEWHEEL, wparam, LPARAM(packed_lparam(screen.x, screen.y)));
        }
    }
    if delta_x != 0 {
        let wparam = WPARAM(((delta_x as i16 as u16 as u32) << 16) as usize);
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd_value as _)), WM_MOUSEHWHEEL, wparam, LPARAM(packed_lparam(screen.x, screen.y)));
        }
    }
}

// --- AppState actions + confirmation surface --------------------------------

impl AppState {
    /// Request entering/leaving wallpaper mode. The first entry is gated by the
    /// confirmation overlay (upstream requestWallpaperEntryConfirmation).
    pub fn request_wallpaper_mode(&mut self, enable: bool) -> bool {
        if !enable {
            self.settings.desktop.wallpaper_mode = false;
            self.wallpaper_confirm_open = false;
            self.settings.save_desktop();
            return true;
        }
        if self.settings.desktop.wallpaper_mode {
            return true;
        }
        if !self.settings.desktop.wallpaper_entry_confirmed {
            self.wallpaper_confirm_open = true;
            return true;
        }
        self.settings.desktop.wallpaper_mode = true;
        self.settings.save_desktop();
        true
    }

    pub fn confirm_wallpaper_mode(&mut self) {
        self.settings.desktop.wallpaper_entry_confirmed = true;
        self.settings.desktop.wallpaper_mode = true;
        self.wallpaper_confirm_open = false;
        self.settings.save_desktop();
    }

    pub fn cancel_wallpaper_mode(&mut self) {
        self.wallpaper_confirm_open = false;
    }

    pub fn toggle_wallpaper_mode(&mut self) -> bool {
        let next = !self.settings.desktop.wallpaper_mode;
        self.request_wallpaper_mode(next)
    }

    pub fn set_wallpaper_display_choice(&mut self, choice: Option<WallpaperDisplayChoice>) {
        self.settings.desktop.wallpaper_display = choice;
        self.settings.save_desktop();
    }
}

/// The first-entry confirmation sheet (upstream wallpaperEnterConfirmTitle/Desc/Action).
pub fn confirm_overlay(s: &AppState) -> Option<El> {
    if !s.wallpaper_confirm_open {
        return None;
    }
    let title = s
        .i18n
        .lookup("options.wallpaperEnterConfirmTitle")
        .filter(|value| *value != "options.wallpaperEnterConfirmTitle")
        .unwrap_or("Enter wallpaper mode?");
    let desc = s
        .i18n
        .lookup("options.wallpaperEnterConfirmDesc")
        .filter(|value| *value != "options.wallpaperEnterConfirmDesc")
        .unwrap_or("The window will sink under the desktop and stay there as a lyrics wallpaper. Leave it from the tray menu or the desktop-toggle-wallpaper-mode command.");
    let action = s
        .i18n
        .lookup("options.wallpaperEnterConfirmAction")
        .filter(|value| *value != "options.wallpaperEnterConfirmAction")
        .unwrap_or("Enter wallpaper mode");
    let cancel = s.i18n.lookup("ui.cancel").filter(|value| *value != "ui.cancel").unwrap_or("Cancel");
    let panel = col()
        .key("wallpaper_confirm_panel")
        .w(520.0)
        .padding(18.0)
        .radius(14.0)
        .gap(10.0)
        .fill(Color { r: 0.08, g: 0.08, b: 0.10, a: 0.97 })
        .child(text(title.to_owned()).font(TextStyle::new(16.0, 700.0)).color(Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 }))
        .child(text(desc.to_owned()).font(TextStyle::new(12.0, 400.0)).color(Color { r: 0.72, g: 0.72, b: 0.76, a: 1.0 }))
        .child(
            row()
                .gap(8.0)
                .child(
                    el().key("wallpaper_confirm_cancel")
                        .h(34.0)
                        .px(14.0)
                        .radius(9.0)
                        .center()
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                        .child(text(cancel.to_owned()).font(TextStyle::new(12.5, 500.0)).color(Color { r: 0.9, g: 0.9, b: 0.92, a: 1.0 }))
                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.cancel_wallpaper_mode()),
                )
                .child(
                    el().key("wallpaper_confirm_enter")
                        .h(34.0)
                        .px(14.0)
                        .radius(9.0)
                        .center()
                        .fill(Color { r: 0.486, g: 0.361, b: 1.0, a: 0.95 })
                        .child(text(action.to_owned()).font(TextStyle::new(12.5, 600.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }))
                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.confirm_wallpaper_mode()),
                ),
        );
    Some(
        el().key("wallpaper_confirm_overlay")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 })
            .center()
            .child(panel),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: i64, x: i32, y: i32, w: u32, h: u32, primary: bool) -> WallpaperDisplayInfo {
        WallpaperDisplayInfo { id, x, y, width: w, height: h, scale: 1.0, primary, label: format!("D{id}") }
    }

    #[test]
    fn display_choice_resolves_by_id_then_geometry_and_moves_only_when_needed() {
        let displays = vec![display(10, 0, 0, 1920, 1080, true), display(20, 1920, 0, 2560, 1440, false)];
        let choice = display(20, 1920, 0, 2560, 1440, false).to_choice();
        let resolved = resolve_wallpaper_display(&displays, Some(&choice)).expect("resolved by id");
        assert_eq!(resolved.id, 20);
        let stale_bounds = WallpaperDisplayChoice {
            id: 999,
            bounds: WallpaperDisplayBounds { x: 0, y: 0, width: 1920, height: 1080 },
            label: "old".to_owned(),
        };
        assert_eq!(resolve_wallpaper_display(&displays, Some(&stale_bounds)).map(|d| d.id), Some(10));
        let current = display(10, 0, 0, 1920, 1080, true);
        assert!(should_move_wallpaper(&displays, Some(&choice), Some(&current)), "chosen display differs from current");
        assert!(!should_move_wallpaper(&displays, None, Some(&current)), "automatic never moves");
        assert!(!should_move_wallpaper(&displays, Some(&stale_bounds), Some(&current)), "unplugged choice resolved to current display never moves");
    }

    #[test]
    fn invalid_hand_edited_choice_counts_as_automatic() {
        let bad = WallpaperDisplayChoice {
            id: 1,
            bounds: WallpaperDisplayBounds { x: 0, y: 0, width: 0, height: 1080 },
            label: String::new(),
        };
        assert!(normalize_display_choice(&bad).is_none());
        let good = display(1, 0, 0, 1920, 1080, true).to_choice();
        assert!(normalize_display_choice(&good).is_some());
    }
}
