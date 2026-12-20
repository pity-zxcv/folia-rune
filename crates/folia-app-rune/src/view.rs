//! The scene root: what the shell window shows. Structure, not polish —
//! Stage 4 replaces the placeholders with the real screens.
//!
//! Layout contract with the bridge (unchanged from the integration example):
//! exactly one rectangular `effect(MARK_VISUALIZER)` slot in the root frame
//! pass, never inside layer content. UI elements that must paint above the
//! visualizer are emitted after the slot in painter order.

use folia_visualizer_rune::MARK_VISUALIZER;
use folia_visualizer_rune::cinema_producer::MARK_CINEMA;
use folia_visualizer_rune::latent_producer::MARK_LATENT;
use folia_shell_rune::window;
use folia_ui_rune::collection::collection_screen;
use rune::{Cx, Color, El, el};

use crate::settings_ui::{hifi_signal_overlay, settings_gear, settings_overlay};
use crate::state::NavSurface;
use crate::workbench::{workbench_gear, workbench_overlay};
use crate::state::AppState;

/// The shell titlebar options the desktop/player settings imply: controls
/// reveal, side, fullscreen button visibility.
pub fn titlebar_options(s: &AppState) -> window::TitlebarOptions {
    window::TitlebarOptions {
        controls_visible: s.titlebar_controls_visible(),
        side_left: matches!(s.settings.desktop.titlebar_side, folia_store::TitlebarSide::Left),
        show_fullscreen: !s.settings.desktop.hide_fullscreen_button,
    }
}

