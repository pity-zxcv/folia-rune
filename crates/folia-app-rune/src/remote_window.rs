//! The remote-control window — upstream's 602x184 transparent frameless
//! mini-player (`createRemoteControlWindow`, `main.cjs:3475+`), ported as a
//! rune shared window. Upstream drives its slave window over IPC snapshot-push
//! because Electron isolates processes; `SharedWindowSpec` shares the one
//! `AppState` with automatic cross-window dirty propagation, so no sync bridge
//! exists here at all.
//!
//! R2 structure follows upstream's geometry (remoteControlWindowGeometry.cjs
//! and remote.css): the card is 594x176 centred in the window; the card in
//! use is its right 420px (the face) and the left 174px is the sleeve — the
//! large cover of the idle look, empty while the keys are lit. Idle is
//! pointer-driven exactly as upstream: the keys light while the cursor is in
//! the window plus an 800ms linger, then the line takes their place and the
//! sleeve opens. The sleeve strip is click-through whenever the cursor is
//! over it (upstream's pollRemoteControlPointer), the queue grows the window
//! down or up wherever the work area has room, and the appearance settings
//! (background mode, text shade, lyric pairs) read live from remote.toml.
//!
//! Simplifications documented against upstream: the look swap is instant
//! rather than the 0.62s slide, the cover background mode overlays the art
//! without the upstream blur, the lyric-row Auto source resolves translation
//! before original without the full subtitle-content preference chain, and
//! the sheet/export surface is out of scope.

use rune::{Color, Cx, El, SurfaceFit, TextStyle, col, el, row, text};

use crate::state::AppState;
use folia_player::PlayerState;

/// The shared window key — `Tx::open_shared_window` keys reopening after close.
pub const REMOTE_WINDOW_KEY: &str = "remote-control";

fn white(alpha: f32) -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: alpha }
}

fn ink(alpha: f32) -> Color {
    Color { r: 0.07, g: 0.07, b: 0.08, a: alpha }
}

/// Upstream's geometry vocabulary (remoteControlWindowGeometry.cjs).
pub const WINDOW_WIDTH: f32 = 602.0;
pub const WINDOW_HEIGHT: f32 = 184.0;
pub const CARD_WIDTH: f32 = 594.0;
pub const CARD_HEIGHT: f32 = 176.0;
pub const SLEEVE_WIDTH: f32 = 174.0;
pub const FACE_WIDTH: f32 = 420.0;
/// The click-through strip: the window margin plus the sleeve, upstream's
/// getRemoteControlStripWidth — (602-594)/2 + 174.
pub const STRIP_WIDTH: f32 = (WINDOW_WIDTH - CARD_WIDTH) / 2.0 + SLEEVE_WIDTH;
/// Upstream's REMOTE_CONTROL_QUEUE_MIN_HEIGHT: search field + three rows.
pub const QUEUE_MIN_HEIGHT: f32 = 160.0;
/// Upstream's REMOTE_CONTROL_POINTER_POLL_INTERVAL_MS.
pub const POINTER_POLL_MS: u64 = 150;
/// Upstream's LIT_LINGER_MS — the keys stay lit this long after the pointer leaves.
pub const LIT_LINGER_MS: u64 = 800;

/// The window's logical size at rest, mirrored for the resize sync.
pub const LOGICAL_SIZE: (f32, f32) = (WINDOW_WIDTH, WINDOW_HEIGHT);

fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Is the lit (in-use) look on? Upstream: the pointer inside the window plus
/// the linger, never while the whole window is click-through ("a click-through
/// window is a display and always shows the look of not in use").
pub fn in_use(s: &AppState) -> bool {
    if s.settings.remote.click_through {
        return false;
    }
    s.remote_pointer_inside || s.remote_lit_until.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(LIT_LINGER_MS))
}

fn transport_button(key: &str, glyph: &str, label: String, size: f32, action: fn(&mut AppState, &mut rune::Tx)) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label)
        .size(size, size)
        .radius(size / 2.0)
        .fill(white(0.10))
        .center()
        .child(text(glyph.to_owned()).font(TextStyle::new(size * 0.42, 500.0)).color(white(0.9)))
        .no_window_drag()
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| action(s, tx))
}

fn toggle_play(s: &mut AppState, _tx: &mut rune::Tx) {
    match s.playback.status().state {
        PlayerState::Playing => s.pause_playback(),
        _ => s.resume_playback(),
    }
}

