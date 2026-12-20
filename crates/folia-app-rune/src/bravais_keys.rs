//! The bravais wall's keyboard layer (upstream useBravaisKeyboard +
//! useBravaisInteractions): arrows walk the wall, Enter activates the
//! focused tile, Escape clears focus before backing out. The key model is
//! folia-ui-rune's verbatim `resolveBravaisKey`/`resolveBravaisHomeKey`
//! port; this file is the wiring upstream gets from the wall component —
//! directional scoring is `pickAdjacentRect` from wallNavigation.ts,
//! transcribed verbatim.

use folia_ui_rune::bravais::{
    BravaisHomeKeyAction, BravaisKeyAction, BravaisKeyInput, blocks_shape_slot_at,
    blocks_shape_slots, blocks_shape_start_key_at, resolve_bravais_home_key, resolve_bravais_key,
};

use crate::state::AppState;

/// rune key → the DOM key name the ported model matches on.
fn dom_key(key: &rune::Key) -> Option<&'static str> {
    Some(match key {
        rune::Key::Enter => "Enter",
        rune::Key::Escape => "Escape",
        rune::Key::Tab => "Tab",
        rune::Key::Left => "ArrowLeft",
        rune::Key::Right => "ArrowRight",
        rune::Key::Up => "ArrowUp",
        rune::Key::Down => "ArrowDown",
        rune::Key::Home => "Home",
        rune::Key::End => "End",
        rune::Key::PageUp => "PageUp",
        rune::Key::PageDown => "PageDown",
        rune::Key::Insert => "Insert",
        rune::Key::Delete => "Delete",
        rune::Key::Function(6) => "F6",
        _ => return None,
    })
}

fn key_input(ev: &rune::KeyEvent, repeat: bool) -> Option<BravaisKeyInput<'static>> {
    // Ctrl+letter commands (upstream's `key === 'a'` with ctrlKey): the DOM
    // key name is the letter itself, so a modified printable still reaches
    // the home-key model. Unmodified printables stay on the type-to-filter
    // path — they never pass through here.
    if (ev.mods.ctrl || ev.mods.logo) && !ev.mods.alt {
        // Ctrl+letter arrives in one of three shapes depending on the
        // platform's key translation: `Key::Command(c)` (the primary-modifier
        // chord shape rune uses on Windows, and what the debug injector
        // builds), or `Key::Text` carrying either the letter itself or its
        // control character (0x01-0x1A). All normalize to the letter the
        // DOM key name would be.
        let letter = match &ev.key {
            rune::Key::Command(c) => Some(*c),
            rune::Key::Text(text) => text.chars().next().map(|c| match c {
                '\u{1}'..='\u{1a}' => (c as u8 - 1 + b'a') as char,
                other => other,
            }),
            _ => None,
        };
        if letter.is_some_and(|c| c.eq_ignore_ascii_case(&'a')) {
            return Some(BravaisKeyInput {
                key: "a",
                shift_key: ev.mods.shift,
                alt_key: ev.mods.alt,
                ctrl_key: ev.mods.ctrl,
                meta_key: ev.mods.logo,
                repeat,
            });
        }
    }
    let key = dom_key(&ev.key)?;
    Some(BravaisKeyInput {
        key,
        shift_key: ev.mods.shift,
        alt_key: ev.mods.alt,
        ctrl_key: ev.mods.ctrl,
        meta_key: false,
        // Upstream reads KeyboardEvent.repeat: held one-shot keys (Enter,
        // PageUp/Down, the Escape ladder) must not retrigger. Rune surfaces
        // the flag on the Tx, not the event.
        repeat,
    })
}

/// The view's element keys are `bravais_slot_{c}_{r}_{slot}`; column and row
/// may be negative (the sign never collides with the `_` separators).
fn parse_slot_key(key: &str) -> Option<(i32, i32, usize)> {
    let rest = key.strip_prefix("bravais_slot_")?;
    let mut parts = rest.split('_');
    let column = parts.next()?.parse().ok()?;
    let row = parts.next()?.parse().ok()?;
    let slot = parts.next()?.parse().ok()?;
    Some((column, row, slot))
}

