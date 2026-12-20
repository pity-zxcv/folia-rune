//! Window wiring: the frameless transparent Snap-aware shell window.
//!
//! [`configure`] applies what the spike verified on real hardware:
//!
//! - `WindowOptions::transparent(true)` + `Titlebar::new(h).controls(false)`:
//!   a frameless transparent surface where rune keeps the OS resize edges,
//!   Aero Snap and the snap-layouts flyout, while the app draws its own
//!   caption buttons (`shell_titlebar` is a ready-made row).
//! - CJK script fallbacks so preedit and CJK content resolve to real fonts.
//! - `on_visibility`: mirrors the flag into [`ShellShared`] and, on hide,
//!   `tx.live_only()` — the view need not rebuild for an off-screen
//!   transition, which keeps the dedup path clean so the cover frame asks
//!   nothing.
//! - `on_ready`: captures the Win32 HWND (the occlusion watcher and the
//!   debug input injector both need it) and the window scale.
//!
//! Rune's `on_visibility` takes a plain `fn` pointer rather than a closure,
//! which is why the wiring reaches [`ShellShared`] through the
//! [`ShellWindowState`](crate::ShellWindowState) trait instead of a capture.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use rune::{Color, El, TextStyle, Tx, el, row, text};

use crate::ShellWindowState;
use crate::shared::{ShellShared, lock};

pub struct ShellWindowConfig {
    /// Height of the custom titlebar row in DIP.
    pub titlebar_height: f32,
    /// Register the CJK script fallbacks (Jpan/Kana/Hani/Hang/Hans/Hant).
    /// On for a music player; embedders with their own text stack can opt
    /// out.
    pub cjk_fallbacks: bool,
}

impl Default for ShellWindowConfig {
    fn default() -> Self {
        Self { titlebar_height: 40.0, cjk_fallbacks: true }
    }
}

/// The visibility hook, installed by [`configure`]. Mirrors into shared
/// state, then tells the runtime the view is live-only while hidden.
fn visibility_hook<S: ShellWindowState>(s: &mut S, visible: bool, tx: &mut Tx) {
    s.shell_set_visible(visible);
    s.shell_shared().visible.store(visible, Ordering::Release);
    if !visible {
        tx.live_only();
    }
}

/// Apply the shell window configuration to a rune app builder.
pub fn configure<S: ShellWindowState>(
    app: rune::App<S>,
    shared: Arc<ShellShared>,
    cfg: &ShellWindowConfig,
) -> rune::App<S> {
    let mut app = app
        .titlebar(rune::Titlebar::new(cfg.titlebar_height).controls(false))
        .window_options(rune::WindowOptions::default().transparent(true))
        .on_visibility(visibility_hook::<S>);

    if cfg.cjk_fallbacks {
        app = app.script_fallbacks([
            (*b"Jpan", "Yu Gothic UI"),
            (*b"Kana", "Yu Gothic UI"),
            (*b"Hani", "Yu Gothic UI"),
            (*b"Hang", "Malgun Gothic"),
            (*b"Hans", "Microsoft YaHei"),
            (*b"Hant", "Microsoft JhengHei"),
        ]);
    }

    let shared2 = shared.clone();
    app.on_ready(move |wh| {
        let _ = shared.window.set(wh.clone());
        let _ = wh.with_raw_handle(|h| {
            #[cfg(windows)]
            if let rune::raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
                shared2.hwnd.store(w.hwnd.get(), Ordering::Release);
            }
            #[cfg(not(windows))]
            let _ = h;
        });
        if let Some(scale) = wh.scale() {
            *lock(&shared2.window_scale) = scale as f32;
        }
    })
}

