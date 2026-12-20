//! Shared shell state: occlusion/Game Mode flags, frame/present/submit
//! counters for `/api/debug/clock` and `/perf`, the screenshot relay, and the
//! window handle the helper threads reach the window through.
//!
//! Everything here is thread-shared mirrors; the UI thread remains the source
//! of truth and writes these atomics from `on_visibility` / the compositor.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

/// Lock a mutex, ignoring poisoning: the mirrors here are best-effort
/// diagnostics, and a panicking writer must not take the shell down with it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Last recorded named-element layout, mirrored for `/api/debug/layout`.
#[derive(Default)]
pub struct LayoutInfo {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub elements: serde_json::Map<String, serde_json::Value>,
}

pub struct ShellShared {
    pub start: Instant,
    /// `on_visibility` reports the window isn't shown (minimised, hidden, or
    /// covered whole where the system says so). `occluded()` = !visible ||
    /// game_mode (which hides the window itself).
    pub visible: AtomicBool,
    pub game_mode: AtomicBool,
    /// Frames the compositor drew (window or headless).
    pub frame_count: AtomicU64,
    /// Presents the platform reported (`surface_stats().totals.presents`), last
    /// observed value.
    pub present_count: AtomicU64,
    /// Frame timestamps for presents_last_1s + frame_ms percentiles.
    pub frame_times: Mutex<VecDeque<f64>>,
    /// (mono_ms, cumulative presents) ring for presents_last_1s.
    pub present_log: Mutex<VecDeque<(f64, u64)>>,
    /// (mono_ms, cumulative submits) ring for gpu_submits_last_1s.
    pub submit_log: Mutex<VecDeque<(f64, u64)>>,
    pub submits: AtomicU64,
    /// Win32 HWND of the main window, captured in `on_ready` (0 until then).
    pub hwnd: AtomicIsize,
    /// Requested screenshot: set true; the compositor fills `shot`.
    pub shot_pending: AtomicBool,
    pub shot: Mutex<Option<Vec<u8>>>,
    pub window_scale: Mutex<f32>,
    /// Last recorded named-element layout (for `/api/debug/layout`).
    pub layout: Mutex<LayoutInfo>,
    /// Whether any time-dependent content currently animates (the producer's
    /// answer, mirrored so the debug API can report it).
    pub animating: AtomicBool,
    /// The main window's handle: lets the debug server read `surface_stats()`
    /// and the tray hide/show the window.
    pub window: OnceLock<rune::WindowHandle>,
}

impl ShellShared {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            start: Instant::now(),
            visible: AtomicBool::new(true),
            game_mode: AtomicBool::new(false),
            frame_count: AtomicU64::new(0),
            present_count: AtomicU64::new(0),
            frame_times: Mutex::new(VecDeque::with_capacity(1024)),
            present_log: Mutex::new(VecDeque::with_capacity(1024)),
            submit_log: Mutex::new(VecDeque::with_capacity(1024)),
            submits: AtomicU64::new(0),
            hwnd: AtomicIsize::new(0),
            shot_pending: AtomicBool::new(false),
            shot: Mutex::new(None),
            window_scale: Mutex::new(1.0),
            layout: Mutex::new(LayoutInfo::default()),
            animating: AtomicBool::new(false),
            window: OnceLock::new(),
        })
    }

    pub fn mono_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Whether the shell currently treats the window as occluded: not visible
    /// to the user, or Game Mode hid it.
    pub fn occluded(&self) -> bool {
        !self.visible.load(Ordering::Acquire) || self.game_mode.load(Ordering::Acquire)
    }

    /// Record a present-sample (cumulative count from `surface_stats`).
    pub fn note_present_sample(&self, presents: u64) {
        self.present_count.store(presents, Ordering::Relaxed);
        let now = self.mono_ms();
        let mut log = lock(&self.present_log);
        log.push_back((now, presents));
        prune_log(&mut log, now);
    }

    /// Called from the compositor each frame it draws.
    pub fn note_frame(&self, presents: u64, submits: u64) {
        self.frame_count.fetch_add(1, Ordering::Relaxed);
        self.submits.store(submits, Ordering::Relaxed);
        self.note_present_sample(presents);
        let now = self.mono_ms();
        {
            let mut log = lock(&self.submit_log);
            log.push_back((now, submits));
            prune_log(&mut log, now);
        }
        let mut times = lock(&self.frame_times);
        times.push_back(now);
        while times.len() > 600 {
            times.pop_front();
        }
    }

    /// Presents issued within the last 1.0s window, diffed against the
    /// cumulative counter as of the cutoff.
    pub fn presents_last_1s(&self) -> u64 {
        last_1s(&self.present_log, self.mono_ms())
    }

    /// GPU submits issued within the last 1.0s window.
    pub fn submits_last_1s(&self) -> u64 {
        last_1s(&self.submit_log, self.mono_ms())
    }

    /// Refresh the present counter from the platform, if the window exists.
    pub fn sample_presents(&self) {
        if let Some(w) = self.window.get() {
            let stats = w.surface_stats();
            self.note_present_sample(stats.totals.presents);
        }
    }
}