// ---- wallNavigation.ts pickAdjacentRect, verbatim ----

struct Axis {
    along_x: bool,
    sign: f64,
}

fn axis_for(direction: &str) -> Axis {
    match direction {
        "right" => Axis { along_x: true, sign: 1.0 },
        "left" => Axis { along_x: true, sign: -1.0 },
        "down" => Axis { along_x: false, sign: 1.0 },
        _ => Axis { along_x: false, sign: -1.0 },
    }
}

struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    fn along(&self, axis: &Axis) -> f64 {
        if axis.along_x { self.x } else { self.y }
    }
    fn along_size(&self, axis: &Axis) -> f64 {
        if axis.along_x { self.width } else { self.height }
    }
    fn cross(&self, axis: &Axis) -> f64 {
        if axis.along_x { self.y } else { self.x }
    }
    fn cross_size(&self, axis: &Axis) -> f64 {
        if axis.along_x { self.height } else { self.width }
    }
}

fn cross_overlap(a: &Rect, b: &Rect, axis: &Axis) -> f64 {
    let a_start = a.cross(axis);
    let b_start = b.cross(axis);
    (a_start + a.cross_size(axis)).min(b_start + b.cross_size(axis)) - a_start.max(b_start)
}

fn along_gap(from: &Rect, candidate: &Rect, axis: &Axis) -> f64 {
    if axis.sign == 1.0 {
        candidate.along(axis) - (from.along(axis) + from.along_size(axis))
    } else {
        from.along(axis) - (candidate.along(axis) + candidate.along_size(axis))
    }
}

/// pickAdjacentRect: wholly-ahead candidates only, shortest step wins with
/// sideways drift and missing the shared band penalised; exact ties go to
/// the candidate nearest on the cross axis.
fn pick_adjacent(
    source: &Rect,
    candidates: &[(String, Rect)],
    direction: &str,
    cell_size: f64,
    gap: f64,
) -> Option<String> {
    let axis = axis_for(direction);
    let miss_penalty = cell_size + gap;
    let mut best: Option<&str> = None;
    let mut best_score = f64::INFINITY;
    let mut best_cross = f64::INFINITY;
    for (key, rect) in candidates {
        let step = along_gap(source, rect, &axis);
        if step < 0.0 {
            continue;
        }
        let overlap = cross_overlap(source, rect, &axis);
        let score = step + if overlap > 0.0 { 0.0 } else { -overlap * 2.0 + miss_penalty };
        let cross_delta = {
            let a = rect.cross(&axis) + rect.cross_size(&axis) / 2.0;
            let b = source.cross(&axis) + source.cross_size(&axis) / 2.0;
            (a - b).abs()
        };
        if score < best_score || (score == best_score && cross_delta < best_cross) {
            best_score = score;
            best_cross = cross_delta;
            best = Some(key);
        }
    }
    best.map(str::to_owned)
}

fn slot_rect(slot: &folia_ui_rune::wall_fixed::WallSlot) -> Rect {
    Rect { x: slot.x, y: slot.y, width: slot.width, height: slot.height }
}

fn view_slot_key(column: i32, row: i32, slot_index: usize) -> String {
    format!("bravais_slot_{column}_{row}_{slot_index}")
}

