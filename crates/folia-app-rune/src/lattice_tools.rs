//! The WallTools surface on the lattice wall — src/components/wall/ ported:
//! the corner tools button, the anchored glass panel (quick-action grid +
//! volume row + the wall's own entries), and the queue island with drag
//! reorder.
//!
//! Upstream truths preserved:
//! - fixed quick-cell order shuffle → theme → queue → destination → player
//!   → settings, cells skipping when unavailable (WallToolsButton.tsx);
//! - shuffle/theme/queue keep the panel open; theme is disabled until the
//!   theme-park epic lands (its reason key renders as the status);
//! - the volume row unmutes on any write and tiers its icon 0/half/full;
//! - the island height is header 36 + min(rows, 8) × 40 + border 2, floor
//!   112 (queueIslandHeight verbatim);
//! - drag reorder follows useQueueDragReorder: 4px threshold, ghost grab
//!   offset, drop index from the dragged row's centre line, rows between
//!   give way one row height, edge autoscroll with start suppression, and
//!   the drop re-verifies the dragged song still sits at `from`;
//! - the display/playing rows cannot be removed or play-nexted.
//!
//! Documented divergences: no virtualization (rune lists are cheap at
//! queue sizes; upstream virtualizes for react-window), no inline
//! search/save-as-playlist inputs yet (the search index domain is ported),
//! no FM mode (online surface), no dock handoff (single window).

use rune::{col, el, row, text, Color, El, TextStyle, Tx};
use std::sync::atomic::Ordering;

use crate::state::AppState;
use folia_ui_rune::lattice::LatticeScreen;
use folia_ui_rune::queue_drag_geometry::{
    auto_scroll_edge_at, queue_row_shift, resolve_auto_scroll, resolve_drop_index, QueueDragState,
    QUEUE_AUTOSCROLL_EDGE_PX, QUEUE_AUTOSCROLL_MAX_SPEED, QUEUE_DRAG_THRESHOLD_PX, QUEUE_ISLAND_ROW_HEIGHT,
};

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn wall_text_primary(s: &AppState) -> Color {
    crate::capsule_host::current_theme_primary(s).unwrap_or_else(|| {
        if s.config.daylight { srgba(0x111827, 1.0) } else { srgba(0xf4f4f5, 1.0) }
    })
}

fn wall_text_secondary(s: &AppState) -> Color {
    Color { a: 0.62, ..wall_text_primary(s) }
}

fn wall_text_accent(s: &AppState) -> Color {
    crate::capsule_host::current_theme_accent(s).unwrap_or_else(|| srgba(0x93c5fd, 1.0))
}

// Island geometry — upstream constants verbatim.
const ISLAND_HEADER_HEIGHT: f32 = 36.0;
const ISLAND_MAX_VISIBLE_ROWS: usize = 8;
const ISLAND_MIN_HEIGHT: f32 = 112.0;
const ISLAND_BORDER_HEIGHT: f32 = 2.0;
const ISLAND_WIDTH: f32 = 300.0;
const PANEL_WIDTH: f32 = 264.0;