fn last_1s(log: &Mutex<VecDeque<(f64, u64)>>, now: f64) -> u64 {
    let cutoff = now - 1000.0;
    let log = lock(log);
    let Some(&(last_t, last)) = log.back() else {
        return 0;
    };
    if last_t < cutoff {
        return 0;
    }
    let baseline = log.iter().rev().find(|(t, _)| *t <= cutoff).map(|&(_, count)| count).unwrap_or(0);
    last.saturating_sub(baseline)
}

fn prune_log(log: &mut VecDeque<(f64, u64)>, now: f64) {
    let cutoff = now - 1000.0;
    while log.len() > 1 && log[1].0 < cutoff {
        log.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presents_last_1s_decays_after_presents_stop() {
        let state = ShellShared::new();
        let old = state.mono_ms() - 5000.0;
        {
            let mut log = lock(&state.present_log);
            for i in 0..10 {
                log.push_back((old + i as f64, i as u64));
            }
        }
        assert_eq!(state.presents_last_1s(), 0);
    }

    #[test]
    fn presents_last_1s_uses_prewindow_baseline() {
        let state = ShellShared::new();
        let old = state.mono_ms() - 5000.0;
        let now = state.mono_ms();
        {
            let mut log = lock(&state.present_log);
            log.push_back((old, 0));
            log.push_back((now - 10.0, 3));
            log.push_back((now, 7));
        }
        assert_eq!(state.presents_last_1s(), 7);
    }

    #[test]
    fn submits_last_1s_decays_after_submits_stop() {
        let state = ShellShared::new();
        let old = state.mono_ms() - 5000.0;
        {
            let mut log = lock(&state.submit_log);
            log.push_back((old, 0));
            log.push_back((old + 1.0, 5));
        }
        assert_eq!(state.submits_last_1s(), 0);
    }

    #[test]
    fn occluded_includes_game_mode() {
        let state = ShellShared::new();
        assert!(!state.occluded());
        state.game_mode.store(true, Ordering::Release);
        assert!(state.occluded());
        state.game_mode.store(false, Ordering::Release);
        state.visible.store(false, Ordering::Release);
        assert!(state.occluded());
    }
}
/// Hide or restore the window with the visibility mirror kept honest: rune's
/// `on_visibility` hook does not fire for programmatic `hide`/`open` (the OS
/// transition is real — occlusion stops the presents — but no hook turn
/// arrives), so every shell-initiated visibility change must go through here
/// or the atomic, the tray toggle's oracle, and the debug probe all drift
/// stale. The game-mode comments once claimed the hook trips; live verification
/// showed it does not.
pub fn set_window_open(shared: &ShellShared, open: bool) {
    let Some(window) = shared.window.get() else { return };
    if open {
        window.open();
    } else {
        window.hide();
    }
    shared.visible.store(open, Ordering::Release);
}