/// Directional step: candidates are the slots of the 3x3 blocks around the
/// focused block (upstream scores the drawn set; the shape is periodic so
/// every adjacent slot lives in that neighborhood), scored with upstream's
/// pickAdjacentRect. With no focus the seed is the nearest slot to the
/// camera center, as upstream's seedSlot.
fn move_focus(state: &mut AppState, direction: &str, tx: &mut rune::Tx) {
    use folia_ui_rune::bravais_view::BravaisScreen;
    let focused = state.bravais_focused_slot();
    let next = match focused.as_deref().and_then(parse_slot_key) {
        Some((c, r, idx)) => {
            let Some(source_slot) = blocks_shape_slot_at(c, r, idx) else { return };
            let source = slot_rect(&source_slot);
            let self_key = view_slot_key(c, r, idx);
            let mut candidates: Vec<(String, Rect)> = Vec::new();
            for dc in -1..=1i32 {
                for dr in -1..=1i32 {
                    for slot in blocks_shape_slots(c + dc, r + dr) {
                        let key = view_slot_key(slot.column, slot.row, slot.slot_index);
                        if key == self_key {
                            continue;
                        }
                        candidates.push((key, slot_rect(&slot)));
                    }
                }
            }
            pick_adjacent(&source, &candidates, direction, 128.0, 8.0)
        }
        None => {
            // startKeyAt returns the wall_slot_key form "c,r,slot" — rekey
            // into the view's element key format.
            let camera = state.bravais_camera();
            let seed = blocks_shape_start_key_at(camera);
            let mut parts = seed.split(',');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(c), Some(r), Some(idx)) => match (c.parse(), r.parse(), idx.parse()) {
                    (Ok(c), Ok(r), Ok(idx)) => Some(view_slot_key(c, r, idx)),
                    _ => None,
                },
                _ => None,
            }
        }
    };
    if let Some(key) = next {
        state.bravais_set_focused_slot(Some(key), tx);
    }
}

/// resolveSlotItem shared by Enter and Shift+Enter: the slot's item index
/// by the same rules the wall render uses (wrap-cycle infinite, rank finite).
fn resolve_slot_item_index(state: &AppState, c: i32, r: i32, idx: usize) -> Option<usize> {
    use folia_ui_rune::bravais_view::BravaisScreen;
    let in_collection = state.bravais_in_collection();
    let len = if in_collection {
        state.bravais_collection_tracks().len()
    } else {
        let sections = state.bravais_home_sections();
        let active = state.bravais_home_active_section().min(sections.len().saturating_sub(1));
        sections.get(active).map(|sec| sec.cards.len()).unwrap_or(0)
    };
    if len == 0 {
        return None;
    }
    let finite = !in_collection && state.bravais_home_finite();
    if finite {
        let viewport = state.bravais_viewport();
        let vw = viewport.0.max(320.0);
        let vh = viewport.1.max(240.0);
        let scale = folia_ui_rune::bravais::bravais_scale(vw) as f64;
        let view = folia_ui_rune::wall_fixed::WallView {
            width: vw as f64,
            height: vh as f64,
            scale,
            line_x: None,
        };
        let start_key = state
            .bravais_start_slot()
            .map(|(c, r, i)| folia_ui_rune::wall_fixed::wall_slot_key(c, r, i));
        let (_c2, _r2, _b, _cap, _order, ranks) = folia_ui_rune::wall_fixed::plan_finite_wall(
            len,
            0,
            folia_ui_rune::bravais::bravais_metrics(),
            &view,
            (0.0, 0.0),
            start_key.as_deref(),
            Some(state.bravais_camera()),
        );
        let rank = ranks.get(&folia_ui_rune::wall_fixed::wall_slot_key(c, r, idx)).copied()?;
        if rank >= len {
            return None;
        }
        Some(rank)
    } else {
        let wrap_offset = folia_ui_rune::wall_start_tile::get_start_wrap_offset(state.bravais_start_slot(), len, 0);
        folia_ui_rune::wall_start_tile::get_infinite_slot_item((c, r, idx), len, wrap_offset, 0)
    }
}