/// Height of the custom titlebar row in DIP; `shell_titlebar` keys are part
/// of the debug-API layout contract.
pub const TITLEBAR_HEIGHT: f32 = 40.0;

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    crate::startup_trace_first_view();
    crate::debug_probe::update(s);
    // The interface is a web-app port: use document-order keyboard focus for
    // pressable controls and let Enter activate the focused control. Rune
    // draws this ring only for keyboard focus, matching :focus-visible.
    cx.web_focus();
    cx.press_on_return();
    cx.focus_ring(2.0, 2.0, Color { r: 0.48, g: 0.36, b: 1.0, a: 0.95 });
    // TEMP commit-loop forensics (FOLIA_COMMIT_TRACE): sample view inputs that
    // could plausibly vary per frame; whichever changes frame-to-frame while
    // idle is the commit-loop driver.
    if std::env::var("FOLIA_COMMIT_TRACE").is_ok() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        if n % 20 == 0 {
            eprintln!(
                "[ctrace] n={n} bar_off={:.4} chrome_hidden={} pos={:.4} nav={:?} capsule_vp=({:.2},{:.2}) scale={}",
                s.bar_offset_now(),
                s.chrome_hidden_now(),
                s.playback.status().position,
                s.nav,
                s.collection.viewport.0,
                s.collection.viewport.1,
                s.collection.scale,
            );
        }
    }
    // The window background: several styles deliberately fade regions to
    // transparency (Hanabi's waterline, Pendolo's ground) so the theme
    // background shows through — in the iced shell the surface behind the
    // visualizer is painted with it. Without this fill those regions would
    // show the desktop through the transparent window.
    let bg = s.config.theme.background;
    let (r, g, b) = (
        rune::color::srgb_decode(bg.r as f32 / 255.0),
        rune::color::srgb_decode(bg.g as f32 / 255.0),
        rune::color::srgb_decode(bg.b as f32 / 255.0),
    );
    // Cursor hiding (App.tsx l1648-1654 + useIdleCursorHide): the chrome-tied
    // lane needs auto-hide mode + chrome hidden; the idle lane is its own
    // clock. Both player-view only. Click-through does not exist yet.
    let cursor_hidden = matches!(s.nav, NavSurface::Player) && {
        let now = s.capsule_now_ms();
        let chrome_lane = s.settings.player.auto_hide_cursor_with_chrome
            && matches!(s.chrome_hide.borrow().mode, folia_ui_rune::chromehide::ChromeVisibilityMode::AutoHide)
            && s.chrome_hidden_now();
        let mut idle = s.idle_cursor.borrow_mut();
        idle.step(now);
        let idle_lane = s.settings.player.hide_cursor_when_idle && idle.is_hidden();
        chrome_lane || idle_lane
    };
    let mut root = el().key("root")
        // Upstream micro-motion, app-wide default: hover colour changes run on
        // the standard easing cubic-bezier(0.4,0,0.2,1) over the 120ms fast
        // band (kit/motion.ts st-t-fast — transition-colors on every hoverable).
        // Inherited by every hover track in the subtree unless overridden.
        .hover_motion_within(
            rune::Curve::tween(0.12, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0)),
            rune::Curve::tween(0.12, rune::Easing::cubic(0.4, 0.0, 0.2, 1.0)),
        )
        .w_full()
        .h_full()
        .fill(rune::Color { r, g, b, a: 1.0 })
        .cursor(if cursor_hidden { rune::el::Cursor::Hidden } else { rune::el::Cursor::Default })
        // Track the laid-out window content size and the backing scale for
        // the surfaces that size themselves off the viewport (the collection
        // wall reads canvas bounds in production — same value, same timing).
        .on_layout_tx(|s: &mut AppState, rect: [f32; 4], tx: &mut rune::Tx| {
            if std::env::var("FOLIA_BISECT").unwrap_or_default().contains("nolw") { return; }
            s.collection.viewport = (rect[2], rect[3]);
            s.collection.scale = tx.scale();
            s.bottom_layout = folia_ui_rune::playerbar::resolve_bottom_layout(rect[2] as f64, Some(s.bottom_layout));
        })
        // Chrome auto-hide: any pointer motion in the window is activity
        // (handleMouseMove upstream); leaving the window hides fast (300ms).
        .on_pointer_move_local(|s: &mut AppState, event: rune::PointerEvent, tx: &mut rune::Tx| {
            s.pointer_moved(event.x as f64, event.y as f64);
            let now = s.capsule_now_ms();
            let mut machine = s.chrome_hide.borrow_mut();
            machine.pointer_activity(now);
            if let Some(deadline) = machine.next_deadline() {
                tx.wake_after(std::time::Duration::from_millis(deadline.saturating_sub(now)));
            }
            drop(machine);
            // The cursor's own idle clock rides the same motion stream.
            let mut idle = s.idle_cursor.borrow_mut();
            idle.activity(now);
            if let Some(deadline) = idle.next_deadline() {
                tx.wake_after(std::time::Duration::from_millis(deadline.saturating_sub(now)));
            }
        })
        .on_hover_change(|s: &mut AppState, inside: bool, tx: &mut rune::Tx| {
            if !inside {
                s.pointer_left();
                let now = s.capsule_now_ms();
                let mut machine = s.chrome_hide.borrow_mut();
                machine.pointer_left_window(now);
                if let Some(deadline) = machine.next_deadline() {
                    tx.wake_after(std::time::Duration::from_millis(deadline.saturating_sub(now)));
                }
            }
        })
        // Held-pointer bookkeeping for both hide clocks. Presses that land on
        // child controls never reach the root — same routing as upstream's
        // window listeners minus the chrome-covered presses, where hiding is
        // irrelevant anyway since the pointer is interacting with the chrome.
        .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
            let now = s.capsule_now_ms();
            match drag.phase {
                rune::el::Phase::Down => {
                    s.chrome_hide.borrow_mut().pointer_down(now);
                    s.idle_cursor.borrow_mut().pointer_down();
                }
                rune::el::Phase::Up => {
                    s.chrome_hide.borrow_mut().pointer_up(now);
                    s.idle_cursor.borrow_mut().pointer_up(now);
                }
                rune::el::Phase::Move => {}
            }
        })
        // Wheel motion is activity for both clocks upstream.
        .on_wheel(|s: &mut AppState, _event: rune::WheelEvent, tx: &mut rune::Tx| {
            let now = s.capsule_now_ms();
            s.chrome_hide.borrow_mut().pointer_activity(now);
            let mut idle = s.idle_cursor.borrow_mut();
            idle.activity(now);
            if let Some(deadline) = idle.next_deadline() {
                tx.wake_after(std::time::Duration::from_millis(deadline.saturating_sub(now)));
            }
            false
        })
        // The animated background sits at the very bottom of painter order —
        // upstream renders it behind the lyric page and the visualizer style.
        // The latent producer paints only when the mode resolves to latent
        // (the upstream default); other modes' producers are pending slices.
        .child(el().key("background").effect(MARK_LATENT).absolute(0.0, 0.0).w_full().h_full());
    if std::env::var("FOLIA_BISECT").unwrap_or_default().contains("nobg") {
        return el().key("root").w_full().h_full();
    }
    if std::env::var("FOLIA_BISECT").unwrap_or_default().contains("bare") {
        return root;
    }
    // Native subset of upstream's URL iframe background: direct images cover the window and the
    // upstream black readability veil rides above them. Ordinary webpages remain transparent here
    // because rune has no DOM/webview surface; only the veil still follows the upstream structure.
    if folia_visualizer::Background::resolve(s.settings.appearance.stored_background_mode()) == folia_visualizer::Background::Url
        && matches!(s.nav, NavSurface::Player)
    {
        if let Some(image) = s.images.as_ref().and_then(|cache| {
            s.url_background.image(&s.settings, cache, s.collection.scale.max(1.0))
        }) {
            root = root.child(
                el().key("url_background_image").absolute(0.0, 0.0).w_full().h_full().pixels_fit(image.pixels(), rune::SurfaceFit::Fill),
            );
        }
        if crate::url_background_host::selected_item(&s.settings).is_some() {
            root = root.child(
                el().key("url_background_veil")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .gradient(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.15 }, rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.35 }),
            );
        }
    }
    root = root
        // The cinema hall sits below the lyric surface in painter order —
        // its screen is a see-through hole. The slot exists whenever the scene
        // is selected; the producer paints nothing otherwise.
        .child(el().key("cinema").effect(MARK_CINEMA).absolute(0.0, 0.0).w_full().h_full()
            // Drag to look — sceneSignals.ts trackLook: a press on the scene
            // that moves past 5px turns the head. The machine lives on the
            // state; the cinema element sits below everything, so presses that
            // land on the capsule or settings never reach it — exactly how the
            // upstream root listener never sees presses on the player chrome.
            .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
                match drag.phase {
                    rune::el::Phase::Down => s.look_tracker.press(),
                    rune::el::Phase::Move => {
                        s.look_tracker.drag(drag.dx as f64, drag.dy as f64);
                    }
                    rune::el::Phase::Up => {
                        s.look_tracker.end();
                    }
                }
            }))
        // The visualizer fills the window. Everything else stacks above it.
        // While the cinema scene is selected it replaces the lyric page
        // upstream; the lyric projection into the screen quad is the pending
        // placement slice, so the full-window slot unmounts in the interim —
        // the honest degradation over a double render.
        // The slot stays mounted while the cinema scene is active: the
        // producer reads the surface channel and either warps its content
        // onto the screen quad or hides it (shutter closed) — upstream's
        // surface box never unmounts either, it is only visibility-hidden.
        .child(el().key("visualizer").effect(MARK_VISUALIZER).absolute(0.0, 0.0).w_full().h_full()
            // visualizer-comes-up (index.css): opacity 0→1 over 350ms ease-in-out
            // once on mount — the exact upstream entrance curve.
            .transition_motion(
                rune::Curve::tween(0.35, rune::Easing::EASE_IN_OUT),
                rune::Curve::tween(0.24, rune::Easing::EASE_OUT),
            ))
        // The lyric surface: karaoke text above the visualizer, below the
        // capsule — upstream's lyric page stacking. Cinema mode unmounts it
        // with the visualizer (the quad composite is the pending slice).
        .child(el().key("karaoke").effect(folia_text_rune::producer::MARK_KARAOKE).absolute(0.0, 0.0).w_full().h_full());
    // Upstream AppShell: titlebar reveal strip, optional player-header blur
    // backdrop, caption controls side/fullscreen visibility.
    if !s.settings.desktop.wallpaper_mode {
        if s.titlebar_backdrop_visible() {
            let bg = s.config.theme.background;
            let luminance = 0.2126 * bg.r as f32 + 0.7152 * bg.g as f32 + 0.0722 * bg.b as f32;
            let fill = if luminance > 127.5 {
                Color { r: 1.0, g: 1.0, b: 1.0, a: 0.65 }
            } else {
                Color { r: 0.0, g: 0.0, b: 0.0, a: 0.40 }
            };
            root = root.child(
                el().key("titlebar_backdrop")
                    .absolute(0.0, 0.0)
                    .w_full()
                    .h(TITLEBAR_HEIGHT)
                    .fill(fill)
                    .backdrop_blur(12.0),
            );
        }
        root = root.child(window::shell_titlebar_with::<AppState>(
            "Folia",
            TITLEBAR_HEIGHT,
            cx.is_maximized(),
            window::TitlebarOptions { ..titlebar_options(s) },
        ));
    }
    // Later: gear buttons and navigation chrome.
    root = root.child(settings_gear()).child(workbench_gear()).child(nav_library());
    if s.player_back_button_visible() {
        let top = s.player_back_button_top();
        root = root.child(
            el().key("player_back_button")
                .pin(Some(top), None, None, Some(24.0))
                .size(40.0, 40.0)
                .radius(999.0)
                .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.2 })
                .backdrop_blur(12.0)
                .center()
                .child(
                    rune::text("\u{2039}")
                        .font(rune::TextStyle::new(20.0, 500.0))
                        .color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 }),
                )
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.open_collection()),
        );
    }
    // The collection is a navigation surface, not an overlay: it replaces
    // the player chrome below the titlebar but stays above the visualizer
    // slot in painter order — the wall's paper covers the window.
    let handoff = s.wall_handoff.as_ref();
    let handoff_to_lattice = handoff
        .map(|h| h.direction == folia_ui_rune::wall_handoff::WallHandoffDirection::ToLattice)
        .unwrap_or(false);
    let handoff_from_lattice = handoff
        .map(|h| h.direction == folia_ui_rune::wall_handoff::WallHandoffDirection::FromLattice)
        .unwrap_or(false);
    // keepsHome/keepsLattice (wallHandoffPresentation): the leaving surface
    // stays mounted and fully shown for the session; the entering one
    // cross-fades over it.
    let show_collection = matches!(s.nav, NavSurface::Collection) || handoff_to_lattice;
    if show_collection {
        let suite = folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&s.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais);
        match suite {
            folia_ui_rune::bravais::LibrarySuiteId::Bravais => {
                root = root.child(folia_ui_rune::bravais_view::bravais_screen::<AppState>("bravais", s));
            }
            folia_ui_rune::bravais::LibrarySuiteId::Grid => {
                // `el` flows non-absolute children horizontally; pin the
                // navigation surface over the window instead of after the chrome.
                root = root.child(collection_screen::<AppState>("collection", s).absolute(0.0, 0.0));
            }
            folia_ui_rune::bravais::LibrarySuiteId::Tui => {
                root = root.child(crate::tui_suite::tui_screen(s));
            }
        }
    }
    if !s.scratchpad_open {
        let viewport = s.collection.viewport;
        root = root.child(crate::scratchpad_ui::scratchpad_edge_handle(s, (viewport.0 as f64, viewport.1 as f64)));
    }
    if s.scratchpad_open {
        let viewport = s.collection.viewport;
        if s.scratchpad_expanded {
            root = root.child(crate::scratchpad_ui::scratchpad_sheet(s, (viewport.0 as f64, viewport.1 as f64)));
        } else {
            root = root.child(crate::scratchpad_ui::scratchpad_drawer(s, (viewport.0 as f64, viewport.1 as f64)));
        }
    }

    // The player panel (upstream UnifiedPanel): player-view only — the round
    // handle always, the glass panel while open. The measured-height unfold
    // motion, obstacle registration and the slide-left-to-palette drag are the
    // shell-boundary contract in REPORT.md.
    if matches!(s.nav, NavSurface::Player) {
        let viewport = s.collection.viewport;
        let vp = (viewport.0 as f64, viewport.1 as f64);
        root = root.child(crate::player_panel_ui::panel_handle(s, vp));
        if s.player_panel_open {
            root = root.child(crate::player_panel_ui::player_panel(s, vp));
        }
    }

    // The stage-session empty card (upstream StageSessionEmptyState): while
    // the player follows an external stage that has nothing playing yet, a
    // centered glass card names the source and what it is waiting for.
    // now-playing keeps reporting an empty session even once an entry is
    // active, so its card stays up where every other source hides.
    if matches!(s.nav, NavSurface::Player) && s.active_playback_context == "stage" && s.playback.current().is_none() {
        let source = s.settings.stage.stage_mode_source();
        let entry_active = match source {
            "stage-api" => s.stage_host.stage_api_snapshot.as_ref().and_then(|snap| snap.active_entry_kind.as_deref()).is_some(),
            "playercap" => s.stage_host.player_cap_session.clock.duration_sec > 0.0,
            _ => false,
        };
        if !entry_active || source == "now-playing" {
            use folia_ui_rune::capsule::CapsuleHost;
            let daylight = s.capsule_is_daylight();
            let ink = if daylight { rune::Color { r: 0.16, g: 0.16, b: 0.2, a: 1.0 } } else { rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } };
            let label = match source {
                "now-playing" => "STAGE · NOW PLAYING",
                "playercap" => "STAGE · NEXUS PLAYERCAP",
                _ => "STAGE · STAGE API",
            };
            let detail_key = if source == "playercap" {
                if s.stage_host.player_cap_connection == folia_stage::SourceConnectionStatus::Connected { "options.playerCapWaitingLyrics" } else { "options.playerCapConnecting" }
            } else if source == "now-playing" {
                if s.stage_host.now_playing_connection == folia_stage::SourceConnectionStatus::Error { "options.stageConnectionError" } else { "options.stageNotRunning" }
            } else {
                "options.enableStageModeDesc"
            };
            // text-xs uppercase tracking-[0.22em] opacity-50: 12px all-caps,
            // letter-spacing 2.64px at 12px, half-opacity ink.
            let mut label_style = rune::TextStyle::new(12.0, 400.0);
            label_style.tracking = 2.64;
            let viewport = s.collection.viewport;
            let card = rune::col()
                .key("stage_empty_card")
                .w(448.0_f32.min(viewport.0 - 48.0))
                .radius(24.0)
                .backdrop_blur(12.0)
                .fill(if daylight { rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.5 } } else { rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.3 } })
                .border(1.0, if daylight { rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.1 } } else { rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.1 } })
                .padding(20.0)
                .gap(10.0)
                .child(el().key("stage_empty_label_row").w_full().center().child(
                    rune::text(label).font(label_style).color(rune::Color { a: 0.5, ..ink })))
                .child(el().key("stage_empty_title_row").w_full().center().child(
                    rune::text(s.i18n.t("options.stageSessionEmpty")).font(rune::TextStyle::new(24.0, 600.0)).color(ink)))
                .child(el().key("stage_empty_detail_row").w_full().center().child(
                    rune::text(s.i18n.t(detail_key)).font(rune::TextStyle::new(14.0, 400.0)).color(rune::Color { a: 0.7, ..ink })));
            // pointer-events-none upstream: no handlers anywhere on the card.
            root = root.child(
                el().key("stage_empty_overlay")
                    .absolute(0.0, 0.0)
                    .w(viewport.0)
                    .h(viewport.1)
                    .center()
                    .child(card));
        }
    }

    // The grid inline filter box (upstream grid filter view): opens from the
    // search disc or Ctrl+F on the collection grid / TUI suite. The input
    // writes the stripped query live; `--play`/`--add` act on Enter.
    if matches!(s.nav, NavSurface::Collection)
        && matches!(
            folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&s.settings.home.library_suite)
                .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais),
            folia_ui_rune::bravais::LibrarySuiteId::Grid | folia_ui_rune::bravais::LibrarySuiteId::Tui
        )
        && (s.collection.filter_editing || !s.collection.filter_edit.text.is_empty())
    {
        let mut input = rune::text_input(&s.collection.filter_edit, rune::TextStyle::new(13.0, 400.0))
            .key("collection_filter_input")
            .single_line()
            .h(30.0)
            .padding(6.0)
            .radius(8.0)
            .fill(rune::Color { r: 0.10, g: 0.10, b: 0.12, a: 0.85 })
            .color(rune::Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 })
            .on_edit(|s: &mut AppState| &mut s.collection.filter_edit)
            .on_input_change(|s: &mut AppState, _tx: &mut rune::Tx| s.collection_filter_changed())
            .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx| s.collection_filter_key(ev, tx));
        if s.collection.filter_editing {
            input = input.autofocus();
        }
        root = root.child(
            el().key("collection_filter_box")
                .pin(Some(TITLEBAR_HEIGHT + 8.0), None, None, Some(24.0))
                .w(360.0)
                .h(40.0)
                .radius(12.0)
                .fill(rune::Color { r: 0.08, g: 0.08, b: 0.10, a: 0.92 })
                .backdrop_blur(12.0)
                .padding(5.0)
                .child(input),
        );
    }

    // The song-note pin popup (SongNotePinHost): one small input floating
    // above the capsule. Enter saves with text, Escape leaves the bare mark,
    // the cancel button drops everything — upstream semantics verbatim.
    if s.song_note_pin.is_some() {
        let pin_at = s.song_note_pin.as_ref().map(|pin| pin.at).unwrap_or(0.0);
        let viewport = s.collection.viewport;
        let input = rune::text_input(&s.song_note_pin.as_ref().unwrap().input, rune::TextStyle::new(12.5, 400.0))
            .key("song_note_pin_input")
            .single_line()
            .autofocus()
            .w(240.0)
            .padding(8.0)
            .radius(10.0)
            .fill(rune::Color { r: 0.12, g: 0.12, b: 0.14, a: 0.95 })
            .color(rune::Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 })
            .on_edit(|s: &mut AppState| &mut s.song_note_pin.as_mut().unwrap().input)
            .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
                if ev.key == rune::Key::Enter {
                    crate::song_notes_host::commit_song_note_pin(s);
                    return true;
                }
                if ev.key == rune::Key::Escape {
                    crate::song_notes_host::escape_song_note_pin(s);
                    return true;
                }
                false
            });
        let popup = rune::el()
            .key("song_note_pin_host")
            .absolute((viewport.0 / 2.0 - 130.0).max(8.0), (viewport.1 - 170.0).max(8.0))
            .child(
                rune::col()
                    .key("song_note_pin_box")
                    .gap(2.0)
                    .child(
                        rune::text(format!("📌 {}", folia_core::format_note_at(pin_at)))
                            .font(rune::TextStyle::new(10.5, 500.0))
                            .color(rune::Color { r: 0.9, g: 0.9, b: 0.92, a: 0.7 }),
                    )
                    .child(
                        rune::row()
                            .key("song_note_pin_actions")
                            .gap(4.0)
                            .child(input)
                            .child(
                                rune::el()
                                    .key("song_note_pin_cancel")
                                    .padding(6.0)
                                    .radius(8.0)
                                    .fill(rune::Color { r: 0.12, g: 0.12, b: 0.14, a: 0.95 })
                                    .child(
                                        rune::text("×")
                                            .font(rune::TextStyle::new(12.0, 500.0))
                                            .color(rune::Color { r: 0.9, g: 0.9, b: 0.92, a: 0.7 }),
                                    )
                                    .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                                        crate::song_notes_host::cancel_song_note_pin(s);
                                    }),
                            ),
                    ),
            );
        root = root.child(popup);
    }

    let show_lattice = matches!(s.nav, NavSurface::Lattice) || handoff_from_lattice;
    if show_lattice {
        let mut lattice_layer = folia_ui_rune::lattice::lattice_screen::<AppState>("lattice", s);
        if handoff.is_some() {
            lattice_layer = lattice_layer.opacity(s.wall_handoff_lattice_opacity.clamp(0.0, 1.0));
        }
        root = root.child(lattice_layer);
        let viewport = s.collection.viewport;
        root = root.child(crate::lattice_tools::lattice_tools_overlay(s, (viewport.0 as f64, viewport.1 as f64)));
        if let Some(panel) = crate::lattice_extras::lattice_extras_panel(s) {
            root = root.child(panel);
        }
    }
    // The picker and search overlays are surface-global upstream (AddToPlaylistHost
    // and the search workspace cover whatever page is open) — they render above
    // every nav surface, not only the lattice. Live verification catch: gated
    // inside the lattice branch they never appeared over the player.
    {
        let viewport = s.collection.viewport;
        if let Some(picker) = crate::add_picker::add_picker_overlay(s, (viewport.0 as f64, viewport.1 as f64)) {
            root = root.child(picker);
        }
        if let Some(playlists) = crate::playlist_host::playlist_host_overlay(s, (viewport.0 as f64, viewport.1 as f64)) {
            root = root.child(playlists);
        }
        if let Some(search) = crate::search_overlay::search_workspace_overlay(s, (viewport.0 as f64, viewport.1 as f64)) {
            root = root.child(search);
        }
        if let Some(signin) = crate::signin_overlay::signin_overlay(s, (viewport.0 as f64, viewport.1 as f64)) {
            root = root.child(signin);
        }
    }
    // Both layers are pointer-inert for the session (wallHandoffPresentation
    // active): one transparent shield absorbs every hit above both walls.
    if handoff.is_some() {
        let viewport = s.collection.viewport;
        root = root.child(
            el()
                .key("wall_handoff_shield")
                .absolute(0.0, 0.0)
                .w(viewport.0)
                .h(viewport.1)
                .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.01 })
                .on_press(|_s: &mut AppState, _tx: &mut rune::Tx| {}),
        );
    }
    // The morph flight carrier (CollectionMorphOverlay): portalled above the
    // pages it crosses, takes no input and blocks none.
    if let Some(carrier) = crate::morph_overlay::morph_overlay(s) {
        root = root.child(carrier);
    }

    // The floating player capsule: bottom-anchored above the visualizer on the
    // player surface (the collection surface replaces the player chrome). Pinned
    // to the bottom edge with natural height — upstream is content-driven, and the
    // island/quick rows growing upward never move the bottom rest position.
    // Positioning mode force-shows and force-expands the capsule, and its drag
    // repositions instead of acting — upstream `showExpanded = isPositioning || …`
    // and the inert-controls semantics (FloatingPlayerControls.tsx l339).
    let positioning = s.bar_positioning_active();
    // Upstream renders the capsule on every view (home/lattice/player) — the
    // tap on a non-player view is exactly how the user navigates to the player.
    // Positioning itself is player-view-only (the mode cancels off it).
    // Upstream scopes the auto-hide to the player view (`isHidden:
    // currentView === 'player' && isPlayerChromeHidden`) and the open slot
    // picker pins the chrome visible (`isChromeHidden && slotPicker === null`
    // — the picker's own layer must not fade with the bar). Positioning
    // overrides everything.
    let chrome_hidden = matches!(s.nav, NavSurface::Player)
        && s.chrome_hidden_now()
        && s.slot_picker.is_none();
    // Upstream `showsCapsule` (AppOverlays.tsx): on the lattice view the
    // capsule hides while the playing song's poster is visible on the wall —
    // the grown card IS the transport there. The flag is reported out of the
    // lattice view build each frame (one frame of lag, imperceptible).
    let lattice_carries_transport = matches!(s.nav, NavSurface::Lattice)
        && s.lattice.current_poster_visible.get();
    // hideControlBar truth: on the player view with the setting on, the whole
    // control bar returns null upstream — nothing renders, positioning included.
    let control_bar_hidden = matches!(s.nav, NavSurface::Player) && s.settings.player.hide_progress_bar;
    let bisect = std::env::var("FOLIA_BISECT").unwrap_or_default();
    if !bisect.contains("nocapsule") && !control_bar_hidden && !lattice_carries_transport && ((positioning && matches!(s.nav, NavSurface::Player)) || !chrome_hidden) {
        use folia_ui_rune::capsule::CapsuleHost;
        use folia_ui_rune::playerbar::BottomLayout;
        let (vw, _vh) = s.collection.viewport;
        let expanded = s.capsule_expanded() || positioning;
        let compact = s.bottom_layout == BottomLayout::Compact;
        let (left, width, bottom) = crate::capsule_host::capsule_horizontal(vw, expanded, compact, s.bar_offset_now(), matches!(s.nav, NavSurface::Collection));
        let capsule = if compact {
            folia_ui_rune::capsule::compact_capsule_view::<AppState>(s, "capsule")
        } else {
            folia_ui_rune::capsule::capsule_view::<AppState>(s, "capsule")
        };
        // Chrome hide/show: upstream animates opacity 0/1, y +24/0, scale 0.97/1
        // over 0.26s easeOut (FloatingPlayerControls.tsx l732-739 — a tween, not
        // the layout spring). rune's removal fades as it travels under kit_rules,
        // matching upstream's combined opacity lane; `initial={false}` upstream
        // only suppresses the very first entrance, which rune presence has no
        // equivalent of — documented one-time divergence.
        let hidden_transition = rune::Transition::offset(0.0, 24.0).combined(rune::Transition::scale(0.97));
        let tween = rune::Curve::tween(0.26, rune::Easing::EASE_OUT);
        // paddingBottom/marginBottom upstream: the pinned element is lowered by
        // the hitbox buffer and the trailing strip inside the hover region
        // fills the gap — hitbox extends below the capsule, visuals unmoved.
        let buffer = folia_ui_rune::capsule::CapsuleHost::capsule_hitbox_buffer(s);
        let pinned = capsule
            // Pinning both horizontal edges while the capsule content says
            // `w_full` over-constrains the absolutely positioned element and
            // lets it overflow the viewport; upstream has one explicit width.
            .pin(Some(left), None, None, Some(bottom - buffer))
            .w(width)
            .transition(hidden_transition)
            .transition_motion(tween, tween);
        root = root.child(pinned);

        if positioning {
            use rune::{el, text, col, row, Color, TextStyle};
            let vh = _vh;
            // The input-capturing overlay exactly over the capsule: topmost hit
            // testing makes every press land here, which is upstream's "the
            // capsule does not answer normal controls while positioning" — the
            // whole capsule is the drag handle. rune's dy is press-relative
            // travel, so origin-offset-minus-dy is the exact upstream formula
            // without tracking the origin pointer position separately.
            let capture = el()
                .key("bar_position_capture")
                .pin(Some(left), None, Some(vw - left - width), Some(bottom))
                .h(160.0)
                .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut rune::Tx| {
                    match drag.phase {
                        rune::el::Phase::Down => s.bar_position_drag_start(0.0),
                        rune::el::Phase::Move => {
                            let vh = s.collection.viewport.1 as f64;
                            let Some((_, Some((origin_offset, _)))) = s.bar_positioning else { return };
                            s.bar_live_offset = Some(folia_ui_rune::playerbar::clamp_player_bottom_bar_offset(
                                origin_offset - drag.dy as f64, vh));
                        }
                        rune::el::Phase::Up => s.bar_position_drag_end(),
                    }
                });
            root = root.child(capture);

            // The dashed frame: inset-x-4 (16px; the md 32px variant is the wide
            // breakpoint — compact uses 16), rounded-3xl, bottom BASE-12, height
            // maxOffset-BASE+24, accent color at 0.32 opacity (PlayerBottomBar-
            // Positioner.tsx). The accent is the documented white fallback until
            // the cover palette lands.
            use folia_ui_rune::playerbar::{PLAYER_BOTTOM_BAR_BASE_OFFSET_PX, resolve_player_bottom_bar_max_offset};
            let max_offset = resolve_player_bottom_bar_max_offset(vh as f64);
            let frame_bottom = (PLAYER_BOTTOM_BAR_BASE_OFFSET_PX - 12.0) as f32;
            let frame_height = (max_offset - PLAYER_BOTTOM_BAR_BASE_OFFSET_PX).max(0.0) as f32 + 24.0;
            let accent = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
            let frame = el()
                .key("bar_position_frame")
                .pin(Some(16.0), None, Some(16.0), Some(frame_bottom))
                .h(frame_height)
                .radius(24.0)
                .border(2.0, Color { a: 0.32, ..accent })
                .border_dash(6.0, 4.0);
            root = root.child(frame);

            // The chip: top-8 centered, hint + divider + reset/cancel/commit.
            // Glyphs are the same unicode approximation as the slot icons
            // (lucide needs the vector pipeline — documented divergence).
            let chip_button = |key: &'static str, glyph: &'static str, accent_filled: bool, f: fn(&mut AppState, &mut rune::Tx)| {
                el()
                    .key(key)
                    .w(28.0)
                    .h(28.0)
                    .radius(14.0)
                    .fill(if accent_filled { Color { a: 0.9, ..accent } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.0 } })
                    .center()
                    .child(text(glyph).font(TextStyle::new(13.0, 400.0)).color(
                        if accent_filled { Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 } }))
                    .on_press(f)
            };
            let chip = row()
                .key("bar_position_chip")
                .h(36.0)
                .radius(18.0)
                .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.6 })
                // Upstream bottom-bar chips: backdrop-blur-xl.
                .backdrop_blur(24.0)
                .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.15 })
                .padding(8.0)
                .gap(10.0)
                .items_center()
                .child(text("Drag the bar to reposition").font(TextStyle::new(13.0, 400.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.85 }))
                .child(el().key("bar_position_divider").w(1.0).h(16.0).fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.2 }))
                .child(chip_button("bar_position_reset", "\u{21BA}", false, |s: &mut AppState, _tx: &mut rune::Tx| {
                    s.bar_live_offset = Some(folia_ui_rune::playerbar::PLAYER_BOTTOM_BAR_BASE_OFFSET_PX);
                }))
                .child(chip_button("bar_position_cancel", "\u{2715}", false, |s: &mut AppState, _tx: &mut rune::Tx| {
                    s.cancel_bar_positioning();
                }))
                .child(chip_button("bar_position_commit", "\u{2713}", true, |s: &mut AppState, _tx: &mut rune::Tx| {
                    let vh = s.collection.viewport.1 as f64;
                    s.commit_bar_positioning(vh);
                }));
            let chip_centered = col().key("bar_position_chip_row").pin(Some(0.0), Some(32.0), Some(0.0), None).items_center().child(chip);
            root = root.child(chip_centered);
        }
    }
    // The now-playing card — upstream z-40: over the visualizer surface,
    // under the workbench/settings modals, the pickers, the ring and the
    // palette.
    if let Some(toast) = crate::now_playing::toast_overlay(s) {
        root = root.child(toast);
    }
    // The machi viewfinder bar — upstream z-30: over the visualizer surface,
    // under the workbench/settings modals.
    if let Some(bar) = crate::machi_camera_bar::machi_camera_bar_overlay(s) {
        root = root.child(bar);
    }
    if let Some(overlay) = workbench_overlay(s, cx) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings_overlay(s, cx) {
        root = root.child(overlay);
    }
    if let Some(overlay) = hifi_signal_overlay(s) {
        root = root.child(overlay);
    }
    // PlaybackEntryViewPrompt is a startup modal above the ordinary settings surfaces. Its
    // backdrop close is itself the answer handoff, matching upstream.
    if let Some(overlay) = crate::sources_onboarding_ui::sources_onboarding_overlay(s, cx) {
        root = root.child(overlay);
    }
    // ThemeQuickEditorHost mounts after AppOverlays upstream. Both are Sheets at
    // the same z-index, so that DOM order is what puts the quick editor's panel
    // and hit region above the settings sheet it was opened from.
    if s.theme_editor_open {
        let viewport = s.collection.viewport;
        root = root.child(crate::theme_editor_ui::theme_editor_dialog(s, (viewport.0 as f64, viewport.1 as f64)));
    }
    if let Some(picker) = slot_picker_overlay(s) {
        root = root.child(picker);
    }
    // The transition ring draws over whatever the listener is looking at —
    // upstream z-[170], above the settings modal, under the palette.
    if let Some(ring) = crate::transition_cue::transition_ring_overlay(s) {
        root = root.child(ring);
    }
    // The lyric match window — upstream renders above the sheets, below the toast
    // stack and the palette.
    {
        let viewport = s.collection.viewport;
        if let Some(dialog) = crate::lyric_match_ui::lyric_match_overlay(s, (viewport.0 as f64, viewport.1 as f64)) {
            root = root.child(dialog);
        }
    }
    // Upstream AppDialogs' status toast stack is z-[210], above ordinary dialogs and
    // the z-[170] transition ring, below the command palette.
    if let Some(status) = crate::status_toast::status_toast_overlay(s) {
        root = root.child(status);
    }
    // The command palette sits above everything — upstream renders it at the
    // app root, over the settings modal too.
    if let Some(palette) = crate::palette_view::palette_overlay(s, cx) {
        root = root.child(palette);
    }
    if let Some(overlay) = crate::shortcuts_host::dev_debug_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::shortcuts_host::memory_monitor_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::shortcuts_host::ponder_hint_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::collection_ops::playlist_export_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::collection_ops::entity_editor_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::collection_ops::song_info_organizer_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::wallpaper_host::confirm_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::ponder_tour::ponder_tour_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::choice_picker::choice_picker_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::help_ui::help_modal_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::local_song_match::local_song_match_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::onboarding_ui::onboarding_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::recognition_ui::recognition_overlay(s) {
        root = root.child(overlay);
    }
    if let Some(overlay) = crate::update_ui::update_notice_overlay(s) {
        root = root.child(overlay);
    }
    if s.settings.remote.main_border {
        root = root.border(1.25, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.2 });
    }
    // Upstream dismisses the transition ring on any click at all, capture
    // phase. rune has no capture-phase press hook: a background press — one
    // no control consumed — is the closest cover, and button presses are
    // the documented gap (the ring still finishes its own clock).
    root.on_background_press(|s: &mut AppState, _tx: &mut rune::Tx| {
        crate::transition_cue::dismiss(s);
    })
}