/// Spawn every shell service: the occlusion watcher (Windows), the debug
/// server (if `FOLIA_DEBUG_API` opts in), and optionally the tray.
pub fn spawn_services<S: Send + 'static>(
    shared: Arc<ShellShared>,
    handle: rune::AppHandle<S>,
    debug: crate::debug::DebugConfig,
    tray: Option<crate::tray::TrayConfig>,
) {
    #[cfg(windows)]
    crate::occlusion::spawn(shared.clone(), handle.clone());
    crate::debug::spawn(shared.clone(), handle, debug);
    if let Some(cfg) = tray {
        crate::tray::spawn(shared, cfg);
    }
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// The caption glyphs as vector shapes — upstream WindowControls.tsx's
/// lucide icons (stroke-width 2 on a 24 viewBox, round caps), redrawn in
/// rune primitives at the upstream px sizes: Minus 16, Square/Copy 13, X 16.
/// Lucide's 2px corner rounding shrinks to a single pixel at these sizes,
/// so the rects are traced as straight polylines.
fn icon_shape(kind: CaptionIcon, color: Color) -> (f32, rune::shape::Shape) {
    use rune::LineCap;
    let scale_pts = |size: f32, pts: &[[f32; 2]]| -> Vec<[f32; 2]> {
        let k = size / 24.0;
        pts.iter().map(|p| [p[0] * k, p[1] * k]).collect()
    };
    match kind {
        CaptionIcon::Minimize => {
            let size = 16.0;
            let k = size / 24.0;
            let shape = rune::shape::Shape::new()
                .line([5.0 * k, 12.0 * k], [19.0 * k, 12.0 * k], 2.0 * k, LineCap::Round, color);
            (size, shape)
        }
        CaptionIcon::Maximize => {
            let size = 13.0;
            let k = size / 24.0;
            let shape = rune::shape::Shape::new()
                .stroke_with(scale_pts(size, &[[3.0, 3.0], [21.0, 3.0], [21.0, 21.0], [3.0, 21.0]]), true, 2.0 * k, LineCap::Round, color);
            (size, shape)
        }
        CaptionIcon::Restore => {
            // lucide Copy: front rect x8..22, back rect x2..16 with the
            // front-covered span left open, corners straightened.
            let size = 13.0;
            let k = size / 24.0;
            let shape = rune::shape::Shape::new()
                .stroke_with(scale_pts(size, &[[4.0, 16.0], [2.0, 14.0], [2.0, 4.0], [4.0, 2.0], [14.0, 2.0], [16.0, 4.0]]), false, 2.0 * k, LineCap::Round, color)
                .stroke_with(scale_pts(size, &[[8.0, 8.0], [22.0, 8.0], [22.0, 22.0], [8.0, 22.0]]), true, 2.0 * k, LineCap::Round, color);
            (size, shape)
        }
        CaptionIcon::Close => {
            let size = 16.0;
            let k = size / 24.0;
            let shape = rune::shape::Shape::new()
                .line([18.0 * k, 6.0 * k], [6.0 * k, 18.0 * k], 2.0 * k, LineCap::Round, color)
                .line([6.0 * k, 6.0 * k], [18.0 * k, 18.0 * k], 2.0 * k, LineCap::Round, color);
            (size, shape)
        }
        CaptionIcon::Fullscreen => {
            let size = 13.0;
            let k = size / 24.0;
            let shape = rune::shape::Shape::new()
                .stroke_with(scale_pts(size, &[[8.0, 3.0], [5.0, 3.0], [3.0, 5.0], [3.0, 8.0]]), false, 2.0 * k, LineCap::Round, color)
                .stroke_with(scale_pts(size, &[[16.0, 3.0], [19.0, 3.0], [21.0, 5.0], [21.0, 8.0]]), false, 2.0 * k, LineCap::Round, color)
                .stroke_with(scale_pts(size, &[[8.0, 21.0], [5.0, 21.0], [3.0, 19.0], [3.0, 16.0]]), false, 2.0 * k, LineCap::Round, color)
                .stroke_with(scale_pts(size, &[[16.0, 21.0], [19.0, 21.0], [21.0, 19.0], [21.0, 16.0]]), false, 2.0 * k, LineCap::Round, color);
            (size, shape)
        }
    }
}

#[derive(Clone, Copy)]
enum CaptionIcon {
    Minimize,
    Maximize,
    Restore,
    Fullscreen,
    Close,
}

fn caption_button<S: ShellWindowState>(
    key: &'static str,
    icon: CaptionIcon,
    height: f32,
    f: fn(&mut S, &mut Tx),
) -> El {
    let ink = srgba(0xffffff, 0.9);
    // Upstream: hover surfaces are white/10 except the close button's
    // red-500; the icons stay near-white in both cases.
    let hover = match icon {
        CaptionIcon::Close => srgba(0xef4444, 1.0),
        _ => Color { r: 1.0, g: 1.0, b: 1.0, a: 0.10 },
    };
    let (size, shape) = icon_shape(icon, ink);
    el().key(key)
        // Upstream w-11: 44px, full height.
        .w(44.0)
        .h(height)
        .center()
        // Inside the drag row the hit target must be explicit: live verification
        // (synthesized clicks, 2026-12-18) showed presses on the bare buttons
        // never arriving while the same clicks reach controls pinned outside
        // the drag subtree — without this the caption strip is dead weight.
        .no_window_drag()
        .on_press(f)
        .child(
            // The rounded hover surface: upstream's inset-x-1 (36px wide),
            // top/bottom 0.5 (2px), rounded-lg (8px).
            el().w(36.0)
                .h(height - 4.0)
                .radius(8.0)
                .center()
                .hover_fill(hover)
                // Upstream micro-motion: colour changes transition on the
                // standard easing cubic-bezier(0.4,0,0.2,1) in the 120ms fast
                // band (kit/motion.ts st-t-fast; folia-ui-rune::micro_motion
                // is the same vocabulary — inlined here to keep the shell
                // dependency-free).
                .hover_motion(
                    rune::Curve::tween(0.12, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0)),
                    rune::Curve::tween(0.12, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0)),
                )
                .child(el().w(size).h(size).shape(shape)),
        )
}

