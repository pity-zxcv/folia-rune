//! The desktop lyric window — a documented enhancement deviation from upstream.
//!
//! Upstream's "desktop lyrics" is a preset applied to the main window itself
//! (`main.cjs:3340-3366`: always-on-top + click-through + transparent player
//! background + skip-taskbar), which makes the whole app window unusable while
//! the mode is on. This port instead dedicates a secondary shared window to the
//! lyric surface — rune's `SharedWindowSpec` shares the one `AppState` across
//! both windows with automatic cross-window dirty propagation, so the lyrics
//! need no sync bridge at all, and the main window stays fully usable. This is
//! a superset of the upstream feature: everything upstream's preset shows is
//! here, plus the app keeps working beside it.
//!
//! The window is borderless, transparent, always-on-top and absent from the
//! taskbar; click-through toggles at runtime (`WindowHandle::set_click_through`)
//! exactly as upstream flips mouse-ignore.

use rune::{Color, Cx, El, Icon, TextStyle, col, el, icon, text};

use crate::state::AppState;

/// The shared window key — `Tx::open_shared_window` keys reopening after close.
pub const LYRIC_WINDOW_KEY: &str = "desktop-lyrics";

fn white(alpha: f32) -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: alpha }
}

/// Feather's unlock icon — the affordance upstream's titlebar unlock button
/// carries, rendered in the hotspot corner while click-through is on.
static UNLOCK_ICON: Icon = Icon {
    name: "lyric-unlock",
    view: 24.0,
    body: r#"<rect x="3" y="11" width="18" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M7 11V7a5 5 0 0 1 9.9-1" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

/// The click-through unlock hotspot, in the lyric window's logical units —
/// upstream's `MAIN_WINDOW_CLICK_THROUGH_UNLOCK_HOTSPOT` (206x40 at the
/// titlebar corner) scaled to this window's 720x120 strip.
pub const HOTSPOT_WIDTH: f32 = 140.0;
pub const HOTSPOT_HEIGHT: f32 = 44.0;
/// Upstream's `MAIN_WINDOW_CLICK_THROUGH_UNLOCK_HOVER_INTERVAL_MS`.
pub const HOVER_POLL_MS: u64 = 150;
/// The window's logical size, mirrored from the spec for the hit test.
pub const LOGICAL_SIZE: (f32, f32) = (720.0, 120.0);

/// The lyric window's view: the line being sung, centered, with its translation
/// under it — upstream `RemoteLyricBlock`'s content minus the card chrome.
/// Nothing paints when nothing plays, so the window is invisible chrome-free
/// glass rather than an empty box.
pub fn lyric_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _ = cx;
    let position = s.playback.status().position;
    let line = s
        .playback
        .lyrics_snapshot()
        .and_then(|lyrics| lyrics.line_at(position).and_then(|index| lyrics.lines.get(index)));


    let mut block = col().key("lyric_block").w_full().h_full().center();
    if let Some(line) = line {
        block = block.child(
            text(line.text.clone())
                .font(TextStyle::new(28.0, 600.0))
                .color(white(0.95))
                .key("lyric_line"),
        );
        if let Some(translation) = line.translation.as_ref().filter(|text| !text.is_empty()) {
            block = block.child(
                text(translation.clone())
                    .font(TextStyle::new(16.0, 400.0))
                    .color(white(0.6))
                    .key("lyric_translation"),
            );
        }
    }
    // The body is the drag handle — upstream's desktop lyrics drag the same
    // way. Click-through never reaches the press anyway, so no gating needed.
    let mut root = el().key("lyric_window_root").w_full().h_full().child(block).window_drag();
    // Upstream's click-through escape: while click-through is on, the unlock
    // button renders in the hotspot corner whether or not it can currently be
    // pressed — rendering is independent of mouse-ignore, and the always-drawn
    // affordance is how the user learns where to hover. It comes alive when
    // the cursor poll unlocks the window, and pressing it leaves click-through
    // for good (the same one-way escape as upstream's unlock button).
    if s.settings.desktop.desktop_lyrics_click_through {
        let active = s.lyric_unlock_hover;
        root = root.child(
            el().key("lyric_unlock")
                .size(28.0, 28.0)
                .radius(6.0)
                .fill(white(if active { 0.28 } else { 0.12 }))
                .center()
                .child(icon(&UNLOCK_ICON, 14.0).key("lyric_unlock_icon").color(white(if active { 0.95 } else { 0.55 })))
                .pin(None, Some(8.0), Some(8.0), None)
                .no_window_drag()
                .on_press(|s: &mut AppState| {
                    s.settings.desktop.desktop_lyrics_click_through = false;
                    s.settings.save_desktop();
                    s.lyric_unlock_hover = false;
                }),
        );
    }
    root
}