/// Home/End (upstream useBravaisInteractions first/last): finite tiling
/// focuses the slot of rank 0 / rank len-1 — the finite plan's rank map
/// inverted; the infinite wall has no last item, so End falls through
/// there exactly as upstream's `return false`, and Home takes the layer's
/// start slot (or the camera seed when none is pinned, upstream's
/// seedSlot fallback). Focus reveal is the port's pre-existing gap the
/// arrow walk shares — no camera motion layer on focus yet.
pub(crate) fn focus_edge_slot(state: &mut AppState, first: bool, tx: &mut rune::Tx) -> bool {
    use folia_ui_rune::bravais_view::BravaisScreen;
    let in_collection = state.bravais_in_collection();
    let len = if in_collection {
        state.bravais_collection_tracks().len()
    } else {
        let sections = state.bravais_home_sections();
        let active = state.bravais_home_active_section().min(sections.len().saturating_sub(1));
        sections.get(active).map(|sec| sec.cards.len()).unwrap_or(0)
    };
    if len == 0 {
        return false;
    }
    let finite = !in_collection && state.bravais_home_finite();
    if finite {
        let viewport = state.bravais_viewport();
        let vw = viewport.0.max(320.0);
        let vh = viewport.1.max(240.0);
        let scale = folia_ui_rune::bravais::bravais_scale(vw) as f64;
        let view = folia_ui_rune::wall_fixed::WallView {
            width: vw as f64,
            height: vh as f64,
            scale,
            line_x: None,
        };
        let start_key = state
            .bravais_start_slot()
            .map(|(c, r, i)| folia_ui_rune::wall_fixed::wall_slot_key(c, r, i));
        let (_c2, _r2, _b, _cap, _order, ranks) = folia_ui_rune::wall_fixed::plan_finite_wall(
            len,
            0,
            folia_ui_rune::bravais::bravais_metrics(),
            &view,
            (0.0, 0.0),
            start_key.as_deref(),
            Some(state.bravais_camera()),
        );
        let want = if first { 0 } else { len - 1 };
        let Some((slot_key, _)) = ranks.iter().find(|(_, rank)| **rank == want) else { return false };
        let mut parts = slot_key.split(',');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(c), Some(r), Some(idx)) => match (c.parse(), r.parse(), idx.parse()) {
                (Ok(c), Ok(r), Ok(idx)) => {
                    state.bravais_set_focused_slot(Some(view_slot_key(c, r, idx)), tx);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    } else {
        if !first {
            return false;
        }
        // Infinite wall: the layer's pinned start slot, else the camera seed.
        let seeded = state.bravais_start_slot().or_else(|| {
            let seed = blocks_shape_start_key_at(state.bravais_camera());
            let mut parts = seed.split(',');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(c), Some(r), Some(idx)) => match (c.parse(), r.parse(), idx.parse()) {
                    (Ok(c), Ok(r), Ok(idx)) => Some((c, r, idx)),
                    _ => None,
                },
                _ => None,
            }
        });
        match seeded {
            Some((c, r, idx)) => {
                state.bravais_set_focused_slot(Some(view_slot_key(c, r, idx)), tx);
                true
            }
            None => false,
        }
    }
}

/// The keyboard item lookup mirrors the render path exactly (upstream
/// resolveSlotItem): the infinite wall follows startTile.ts — wrap offset
/// from the layer's start tile, position p of the period shows item p mod N;
/// the finite home wall's item is the slot's rankSlots rank.
fn activate_focused(state: &mut AppState, tx: &mut rune::Tx) -> bool {
    use folia_ui_rune::bravais_view::BravaisScreen;
    let Some(focused) = state.bravais_focused_slot() else { return false };
    let Some((c, r, idx)) = parse_slot_key(&focused) else { return false };
    let in_collection = state.bravais_in_collection();
    let Some(item_idx) = resolve_slot_item_index(state, c, r, idx) else { return false };
    if in_collection {
        state.bravais_play_or_toggle_track(item_idx, tx);
    } else {
        // Opening a layer from the keyboard makes the focused tile the new
        // layer's start tile, matching the click path.
        state.bravais_note_start_slot((c, r, idx));
        state.bravais_home_open_card(item_idx, tx);
    }
    true
}