/// A ready-made custom-frame titlebar row: drag region + title on the left,
/// minimize/maximize/close caption buttons on the right, keyed as
/// `titlebar`/`titlebar_minimize`/`titlebar_maximize`/`titlebar_close` so
/// `/api/debug/layout` can find them. Apps replacing this must keep
/// `.window_drag()` on the drag regions and the same keys for the contract.
///
/// Note (from the spike report): `on_press` closures need both parameter
/// types annotated — `|s: &mut S, tx: &mut Tx|` — or `IntoPressHandler`
/// doesn't resolve.
/// Options for the custom titlebar row — the desktop settings that change
/// which caption controls exist and which side they sit on (upstream
/// `WindowControls` + `usePlayerChromeSettingsStore.titlebarSide`).
#[derive(Clone, Copy, Debug)]
pub struct TitlebarOptions {
    /// Whether the caption buttons are revealed; upstream hides them until the
    /// pointer reaches the top reveal strip unless "always show" is on.
    pub controls_visible: bool,
    /// Window controls on the left edge (mirrors the array order upstream).
    pub side_left: bool,
    /// Show the fullscreen toggle before the standard controls.
    pub show_fullscreen: bool,
}

impl Default for TitlebarOptions {
    fn default() -> Self {
        Self { controls_visible: true, side_left: false, show_fullscreen: true }
    }
}

pub fn shell_titlebar<S: ShellWindowState>(title: &str, height: f32, maximized: bool) -> El {
    shell_titlebar_with::<S>(title, height, maximized, TitlebarOptions::default())
}

/// [`shell_titlebar`] with the upstream window-control options: revealed or
/// hidden controls, left or right side, and the optional fullscreen button.
pub fn shell_titlebar_with<S: ShellWindowState>(title: &str, height: f32, maximized: bool, options: TitlebarOptions) -> El {
    let title_area = el()
        .grow(1.0)
        .h(height)
        .items_center()
        .pl(16.0)
        .window_drag()
        .child(text(title).font(TextStyle::new(12.0, 400.0)).color(srgba(0xffffff, 0.6)));

    let mut controls: Vec<El> = Vec::new();
    if options.show_fullscreen {
        controls.push(caption_button::<S>("titlebar_fullscreen", CaptionIcon::Fullscreen, height, |s: &mut S, tx: &mut Tx| {
            s.shell_toggle_fullscreen_request(tx);
        }));
    }
    controls.push(caption_button::<S>("titlebar_minimize", CaptionIcon::Minimize, height, |s: &mut S, tx: &mut Tx| {
        s.shell_minimize_request(tx);
    }));
    // Upstream swaps the maximize glyph for the restore (Copy) glyph while maximized.
    controls.push(caption_button::<S>(
        "titlebar_maximize",
        if maximized { CaptionIcon::Restore } else { CaptionIcon::Maximize },
        height,
        |_s: &mut S, tx: &mut Tx| {
            tx.toggle_maximized();
        },
    ));
    controls.push(caption_button::<S>("titlebar_close", CaptionIcon::Close, height, |s: &mut S, tx: &mut Tx| {
        s.shell_close_request(tx);
    }));

    let mut row = row().key("titlebar").w_full().h(height).items_center().window_drag();
    if !options.controls_visible {
        return row.child(title_area);
    }
    if options.side_left {
        // Upstream left order: close, minimize, maximize, then fullscreen.
        let mut ordered: Vec<El> = Vec::with_capacity(controls.len());
        let close = controls.pop();
        let maximize = controls.pop();
        let minimize = controls.pop();
        if let Some(fullscreen) = controls.pop() {
            ordered.push(fullscreen);
        }
        if let Some(button) = close {
            ordered.insert(0, button);
        }
        if let Some(button) = minimize {
            ordered.insert(1, button);
        }
        if let Some(button) = maximize {
            ordered.insert(2, button);
        }
        for button in ordered {
            row = row.child(button);
        }
        row.child(title_area)
    } else {
        row = row.child(title_area);
        for button in controls {
            row = row.child(button);
        }
        row
    }
}
