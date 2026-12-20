//! Global key routing for the command palette — upstream keyboardTargets.ts
//! and the listener half of useCommandPalette. The hook is the app-level key
//! capture, so it runs before any widget: it must return false for anything
//! the focused input still owns (typed text while the palette is open edits
//! the query through the normal focus path).

use crate::palette::{self, PaletteCommandId};
use crate::state::AppState;

/// Returns true when the key is consumed. Mirrors upstream:
/// - Ctrl+K toggles the palette from anywhere (isCommandPaletteShortcut —
///   primary modifier, no secondary/alt/shift);
/// - with the palette open, Escape closes (input mode first, then the
///   palette), arrows move the highlight, Enter activates;
/// - everything else falls through so the query input receives its text.
use folia_ui_rune::lattice::LatticeScreen as _;

/// Canvas Delete / Backspace share the selection removal (upstream
/// ScratchpadCanvas handles both keys).
pub fn canvas_delete_shortcut(ev: &rune::KeyEvent) -> bool {
    matches!(ev.key, rune::Key::Delete | rune::Key::Backspace)
}

pub fn handle_key(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    // The transition ring gets out of the way of whatever the listener is
    // about to do — upstream's capture-phase keydown dismissal, never
    // consuming the key itself.
    crate::transition_cue::dismiss(state);
    // Modal key captures own the next key before any sheet-level Escape
    // ordering. In particular, Escape cancels the capture instead of closing
    // the settings sheet underneath it.
    if state.capturing_hotkey.is_some() {
        state.capture_hotkey_key(ev);
        return true;
    }
    if state.capturing_shortcut_letter {
        state.capture_shortcut_letter_key(ev);
        return true;
    }
    if state.wallpaper_confirm_open && ev.key == rune::Key::Escape {
        state.cancel_wallpaper_mode();
        return true;
    }
    if state.ponder_tour.open && ev.key == rune::Key::Escape {
        state.close_ponder_tour();
        return true;
    }
    if state.choice_picker.open.is_some() && ev.key == rune::Key::Escape {
        state.close_choice_picker();
        return true;
    }
    if state.help_modal.open && ev.key == rune::Key::Escape {
        state.close_help_modal();
        return true;
    }
    if state.local_song_match.is_some() && ev.key == rune::Key::Escape {
        state.close_local_song_match_dialog();
        return true;
    }
    if state.onboarding_prompt.is_some() && ev.key == rune::Key::Escape {
        state.dismiss_onboarding_prompt();
        return true;
    }
    if state.recognition.open && ev.key == rune::Key::Escape {
        state.close_recognition();
        return true;
    }
    // The Ponder page-hint layer takes every unmodified key while open
    // (upstream usePonderSessionKeys capture: ctrl/alt/meta and Tab pass).
    if state.ponder_hint_open && !ev.mods.ctrl && !ev.mods.logo && !ev.mods.alt && ev.key != rune::Key::Tab {
        if ev.key == rune::Key::Escape {
            state.close_ponder_hint();
        }
        return true;
    }
    // Alt+Shift+D / Alt+Shift+M toggle the developer overlay and the memory
    // monitor window (usePlaybackInteractionBridge, capture-phase before
    // sheet guards).
    if ev.mods.alt && ev.mods.shift && !ev.mods.ctrl && !ev.mods.logo {
        if let rune::Key::Text(text) = &ev.key {
            if text.eq_ignore_ascii_case("d") {
                state.toggle_dev_debug_overlay();
                return true;
            }
            if text.eq_ignore_ascii_case("m") {
                state.toggle_memory_monitor_overlay();
                return true;
            }
        }
    }
    if (state.dev_debug_overlay_open || state.memory_monitor_overlay_open) && ev.key == rune::Key::Escape {
        if state.dev_debug_overlay_open {
            state.close_dev_debug_overlay();
        }
        if state.memory_monitor_overlay_open {
            state.close_memory_monitor_overlay();
        }
        return true;
    }
    // Sheet dialogs close on Escape upstream. The theme editor is above the
    // settings sheet, so it eats the key before the scratchpad's own two-level
    // close order.
    // The lyric match window sits over the sheets (upstream overAllLayers for the
    // playing song's window): Escape closes it, Enter in the search box submits —
    // everything else falls through so the input receives its text.
    if state.lyric_match.is_some() {
        if ev.key == rune::Key::Escape {
            state.close_lyric_match();
            return true;
        }
        if ev.key == rune::Key::Enter {
            state.lyric_match_forget_misses();
            state.kick_lyric_match_search(false);
            return true;
        }
    }
    // The palette is above sheet overlays: Escape must close an ordinary open
    // palette before a background sheet (playlist host, settings, theme editor)
    // consumes it. Argument/execute modes keep their own palette handling below.
    if state.palette.open
        && ev.key == rune::Key::Escape
        && state.palette.input_command.is_none()
        && !state.palette.execute_mode
    {
        state.palette.close();
        return true;
    }
    if state.playlist_host.is_some() && ev.key == rune::Key::Escape {
        let host = state.playlist_host.as_ref();
        if host.is_some_and(|host| host.creating) {
            state.playlist_host_cancel_create();
        } else if host.is_some_and(|host| host.renaming.is_some()) {
            state.playlist_host_cancel_rename();
        } else if host.is_some_and(|host| host.deleting.is_some()) {
            state.playlist_host_cancel_delete();
        } else if host.is_some_and(|host| host.selected.is_some()) {
            state.playlist_host_back();
        } else {
            state.close_playlist_host();
        }
        return true;
    }
    if state.theme_editor_open && ev.key == rune::Key::Escape {
        state.theme_editor_close();
        state.theme_editor_draft = None;
        return true;
    }
    // Settings is the next z-200 Sheet under the quick editor; while it is
    // open it sits above the z-95 scratchpad, so it eats Escape first.
    if state.settings_open.is_some() && ev.key == rune::Key::Escape {
        state.close_settings();
        return true;
    }
    // The scratchpad eats Escape before anything else while open: the
    // expanded sheet collapses back into the drawer first, then the drawer
    // itself closes — upstream's two-level Escape.
    // Canvas keyboard semantics (ScratchpadCanvas): Ctrl+A selects the
    // whole canvas, Delete hands the selection to the tab's delete.
    if state.scratchpad_open && state.scratchpad_expanded {
        if matches!(&ev.key, rune::Key::Text(text) if text.eq_ignore_ascii_case("a")) && (ev.mods.ctrl || ev.mods.logo) {
            crate::scratchpad_ui::canvas_select_all(state);
            return true;
        }
        if canvas_delete_shortcut(ev) && !state.canvas_selection.is_empty() {
            crate::scratchpad_ui::canvas_delete_selection(state);
            return true;
        }
    }
    if state.scratchpad_open && ev.key == rune::Key::Escape {
        // Upstream order inside the canvas: selection clears first, then
        // the sheet collapses, then the drawer closes.
        if state.scratchpad_expanded && !state.canvas_selection.is_empty() {
            state.canvas_selection.clear();
            state.canvas_anchor = None;
        } else if state.scratchpad_expanded {
            state.scratchpad_set_expanded(false);
        } else {
            state.scratchpad_set_open(false);
        }
        return true;
    }
    // Card positioning mode eats its keys capture-phase — upstream's
    // window keydown listener with stopImmediatePropagation: Escape cancels
    // the session, arrows fine-tune (shift ×10), and while it runs nothing
    // else sees them.
    if state.toast_positioning {
        match &ev.key {
            rune::Key::Escape => {
                state.cancel_toast_positioning();
                return true;
            }
            rune::Key::Left | rune::Key::Right | rune::Key::Up | rune::Key::Down => {
                let step = if ev.mods.shift { 10.0 } else { 1.0 };
                let (vw, vh) = state.collection.viewport;
                let viewport = crate::now_playing::CardViewport {
                    width: vw as f64,
                    height: vh as f64,
                    card_width: crate::now_playing::CARD_WIDTH_PX,
                    card_height: crate::now_playing::CARD_HEIGHT_PX,
                };
                let (mut x, mut y) = crate::now_playing::resolve_card_point(
                    state.toast_draft,
                    viewport,
                    crate::now_playing::CARD_DEFAULT_BOTTOM_PX,
                );
                match ev.key {
                    rune::Key::Left => x -= step,
                    rune::Key::Right => x += step,
                    rune::Key::Up => y -= step,
                    rune::Key::Down => y += step,
                    _ => {}
                }
                state.update_toast_position(x, y);
                return true;
            }
            _ => {}
        }
    }
    // Hardware media keys route to the transport regardless of palette
    // state — upstream's useElectronPlaybackBridge/mediaSession handlers
    // are global too. Play/Pause toggles; the dedicated keys are directional.
    if let rune::Key::Media(media) = &ev.key {
        match media {
            rune::MediaKey::PlayPause => {
                if state.playback.status().state == folia_player::PlayerState::Playing {
                    state.pause_playback();
                } else {
                    state.resume_playback();
                }
                return true;
            }
            rune::MediaKey::Play => {
                state.resume_playback();
                return true;
            }
            rune::MediaKey::Pause => {
                state.pause_playback();
                return true;
            }
            rune::MediaKey::Next => {
                state.advance_queue(true);
                return true;
            }
            rune::MediaKey::Previous => {
                state.advance_queue(false);
                return true;
            }
            _ => return false,
        }
    }
    // The listener-defined custom shortcut — upstream customShortcut.ts:
    // Alt plus one letter runs its command from anywhere, going quiet when
    // the binding names nothing resolvable. Text entry keeps its keys
    // exactly as upstream's isTextEntryTarget guard.
    if ev.mods.alt && !ev.mods.ctrl && !ev.mods.shift && !tx.text_focused() {
        if let rune::Key::Text(text) = &ev.key {
            let letter = text.to_ascii_lowercase();
            if letter.len() == 1 && letter.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                let settings = &state.settings.interaction;
                if settings.custom_shortcut_letter == letter
                    && let Some(id) = palette::resolve_custom_shortcut(&letter, &settings.custom_shortcut_command)
                {
                    palette::execute(state, id, "");
                    return true;
                }
            }
        }
    }
    let ctrl_k = ev.is_command('k') && !ev.mods.shift && !ev.mods.alt;
    if ctrl_k {
        state.toggle_palette();
        return true;
    }
    // Ctrl/Cmd+G page hints (upstream usePagePonderShortcut's primary+G
    // chord; the port opens the page hint panel directly).
    if ev.is_command('g') && !ev.mods.shift && !ev.mods.alt && state.toggle_ponder_hint() {
        return true;
    }
    // Ctrl+J toggles the scratchpad drawer — upstream scratchpad-toggle's
    // openHotkey (jot). The drawer is non-modal; the hotkey works everywhere.
    if ev.is_command('j') && !ev.mods.shift && !ev.mods.alt {
        state.scratchpad_toggle_open();
        return true;
    }
    // Ctrl+P opens straight into the queue surface — upstream's openHotkey
    // on the queue command (their ctrl means the platform primary modifier).
    if ev.is_command('p') && !ev.mods.shift && !ev.mods.alt {
        state.palette.open = true;
        state.palette.execute_mode = false;
        state.palette.input_command = Some(PaletteCommandId::Queue);
        state.palette.query = rune::TextEdit::default();
        state.palette.active_index = 0;
        return true;
    }
    if !state.palette.open {
        // Upstream useCommandPalette's bare-S palette hotkey: S opens the
        // palette on playback surfaces; on the filtering wall it stays the
        // filter's character unless `grid_palette_hotkey` opts into the
        // palette. Checked before the grid's typing path so the setting wins.
        if bare_s_opens_palette(state, ev, tx.text_focused()) {
            state.palette.open_fresh();
            return true;
        }
        // Upstream filterViewCommand's Ctrl/Cmd+F openHotkey: opens whichever
        // filtering surface is active (the Bravais seam filter or the grid's
        // inline filter box).
        if ctrl_f_opens_filter(state, ev, tx.text_focused()) {
            state.open_active_filter_view(tx);
            return true;
        }
        // Upstream's bare openHotkey: `:` opens the palette straight into
        // execute mode from anywhere, yielding to text entry exactly like
        // the player keys do.
        if matches!(&ev.key, rune::Key::Text(t) if t == ":") && !ev.mods.ctrl && !ev.mods.alt && !tx.text_focused() {
            state.palette.open = true;
            state.palette.execute_mode = true;
            state.palette.execute_buffer.clear();
            return true;
        }
        if matches!(state.nav, crate::state::NavSurface::Lattice) {
            return lattice_keys(state, ev, tx);
        }
        // The bravais wall owns its keys when the collection surface shows
        // (upstream useBravaisKeyboard); keys it does not claim fall through
        // to the global player keys exactly like upstream's unhandled
        // actions escaping preventDefault.
        if matches!(state.nav, crate::state::NavSurface::Collection)
            && crate::bravais_keys::bravais_wall_keys(state, ev, tx)
        {
            return true;
        }
        return player_transport_keys(state, ev, tx);
    }
    // Execute mode owns every keystroke while active: the input is a key
    // buffer, and an exact shortcut fires without Enter — upstream's
    // useLiveQuery surface.
    if state.palette.execute_mode {
        return execute_mode_key(state, ev, tx);
    }
    // `:` with an empty query enters execute mode — the same bare hotkey,
    // checked before the character can land in the search box.
    if matches!(&ev.key, rune::Key::Text(t) if t == ":") && state.palette.query_text().is_empty() && state.palette.input_command.is_none() {
        state.palette.execute_mode = true;
        state.palette.execute_buffer.clear();
        return true;
    }
    match &ev.key {
        rune::Key::Escape => {
            if state.palette.input_command.take().is_some() {
                // Escape out of the argument phase returns to the command
                // list with the query intact — upstream backs up one level.
                state.palette.query = rune::TextEdit::default();
            } else {
                state.palette.close();
            }
            true
        }
        rune::Key::Enter => {
            activate(state, tx);
            true
        }
        rune::Key::Tab => {
            // The queue surface's completions are click-only upstream; the
            // keyboard-driven rune adaptation accepts the first one on Tab,
            // rewriting the input to the completion's replacement exactly as
            // upstream's onAcceptSuggestion does.
            if state.palette.input_command == Some(PaletteCommandId::Queue) {
                if let Some((_kind, _label, _count, _preferred, replacement)) =
                    palette::queue_suggestions(state).into_iter().next()
                {
                    state.palette.query = rune::TextEdit::new(replacement);
                    state.palette.active_index = 0;
                }
                true
            } else {
                false
            }
        }
        rune::Key::Down => {
            move_highlight(state, 1);
            true
        }
        rune::Key::Up => {
            move_highlight(state, -1);
            true
        }
        _ => false,
    }
}