/// Upstream filterQueue verbatim over the same normalized index the
/// command palette builds: every whitespace-separated query word must be a
/// substring of the row's search text. Returns the matching QUEUE indices
/// in queue order; `None` when the search is closed (no filtering).
fn island_matches(rows: &[(usize, String, String, bool, bool)], searching: bool, query: &str) -> Option<Vec<usize>> {
    if !searching {
        return None;
    }
    let normalized = crate::palette_search::normalize_search_text(query);
    let words: Vec<String> = crate::palette_search::split_words(&normalized).iter().map(|word| word.to_string()).collect();
    let matches = rows
        .iter()
        .filter(|(index, title, artist, _, _)| {
            let text = crate::palette_search::normalize_search_text(&format!("{} {} {}", index + 1, title, artist));
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .map(|(index, _, _, _, _)| *index)
        .collect();
    Some(matches)
}

/// The two-step clear confirm window (ms) — upstream CLEAR_CONFIRM_MS.
const CLEAR_CONFIRM_MS: u64 = 3000;
/// Clicks within this of arming do not count as the confirm (double-click
/// guard) — upstream CLEAR_CONFIRM_GUARD_MS.
const CLEAR_CONFIRM_GUARD_MS: u64 = 400;

/// `queueIslandHeight` verbatim.
fn island_height(row_count: usize) -> f32 {
    ISLAND_MIN_HEIGHT.max(ISLAND_BORDER_HEIGHT + ISLAND_HEADER_HEIGHT + row_count.min(ISLAND_MAX_VISIBLE_ROWS) as f32 * QUEUE_ISLAND_ROW_HEIGHT as f32)
}

/// One quick-action cell of the grid — a 40px square glyph button with the
/// disabled dim and the busy pulse upstream styles them with.
fn quick_cell(
    key: &'static str,
    glyph: &'static str,
    ink: Color,
    accent: Color,
    disabled: bool,
    active: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let ink = if disabled {
        Color { a: 0.28, ..ink }
    } else if active {
        accent
    } else {
        Color { a: 0.82, ..ink }
    };
    let cell = el()
        .key(key)
        .w(40.0)
        .h(40.0)
        .radius(10.0)
        .center()
        .child(text(glyph).font(TextStyle::new(17.0, 500.0)).color(ink));
    if disabled {
        cell
    } else {
        cell.on_press(on_press)
    }
}

/// The tools button + panel + island stack, layered over the lattice wall
/// at the bottom-right corner. `viewport` is the surface size in points.
pub fn lattice_tools_overlay(s: &AppState, viewport: (f64, f64)) -> El {
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let ink = wall_text_primary(s);
    let accent = wall_text_accent(s);
    let open = s.lattice_tools_open();
    let has_song = s.playback.current().is_some();

    // The tools disc — bottom-right corner, same size as the other chrome
    // discs; the locate disc sits above it (repositioned in lattice.rs).
    let button = folia_ui_rune::collection::disc_with_blur::<AppState>("wall_tools_button", "≡", ink, accent, open, 24.0, |s, _tx| {
        s.lattice_set_tools_open(!s.lattice_tools_open());
    })
    .absolute((vw - 66.0).max(0.0), (vh - 66.0).max(0.0));

    if !open {
        return el().key("wall_tools_stack").absolute(0.0, 0.0).w_full().h_full().child(button);
    }

    // Outside-press dismissal (upstream's document pointerdown listener):
    // a transparent full-frame catcher behind the panel. Divergence: the
    // press that closes is consumed, while upstream's listener lets the
    // same pointerdown start a wall pan — rune hit testing delivers to one
    // element only. The button rides ABOVE the catcher so tapping it still
    // closes the panel through its own toggle.
    let mut stack = el().key("wall_tools_stack").absolute(0.0, 0.0).w_full().h_full().child(
        el()
            .key("wt_outside")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.lattice_set_tools_open(false);
            }),
    ).child(button);

    // --- the panel (upstream WallToolsSurface): quick row → volume →
    // lights/tint entries ---
    let island_open = s.lattice_island_open();
    let rows = s.lattice_queue_rows();
    let current_row = s.lattice_queue_current_row();

    let quick = row().key("wt_quick").gap(4.0);
    let quick = quick
        .child(quick_cell("wt_shuffle", "⤨", wall_text_primary(s), wall_text_accent(s), false, false, |s, tx| {
            s.lattice_tools_shuffle(tx);
        }))
        // Theme generation: the cover-derived path (the AI provider is the
        // online-service remainder). Upstream availability: a playing song.
        .child(quick_cell("wt_theme", "✦", wall_text_primary(s), wall_text_accent(s), !has_song, false, |s, _tx| {
            crate::capsule_host::generate_theme_for_current(s);
        }))
        .child(quick_cell("wt_queue", "☰", wall_text_primary(s), wall_text_accent(s), false, island_open, |s, _tx| {
            let open = s.lattice_island_open();
            s.lattice_set_island_open(!open);
        }))
        .child(quick_cell("wt_home", "⌂", wall_text_primary(s), wall_text_accent(s), false, false, |s, tx| {
            s.lattice_set_tools_open(false);
            s.lattice_go_home(tx);
        }))
        .child(quick_cell("wt_player", "◉", wall_text_primary(s), wall_text_accent(s), false, false, |s, tx| {
            s.lattice_set_tools_open(false);
            s.lattice_open_player(tx);
        }))
        .child(quick_cell("wt_settings", "⚙", wall_text_primary(s), wall_text_accent(s), false, false, |s, tx| {
            s.lattice_set_tools_open(false);
            s.lattice_open_settings(tx);
        }));

    // The volume row: icon button (mute toggle) + slider. The icon tiers
    // 0/muted, below half, the rest — upstream volumeIcon verbatim.
    let (shown_volume, muted) = s.lattice_volume_state();
    let volume_glyph = if muted || shown_volume == 0.0 {
        "🔇"
    } else if shown_volume < 0.5 {
        "🔉"
    } else {
        "🔊"
    };
    let volume_row = row()
        .key("wt_volume")
        .gap(8.0)
        .items_center()

        .child(
            el()
                .key("wt_volume_icon")
                .w(28.0)
                .h(28.0)
                .center()
                .child(text(volume_glyph).font(TextStyle::new(14.0, 400.0)).color(Color { a: 0.82, ..wall_text_primary(s) }))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.lattice_toggle_mute();
                }),
        )
        .child(
            el().w(150.0).h(24.0).child(crate::widgets::slider(
                "wt_volume_slider",
                0.0,
                1.0,
                None,
                shown_volume as f32,
                crate::widgets::SliderStyle::default(),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.lattice_volume_write(v as f64, false);
                },
                move |s: &mut AppState, v: f32, _tx: &mut Tx| {
                    s.lattice_volume_write(v as f64, true);
                },
            )),
        )
        .child(
            text(if muted { "—".to_string() } else { format!("{}%", (shown_volume * 100.0).round() as u32) })
                .font(TextStyle::new(11.0, 500.0))
                .color(wall_text_secondary(s)),
        );

    // The wall's own entries: lights on/off + poster tint toggles.
    let dressing = s.lattice_dressing();
    let toggle_row = |key: &'static str, label_key: &'static str, on: bool, action: fn(&mut AppState) -> ()| {
        row()
            .key(key)
            .gap(8.0)
            .items_center()

            .child(
                text(s_i18n(s, label_key)).font(TextStyle::new(12.5, 500.0)).color(Color { a: 0.85, ..wall_text_primary(s) }),
            )
            .child(el().grow(1.0))
            .child(
                el()
                    .key(format!("{key}_switch"))
                    .w(36.0)
                    .h(20.0)
                    .radius(10.0)
                    .fill(if on { Color { a: 0.85, ..wall_text_accent(s) } } else { srgba(0xffffff, 0.18) })
                    .child(
                        el()
                            .w(14.0)
                            .h(14.0)
                            .radius(7.0)
                            .fill(srgba(0xffffff, 0.95))
                            .absolute(if on { 19.0 } else { 3.0 }, 3.0),
                    )
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| action(s)),
            )
    };
    let entries = col()
        .key("wt_entries")
        .child(toggle_row("wt_tint", "options.latticePosterTint", dressing.tint_enabled, |s| {
            s.lattice_toggle_poster_tint();
        }));

    // Upstream WallToolsButton help-section: the lights control is a
    // segmented two-state pill (one button toggling, both labels rendered
    // with the active state highlighted), next to the help trigger; the
    // help list expands below inside the same section.
    let lights_on = dressing.lights_on;
    let segment = |key: &'static str, label_key: &'static str, active: bool| {
        el()
            .key(key)
            .py(3.0).px(8.0)
            .radius(8.0)
            .fill(if active { srgba(0xffffff, 0.16) } else { srgba(0xffffff, 0.0) })
            .child(
                text(s_i18n(s, label_key))
                    .font(TextStyle::new(11.0, if active { 600.0 } else { 400.0 }))
                    .color(if active { Color { a: 0.92, ..wall_text_primary(s) } } else { Color { a: 0.5, ..wall_text_primary(s) } }),
            )
    };
    let lights_pill = row()
        .key("wt_lights_pill")
        .gap(2.0)
        .items_center()
        .padding(2.0)
        .radius(10.0)
        .fill(srgba(0xffffff, 0.08))
        .child(segment("wt_lights_on", "home.latticeLightsOn", lights_on))
        .child(segment("wt_lights_off", "home.latticeLightsOff", !lights_on))
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.lattice_toggle_lights());
    let help_row = row()
        .key("wt_help_row")
        .gap(8.0)
        .items_center()
        .py(4.0).px(6.0)
        .child(
            text(s_i18n(s, "home.latticeLights")).font(TextStyle::new(12.5, 500.0)).color(Color { a: 0.85, ..wall_text_primary(s) }),
        )
        .child(lights_pill)
        .child(el().grow(1.0))
        .child(
            el()
                .key("wt_help_trigger")
                .w(24.0)
                .h(24.0)
                .radius(12.0)
                .fill(if s.lattice.tools_help_open { srgba(0xffffff, 0.16) } else { srgba(0xffffff, 0.06) })
                .child(
                    text("?".to_string())
                        .font(TextStyle::new(12.0, 600.0))
                        .color(Color { a: 0.8, ..wall_text_primary(s) })
                        .absolute(9.0, 4.0),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.lattice.tools_help_open = !s.lattice.tools_help_open;
                }),
        );

    let mut help_section = col().key("wt_help_section").child(help_row);
    if s.lattice.tools_help_open {
        // Upstream LatticeFocusButton help entries (non-radio): poster
        // keys, move, palette (S), exit (Ctrl+B). Radio-only rows are N/A
        // (Personal FM is an online surface).
        let item = |key: &'static str, label_key: &'static str, hint: &'static str| {
            row()
                .key(key)
                .gap(6.0)
                .items_center()
                .py(2.0).px(6.0)
                .child(
                    text(s_i18n(s, label_key)).font(TextStyle::new(11.0, 400.0)).color(Color { a: 0.62, ..wall_text_primary(s) }).grow(1.0),
                )
                .child(
                    text(hint.to_string()).font(TextStyle::new(10.0, 600.0)).color(Color { a: 0.45, ..wall_text_primary(s) }),
                )
        };
        help_section = help_section
            .child(item("wt_help_poster", "home.latticeHelpPoster", "ESC"))
            .child(item("wt_help_move", "home.latticeHelpMove", "← →"))
            .child(item("wt_help_commands", "home.latticeHelpCommands", "S"))
            .child(item("wt_help_open", "home.latticeHelpOpen", "Ctrl+B"));
    }

    let panel_content = col()
        .key("wt_panel_content")
        .padding(10.0)
        .gap(2.0)
        .child(quick)
        .child(volume_row)
        .child(entries)
        .child(help_section);

    // Panel height: quick row 40 + volume ~30 + tint ~26 + help row ~32 +
    // padding/gaps; the open help adds four ~20 rows. The island rides
    // above it when open.
    let panel_height = if s.lattice.tools_help_open { 176.0 + 84.0 } else { 176.0 };
    let panel_x = (vw - PANEL_WIDTH - 20.0).max(0.0);
    let panel_y = (vh - 66.0 - 8.0 - panel_height).max(0.0);

    let panel = folia_ui_rune::glass::panel("wt_panel", folia_ui_rune::glass::GlassSpec::wall_tools_panel(s.config.daylight))
        .absolute(panel_x, panel_y)
        .w(PANEL_WIDTH)
        .h(panel_height)
        .shadow(
            folia_ui_rune::tokens_upstream::wall_tools::SHADOW_Y,
            folia_ui_rune::tokens_upstream::wall_tools::SHADOW_BLUR,
            folia_ui_rune::tokens_upstream::wall_tools::shadow(s.config.daylight),
        )
        .child(panel_content);

    stack = stack.child(panel);

    // --- the queue island (WallToolsQueueIsland): header + rows + drag ---
    if island_open && !rows.is_empty() {
        let height = island_height(rows.len());
        let island_y = (panel_y - height - 8.0).max(0.0);
        stack = stack.child(island(s, rows, current_row, panel_x, island_y, ISLAND_WIDTH, height));
    }

    stack
}