// --- The slot customization picker (PlayerControlSlotPicker.tsx): a floating
// panel anchored above the slot button, 296 wide viewport-clamped, a 4-column
// grid of every action. Scrim press or selection closes it.

/// `PICKER_WIDTH_PX` / `VIEWPORT_MARGIN_PX` / `ANCHOR_GAP_PX` upstream.
const PICKER_WIDTH: f32 = 296.0;
const PICKER_MARGIN: f32 = 8.0;
const PICKER_GAP: f32 = 12.0;

fn slot_label_key(action: folia_ui_rune::slots::SlotAction) -> &'static str {
    use folia_ui_rune::slots::SlotAction::*;
    match action {
        Loop => "options.playerControlSlotAction_loop",
        Prev => "options.playerControlSlotAction_prev",
        Next => "options.playerControlSlotAction_next",
        Shuffle => "options.playerControlSlotAction_shuffle",
        Like => "options.playerControlSlotAction_like",
        LyricsTimeline => "options.playerControlSlotAction_lyricsTimeline",
        Volume => "options.playerControlSlotAction_volume",
        Queue => "options.playerControlSlotAction_queue",
        SongWall => "options.playerControlSlotAction_songWall",
        SleepTimer => "options.playerControlSlotAction_sleepTimer",
        Locate => "options.playerControlSlotAction_locate",
        MarkMoment => "options.playerControlSlotAction_markMoment",
        AddToPlaylist => "options.playerControlSlotAction_addToPlaylist",
        Subtitles => "options.playerControlSlotAction_subtitles",
        LyricStyle => "options.playerControlSlotAction_lyricStyle",
    }
}