fn next_track(s: &mut AppState, _tx: &mut rune::Tx) {
    s.advance_queue(true);
}

fn previous_track(s: &mut AppState, _tx: &mut rune::Tx) {
    s.advance_queue(false);
}

fn toggle_queue(s: &mut AppState, _tx: &mut rune::Tx) {
    s.remote_queue_open = !s.remote_queue_open;
}

/// One lyric row's text by its source pick — upstream's remoteLyricText
/// resolution. Auto follows the translation before the original here; the
/// full subtitle-content preference chain is a documented simplification.
fn row_text(line: &folia_core::Line, source: folia_store::RemoteSource) -> Option<String> {
    use folia_store::RemoteSource as Rs;
    match source {
        Rs::Original => Some(line.text.clone()).filter(|t| !t.is_empty()),
        Rs::Translation => line.translation.clone().filter(|t| !t.is_empty()),
        Rs::Romanization => line.romanization.clone().filter(|t| !t.is_empty()),
        Rs::Auto => line
            .translation
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| Some(line.text.clone()).filter(|t| !t.is_empty())),
        Rs::None => None,
    }
}

/// The paper fill behind a region, by background mode — upstream's
/// `[data-bg]` looks. Transparent carries no paper at all (the text shade
/// backs the type instead); cover and default both sit on the dark paper
/// here, the cover mode's art backing being drawn under it.
fn paper_fill(s: &AppState) -> Color {
    match s.settings.remote.appearance.background {
        folia_store::RemoteBackground::Transparent => ink(0.0),
        _ => ink(0.82),
    }
}

/// The remote window's view. The card keeps to the edge away from the queue
/// exactly as upstream anchors it before growing the window: queue-down puts
/// the card first in the column, queue-up puts it last.
pub fn remote_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _ = cx;
    let lit = in_use(s);
    let queue_open = s.remote_queue_open;
    let queue_up = queue_open && queue_direction_up(s);

    let card = card_view(s, lit);
    let mut root = col().key("rc_root").w_full().h_full();
    if queue_open && queue_up {
        root = root.child(queue_panel(s)).child(card);
    } else if queue_open {
        root = root.child(card).child(queue_panel(s));
    } else {
        root = root.child(card);
    }
    // The body is the drag handle — upstream drags the frameless window by its
    // card, with interactive children opted out through `no_window_drag`.
    el().key("rc_root_outer").w_full().h_full().child(root).window_drag()
}

/// Which way the queue grows — recomputed for the view from the frame sync
/// the resize logic maintains (they never disagree within a frame).
fn queue_direction_up(s: &AppState) -> bool {
    s.remote_frame_sync.map(|(up, _)| up).unwrap_or(false)
}

/// The card: sleeve + face, 594x176, centred in the 602 window (4px margins).
fn card_view(s: &AppState, lit: bool) -> El {
    let expand_cover = s.settings.remote.appearance.expand_cover;
    let idle = !lit;
    let paper = paper_fill(s);

    // The sleeve: the large cover of the idle look with expand-cover on,
    // empty transparent window area in use — which is exactly why the strip
    // under it lets clicks through.
    let mut sleeve = el().key("rc_sleeve").w(SLEEVE_WIDTH).h(CARD_HEIGHT);
    if idle {
        sleeve = sleeve.fill(paper);
        if expand_cover {
            if let Some(track) = s.playback.current() {
                if let Some(cache) = &s.images {
                    let image = cache.file_scaled(&track.path, CARD_HEIGHT, s.collection.scale.max(1.0));
                    sleeve = el()
                        .key("rc_sleeve")
                        .w(SLEEVE_WIDTH)
                        .h(CARD_HEIGHT)
                        .fill(paper)
                        .child(
                            el().key("rc_sleeve_cover")
                                .size(CARD_HEIGHT - 24.0, CARD_HEIGHT - 24.0)
                                .radius(10.0)
                                .pin(None, None, Some(12.0), Some(12.0))
                                .pixels_fit(image.pixels(), SurfaceFit::Fill),
                        );
                }
            }
        }
    }

    sleeve = sleeve.child(el().key("rc_sleeve_pad")).center();

    let face = face_view(s, lit, paper);

    // The cover background mode: the art sits under the whole card, dimmed —
    // upstream blurs it; the overlay here is the documented simplification.
    // Children paint in insertion order, so the backing goes in before the row.
    let mut card = el().key("rc_card")
        .w(CARD_WIDTH)
        .h(CARD_HEIGHT)
        .radius(14.0)
        .clip_rounded(14.0);
    if s.settings.remote.appearance.background == folia_store::RemoteBackground::Cover {
        if let Some(track) = s.playback.current() {
            if let Some(cache) = &s.images {
                let image = cache.file_scaled(&track.path, CARD_WIDTH, s.collection.scale.max(1.0));
                card = card.child(
                    el().key("rc_card_bg")
                        .w_full()
                        .h_full()
                        .pin(Some(0.0), Some(0.0), None, None)
                        .pixels_fit(image.pixels(), SurfaceFit::Fill),
                );
                card = card.child(
                    el().key("rc_card_dim")
                        .w_full()
                        .h_full()
                        .pin(Some(0.0), Some(0.0), None, None)
                        .fill(ink(0.55)),
                );
            }
        }
    }
    card = card.child(row().key("rc_card_row").child(sleeve).child(face));

    el().key("rc_card_center")
        .w_full()
        .h(CARD_HEIGHT + 8.0)
        .center()
        .child(card)
}