pub(crate) fn s_i18n<'a>(s: &'a AppState, key: &'static str) -> &'a str {
    s.i18n.t(key)
}

/// The island proper: header row (count + search + clear) over the
/// scrollable row list with the drag-reorder ghost.
fn island(
    s: &AppState,
    rows: Vec<(usize, String, String, bool, bool)>,
    current_row: i64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> El {
    let drag = s.lattice_queue_drag();
    let scroll = s.lattice.island_scroll.load(Ordering::Relaxed);
    let searching = s.lattice.island_search_open;
    let query = s.lattice.island_search.text.clone();
    let matches = island_matches(&rows, searching, &query);
    let filtering = matches.is_some();
    // Row indices map through matches back to queue indices, exactly as
    // upstream; while filtering, drag reorder is disabled.
    let visible: Vec<&(usize, String, String, bool, bool)> = match &matches {
        Some(matches) => rows.iter().filter(|row| matches.contains(&row.0)).collect(),
        None => rows.iter().collect(),
    };
    let no_matches = filtering && visible.is_empty();

    // Header: count + search toggle + clear (two-step confirm — the first
    // click arms for CLEAR_CONFIRM_MS; the confirm click must land after
    // the CLEAR_CONFIRM_GUARD_MS double-click guard).
    let now = AppState::capsule_now_ms(s);
    let armed = s
        .lattice
        .island_clear_armed_ms
        .is_some_and(|since| now.saturating_sub(since) < CLEAR_CONFIRM_MS);
    let clear_label = if armed { "\u{203c}" } else { "\u{2715}" };
    let header = row()
        .key("wi_header")
        .h(ISLAND_HEADER_HEIGHT)
        .items_center()
        .padding(8.0)
        .child(
            text(format!("{} \u{00b7} {}", s_i18n(s, "wallTools.queue"), visible.len()))
                .font(TextStyle::new(12.0, 600.0))
                .color(Color { a: 0.85, ..wall_text_primary(s) }),
        )
        .child(el().grow(1.0))
        .child(
            el()
                .key("wi_search_toggle")
                .w(26.0)
                .h(26.0)
                .center()
                .child(text("\u{2315}").font(TextStyle::new(13.0, 400.0)).color(Color { a: if searching { 1.0 } else { 0.6 }, ..wall_text_primary(s) }))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    // Closing clears the query (upstream onClose).
                    if s.lattice.island_search_open {
                        s.lattice.island_search = rune::TextEdit::default();
                    }
                    s.lattice.island_search_open = !s.lattice.island_search_open;
                }),
        )
        .child(
            el()
                .key("wi_clear")
                .w(26.0)
                .h(26.0)
                .center()
                .child(text(clear_label).font(TextStyle::new(12.0, 400.0)).color(Color { a: if armed { 1.0 } else { 0.6 }, ..wall_text_primary(s) }))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    let now = AppState::capsule_now_ms(s);
                    match s.lattice.island_clear_armed_ms {
                        Some(since) if now.saturating_sub(since) < CLEAR_CONFIRM_MS => {
                            if now.saturating_sub(since) >= CLEAR_CONFIRM_GUARD_MS {
                                s.lattice.island_clear_armed_ms = None;
                                s.lattice_queue_clear();
                            }
                        }
                        _ => {
                            s.lattice.island_clear_armed_ms = Some(now);
                            tx.wake_after(std::time::Duration::from_millis(CLEAR_CONFIRM_MS));
                        }
                    }
                }),
        );

    // The search input row rides under the header when open; submit plays
    // the first match (upstream Enter), typing re-filters live.
    let mut header_col = col().key("wi_header_col").child(header);
    if searching {
        let input = rune::text_input(&s.lattice.island_search, TextStyle::new(12.0, 400.0))
            .key("wi_search_input")
            .single_line()
            .autofocus()
            .h(26.0)
            .padding(4.0)
            .color(Color { a: 0.92, ..wall_text_primary(s) })
            .on_edit(|s: &mut AppState| &mut s.lattice.island_search)
            .on_input_key(|s: &mut AppState, key: &rune::KeyEvent, tx: &mut Tx| {
                // Enter plays the first match (upstream search onKeyDown);
                // Escape closes the arch and clears the query.
                if key.key == rune::Key::Enter {
                    let rows = s.lattice_queue_rows();
                    let query = s.lattice.island_search.text.clone();
                    if let Some(matches) = island_matches(&rows, true, &query) {
                        if let Some(first) = matches.first().copied() {
                            s.lattice_queue_play(first, tx);
                        }
                    }
                    return true;
                }
                if key.key == rune::Key::Down {
                    // Down leaves the arch into the first row (upstream
                    // search onKeyDown).
                    tx.focus("wr_body_0", false);
                    return true;
                }
                if key.key == rune::Key::Escape {
                    s.lattice.island_search = rune::TextEdit::default();
                    s.lattice.island_search_open = false;
                    return true;
                }
                false
            });
        header_col = header_col.child(input);
    }

    // Rows: fixed height, drag shifts applied while reordering. The dragged
    // row renders as the ghost overlay; its slot collapses invisible.
    let mut list = col().key("wi_rows").w_full();
    let search_extra = if searching { 30.0 } else { 0.0 };
    let list_height = h - ISLAND_BORDER_HEIGHT - ISLAND_HEADER_HEIGHT - search_extra;
    for row in visible.iter().copied() {
        let (index, title, artist, is_display, is_playing) = row;
        let index = *index;
        let shift = match &drag {
            Some(drag) if drag.active && !filtering => queue_row_shift(index, drag.from, drag.to, QUEUE_ISLAND_ROW_HEIGHT) as f32,
            _ => 0.0,
        };
        let being_dragged = !filtering && drag.as_ref().is_some_and(|d| d.active && d.from == index);
        let is_current = *is_display;
        let visible_pos = visible.iter().position(|row| row.0 == index).unwrap_or(0);
        let visible_count = visible.len();
        let row_el = island_row(s, index, visible_pos, visible_count, title, artist, is_current, *is_playing, being_dragged, filtering);
        if shift != 0.0 {
            list = list.child(el().key(format!("wi_shift_{index}")).h(0.0).child(
                el().absolute(0.0, shift).w_full().child(row_el),
            ));
        } else {
            list = list.child(row_el);
        }
    }
    if no_matches {
        list = list.child(
            el()
                .key("wi_no_matches")
                .h(36.0)
                .center()
                .child(text(s_i18n(s, "wallTools.queueNoMatches").to_string()).font(TextStyle::new(11.5, 400.0)).color(wall_text_secondary(s))),
        );
    }

    // The scroll viewport tracks its offset for the drop-index math.
    let cell = s.lattice.island_scroll.clone();
    let scroll_view = el()
        .key("wi_scroll")
        .w_full()
        .h(list_height.max(0.0))
        .clip_y()
        .scroll(rune::ScrollSpec::default())
        .on_scroll_offset(move |pos| {
            cell.store((pos.offset[1] as f64).to_bits(), Ordering::Relaxed);
        })
        .child(list);

    // The ghost row follows the pointer inside the list viewport.
    let mut body = col().key("wi_body").child(header_col).child(scroll_view);
    if let Some(drag) = &drag {
        if drag.active && !filtering {
            if let Some((_, title, artist, _, _)) = rows.get(drag.from) {
                let y_in_view = (drag.client_y - drag.grab_offset)
                    .max(-QUEUE_ISLAND_ROW_HEIGHT / 2.0)
                    .min(list_height as f64 - QUEUE_ISLAND_ROW_HEIGHT / 2.0) as f32;
                body = body.child(
                    el()
                        .key("wi_ghost")
                        .absolute(4.0, ISLAND_HEADER_HEIGHT + search_extra + y_in_view)
                        .w(w - 8.0)
                        .h(QUEUE_ISLAND_ROW_HEIGHT as f32)
                        .radius(8.0)
                        .fill(srgba(0x2a2a35, 0.96))
                        .border(1.0, Color { a: 0.5, ..wall_text_accent(s) })
                        .child(ghost_content(title, artist, wall_text_primary(s))),
                );
            }
        }
    }

    let _ = scroll;
    let _ = current_row;

    folia_ui_rune::glass::panel("wt_island", folia_ui_rune::glass::GlassSpec::wall_tools_island(s.config.daylight))
        .absolute(x, y)
        .w(w)
        .h(h)
        .shadow(
            folia_ui_rune::tokens_upstream::wall_tools::SHADOW_Y,
            folia_ui_rune::tokens_upstream::wall_tools::SHADOW_BLUR,
            folia_ui_rune::tokens_upstream::wall_tools::shadow(s.config.daylight),
        )
        .child(body)
}