/// Upstream filterViewCommand openHotkey: Ctrl/Cmd+F opens the filtering
/// surface's input. The Bravais collection wall is the port's filtering
/// surface; the player and lattice have no filter, and open sheets keep the
/// keyboard exactly like the other global hotkeys.
pub fn ctrl_f_opens_filter(state: &AppState, ev: &rune::KeyEvent, text_focused: bool) -> bool {
    if text_focused || !ev.is_command('f') || ev.mods.shift || ev.mods.alt {
        return false;
    }
    if state.settings_open.is_some()
        || state.theme_editor_open
        || state.lyric_match.is_some()
        || state.scratchpad_open
        || state.add_picker.is_some()
        || state.playlist_host.is_some()
        || state.interaction_picker.is_some()
        || state.sign_in.open
    {
        return false;
    }
    if !matches!(state.nav, crate::state::NavSurface::Collection) {
        return false;
    }
    // Filtering surfaces: the Bravais wall and the grid/TUI collection screen.
    matches!(
        folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&state.settings.home.library_suite)
            .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais),
        folia_ui_rune::bravais::LibrarySuiteId::Bravais
            | folia_ui_rune::bravais::LibrarySuiteId::Grid
            | folia_ui_rune::bravais::LibrarySuiteId::Tui
    )
}