/// The face — the card in use, 420x176: the song, the line, the progress
/// divider, and while lit the row of keys. Paper covers the face in both
/// looks; the sleeve only joins it when idle.
fn face_view(s: &AppState, lit: bool, paper: Color) -> El {
    let status = s.playback.status();
    let playing = status.state == PlayerState::Playing;
    let duration = status.duration;
    let position = status.position.min(duration.max(0.0));
    let fraction = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };

    let title = s.playback.current().map(|track| track.title.clone()).unwrap_or_else(|| "Folia Rune".to_owned());
    let artist = s.playback.current().and_then(|track| track.artist.clone()).unwrap_or_default();

    // The lyric rows — upstream's pair layout: pair one's main+sub, then pair
    // two's when lyric_pairs is 2. Rows whose source resolves to nothing drop
    // out exactly as upstream's empty rows collapse.
    let line = s
        .playback
        .lyrics_snapshot()
        .and_then(|lyrics| lyrics.line_at(position).and_then(|index| lyrics.lines.get(index)));
    let appearance = &s.settings.remote.appearance;
    let mut lyric_col = col().key("rc_lyrics").gap(2.0);
    if let Some(line) = line {
        let pairs = appearance.lyric_pairs.max(1).min(2) as usize;
        for pair in 0..pairs {
            let main = row_text(line, appearance.lyric_rows[pair * 2]);
            let sub = row_text(line, appearance.lyric_rows[pair * 2 + 1]);
            if let Some(main) = main {
                lyric_col = lyric_col.child(
                    shaded_text(s, format!("rc_lm{pair}"), main, 13.0, 600.0, 0.92),
                );
            }
            if let Some(sub) = sub {
                lyric_col = lyric_col.child(
                    shaded_text(s, format!("rc_ls{pair}"), sub, 11.0, 400.0, 0.6),
                );
            }
        }
    }

    // Progress — upstream's line that is both divider and bar, seekable.
    let seek_bar = el().key("rc_bar_outer")
        .h(4.0)
        .grow(1.0)
        .radius(2.0)
        .fill(white(0.14))
        .child(
            el().key("rc_bar_fill")
                .h(4.0)
                .w_frac(fraction)
                .radius(2.0)
                .fill(white(0.85)),
        );
    let seek_hit = el().key("rc_seek_hit")
        .grow(1.0)
        .h(16.0)
        .center()
        .child(seek_bar)
        .no_window_drag()
        .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
            if matches!(drag.phase, rune::Phase::Down | rune::Phase::Move) && drag.w > 1.0 {
                let fraction = (drag.x / drag.w).clamp(0.0, 1.0) as f64;
                let duration = s.playback.status().duration;
                if duration > 0.0 {
                    s.seek_to_time(fraction * duration, false);
                }
            }
        });
    let progress = row()
        .key("rc_progress")
        .gap(8.0)
        .center()
        .child(text(format_time(position)).font(TextStyle::new(10.0, 400.0)).color(white(0.5)).key("rc_pos"))
        .child(seek_hit)
        .child(text(format_time(duration)).font(TextStyle::new(10.0, 400.0)).color(white(0.5)).key("rc_dur"));

    // The keys — lit only. Upstream's row carries play/pause, prev, next, the
    // queue toggle and the window tools; the sheet/export keys are out of scope.
    let keys = row()
        .key("rc_keys")
        .gap(10.0)
        .center()
        .child(transport_button("rc_prev", "⏮", s.i18n.t("ui.previousTrack").to_string(), 30.0, previous_track))
        .child(transport_button("rc_play", if playing { "⏸" } else { "▶" }, s.i18n.t(if playing { "ui.pause" } else { "ui.play" }).to_string(), 38.0, toggle_play))
        .child(transport_button("rc_next", "⏭", s.i18n.t("ui.nextTrack").to_string(), 30.0, next_track))
        .child(transport_button("rc_queue", "≡", s.i18n.t("wallTools.queue").to_string(), 30.0, toggle_queue));

    // Close — one of the lit keys upstream pins at the top edge.
    let close = el().key("rc_close")
        .role("button")
        .label(s.i18n.t("ui.close").to_string())
        .size(22.0, 22.0)
        .radius(11.0)
        .fill(white(0.10))
        .center()
        .child(text("×").font(TextStyle::new(13.0, 500.0)).color(white(0.8)))
        .pin(None, Some(8.0), Some(8.0), None)
        .no_window_drag()
        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
            s.remote_window_open = false;
        });

    let mut body = col()
        .key("rc_face_body")
        .gap(4.0)
        .padding(14.0)
        .grow(1.0)
        .child(
            col().key("rc_meta").gap(2.0)
                .child(text(title).font(TextStyle::new(15.0, 600.0)).color(white(0.92)).key("rc_title"))
                .child(text(artist).font(TextStyle::new(11.5, 400.0)).color(white(0.55)).key("rc_artist")),
        )
        .child(lyric_col)
        .child(el().key("rc_spring").grow(1.0))
        .child(progress);
    if lit {
        body = body.child(keys);
    }

    let mut face = el().key("rc_face")
        .w(FACE_WIDTH)
        .h(CARD_HEIGHT)
        .child(body);
    if paper.a > 0.0 {
        face = face.fill(paper).radius(14.0);
    }
    if lit {
        face = face.child(close);
    }
    face
}