fn ghost_content(title: &str, artist: &str, ink: Color) -> El {
    row()
        .key("wi_ghost_content")
        .items_center()
        .padding(4.0)
        .gap(8.0)
        .child(text("⠿").font(TextStyle::new(13.0, 400.0)).color(Color { a: 0.5, ..ink }))
        .child(
            col()
                .gap(1.0)
                .child(text(title.to_string()).font(TextStyle::new(12.5, 600.0)).color(ink))
                .child(text(artist.to_string()).font(TextStyle::new(10.5, 400.0)).color(Color { a: 0.62, ..ink })),
        )
}

/// One queue row: index/title/artist, the playing marker, hover actions
/// (play-next / move-to-end / remove) and the drag handle. Click plays.
fn island_row(
    s: &AppState,
    index: usize,
    visible_pos: usize,
    visible_count: usize,
    title: &str,
    artist: &str,
    is_display: bool,
    is_playing: bool,
    being_dragged: bool,
    filtering: bool,
) -> El {
    let protected = is_display || is_playing;
    let ink_row = if is_display {
        wall_text_accent(s)
    } else {
        Color { a: 0.88, ..wall_text_primary(s) }
    };
    let alpha = if being_dragged { 0.25 } else { 1.0 };

    let mut actions = row().key(format!("wr_actions_{index}")).gap(2.0);
    if !protected {
        actions = actions
            .child(row_action("wr_next", index, "⤵", wall_text_primary(s), |s, _tx, i| {
                s.lattice_queue_play_next(i);
            }))
            .child(row_action("wr_end", index, "⇊", wall_text_primary(s), |s, _tx, i| {
                s.lattice_queue_move_to_end(i);
            }))
            .child(row_action("wr_remove", index, "✕", wall_text_primary(s), |s, _tx, i| {
                s.lattice_queue_remove(i);
            }));
    }

    // The drag handle — pressing starts a pending session; movement past
    // the threshold activates it. rune drags report cumulative deltas, so
    // the handle tracks the press position and lets the frame loop drive.
    let handle = el()
        .key(format!("wr_handle_{index}"))
        .w(24.0)
        .h_full()
        .center()
        .child(text("⠿").font(TextStyle::new(13.0, 400.0)).color(Color { a: 0.45 * alpha, ..wall_text_primary(s) }))
        .on_drag(move |s: &mut AppState, drag: &mut rune::Drag, tx| {
            if !filtering {
                handle_row_drag(s, index, drag, tx);
            }
        });

    let marker = if is_display { "♪ " } else { "" };
    row()
        .key(format!("wi_row_{index}"))
        .h(QUEUE_ISLAND_ROW_HEIGHT as f32)
        .items_center()
        .child(handle)
        .child(
            el()
                .key(format!("wr_body_{visible_pos}"))
                .grow(1.0)
                .h_full()
                .center_y()

                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text(format!("{marker}{title}")).font(TextStyle::new(12.5, if is_display { 600.0 } else { 400.0 })).color(Color { a: ink_row.a * alpha, ..ink_row }),
                        )
                        .child(text(artist.to_string()).font(TextStyle::new(10.5, 400.0)).color(Color { a: wall_text_secondary(s).a * alpha, ..wall_text_secondary(s) })),
                )
                .focusable(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    // Clicking a row plays it without leaving the wall
                    // (upstream: 点行播放不跳页).
                    if s.lattice_queue_drag().is_none() {
                        s.lattice_queue_play(index, tx);
                    }
                })
                .on_key(move |s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
                    island_row_key(s, index, visible_pos, visible_count, ev, tx)
                }),
        )
        .child(actions)
        .child(el().w(6.0))
}