/// Upstream pickerOptions `closeAfterExecute`: choosing a visualizer mode keeps
/// the palette open when `visualizer_picker_keep_open` is on, so several modes
/// can be tried in a row; everything else closes after executing.
pub fn keeps_palette_open_after(state: &AppState, id: PaletteCommandId) -> bool {
    state.settings.interaction.visualizer_picker_keep_open && matches!(id, PaletteCommandId::SwitchVisualizer(_))
}

/// Upstream `useCommandPalette`'s bare-S entry: a plain `s` opens the palette
/// on the playback surfaces (no filter owns typed characters there); on the
/// collection's filtering wall `s` types into the filter unless the
/// `grid_palette_hotkey` ("Open the command palette with S on a grid")
/// preference opts into the palette. Text entry and open sheets keep the key,
/// exactly as upstream's `isTextEntryTarget` / `hasOpenSheet` guards.
pub fn bare_s_opens_palette(state: &AppState, ev: &rune::KeyEvent, text_focused: bool) -> bool {
    if text_focused || ev.mods.shift || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
        return false;
    }
    let rune::Key::Text(text) = &ev.key else { return false };
    if text != "s" {
        return false;
    }
    if state.settings_open.is_some()
        || state.theme_editor_open
        || state.lyric_match.is_some()
        || state.scratchpad_open
        || state.add_picker.is_some()
        || state.playlist_host.is_some()
        || state.interaction_picker.is_some()
        || state.sign_in.open
    {
        return false;
    }
    match state.nav {
        crate::state::NavSurface::Collection => state.settings.interaction.grid_palette_hotkey,
        crate::state::NavSurface::Player | crate::state::NavSurface::Lattice => true,
    }
}

