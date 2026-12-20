//! System tray: icon + context menu with the Game Mode toggle.
//!
//! Rune's `Tray` owns its own thread on Win32 and keeps working while the
//! window is hidden (including while occluded), so no shell bookkeeping is
//! needed for the covered case. Game Mode hides the window — `on_visibility`
//! then reports not-visible and presents stop entirely — and `open()` on the
//! way back restores and activates it, because a plain `show` lands the
//! window under whatever else is maximized on the desktop.

use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::shared::ShellShared;

/// Menu id of the shell-owned Game Mode check item.
pub const ID_GAME_MODE: &str = "game_mode";
/// Menu id of the shell-owned Quit item (only present when configured).
pub const ID_QUIT: &str = "quit";
/// Menu id of the shell-owned Show/Hide window item — upstream's first tray
/// row (`trayShowWindow`/`trayHideWindow` depending on live visibility).
pub const ID_SHOW_HIDE: &str = "show_hide";

/// How the tray behaves. The shell owns the Game Mode item; everything else
/// is the app's.
pub struct TrayConfig {
    /// Stable tray id (used for the Win32 tray icon key).
    pub id: String,
    /// Tray title and tooltip text.
    pub tooltip: String,
    pub icon: TrayIcon,
    /// Include the Game Mode check item. Production Folia wants this; tests
    /// and embedding apps can opt out.
    pub game_mode_item: bool,
    /// Include the Show/Hide window item — upstream's leading tray row
    /// (`main.cjs` refreshTrayMenu): hides a visible window, restores and
    /// activates a hidden one, with the label following live visibility.
    pub show_hide_item: bool,
    /// Include a Quit item. When selected the process exits — the same
    /// semantics as the iced shell's tray quit. Apps that need a graceful
    /// shutdown should leave this off and handle their own item through
    /// `on_menu`.
    pub quit_item: bool,
    /// Extra app-defined menu items, after the shell-owned ones — a provider
    /// rather than a static list because the menu rebuilds on every open and
    /// checkbox rows must follow live settings (upstream refreshTrayMenu
    /// rebuilds the whole template for the same reason).
    pub extra_items: std::sync::Arc<dyn Fn() -> Vec<TrayItem> + Send + Sync>,
    /// Called on the tray thread for menu ids the shell doesn't own. The
    /// app bridges to its UI thread through its own `AppHandle` clone.
    pub on_menu: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}

static TRAY: OnceLock<Tray> = OnceLock::new();

/// The dispatch closure's captured state, kept for the debug tray-simulation
/// endpoint: the OS popup itself can't be driven without GUI automation, but
/// everything after the click — id dispatch, Game Mode flip, window
/// hide/restore — is exactly this handler, so the probe exercises it verbatim.
static TRAY_DISPATCH: OnceLock<(Arc<ShellShared>, Arc<MenuShape>, Option<Arc<dyn Fn(&str) + Send + Sync>>)> = OnceLock::new();

/// Debug-probe entry: run one menu id through the real event handler, exactly
/// as if the OS menu had been clicked. Returns false when no tray was spawned.
pub fn simulate_menu(id: &str) -> bool {
    let Some((state, shape, on_menu)) = TRAY_DISPATCH.get() else { return false };
    handle_event(TrayEvent::Menu(id.to_owned()), state, shape, on_menu);
    true
}

fn menu(cfg: &MenuShape, game_mode: bool, visible: bool) -> Vec<TrayItem> {
    let mut items = Vec::new();
    if cfg.show_hide_item {
        // Upstream refreshTrayMenu: the leading row's label follows the live
        // visibility — hiding is offered while the window shows and vice versa.
        let label = if visible { "Hide window" } else { "Show window" };
        items.push(TrayItem::Action { id: ID_SHOW_HIDE.into(), label: label.into(), enabled: true });
    }
    if cfg.game_mode_item {
        items.push(TrayItem::Check {
            id: ID_GAME_MODE.into(),
            label: "Game Mode".into(),
            enabled: true,
            checked: game_mode,
        });
    }
    items.extend((cfg.extra_items)());
    if cfg.quit_item {
        items.push(TrayItem::Action { id: ID_QUIT.into(), label: "Quit".into(), enabled: true });
    }
    items
}