/// Row keyboard semantics (upstream handleRowKeyDown): Enter plays; arrows
/// move focus one row (Alt+arrow instead MOVES the song one position — never
/// while filtering); the first row's plain ArrowUp returns to the search
/// input; Delete removes (never a protected row) and the focus settles on
/// the next surviving row. Consumed keys return true so the wall's own key
/// layer never sees them (upstream preventDefault).
fn island_row_key(
    s: &mut AppState,
    index: usize,
    visible_pos: usize,
    visible_count: usize,
    ev: &rune::KeyEvent,
    tx: &mut Tx,
) -> bool {
    if ev.mods.ctrl || ev.mods.logo {
        return false;
    }
    let alt = ev.mods.alt;
    let shift = ev.mods.shift;
    match ev.key {
        rune::Key::Enter if !alt && !shift => {
            s.lattice_queue_play(index, tx);
            true
        }
        rune::Key::Up | rune::Key::Down if !shift => {
            let up = ev.key == rune::Key::Up;
            let target = visible_pos as i64 + if up { -1 } else { 1 };
            if target < 0 && !alt {
                if s.lattice.island_search_open {
                    tx.focus("wi_search_input", false);
                }
                return true;
            }
            if target < 0 || target >= visible_count as i64 {
                return true;
            }
            if alt {
                // Alt+arrow moves the song one position — disabled while
                // filtering (upstream: the move would jump hidden rows).
                if !filtering_move_allowed(s) {
                    return true;
                }
                let to = index as i64 + if up { -1 } else { 1 };
                if to >= 0 && (to as usize) < s.queue.len() {
                    s.lattice_queue_move(index, to as usize);
                }
            }
            tx.focus(format!("wr_body_{target}"), false);
            true
        }
        rune::Key::Delete => {
            // Consumed either way (upstream: the wall's bulk-remove must
            // never see it); protected rows and modifiers skip the action.
            if alt || shift {
                return true;
            }
            let rows = s.lattice_queue_rows();
            if let Some(row) = rows.get(index) {
                let protected = row.3 || row.4;
                if !protected {
                    s.lattice_queue_remove(index);
                    let next_row = (visible_pos as i64).min(visible_count as i64 - 2);
                    if next_row < 0 {
                        if s.lattice.island_search_open {
                            tx.focus("wi_search_input", false);
                        }
                    } else {
                        tx.focus(format!("wr_body_{next_row}"), false);
                    }
                }
            }
            true
        }
        _ => false,
    }
}