fn move_highlight(state: &mut AppState, delta: isize) {    let count = if state.palette.input_command == Some(PaletteCommandId::Queue) {
        palette::queue_rows(state).len()
    } else if state.palette.input_command == Some(PaletteCommandId::FmMode) {
        palette::fm_mode_rows(state).len()
    } else {
        state.palette.matches(state).len()
    };
    if count == 0 {
        return;
    }
    let current = state.palette.active_index as isize;
    let next = (current + delta).rem_euclid(count as isize);
    state.palette.active_index = next as usize;
}

/// Enter on the highlighted row. A requiresInput command swaps the palette
/// into its argument phase (upstream: the command takes over the input with
/// its own placeholder and preview); anything else executes immediately and
/// closes. In the argument phase Enter executes with the typed argument —
/// a rejection keeps the palette open exactly as upstream does.
fn activate(state: &mut AppState, tx: &mut rune::Tx) {
    if let Some(id) = state.palette.input_command {
        if id == PaletteCommandId::Queue {
            activate_queue_row(state);
            return;
        }
        if id == PaletteCommandId::FmMode {
            // Upstream's picker apply: the row's option parses back to a mode or scene pick,
            // the selection persists, and a live radio of the provider restarts steered.
            let rows = palette::fm_mode_rows(state);
            if let Some((command_id, _label)) = rows.get(state.palette.active_index)
                && let Some(provider) = palette::fm_mode_provider(state)
            {
                let option = folia_omni::read_personal_fm_option(command_id);
                let kind = option.get("kind").and_then(serde_json::Value::as_str).unwrap_or_default();
                let opt_id = option.get("id").and_then(serde_json::Value::as_str).unwrap_or_default();
                if !opt_id.is_empty() {
                    if kind == "scene" {
                        state.apply_personal_fm_selection(&provider, "SCENE_RCMD", Some(opt_id));
                    } else {
                        state.apply_personal_fm_selection(&provider, opt_id, None);
                    }
                }
            }
            state.palette.close();
            return;
        }
        let argument = state.palette.query_text();
        if palette::execute(state, id, &argument) {
            apply_windowing(state, tx);
            if !keeps_palette_open_after(state, id) {
                state.palette.close();
            }
        }
        return;
    }
    let matches = state.palette.matches(state);
    let Some(hit) = matches.get(state.palette.active_index) else { return };
    let id = hit.command.id;
    let input = hit.input.clone();
    let requires_input = hit.command.requires_input;
    if requires_input && input.is_empty() {
        // No argument typed yet: enter the command's input phase. Upstream
        // seeds the field with the current value for volume
        // (getInitialInput: the level as a whole percent).
        state.palette.input_command = Some(id);
        let seed = match id {
            PaletteCommandId::Volume => format!("{}", (state.settings.playback.volume * 100.0).round() as i64),
            _ => String::new(),
        };
        state.palette.query = rune::TextEdit::new(seed);
        state.palette.active_index = 0;
        return;
    }
    if palette::execute(state, id, &input) {
        apply_windowing(state, tx);
        if !keeps_palette_open_after(state, id) {
            state.palette.close();
        }
    }
}