/// Text with the optional text shade — upstream's soft translucent black
/// backdrop behind type on the transparent background.
fn shaded_text(s: &AppState, key: String, content: String, size: f32, weight: f32, alpha: f32) -> El {
    let shade = s.settings.remote.appearance.text_shade
        && s.settings.remote.appearance.background == folia_store::RemoteBackground::Transparent;
    let t = text(content).font(TextStyle::new(size, weight)).color(white(alpha)).key(key.clone());
    if shade {
        el().key(format!("{key}_shade"))
            .radius(6.0)
            .fill(ink(0.45))
            .padding(3.0)
            .child(t)
    } else {
        el().key(format!("{key}_wrap")).child(t)
    }
}

/// The queue panel — upstream's RemoteQueue flattened: the upcoming rows of
/// the play queue, click-to-play, inside the grown part of the window. The
/// search field is a follow-up; the rows carry the upstream 36px pitch.
fn queue_panel(s: &AppState) -> El {
    let mut list = col().key("rc_queue_list").gap(2.0).padding(8.0);
    let current = s.queue_index.unwrap_or(0);
    for (index, id) in s.queue.iter().enumerate() {
        if index <= current {
            continue;
        }
        let Some(track) = s.queue_tracks.iter().find(|track| track.id == *id) else { continue };
        list = list.child(
            row()
                .key(format!("rc_qrow_{index}"))
                .gap(8.0)
                .h(30.0)
                .center()
                .child(
                    text(track.title.clone())
                        .font(TextStyle::new(12.0, 500.0))
                        .color(white(0.85))
                        .key(format!("rc_qtitle_{index}")),
                )
                .child(el().key(format!("rc_qgap_{index}")).grow(1.0))
                .child(
                    text(track.artist.clone().unwrap_or_default())
                        .font(TextStyle::new(10.5, 400.0))
                        .color(white(0.5))
                        .key(format!("rc_qartist_{index}")),
                )
                .no_window_drag()
                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                    s.play_collection_track(index);
                }),
        );
    }
    el().key("rc_queue")
        .w_full()
        .grow(1.0)
        .fill(ink(0.85))
        .child(list)
}