/// Alt+arrow moves need the unfiltered list — the visible rows ARE the queue
/// order then (upstream `if (locked || rows) return`).
fn filtering_move_allowed(s: &AppState) -> bool {
    !(s.lattice.island_search_open && !s.lattice.island_search.text.is_empty())
}

fn row_action(
    key: &'static str,
    index: usize,
    glyph: &'static str,
    ink: Color,
    action: impl Fn(&mut AppState, &mut Tx, usize) + 'static,
) -> El {
    el()
        .key(format!("{key}_{index}"))
        .w(24.0)
        .h(24.0)
        .center()
        .child(text(glyph).font(TextStyle::new(11.0, 400.0)).color(Color { a: 0.6, ..ink }))
        .on_press(move |s: &mut AppState, tx: &mut Tx| action(s, tx, index))
}

/// The drag gesture state machine (useQueueDragReorder): the press arms a
/// pending session, crossing the threshold activates it, moves update the
/// drop index, and release applies the move — after re-verifying the
/// dragged song still sits at `from` (upstream's songKey re-check: a queue
/// mutation mid-drag cancels the drop).
fn handle_row_drag(s: &mut AppState, index: usize, drag: &mut rune::Drag, tx: &mut Tx) {
    // rune drag coordinates: `start_y` is the press point inside the
    // 24px-wide handle (it spans the full row height, so it IS the
    // row-relative grab point); `dy` is window-space travel since the
    // press. Content-space pointer position is therefore
    // index*ROW + start_y + dy, and the viewport-relative client_y
    // subtracts the list scroll exactly as upstream's getBoundingClientRect
    // chain does implicitly.
    match drag.phase {
        rune::Phase::Down => {
            let track_id = match s.queue.get(index) {
                Some(id) => *id,
                None => return,
            };
            s.lattice_set_queue_drag(Some(QueueDragState {
                from: index,
                to: index,
                track_id,
                client_y: 0.0,
                grab_offset: drag.start_y.max(0.0) as f64,
                suppressed_edge: None,
                active: false,
                start_y: drag.start_y.max(0.0) as f64,
            }));
        }
        rune::Phase::Move => {
            let Some(mut session) = s.lattice_queue_drag() else { return };
            if session.from != index {
                return;
            }
            let scroll = f64::from_bits(s.lattice.island_scroll.load(Ordering::Relaxed));
            let content_y = index as f64 * QUEUE_ISLAND_ROW_HEIGHT + session.start_y + drag.dy as f64;
            session.client_y = content_y - scroll;
            if !session.active && (drag.dy as f64).abs() > QUEUE_DRAG_THRESHOLD_PX {
                session.active = true;
                // The edge the drag started in stays suppressed until the
                // pointer leaves it once (upstream resolveAutoScroll).
                session.suppressed_edge = auto_scroll_edge_at(
                    session.client_y,
                    0.0,
                    island_viewport_height(s) as f64,
                    QUEUE_AUTOSCROLL_EDGE_PX,
                );
            }
            if session.active {
                let center_y = content_y - session.start_y + QUEUE_ISLAND_ROW_HEIGHT / 2.0;
                let row_count = s.queue.len();
                session.to = resolve_drop_index(center_y, QUEUE_ISLAND_ROW_HEIGHT, row_count);
                // Autoscroll one step per move event — upstream runs it on
                // rAF; rune repaints during the drag anyway, and the
                // velocity math is the same resolveAutoScroll chain.
                let (velocity, suppressed) = resolve_auto_scroll(
                    session.client_y,
                    0.0,
                    island_viewport_height(s) as f64,
                    session.suppressed_edge,
                    QUEUE_AUTOSCROLL_EDGE_PX,
                    QUEUE_AUTOSCROLL_MAX_SPEED,
                );
                session.suppressed_edge = suppressed;
                if velocity != 0.0 {
                    let next = (scroll + velocity).max(0.0);
                    s.lattice.island_scroll.store(next.to_bits(), Ordering::Relaxed);
                    tx.scroll_to_y("wi_scroll", next as f32);
                }
            }
            s.lattice_set_queue_drag(Some(session));
        }
        rune::Phase::Up => {
            let Some(session) = s.lattice_queue_drag() else { return };
            s.lattice_set_queue_drag(None);
            if !session.active || drag.cancelled() {
                return;
            }
            // The drop re-verifies: the dragged song must still sit at
            // `from` — a queue mutation mid-drag (skip removal, edits from
            // elsewhere) abandons the move exactly as upstream.
            if s.queue.get(session.from) != Some(&session.track_id) {
                return;
            }
            if session.from != session.to {
                s.lattice_queue_move(session.from, session.to);
            }
        }
    }
}

/// The island list viewport height for the autoscroll zones — recomputed
/// from the queue length exactly like upstream's measured list box.
fn island_viewport_height(s: &AppState) -> f32 {
    island_height(s.queue.len()) - ISLAND_BORDER_HEIGHT - ISLAND_HEADER_HEIGHT
}