/// The window handle is key-bound inside rune and `WindowHandle::new` is
/// crate-private, so the registration-time handle is stashed here for the
/// runtime sync — the same pattern `global_shortcuts::store_handle` uses.
static HANDLE: std::sync::Mutex<Option<rune::WindowHandle>> = std::sync::Mutex::new(None);

pub fn store_handle(handle: rune::WindowHandle) {
    *HANDLE.lock().unwrap() = Some(handle);
}

fn handle() -> Option<rune::WindowHandle> {
    HANDLE.lock().unwrap().clone()
}

/// Runtime sync, driven from `transport_tick` — upstream's settings-change →
/// apply shape, serviced by the same pump discipline as the window-placement
/// flush beside it: a comparison in the common case, platform calls only on
/// transitions. Also flushes the debounced drag-position save.
pub fn sync(s: &mut AppState, tx: &mut rune::Tx) {
    let want_visible = s.settings.desktop.desktop_lyrics;
    let want_through = s.settings.desktop.desktop_lyrics_click_through && want_visible;

    // Upstream's unlock-hotspot poll (`syncMainWindowClickThroughUnlockHoverFromCursor`
    // on a 150ms interval): while click-through is live, the cursor position
    // decides whether the window ignores the mouse. Inside the hotspot the
    // window unlocks so the button can be pressed and the strip dragged;
    // outside, clicks fall through to the desktop underneath.
    if want_visible && want_through {
        let due = s.lyric_hover_poll_at.is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(HOVER_POLL_MS));
        if due {
            s.lyric_hover_poll_at = Some(std::time::Instant::now());
            let inside = cursor_in_hotspot(s);
            if inside != s.lyric_unlock_hover {
                s.lyric_unlock_hover = inside;
            }
        }
        tx.wake_after(std::time::Duration::from_millis(HOVER_POLL_MS));
    } else if s.lyric_unlock_hover {
        s.lyric_unlock_hover = false;
    }
    let effective_through = want_through && !s.lyric_unlock_hover;

    let applied = s.lyric_window_sync.get_or_insert((false, false));
    if let Some(handle) = handle() {
        if applied.0 != want_visible {
            if want_visible { handle.show(); } else { handle.hide(); }
            applied.0 = want_visible;
        }
        if applied.1 != effective_through {
            // A click-through failure is not fatal — the window stays usable,
            // exactly as upstream's mouse-ignore flip is best-effort.
            let _ = handle.set_click_through(effective_through);
            applied.1 = effective_through;
        }
    }
    // Debounced drag-position save — the main window's 1500ms quiet-spell
    // discipline, so a drag costs at most one write after it ends.
    if let Some((placement, at)) = s.pending_lyric_placement {
        if at.elapsed() >= std::time::Duration::from_millis(1500) {
            s.pending_lyric_placement = None;
            s.settings.desktop.desktop_lyrics_position = Some((placement.position.0, placement.position.1));
            s.settings.save_desktop();
        }
    }
}