/// The window's own frame poll — the pump that makes the surface live.
/// Cross-window dirty marking does not wake a shared window's event loop in
/// rune afd6ec0 (verified: zero pixel changes over 5s of playback without
/// this), so the window self-sustains on its wake chain while open: the sync
/// runs here rather than in the main tick, and the rebuild signal is a
/// material-change comparison — returning true rebuilds every window sharing
/// the state, so it only fires when what is on screen actually changed.
pub fn poll(s: &mut AppState, _clock: f64, tx: &mut rune::Tx) -> bool {
    sync(s, tx);
    if !s.remote_window_open {
        s.remote_poll_cache = None;
        return false;
    }
    let status = s.playback.status();
    let line = s
        .playback
        .lyrics_snapshot()
        .and_then(|lyrics| lyrics.line_at(status.position))
        .unwrap_or(usize::MAX);
    // The appearance byte packs the settings the view reads live — background
    // mode, expand-cover, text shade, lyric pairs — so a settings-page change
    // rebuilds the window without a restart.
    let appearance = &s.settings.remote.appearance;
    let appearance_byte = (match appearance.background {
        folia_store::RemoteBackground::Default => 0u8,
        folia_store::RemoteBackground::Cover => 1,
        folia_store::RemoteBackground::Transparent => 2,
    }) | if appearance.expand_cover { 4 } else { 0 }
        | if appearance.text_shade { 8 } else { 0 };
    let queue_len = s.queue.len().min(255) as u8;
    let material = (
        (status.position * 10.0) as u32,
        status.state == PlayerState::Playing,
        in_use(s),
        s.remote_queue_open,
        line,
        s.playback.current().map(|track| track.id).unwrap_or(-1),
        appearance_byte.wrapping_mul(4).wrapping_add(appearance.lyric_pairs),
        queue_len,
    );
    let changed = s.remote_poll_cache.replace(material) != Some(material);
    changed
}

/// Workaround for rune afd6ec0's cross-window wake gap: mutating shared state
/// marks sibling windows dirty but does not reliably wake their event loops,
/// so a window with no input traffic never frames. This timer thread pushes an
/// update through `AppHandle` — the documented cross-thread mutation path —
/// which commits a frame only when either secondary window's material state
/// actually changed, so idle cost is one cheap comparison per tick. The lyric
/// window's cursor-strip polling rides the same pump.
///
/// Verified necessary 2026-12-19: with the pump removed the remote window's
/// position text lagged real playback by 30+ seconds (updates trickle through
/// incidental frames only); with it the text tracks within a second. An
/// earlier contrary reading was a broken A/B — the disable env var never
/// reached the test process.
pub fn spawn_pump(handle: rune::AppHandle<AppState>) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(160));
        handle.update_if(|s, tx| {
            let mut changed = false;
            if s.remote_window_open {
                changed |= poll(s, 0.0, tx);
            }
            if crate::lyric_window::needs_pump(s) {
                changed |= crate::lyric_window::poll(s, 0.0, tx);
            }
            changed
        });
    });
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