fn slot_picker_overlay(s: &AppState) -> Option<El> {
    use folia_ui_rune::slots::SlotAction;
    use rune::{TextStyle, col, row, text};
    let primary_side = s.slot_picker?;
    let anchor = s.slot_rects[primary_side as usize]?;
    let (vw, vh) = s.collection.viewport;
    if vw <= 0.0 || vh <= 0.0 {
        return None;
    }
    let width = PICKER_WIDTH.min(vw - 2.0 * PICKER_MARGIN);
    let anchor_cx = anchor[0] + anchor[2] / 2.0;
    let mut left = anchor_cx - width / 2.0;
    left = left.max(PICKER_MARGIN).min(vw - width - PICKER_MARGIN).max(PICKER_MARGIN);
    // bottom = vh - anchorRect.top + gap — anchored to the button's TOP edge.
    let bottom = vh - anchor[1] + PICKER_GAP;

    use folia_ui_rune::capsule::CapsuleHost;
    let primary_color = s.capsule_primary();
    let secondary_color = s.capsule_secondary();
    let loop_mode = s.capsule_slot_context().loop_mode;
    let layout = s.control_layout();
    let current = if primary_side { layout.primary } else { layout.secondary };
    let other = if primary_side { layout.secondary } else { layout.primary };

    let mut grid = col().key("picker_grid").w_full().gap(4.0);
    let all = folia_ui_rune::slots::PLAYER_CONTROL_SLOT_OPTIONS;
    let mut row_i = 0usize;
    while row_i * 4 < all.len() {
        let mut line = row().key(Box::leak(format!("picker_row{row_i}").into_boxed_str()) as &'static str).w_full().gap(4.0);
        for col_i in 0..4 {
            let idx = row_i * 4 + col_i;
            if idx >= all.len() { break; }
            let action = all[idx];
            let is_current = action == current;
            let is_other = action == other;
            let key: &'static str = Box::leak(format!("picker_opt{idx}").into_boxed_str());
            let label = s.i18n.t(slot_label_key(action));
            let glyph = folia_ui_rune::slots::glyph_of(action, loop_mode);
            let wash = if is_current {
                rune::Color { a: 0.12 * primary_color.a, ..primary_color }
            } else {
                rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
            };
            // Upstream's swap hint: occupying the other slot means selecting
            // swaps the two — a small swap glyph marks it.
            let caption = if is_other { format!("\u{21C4} {label}") } else { label.to_string() };
            let cell = el()
                .key(key)
                .grow(1.0)
                .radius(16.0)
                .fill(wash)
                .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                    s.capsule_slot_pick(action, tx);
                })
                .child(
                    col().key(Box::leak(format!("picker_opt{idx}_col").into_boxed_str()) as &'static str)
                        .w_full()
                        .items_center()
                        .gap(4.0)
                        .child(
                            el().key(Box::leak(format!("picker_opt{idx}_pad").into_boxed_str()) as &'static str)
                                .w_full()
                                .items_center()
                                .child(
                                    text(glyph).font(TextStyle::new(18.0, 400.0))
                                        .color(rune::Color { a: if is_current { primary_color.a } else { 0.7 * primary_color.a }, ..primary_color }),
                                ),
                        )
                        .child(
                            text(caption).font(TextStyle::new(10.0, 400.0))
                                .color(rune::Color { a: 0.7 * secondary_color.a, ..secondary_color }),
                        ),
                );
            line = line.child(cell);
        }
        grid = grid.child(line);
        row_i += 1;
    }

    let header = text(if primary_side {
        s.i18n.t("options.playerControlSlotPrimary")
    } else {
        s.i18n.t("options.playerControlSlotSecondary")
    })
    .font(TextStyle::new(11.0, 500.0))
    .color(rune::Color { a: 0.55 * secondary_color.a, ..secondary_color });

    let panel = col()
        .key("slot_picker")
        .w(width)
        .pin(Some(left), None, None, Some(bottom))
        .gap(8.0)
        .child(
            col().key("slot_picker_inner")
                .w_full()
                .radius(20.0)
                // capsuleGlass.ts: the floating surfaces share the expanded
                // capsule's fill; the edge is panelEdgeColor — white 0.09 dark /
                // black 0.06 daylight. backdrop-blur-xl documented pending.
                .fill(if s.capsule_is_daylight() {
                    rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 }
                } else {
                    rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.4 }
                })
                // capsuleGlassClass: backdrop-blur-xl = blur(24px) — the CSS
                // parameter is the gaussian sigma.
                .backdrop_blur(24.0)
                .border(1.0, if s.capsule_is_daylight() {
                    rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.06 }
                } else {
                    rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 }
                })
                .gap(8.0)
                .child(el().key("picker_pad_top").h(8.0))
                .child(el().key("picker_head").w_full().child(el().key("picker_head_in").w_full().child(header)))
                .child(grid)
                .child(el().key("picker_pad_bottom").h(8.0)),
        );
    // Upstream's entrance: opacity 0 / y+8 / scale 0.97 over 0.16s easeOut.
    let enter = rune::Transition::offset(0.0, 8.0).combined(rune::Transition::scale(0.97));
    let tween = rune::Curve::tween(0.16, rune::Easing::EASE_OUT);
    let panel = panel.transition(enter).transition_motion(tween, tween);

    let scrim = el()
        .key("slot_picker_scrim")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
            s.capsule_slot_picker_close();
        });
    Some(col().key("slot_picker_layer").child(scrim).child(panel))
}

/// Skeleton navigation chrome: the same temporary titlebar idiom as the
/// gear buttons, opening the collection surface. Dies with them when the
/// real navigation bar lands.
fn nav_library() -> El {
    use rune::{TextStyle, col, row, text};
    let srgba = |hex: u32, a: f32| {
        let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
        rune::Color { r: ch(16), g: ch(8), b: ch(0), a }
    };
    el().key("nav_library")
        .w(46.0)
        .h(TITLEBAR_HEIGHT)
        .center()
        .absolute(92.0, 0.0)
        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
            s.open_collection();
        })
        .child(text("grid").font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.7)))
}