/// The window's own frame poll — the same self-sustaining discipline as the
/// remote window's: cross-window dirty marking does not wake a shared
/// window's event loop in rune afd6ec0, so the lyrics would freeze at their
/// first frame without this pump. The rebuild comparison is the sung line,
/// the playback clock quanta and the track — what the view can paint.
/// True while the lyric window has time-dependent work: visible (position
/// text) or click-through with the cursor hotspot active.
pub fn needs_pump(s: &AppState) -> bool {
    s.settings.desktop.desktop_lyrics
}

pub fn poll(s: &mut AppState, _clock: f64, tx: &mut rune::Tx) -> bool {
    sync(s, tx);
    if !s.settings.desktop.desktop_lyrics {
        s.lyric_poll_cache = None;
        return false;
    }
    let position = s.playback.status().position;
    let line = s
        .playback
        .lyrics_snapshot()
        .and_then(|lyrics| lyrics.line_at(position))
        .unwrap_or(usize::MAX);
    let material = (
        (position * 10.0) as u32,
        line,
        s.playback.current().map(|track| track.id).unwrap_or(-1),
        s.lyric_unlock_hover,
        s.settings.desktop.desktop_lyrics_click_through,
    );
    let changed = s.lyric_poll_cache.replace(material) != Some(material);
    changed
}

/// `SharedWindowSpec::on_placement` — track the window's spot for the hotspot
/// hit test, and coalesce the drag into the debounce slot.
pub fn on_placement(s: &mut AppState, placement: rune::WindowPlacement, tx: &mut rune::Tx) -> bool {
    s.lyric_placement = Some(placement);
    s.pending_lyric_placement = Some((placement, std::time::Instant::now()));
    tx.wake_after(std::time::Duration::from_millis(1600));
    false
}

/// Is the desktop cursor inside the unlock hotspot right now? Windows-only —
/// the poll is upstream's Windows/macOS shape; other platforms never unlock
/// (click-through toggles only from settings there), matching upstream's
/// Wayland degradation where the monitor never starts.
#[cfg(target_os = "windows")]
fn cursor_in_hotspot(s: &AppState) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let Some(placement) = s.lyric_placement else { return false };
    let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut at) } == 0 {
        return false;
    }
    // Logical units scale to the physical pixels both the placement and the
    // cursor arrive in — the hotspot reaches the window's top-right corner.
    let scale = placement.scale as f32;
    let x0 = placement.position.0 as f32 + (LOGICAL_SIZE.0 - HOTSPOT_WIDTH) * scale;
    let y0 = placement.position.1 as f32;
    let x1 = placement.position.0 as f32 + LOGICAL_SIZE.0 * scale;
    let y1 = y0 + HOTSPOT_HEIGHT * scale;
    let (cx, cy) = (at.x as f32, at.y as f32);
    cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1
}

#[cfg(not(target_os = "windows"))]
fn cursor_in_hotspot(_s: &AppState) -> bool {
    false
}

/// The window specification: overlay chrome exactly as upstream's remote
/// window carries it — borderless, transparent, non-resizable, always-on-top,
/// off the taskbar, and not activatable (a click-through overlay never wants
/// focus; when click-through is off the user still drags it by its body).
pub fn lyric_window_spec(
    initially_visible: bool,
    click_through: bool,
    position: Option<(i32, i32)>,
) -> rune::SharedWindowSpec<AppState> {
    let mut options = rune::WindowOptions::default()
        .transparent(true)
        .borderless(true)
        .always_on_top(true)
        .click_through(click_through)
        .visible(initially_visible)
        .resizable(false)
        .min_size((0.0, 0.0))
        .windows(|w| w.skip_taskbar(true).no_activate(true).tool_window(true));
    if let Some(position) = position {
        options = options.position(position);
    }
    rune::SharedWindowSpec::new(LYRIC_WINDOW_KEY, "Folia Lyrics", (720.0, 120.0), lyric_window_view)
        .options(options)
        .poll(poll)
        .on_placement(on_placement)
}
