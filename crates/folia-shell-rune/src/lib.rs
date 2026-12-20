//! # folia-shell-rune — production rune shell
//!
//! The platform shell for the rune UI migration: everything around the app
//! content that the iced shell (`folia-ui/src/shell/`) owns today, rebuilt on
//! rune's primitives. Ported from the machine-verified spike
//! (`spike-2026-12/arms/arm-c-rune`, rune pinned rev `afd6ec07`).
//!
//! ## What lives here
//!
//! - **Frameless transparent window** with a Snap-aware frame — wired by
//!   [`window::configure`], which applies `WindowOptions::transparent(true)`,
//!   rune's `Titlebar` (OS resize edges, Aero Snap, snap-layouts flyout; the
//!   app draws its own caption buttons), CJK script fallbacks, and the
//!   visibility/ready hooks the occlusion machinery depends on.
//! - **Occlusion suppression** ([`occlusion`]): zero presents while the window
//!   is covered. A `SetWinEventHook`-driven watcher thread re-walks the
//!   z-order on reorder/show/hide/minimize events (80ms fallback wait for
//!   eventless changes), debounces "uncovered" sightings across two samples,
//!   re-verifies `look` at commit time on the UI thread, and posts a
//!   `WM_MOUSEMOVE` at (1,1) so rune's `sighted()` path unlatches the cover
//!   without waiting out `CoveredDraw`'s 250ms quiet. The frame request
//!   remains as the slow-path fallback.
//! - **Tray + Game Mode** ([`tray`]): Game Mode hides the window (0 presents,
//!   GPU idle) and restores it with `open()` so it lands above other windows.
//! - **Debug API** ([`debug`]): the DEBUG-API contract endpoints
//!   (`clock`/`ui-state`/`input`/`scene`/`layout`/`perf`/`shot`/`version`),
//!   loopback-only and **opt-in** via `FOLIA_DEBUG_API` (same truthy parsing
//!   as `FOLIA_DEBUG_INPUT` in `folia-ui`'s phone_remote). That variable gates
//!   LAN pairing debug input; this one gates a loopback window-inspection
//!   surface, so it gets its own opt-in rather than sharing the flag — a
//!   developer enabling phone input debugging should not silently expose the
//!   window internals too. Port: `FOLIA_DEBUG_PORT`, default 4790 (4780-4783
//!   are the spike harness).
//! - **Compositor boundary** ([`compositor`]): [`compositor::VisualProducer`]
//!   is the integration point the visualizer compositor (Stream 2) implements.
//!   The producer renders on the same `wgpu` device/queue/encoder as rune's
//!   UI — no NT handles, no fences — and draws into `El::effect` slots in
//!   painter order. The shell compositor owns the counters, the occlusion
//!   `animating()` gate, the layout snapshot and the screenshot relay.
//!
//! ## State wiring
//!
//! The shell never reaches into app state concretely: helper threads
//! (occlusion watcher, tray, debug server) read the atomics in
//! [`shared::ShellShared`] and post `update_if` kicks gated on visibility, so
//! a covered window is never asked to draw. The app state type only needs
//! [`ShellWindowState`] for the visibility hook (`fn` pointer, so no captured
//! state is possible).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::dbg_macro,
    clippy::print_stdout,
    clippy::print_stderr
)]
pub mod compositor;
pub mod warp;
pub mod debug;
pub mod shared;
pub mod tray;
pub mod window;

#[cfg(windows)]
pub mod occlusion;
pub mod mod_protocol;
#[cfg(windows)]
pub mod hidden_webview;

use std::sync::Arc;

pub use shared::ShellShared;

/// What the shell needs from the app's rune state type.
///
/// Only `shell_shared` is required. `shell_set_visible` lets the app mirror
/// visibility into its own state (e.g. to gate scroll/animation work in
/// `poll`); the shell itself only needs the atomic in [`ShellShared`].
pub trait ShellWindowState: Send + 'static {
    fn shell_shared(&self) -> &Arc<ShellShared>;
    fn shell_set_visible(&mut self, visible: bool) {
        let _ = visible;
    }
    /// What the caption close button does. The default closes the window;
    /// apps with a close-to-tray setting override this to hide instead —
    /// the same funnel upstream's single 'close' event gives both the
    /// custom caption button and the native close path.
    fn shell_close_request(&mut self, tx: &mut rune::Tx) {
        tx.close_window();
    }
    /// What the caption minimize button does. The default minimizes; apps
    /// with a minimize-to-tray setting override this to hide the window —
    /// upstream main.cjs `window-minimize` handler.
    fn shell_minimize_request(&mut self, tx: &mut rune::Tx) {
        tx.minimize();
    }
    /// The fullscreen caption button (upstream `WindowControls` fullscreen
    /// control): toggles the window's fullscreen state.
    fn shell_toggle_fullscreen_request(&mut self, tx: &mut rune::Tx) {
        tx.toggle_full_screen();
    }
}