/// Apply the remote window's taskbar visibility live (Windows ex-style update;
/// elsewhere the creation-time option is the only backend support).
fn apply_remote_taskbar(handle: &rune::WindowHandle, hide: bool) {
    let Ok(hwnd) = handle.with_raw_handle(|raw| {
        #[cfg(windows)]
        if let rune::raw_window_handle::RawWindowHandle::Win32(window) = raw.as_raw() {
            return window.hwnd.get() as isize;
        }
        let _ = raw;
        0isize
    }) else {
        return;
    };
    if hwnd == 0 {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        };
        let hwnd = hwnd as *mut core::ffi::c_void;
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if hide {
            ex = (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        } else {
            ex = (ex & !(WS_EX_TOOLWINDOW as isize)) | WS_EX_APPWINDOW as isize;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    #[cfg(not(windows))]
    let _ = (hwnd, hide);
}

/// The queue's pixel height for the current queue — upstream squeezes it
/// into the work area but never below the search-plus-three-rows minimum;
/// here the row count sizes it, floored at the same minimum.
fn queue_height(s: &AppState) -> f32 {
    let current = s.queue_index.unwrap_or(0);
    let rows = s.queue.len().saturating_sub(current + 1) as f32;
    (46.0 + rows.min(8.0) * 32.0).max(QUEUE_MIN_HEIGHT).min(400.0)
}

/// Runtime sync, driven from `transport_tick` beside the lyric window's — a
/// comparison in the common case, platform calls only on transitions.
/// Handles visibility, the whole-window click-through setting, the strip's
/// cursor-driven click-through, the pointer-inside poll feeding the lit
/// look, the queue expansion's resize, and the debounced position save.
pub fn sync(s: &mut AppState, tx: &mut rune::Tx) {
    let want_visible = s.remote_window_open;

    // The pointer poll — upstream's pollRemoteControlPointer on its interval:
    // cursor position decides both the lit look and the strip click-through.
    if want_visible {
        let due = s.remote_pointer_poll_at.is_none_or(|at| at.elapsed() >= std::time::Duration::from_millis(POINTER_POLL_MS));
        if due {
            s.remote_pointer_poll_at = Some(std::time::Instant::now());
            poll_pointer(s);
        }
        tx.wake_after(std::time::Duration::from_millis(POINTER_POLL_MS));
    }

    let whole_through = s.settings.remote.click_through && want_visible;
    let effective_through = whole_through || (s.remote_strip_ignored && want_visible);

    let applied = s.remote_window_sync.get_or_insert((false, false));
    if let Some(handle) = handle() {
        if applied.0 != want_visible {
            if want_visible { handle.show(); } else { handle.hide(); }
            applied.0 = want_visible;
        }
        if applied.1 != effective_through {
            let _ = handle.set_click_through(effective_through);
            applied.1 = effective_through;
        }
        let hide_taskbar = s.settings.remote.hide_taskbar_icon;
        if s.remote_taskbar_sync != Some(hide_taskbar) {
            apply_remote_taskbar(&handle, hide_taskbar);
            s.remote_taskbar_sync = Some(hide_taskbar);
        }
    }

    // The queue expansion — upstream's resizeRemoteControlWindow: the window
    // grows down or up wherever the work area has room, the card keeping its
    // spot (so an up-growth moves the window's top edge up).
    sync_frame(s);

    // Debounced drag-position save — the same 1500ms quiet-spell discipline
    // as the lyric window and the main window. What is remembered is the
    // card's spot: with the queue open upward the window's top is not the
    // card's, so the saved y is shifted back by the growth.
    if let Some((placement, at)) = s.pending_remote_placement {
        if at.elapsed() >= std::time::Duration::from_millis(1500) {
            s.pending_remote_placement = None;
            let growth = match s.remote_frame_sync {
                Some((true, h)) if s.remote_queue_open => ((h - WINDOW_HEIGHT) * placement.scale as f32) as i32,
                _ => 0,
            };
            s.settings.remote.position = Some([placement.position.0, placement.position.1 + growth]);
            s.settings.save_remote();
        }
    }
}

/// Cursor poll — Windows-only like the lyric hotspot; other platforms keep
/// the window interactive, matching upstream's Wayland degradation.
#[cfg(target_os = "windows")]
fn poll_pointer(s: &mut AppState) {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let Some(placement) = s.remote_placement else { return };
    let mut at = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    if unsafe { GetCursorPos(&mut at) } == 0 {
        return;
    }
    let scale = placement.scale as f32;
    let x0 = placement.position.0 as f32;
    let y0 = placement.position.1 as f32;
    let (rest_w, _) = rest_size(s);
    let height = s.remote_frame_sync.map(|(_, h)| h).unwrap_or(WINDOW_HEIGHT);
    let x1 = x0 + rest_w * scale;
    let y1 = y0 + height * scale;
    let (cx, cy) = (at.x as f32, at.y as f32);
    let inside = cx >= x0 && cx < x1 && cy >= y0 && cy < y1;
    if inside != s.remote_pointer_inside {
        s.remote_pointer_inside = inside;
    }
    if inside {
        s.remote_lit_until = Some(std::time::Instant::now());
    }
    // The strip is the sleeve region in window coordinates — upstream's
    // isPointOverRemoteControlStrip, the card staying out of it entirely.
    let strip_right = x0 + STRIP_WIDTH * scale;
    let over_strip = cx >= x0 && cx < strip_right && cy >= y0 && cy < y1;
    if over_strip != s.remote_strip_ignored {
        s.remote_strip_ignored = over_strip;
    }
}

#[cfg(not(target_os = "windows"))]
fn poll_pointer(_s: &mut AppState) {}

fn rest_size(s: &AppState) -> (f32, f32) {
    let size = s.settings.remote.size;
    let width = if size[0].is_finite() { size[0].clamp(WINDOW_WIDTH, WINDOW_WIDTH * 2.0) } else { WINDOW_WIDTH };
    let height = if size[1].is_finite() { size[1].clamp(WINDOW_HEIGHT, WINDOW_HEIGHT * 2.0) } else { WINDOW_HEIGHT };
    (width, height)
}

/// The frame resize — converging the window's size and position on the remote
/// settings' rest size and the queue expansion state. Width/height follow the
/// selected size preset; direction down when the work area has room below the
/// card, else up.
fn sync_frame(s: &mut AppState) {
    let Some(handle) = handle() else { return };
    if !s.remote_window_open {
        return;
    }
    let scale = s.remote_placement.map(|p| p.scale as f32).unwrap_or(1.0);
    let (rest_w, rest_h) = rest_size(s);
    let queue_h = if s.remote_queue_open { queue_height(s) } else { 0.0 };
    let total_h = rest_h + queue_h;
    let up = s.remote_queue_open && !room_below(s, queue_h * scale);
    let applied = s.remote_applied_size;
    if applied == Some((rest_w, total_h)) {
        return;
    }
    let previous = s.remote_frame_sync;
    s.remote_frame_sync = Some((up, total_h));
    s.remote_applied_size = Some((rest_w, total_h));
    handle.resize_instant((rest_w, total_h));
    // Position correction: growing up moves the top edge up by the growth;
    // shrinking back from an up-expansion moves it down. Down-expansions
    // leave the top edge where it is. Physical pixels, so scale-adjusted.
    if let (Some(placement), Some((prev_up, prev_h))) = (s.remote_placement, previous) {
        let mut dy = 0.0f32;
        if up && !prev_up {
            dy -= (total_h - rest_h) * scale;
        } else if up && prev_up {
            dy -= (total_h - prev_h) * scale;
        } else if !up && prev_up {
            dy += (prev_h - rest_h) * scale;
        }
        if dy != 0.0 {
            let (x, y) = placement.position;
            handle.set_position((x, y + dy as i32));
        }
    }
}

/// Is there room for the queue below the window on the primary work area?
#[cfg(target_os = "windows")]
fn room_below(s: &AppState, needed_physical: f32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};
    let Some(placement) = s.remote_placement else { return true };
    let mut rect = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut _ as *mut _, 0) } == 0 {
        return true;
    }
    let scale = placement.scale as f32;
    let window_bottom = placement.position.1 as f32 + WINDOW_HEIGHT * scale;
    rect.bottom as f32 - window_bottom >= needed_physical
}