/// The wall keyboard entry point, called when the collection surface is
/// showing and no text entry / palette owns the keys. Returns true when the
/// wall consumed the key; unclaimed keys fall through to the global player
/// keys exactly like upstream's `return false` (no preventDefault).
pub fn bravais_wall_keys(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    use folia_ui_rune::bravais_view::BravaisScreen;
    if tx.text_focused() {
        return false;
    }
    // Keys the non-printable model does not know — printable characters —
    // are the type-to-filter stream exactly like upstream's ordering (the
    // key model first, typing second).
    let Some(input) = key_input(ev, tx.key_repeat()) else { return take_filter_typing_key(state, ev, tx) };
    // Upstream: resolveBravaisKey first, then the home-only rules.
    if let Some(action) = resolve_bravais_key(&input) {
        match action {
            BravaisKeyAction::Move { direction } => {
                // Upstream moveInSeam: inside the seam the arrows walk the
                // control sequence (up/left backward, down/right forward).
                if state.bravais_focus_in_seam() {
                    state.bravais_seam_arrow_step(matches!(direction.as_str(), "up" | "left"));
                    return true;
                }
                move_focus(state, &direction, tx);
                true
            }
            BravaisKeyAction::Enter => {
                // Inside the seam Enter activates the focused control —
                // upstream's DOM-button Enter the port dispatches itself.
                if state.bravais_focus_in_seam() {
                    return state.bravais_seam_activate_focused(tx);
                }
                // Grow-then-play (upstream useBravaisInteractions enter): a
                // non-track card activates (opens) directly; a track expands
                // its focus card first and only plays when Enter lands on the
                // already-expanded card.
                let Some(focused) = state.bravais_focused_slot() else { return false };
                if state.bravais_in_collection() {
                    // B9 batch mode (upstream useBravaisInteractions enter):
                    // Enter only toggles the selection, never expands or plays.
                    if state.bravais.batch_active {
                        let Some((c, r, idx)) = parse_slot_key(&focused) else { return false };
                        let Some(item_idx) = resolve_slot_item_index(state, c, r, idx) else { return false };
                        state.bravais_batch_toggle(item_idx);
                        return true;
                    }
                    if state.bravais_expanded_slot().as_deref() == Some(focused.as_str()) {
                        activate_focused(state, tx)
                    } else {
                        state.bravais_set_expanded_slot(Some(focused), tx);
                        true
                    }
                } else {
                    activate_focused(state, tx)
                }
            }
            BravaisKeyAction::Escape => {
                // Upstream's ladder (设计稿 §10.8): focus card first, then
                // keyboard focus, then the filter query, then back
                // (form/panel unported). The query level is upstream's
                // two-step clearQuery: Escape with text clears the text and
                // editing continues; Escape with an empty query ends the
                // editing itself.
                if state.bravais_expanded_slot().is_some() {
                    state.bravais_set_expanded_slot(None, tx);
                } else if state.bravais_focused_slot().is_some() {
                    state.bravais_set_focused_slot(None, tx);
                } else if !state.bravais.filter.text.is_empty() {
                    state.bravais_filter_clear(tx);
                } else if state.bravais.filter_editing {
                    state.bravais_filter_end(tx);
                } else if state.bravais_directory_form_open() {
                    // Upstream's ladder: an open bottom-form cancels before
                    // the panel itself closes.
                    state.bravais_directory_form_cancel(tx);
                } else if state.bravais_panel_open() {
                    // Upstream's ladder: the panel closes before backing out
                    // — the close drops batch mode and both selections.
                    state.bravais_toggle_panel(tx);
                } else {
                    state.bravais_back(tx);
                }
                true
            }
            BravaisKeyAction::Enqueue => {
                // Shift+Enter: upstream's enqueueTrack — the queue-add
                // behavior setting decides append vs after-current.
                let Some(focused) = state.bravais_focused_slot() else { return false };
                let Some((c, r, idx)) = parse_slot_key(&focused) else { return false };
                if !state.bravais_in_collection() {
                    return false;
                }
                let Some(item_idx) = resolve_slot_item_index(state, c, r, idx) else { return false };
                state.enqueue_collection_track(item_idx);
                true
            }
            BravaisKeyAction::Page { direction } => {
                // Upstream tweens the camera by 85% of the viewport height
                // (scaled) — tweenTo's eased flight. The scale is
                // seam-dependent and not in state, so the step uses the
                // unscaled viewport height.
                let (_, vh) = state.bravais_viewport();
                let (cx, cy) = state.bravais_camera();
                state.bravais_fly_camera((cx, cy + direction as f64 * vh as f64 * 0.85), tx);
                true
            }
            BravaisKeyAction::First => focus_edge_slot(state, true, tx),
            BravaisKeyAction::Last => focus_edge_slot(state, false, tx),
            BravaisKeyAction::Tab { .. } => {
                // Upstream handleTab: Tab and Shift+Tab both switch station
                // — two stations, backwards is the same destination.
                let was_in = state.bravais_focus_in_seam();
                state.bravais_seam_tab_toggle();
                was_in || state.bravais_focus_in_seam()
            }
            BravaisKeyAction::OpenAlbum | BravaisKeyAction::OpenArtist => {
                // Alt+Enter / Alt+Shift+Enter (upstream openAlbum/openArtist
                // index 0): the focused collection track's album/artist opens
                // as a seam layer. Empty entity ids are upstream's
                // canOpen* false — the state path no-ops on them.
                let Some(focused) = state.bravais_focused_slot() else { return false };
                let Some((c, r, idx)) = parse_slot_key(&focused) else { return false };
                if !state.bravais_in_collection() {
                    return false;
                }
                let Some(item_idx) = resolve_slot_item_index(state, c, r, idx) else { return false };
                if matches!(action, BravaisKeyAction::OpenAlbum) {
                    state.bravais_open_album(item_idx);
                } else {
                    state.bravais_open_artist(item_idx, 0);
                }
                true
            }
            _ => false,
        }
    } else if let Some(home) = resolve_bravais_home_key(&input) {
        match home {
            BravaisHomeKeyAction::OpenSearch => {
                // `/` (upstream setBravaisSearchOpen): the home seam expands
                // to full width with the query composition inside — NOT the
                // fullscreen workspace. Only the input's submit leaves the
                // wall (设计稿 §10.5).
                state.bravais_seam_search_set_open(true, tx);
                true
            }
            BravaisHomeKeyAction::CycleTab { delta } => {
                let sections = state.bravais_home_sections();
                if sections.is_empty() {
                    return false;
                }
                let active = state.bravais_home_active_section();
                let len = sections.len() as i32;
                let next = (active as i32 + delta).rem_euclid(len) as usize;
                state.bravais_home_select_section(next, tx);
                true
            }
            BravaisHomeKeyAction::BatchToggle => {
                // Insert (upstream batch.toggle + move-down): flips the
                // focused item's selection, then the focus walks down one
                // slot — the TUI directory page's toggle-and-advance.
                if !state.bravais.batch_active || state.bravais_focused_slot().is_none() {
                    return false;
                }
                let focused = state.bravais_focused_slot().unwrap_or_default();
                let Some((c, r, idx)) = parse_slot_key(&focused) else { return false };
                let Some(item_idx) = resolve_slot_item_index(state, c, r, idx) else { return false };
                state.bravais_batch_toggle(item_idx);
                move_focus(state, "down", tx);
                true
            }
            BravaisHomeKeyAction::BatchSelectAll => {
                if !state.bravais.batch_active {
                    return false;
                }
                state.bravais_batch_select_all();
                true
            }
            BravaisHomeKeyAction::BatchPlay { enqueue } => {
                if !state.bravais.batch_active {
                    return false;
                }
                state.bravais_batch_play(enqueue);
                true
            }
            BravaisHomeKeyAction::BatchRemove => {
                if !state.bravais.batch_active {
                    return false;
                }
                state.bravais_batch_request_remove();
                true
            }
            _ => false,
        }
    } else {
        take_filter_typing_key(state, ev, tx)
    }
}

/// Type-to-filter (upstream useBravaisSeamFilter's takeBravaisFilterKey):
/// an unmodified printable character on the wall opens the seam's filter
/// editing and lands in its text. `/` is reserved on the home layer —
/// upstream's global-search key the wall must not swallow. Space is the
/// global play/pause key and never filters, exactly as upstream excludes
/// it in resolveBravaisTypingKey. The IME composition start upstream
/// expands the seam for has no rune counterpart yet — rune surfaces IME
/// through the focused input itself.
fn take_filter_typing_key(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    use folia_ui_rune::bravais_view::BravaisScreen;
    let rune::Key::Text(text) = &ev.key else { return false };
    if ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
        return false;
    }
    if text.chars().count() != 1 || text == " " {
        return false;
    }
    if text == "/" && !state.bravais_in_collection() {
        return false;
    }
    state.bravais_set_filter_editing(true, tx);
    state.bravais_filter_edit_mut().insert(text);
    true
}