/// The parts of [`TrayConfig`] the event handler needs; `Send + Sync` and
/// cloneable so it can live inside the tray callback.
struct MenuShape {
    game_mode_item: bool,
    show_hide_item: bool,
    quit_item: bool,
    extra_items: std::sync::Arc<dyn Fn() -> Vec<TrayItem> + Send + Sync>,
}

/// A solid-color square icon; useful until the app supplies real artwork.
pub fn solid_icon(size: u32, rgba: [u8; 4]) -> TrayIcon {
    let mut px = Vec::with_capacity((size * size * 4) as usize);
    for _ in 0..size * size {
        px.extend_from_slice(&rgba);
    }
    TrayIcon::rgba(size, size, px)
}

/// Build and spawn the tray. Returns false if the tray is unavailable (the
/// shell continues without it, as a trayless but otherwise normal app).
pub fn spawn(state: Arc<ShellShared>, cfg: TrayConfig) -> bool {
    let shape = MenuShape {
        game_mode_item: cfg.game_mode_item,
        show_hide_item: cfg.show_hide_item,
        quit_item: cfg.quit_item,
        extra_items: cfg.extra_items.clone(),
    };
    let spec = TraySpec::new(cfg.id.clone(), cfg.tooltip.clone(), cfg.icon.clone())
        .tooltip(cfg.tooltip.clone())
        .menu(menu(&shape, state.game_mode.load(Ordering::Acquire), state.visible.load(Ordering::Acquire)));

    let on_menu = cfg.on_menu.clone();
    let st = state.clone();
    let shape = Arc::new(shape);
    let cb_shape = shape.clone();
    let _ = TRAY_DISPATCH.set((state.clone(), shape, on_menu.clone()));
    match Tray::new(spec, move |event| {
        handle_event(event, &st, &cb_shape, &on_menu);
    }) {
        Ok(tray) => {
            let _ = TRAY.set(tray);
            true
        }
        Err(e) => {
            tracing::warn!("tray unavailable: {e}");
            false
        }
    }
}

fn handle_event(
    event: TrayEvent,
    state: &Arc<ShellShared>,
    shape: &MenuShape,
    on_menu: &Option<Arc<dyn Fn(&str) + Send + Sync>>,
) {
    match event {
        TrayEvent::Menu(id) if id == ID_SHOW_HIDE && shape.show_hide_item => {
            // Upstream's trayShowWindow/trayHideWindow row: a visible window
            // hides; a hidden one restores *and activates* — `open`, not
            // `show`, the same reasoning as the Game Mode restore below.
            crate::shared::set_window_open(state, !state.visible.load(Ordering::Acquire));
        }
        TrayEvent::Menu(id) if id == ID_GAME_MODE && shape.game_mode_item => {
            // Flip the flag, then hide or restore the window. Hiding trips
            // `on_visibility(false)`, so presents stop entirely; `open` (not
            // `show`) on the way back restores *and activates* — a plain show
            // lands the window under whatever is maximized on the desktop.
            let now = !state.game_mode.load(Ordering::Acquire);
            state.game_mode.store(now, Ordering::Release);
            crate::shared::set_window_open(state, !now);
        }
        TrayEvent::Menu(id) if id == ID_QUIT && shape.quit_item => {
            std::process::exit(0);
        }
        TrayEvent::Menu(id) => {
            if let Some(f) = on_menu {
                f(&id);
            }
        }
        TrayEvent::MenuOpened => {
            // Rebuild the menu so the Game Mode check reflects the live flag.
            if let Some(t) = TRAY.get() {
                t.set_menu(menu(shape, state.game_mode.load(Ordering::Acquire), state.visible.load(Ordering::Acquire)));
            }
        }
        TrayEvent::Activate { .. } => {
            crate::shared::set_window_open(state, true);
        }
        _ => {}
    }
}