#[cfg(not(target_os = "windows"))]
fn room_below(_s: &AppState, _needed: f32) -> bool {
    true
}

/// `SharedWindowSpec::on_placement` — track the window's spot for the strip
/// hit test and queue geometry, and coalesce the drag into the debounce slot.
pub fn on_placement(s: &mut AppState, placement: rune::WindowPlacement, tx: &mut rune::Tx) -> bool {
    s.remote_placement = Some(placement);
    s.pending_remote_placement = Some((placement, std::time::Instant::now()));
    tx.wake_after(std::time::Duration::from_millis(1600));
    false
}

/// The window specification, mirroring upstream's `BrowserWindow` options:
/// fixed 602x184 at rest (the resize sync opens the height for the queue),
/// frameless, transparent, off the taskbar. Unlike the lyric window the
/// remote is an interactive control surface, so it activates normally —
/// upstream even focuses it on open.
pub fn remote_window_spec(position: Option<[i32; 2]>, hide_taskbar_icon: bool) -> rune::SharedWindowSpec<AppState> {
    let mut options = rune::WindowOptions::default()
        .transparent(true)
        .borderless(true)
        .always_on_top(true)
        .visible(false)
        .resizable(false)
        .min_size((0.0, 0.0))
        .windows(|w| w.skip_taskbar(hide_taskbar_icon).tool_window(true));
    if let Some(position) = position {
        options = options.position((position[0], position[1]));
    }
    rune::SharedWindowSpec::new(REMOTE_WINDOW_KEY, "Folia Remote", LOGICAL_SIZE, remote_window_view)
        .options(options)
        .poll(poll)
        .on_placement(on_placement)
}