/// The player keyboard surface of upstream usePlaybackInteractionBridge:
/// Space toggles, bare arrows seek ±5s on the player view, Ctrl+arrows are
/// prev/next track anywhere, H cycles chrome visibility on the player view.
/// Every bare key yields to text entry exactly as upstream's
/// isTextEntryTarget guard — the rune equivalent is `Tx::text_focused`.
fn player_transport_keys(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if tx.text_focused() {
        return false;
    }
    let on_player = matches!(state.nav, crate::state::NavSurface::Player);
    let has_track = state.playback.current().is_some();
    // The player panel's keys (upstream UnifiedPanel + usePlayerPanelTabShortcut):
    // Escape closes it before anything else on the player view, KeyP toggles it,
    // Tab cycles its tabs with stale-tab recovery — the decisions are
    // playback_keys.rs / player_panel.rs verbatim.
    if on_player && state.player_panel_open {
        if ev.key == rune::Key::Escape {
            state.player_panel_open = false;
            return true;
        }
        if ev.key == rune::Key::Tab && !ev.mods.ctrl && !ev.mods.alt {
            let tabs: Vec<String> = crate::player_panel_ui::panel_tabs_for(state).iter().map(|tab| tab.id.clone()).collect();
            let direction = if ev.mods.shift { -1 } else { 1 };
            if let Some(next) = folia_ui_rune::player_panel::resolve_cycled_panel_tab(&state.player_panel_tab, &tabs, direction) {
                state.player_panel_tab = next;
            }
            return true;
        }
    }
    // resolve_player_escape_action's last rung: the panel is closed (the open
    // case returned above), so Escape on the player view navigates back.
    // Upstream walks browser history when it can and falls back to home; the
    // port keeps no navigation history, so the home surface — Collection —
    // is the whole semantics. The fullscreen-exit rung above it upstream has
    // no port surface: rune's KeyEvent exposes neither a repeat flag nor the
    // window's fullscreen state here, both documented divergences.
    if on_player && ev.key == rune::Key::Escape {
        state.open_collection();
        return true;
    }
    if let rune::Key::Text(text) = &ev.key {
        if text.eq_ignore_ascii_case("p") && on_player && !ev.mods.ctrl && !ev.mods.alt {
            // resolve_player_panel_key: no blocking window is the palette being
            // closed, already guaranteed here.
            state.player_panel_open = !state.player_panel_open;
            return true;
        }
    }
    match &ev.key {
        rune::Key::Text(text) if text == " " => {
            // Space toggles only with a song loaded — upstream gates on
            // currentSong the same way.
            if has_track && !ev.mods.ctrl && !ev.mods.alt {
                if state.playback.status().state == folia_player::PlayerState::Playing {
                    state.pause_playback();
                } else {
                    state.resume_playback();
                }
                return true;
            }
            false
        }
        rune::Key::Left => {
            if ev.mods.ctrl && !ev.mods.alt && !ev.mods.shift {
                if has_track {
                    state.advance_queue(false);
                }
                return true;
            }
            if on_player {
                state.seek_by(-5.0);
                return true;
            }
            false
        }
        rune::Key::Right => {
            if ev.mods.ctrl && !ev.mods.alt && !ev.mods.shift {
                if has_track {
                    state.advance_queue(true);
                }
                return true;
            }
            if on_player {
                state.seek_by(5.0);
                return true;
            }
            false
        }
        rune::Key::Text(text) if text.eq_ignore_ascii_case("h") => {
            if on_player && !ev.mods.ctrl && !ev.mods.alt && !state.player_panel_open {
                state.cycle_chrome_visibility();
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Palette commands that need the windowing layer raise flags on the state;
/// the key handler owns the Tx and applies them here.
fn apply_windowing(state: &mut crate::state::AppState, tx: &mut rune::Tx) {
    if std::mem::take(&mut state.pending_fullscreen_toggle) {
        tx.toggle_full_screen();
    }
}

/// One keystroke inside execute mode. Escape clears a half-typed buffer
/// before it leaves the mode (upstream onEscape); anything printable
/// extends the buffer and an exact resolution fires immediately.
fn execute_mode_key(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    match &ev.key {
        rune::Key::Escape => {
            if state.palette.execute_buffer.is_empty() {
                state.palette.execute_mode = false;
                state.palette.close();
            } else {
                state.palette.execute_buffer.clear();
            }
            true
        }
        rune::Key::Backspace => {
            state.palette.execute_buffer.pop();
            true
        }
        rune::Key::Enter => {
            if let Some(command) = resolve_execute_exact(state) {
                fire_execute_mode(state, command, tx);
            }
            true
        }
        rune::Key::Text(text) if text.chars().count() == 1 => {
            for ch in text.chars() {
                state.palette.execute_buffer.push(ch.to_ascii_lowercase());
            }
            if let Some(command) = resolve_execute_exact(state) {
                fire_execute_mode(state, command, tx);
            }
            true
        }
        _ => true,
    }
}

/// upstream resolveExecuteShortcut: exact when the buffer IS a registered
/// shortcut of an available command — prefix candidates only affect the
/// view, never execution.
fn resolve_execute_exact(state: &AppState) -> Option<PaletteCommandId> {
    let buffer = state.palette.execute_buffer.trim().to_lowercase();
    if buffer.is_empty() {
        return None;
    }
    crate::palette::COMMANDS
        .iter()
        .filter(|c| crate::palette::is_available_pub(state, c))
        .find(|c| c.execute_shortcut.is_some_and(|key| key.to_string() == buffer))
        .map(|c| c.id)
}

/// Firing through execute mode is the same path as Enter-activation: an
/// input command transitions into its argument phase, anything else
/// executes and closes.
fn fire_execute_mode(state: &mut AppState, id: PaletteCommandId, tx: &mut rune::Tx) {
    state.palette.execute_mode = false;
    state.palette.execute_buffer.clear();
    let command = crate::palette::COMMANDS.iter().find(|c| c.id == id);
    if command.is_some_and(|c| c.requires_input) {
        state.palette.input_command = Some(id);
        let seed = match id {
            PaletteCommandId::Volume => format!("{}", (state.settings.playback.volume * 100.0).round() as i64),
            _ => String::new(),
        };
        state.palette.query = rune::TextEdit::new(seed);
        state.palette.active_index = 0;
        return;
    }
    if palette::execute(state, id, "") {
        apply_windowing(state, tx);
        if !keeps_palette_open_after(state, id) {
            state.palette.close();
        }
    }
}

/// Enter inside the queue surface. With a batch flag the targets upstream
/// calls eligible — everything but the current song — are mutated; without
/// one, the highlighted row plays. Upstream queuePaletteKeepOpen defaults
/// to closing after play.
fn activate_queue_row(state: &mut AppState) {
    let query = state.palette.query_text();
    let metas = state.queue_metas();
    let index = crate::queue_search::build_queue_search_index(&metas);
    let current_facets: Vec<(String, String)> = state
        .queue_index
        .and_then(|position| index.get(position))
        .map(|entry| entry.facets.iter().map(|(kind, normalized, _)| (kind.clone(), normalized.clone())).collect())
        .unwrap_or_default();
    let eval = crate::queue_search::evaluate_queue_search(&index, state.queue_index, &current_facets, &query);

    match eval.parsed.flag.as_deref() {
        Some("remove") => {
            state.queue_batch_remove(&eval.eligible_target_indices);
            state.palette.close();
        }
        Some("next") => {
            state.queue_batch_move(&eval.eligible_target_indices, true);
            state.palette.close();
        }
        Some("end") => {
            state.queue_batch_move(&eval.eligible_target_indices, false);
            state.palette.close();
        }
        _ => {
            let Some(hit) = eval.matches.get(state.palette.active_index) else { return };
            state.play_queue_position(hit.queue_index);
            // Upstream closeAfterExecute: !queuePaletteKeepOpen — the
            // preference keeps the surface open for consecutive picks.
            if !state.settings.interaction.queue_palette_keep_open {
                state.palette.close();
            }
        }
    }
}

/// The lattice wall's keyboard layer (upstream useWallKeyboardFocus +
/// LatticePoster's key handler): Escape clears the grown card and the focus
/// before backing out, arrows walk the wall, Enter grows-then-plays, Space
/// grows (the chrome toggle is the disclosure's, which keyboard focus
/// already reveals). Every key yields to text entry like upstream's
/// isTextEntryTarget guard.
fn lattice_keys(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if tx.text_focused() {
        return false;
    }
    if ev.mods.ctrl || ev.mods.alt {
        // Ctrl+B is the wall's back — handled below; every other modified
        // key is not the wall's (upstream checks isPrimaryModifierPressed
        // for Ctrl+B only).
    }
    match &ev.key {
        rune::Key::Escape => {
            // Escape clears card focus before leaving (upstream order:
            // active+focus first, then onBack).
            if state.lattice.active.is_some() || state.lattice.focused.is_some() {
                state.lattice_collapse(tx);
                state.lattice.focused = None;
            } else {
                state.lattice_back(tx);
            }
            true
        }
        rune::Key::Left if !ev.mods.ctrl && !ev.mods.alt => {
            state.lattice_move_focus(2, tx);
            true
        }
        rune::Key::Right if !ev.mods.ctrl && !ev.mods.alt => {
            state.lattice_move_focus(3, tx);
            true
        }
        rune::Key::Up if !ev.mods.ctrl && !ev.mods.alt => {
            state.lattice_move_focus(0, tx);
            true
        }
        rune::Key::Down if !ev.mods.ctrl && !ev.mods.alt => {
            state.lattice_move_focus(1, tx);
            true
        }
        rune::Key::Enter => {
            // LatticePoster Enter: the press that grows the poster does not
            // go on to open it; on the grown poster Enter toggles the
            // playing song or plays the tile.
            use folia_ui_rune::lattice::LatticeScreen;
            let focused = state.lattice.focused.clone();
            let Some(id) = focused else { return false };
            if state.lattice.active.as_deref() == Some(id.as_str()) {
                // Grown: toggle when playing, otherwise play the tile.
                let tile = state.lattice.tiles.iter().find(|tile| {
                    // instance id → queue index: the tile list indexes match
                    // the instance's queue_index; resolve through the id's
                    // cell slot when possible — simpler: the focused tile
                    // the wall tracks is keyed by instance, so read the
                    // first tile whose expansion this is.
                    false && tile.queue_index == usize::MAX
                });
                let _ = tile;
                // Resolve the queue index from the instance id's slot:
                // instanceId is cellSlot:repeatX:repeatY, and the queue index
                // of cellSlot is cellSlot % total entries — but slots map by
                // template, not directly. Use the grown poster's tile the
                // wall cached instead: the expansion remembers its tile.
                if let Some(index) = state.lattice_expanded_queue_index() {
                    let playing_now = state.queue_index == Some(index)
                        && state.playback.status().state == folia_player::PlayerState::Playing;
                    let is_current = state.queue_index == Some(index);
                    if is_current {
                        if state.playback.status().state == folia_player::PlayerState::Playing {
                            state.pause_playback();
                        } else {
                            state.resume_playback();
                        }
                        let _ = playing_now;
                    } else {
                        // The wall is the queue: Enter plays the entry in
                        // place, it does not re-activate the collection.
                        state.play_queue_position(index);
                    }
                }
            } else {
                // Not grown: the first Enter grows it.
                if let Some(index) = state.lattice_focused_queue_index() {
                    state.lattice_expand(index, tx);
                }
            }
            true
        }
        rune::Key::Text(text) if text == " " => {
            // Space: grow, or on the grown poster toggle the chrome — which
            // keyboard focus already discloses, so Space's second act is a
            // no-op for keyboard users upstream too (toggleKeyboard flips
            // the touch disclosure the keyboard never reads).
            if !ev.mods.ctrl && !ev.mods.alt {
                use folia_ui_rune::lattice::LatticeScreen;
                let _ = <AppState as LatticeScreen>::lattice_active;
                if state.lattice.active.is_none() {
                    if let Some(index) = state.lattice_focused_queue_index() {
                        state.lattice_expand(index, tx);
                    }
                }
                true
            } else {
                false
            }
        }
        rune::Key::PageUp if !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo => {
            state.lattice_jump_section(false);
            true
        }
        rune::Key::PageDown if !ev.mods.ctrl && !ev.mods.alt && !ev.mods.logo => {
            state.lattice_jump_section(true);
            true
        }
        rune::Key::Text(text) if text.eq_ignore_ascii_case("b") && ev.mods.ctrl && !ev.mods.alt && !ev.mods.shift => {
            // Ctrl+B backs out of the wall (Lattice.tsx keydown listener).
            state.lattice_back(tx);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::bare_s_opens_palette;
    use crate::state::{AppState, NavSurface};
    use folia_shell_rune::shared::ShellShared;

    fn state() -> AppState {
        AppState::new(ShellShared::new())
    }

    fn key(key: rune::Key, mods: rune::Mods) -> rune::KeyEvent {
        rune::KeyEvent { key, mods }
    }

    fn plain() -> rune::Mods {
        rune::Mods { shift: false, cmd: false, alt: false, ctrl: false, logo: false }
    }

    fn letter(character: &str) -> rune::Key {
        rune::Key::Text(character.to_owned())
    }

    #[test]
    fn bare_s_opens_the_palette_on_the_player_and_lattice() {
        let mut s = state();
        assert!(bare_s_opens_palette(&s, &key(letter("s"), plain()), false));
        s.nav = NavSurface::Lattice;
        assert!(bare_s_opens_palette(&s, &key(letter("s"), plain()), false));
    }

    #[test]
    fn bare_s_yields_to_text_entry_modifiers_and_sheets() {
        let mut s = state();
        assert!(!bare_s_opens_palette(&s, &key(letter("s"), plain()), true), "typing in a field keeps s");
        let mut shifted = plain();
        shifted.shift = true;
        assert!(!bare_s_opens_palette(&s, &key(letter("s"), shifted), false), "capital S is not the hotkey");
        let mut ctrl = plain();
        ctrl.ctrl = true;
        assert!(!bare_s_opens_palette(&s, &key(letter("s"), ctrl), false));
        assert!(!bare_s_opens_palette(&s, &key(letter("x"), plain()), false));
        s.settings_open = Some(crate::settings_ui::SettingsSection::General);
        assert!(!bare_s_opens_palette(&s, &key(letter("s"), plain()), false), "a settings sheet owns the keyboard");
        s.settings_open = None;
        s.scratchpad_open = true;
        assert!(!bare_s_opens_palette(&s, &key(letter("s"), plain()), false), "the scratchpad drawer owns the keyboard");
    }

    #[test]
    fn grid_palette_hotkey_decides_s_on_the_filtering_wall() {
        let mut s = state();
        s.nav = NavSurface::Collection;
        assert!(
            !bare_s_opens_palette(&s, &key(letter("s"), plain()), false),
            "off: S belongs to the wall's type-to-filter, exactly upstream's default"
        );
        s.settings.interaction.grid_palette_hotkey = true;
        assert!(
            bare_s_opens_palette(&s, &key(letter("s"), plain()), false),
            "on: S opens the command palette on the wall"
        );
    }

    #[test]
    fn ctrl_f_opens_the_bravais_filter_only_on_the_filtering_wall() {
        use super::ctrl_f_opens_filter;
        let mut s = state();
        let mut ctrl = plain();
        ctrl.ctrl = true;
        ctrl.cmd = true;
        let chord = key(rune::Key::Command('f'), ctrl);
        assert!(!ctrl_f_opens_filter(&s, &chord, false), "the player has no filter surface");
        s.nav = NavSurface::Collection;
        s.settings.home.library_suite = "bravais".to_owned();
        assert!(ctrl_f_opens_filter(&s, &chord, false), "Ctrl+F opens the Bravais seam filter");
        assert!(!ctrl_f_opens_filter(&s, &chord, true), "a focused input keeps Ctrl+F");
        let mut shifted = plain();
        shifted.ctrl = true;
        shifted.cmd = true;
        shifted.shift = true;
        assert!(!ctrl_f_opens_filter(&s, &key(rune::Key::Command('f'), shifted), false), "modifiers beyond primary are not the hotkey");
        s.settings.home.library_suite = "grid".to_owned();
        assert!(ctrl_f_opens_filter(&s, &chord, false), "Ctrl+F opens the grid inline filter");
        s.settings.home.library_suite = "bravais".to_owned();
        s.settings_open = Some(crate::settings_ui::SettingsSection::General);
        assert!(!ctrl_f_opens_filter(&s, &chord, false), "an open sheet owns the keyboard");
    }

    #[test]
    fn visualizer_picker_keep_open_only_keeps_a_visualizer_pick() {
        use super::keeps_palette_open_after;
        use crate::palette::PaletteCommandId;
        let mut s = state();
        let pick = PaletteCommandId::SwitchVisualizer("classic");
        assert!(!keeps_palette_open_after(&s, pick), "off: a visualizer pick closes the palette");
        s.settings.interaction.visualizer_picker_keep_open = true;
        assert!(keeps_palette_open_after(&s, pick), "on: the palette stays for another visualizer pick");
        assert!(!keeps_palette_open_after(&s, PaletteCommandId::ClearQueue), "the preference is visualizer-only");
    }
}
