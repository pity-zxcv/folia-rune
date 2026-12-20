//! The command palette overlay — upstream CommandPalette.tsx layout: a
//! centered panel near the top of the window, `max-w-2xl` (672pt) wide,
//! rounded-3xl, the query input on top and the ranked command rows below.
//! Scrim press closes, exactly as clicking the backdrop does upstream.

use rune::el::{col, el, row, text};
use rune::{Cx, El, TextStyle, Tx};

use crate::palette::PaletteCommandId;
use crate::state::AppState;

/// White with alpha, matching the settings overlay's dark-glass recipe.
fn srgba(rgb: u32, a: f32) -> rune::Color {
    let ch = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xff) as f32 / 255.0);
    rune::Color { r: ch(16), g: ch(8), b: ch(0), a }
}

/// Upstream overlay frame: `w-full max-w-2xl` — 672pt at desktop widths.
const PANEL_WIDTH: f32 = 672.0;
/// The overlay is one unified `rounded-3xl` panel (24px), not a separate
/// input pill plus results card.
const PANEL_RADIUS: f32 = 24.0;
/// Upstream positions the overlay at `pt-[18vh]`; 144pt at the 800px
/// reference height.
const TOP_GAP: f32 = 144.0;

pub fn palette_overlay(s: &AppState, cx: &mut Cx<AppState>) -> Option<El> {
    if !s.palette.open {
        return None;
    }

    let input = rune::text_input(&s.palette.query, TextStyle::new(15.0, 400.0))
        .key("palette_query")
        .single_line()
        .autofocus()
        .w_full()
        .padding(6.0)
        .color(srgba(0xffffff, 0.92))
        .placeholder("Try searching for a song, setting, or action".to_owned(), srgba(0xffffff, 0.45))
        .on_edit(|s: &mut AppState| &mut s.palette.query)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| {
            // The highlight resets as the match list reshapes — upstream
            // resets activeIndex on query change.
            s.palette.active_index = 0;
        });

    let mut list = col().key("palette_rows").w_full();
    if s.palette.execute_mode {
        // Execute mode surface: the buffer itself, the prefix candidates
        // upstream lists, and the invalid flag when nothing starts with it.
        let buffer = s.palette.execute_buffer.clone();
        let candidates: Vec<String> = crate::palette::COMMANDS
            .iter()
            .filter(|c| crate::palette::is_available_pub(s, c))
            .filter_map(|c| c.execute_shortcut)
            .map(|key| key.to_string())
            .filter(|shortcut| shortcut.starts_with(buffer.as_str()) && *shortcut != buffer)
            .collect();
        let exact = crate::palette::COMMANDS
            .iter()
            .filter(|c| crate::palette::is_available_pub(s, c))
            .any(|c| c.execute_shortcut.is_some_and(|key| key.to_string() == buffer));
        let invalid = !buffer.is_empty() && candidates.is_empty() && !exact;
        let caption = if buffer.is_empty() {
            "Press a shortcut key to run it instantly".to_string()
        } else if invalid {
            format!("{buffer} — no command")
        } else {
            buffer.clone()
        };
        list = list.child(
            row().key("execute_buffer")
                .w_full()
                .padding(10.0)
                .child(text(caption).font(TextStyle::new(15.0, 600.0)).color(if invalid { srgba(0xff6b6b, 0.9) } else { srgba(0xffffff, 0.92) })),
        );
        for shortcut in candidates {
            list = list.child(
                row().key(format!("cand_{shortcut}"))
                    .w_full()
                    .padding(8.0)
                    .child(text(shortcut).font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, 0.6))),
            );
        }
    } else if s.palette.input_command == Some(PaletteCommandId::Queue) {
        // The queue surface: one row per matching song — position number,
        // title, artist · album — upstream CommandPaletteQueueRow shape.
        // The batch-action preview — upstream's explicit line above the
        // results: the count the action would take or that it needs a
        // filter, and the skipped-current note.
        if let Some((action, eligible, skipped, meaningful)) = crate::palette::queue_batch_preview(s) {
            let line = if meaningful {
                format!("--{action}: {eligible} songs")
            } else {
                format!("--{action}: type to filter first")
            };
            let note = if skipped > 0 { format!(" — the playing song is skipped ({skipped})") } else { String::new() };
            list = list.child(
                row().key("queue_batch_preview")
                    .w_full()
                    .padding(8.0)
                    .child(text(format!("{line}{note}")).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.7))),
            );
        }
        // Facet suggestion rows first — upstream CommandPaletteQueueView's
        // completion buttons: label, match count, the current-song marker.
        // Upstream accepts them by click; the keyboard-driven adaptation
        // accepts the first one on Tab (documented).
        let suggestions = crate::palette::queue_suggestions(s);
        for (sindex, (kind, label, count, preferred, _replacement)) in suggestions.iter().enumerate() {
            let marker = if *preferred { " ·" } else { "" };
            list = list.child(
                row().key(format!("queue_sug_{sindex}"))
                    .w_full()
                    .padding(8.0)
                    .child(text(format!("@{kind}: {label}{marker}")).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.75)).grow(1.0))
                    .child(text(format!("{count}")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45))),
            );
        }
        let rows = crate::palette::queue_rows(s);
        if rows.is_empty() {
            list = list.child(
                row().key("queue_empty")
                    .w_full()
                    .padding(10.0)
                    .child(text("Type a song name, artist, album, or queue index").font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, 0.6))),
            );
        }
        for (index, (queue_index, name, detail)) in rows.iter().enumerate() {
            let active = index == s.palette.active_index;
            let bg = if active { srgba(0xffffff, 0.12) } else { srgba(0xffffff, 0.0) };
            let title_line = format!("#{} {}", queue_index + 1, name);
            list = list.child(
                row().key(format!("queue_{index}"))
                    .w_full()
                    .padding(8.0)
                    .fill(bg)
                    .child(
                        col().child(text(title_line).font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.92)))
                            .child(text(detail.clone()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.6))),
                    ),
            );
        }
    } else if s.palette.input_command == Some(PaletteCommandId::FmMode) {
        // The mode/scene picker: one row per surviving match, upstream fmModeSurface's pill
        // grid adapted to the input mode's plain row list.
        let rows = crate::palette::fm_mode_rows(s);
        if rows.is_empty() {
            list = list.child(
                row().key("fm_empty")
                    .w_full()
                    .padding(10.0)
                    .child(text("No matching modes or scenes").font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, 0.6))),
            );
        }
        for (index, (_command_id, label)) in rows.iter().enumerate() {
            let active = index == s.palette.active_index;
            let bg = if active { srgba(0xffffff, 0.12) } else { srgba(0xffffff, 0.0) };
            list = list.child(
                row().key(format!("fm_opt_{index}"))
                    .w_full()
                    .padding(8.0)
                    .fill(bg)
                    .child(text(label.clone()).font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.92))),
            );
        }
    } else if let Some(id) = s.palette.input_command {
        if let PaletteCommandId::FoliumCommand(command_id) = id {
            if let Some(command) = s.mods.as_ref().and_then(|mods| mods.snapshot().commands.iter().find(|command| command.id == command_id)) {
                list = list.child(crate::settings_ui::mod_command_card(s, command));
            }
        } else {
        // The argument phase: one preview line instead of the command list,
        // the same text upstream's getPreview produces.
        let preview = match id {
            PaletteCommandId::Volume => {
                let input_text = s.palette.query_text();
                if input_text.trim().is_empty() {
                    format!("Current volume: {}%", (s.settings.playback.volume * 100.0).round() as i64)
                } else if let Some(value) = crate::palette::parse_volume_percent(&input_text) {
                    format!("Set volume to {}%", value)
                } else {
                    "Enter a number from 0 to 100".to_string()
                }
            }
            PaletteCommandId::SleepTimer => {
                let input_text = s.palette.query_text();
                let configured = s.sleep_timer_configured_minutes();
                match crate::sleep_timer::parse_sleep_timer_query(&input_text, configured) {
                    crate::sleep_timer::SleepTimerQuery::Enable { total_minutes } => {
                        if total_minutes >= 60 {
                            format!("Sleep timer: {}h {}m", total_minutes / 60, total_minutes % 60)
                        } else {
                            format!("Sleep timer: {}m", total_minutes)
                        }
                    }
                    crate::sleep_timer::SleepTimerQuery::Disable => "Sleep timer off".to_string(),
                    crate::sleep_timer::SleepTimerQuery::Error { .. } => {
                        "Enter minutes, --on, or --off".to_string()
                    }
                }
            }
            _ => String::new(),
        };
        list = list.child(
            row().key("palette_preview")
                .w_full()
                .padding(10.0)
                .child(text(preview).font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, 0.7))),
        );
        }
    } else {
        let matches = s.palette.matches(s);
        for (index, hit) in matches.iter().enumerate() {
            let active = index == s.palette.active_index;
            let bg = if active { srgba(0xffffff, 0.12) } else { srgba(0xffffff, 0.0) };
            let title = hit.command.title.to_string();
            let description = hit.command.description.to_string();
            let id = hit.command.id;
            let input_arg = hit.input.clone();
            let requires_input = hit.command.requires_input;
            // Upstream row anatomy: a 36px bordered circle with the
            // accent-colored command glyph (upstream falls back to the
            // Command icon), then title + monospace execute-shortcut chip,
            // description below; the active row carries the corner-run
            // affordance on the right.
            let mut title_row = row()
                .items_center()
                .gap(8.0)
                .child(text(title).font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.92)));
            let primary_term = hit.command.title.to_lowercase();
            title_row = title_row.child(
                el()
                    .px(6.0)
                    .py(2.0)
                    .radius(6.0)
                    .fill(srgba(0xffffff, 0.10))
                    .child(
                        text(primary_term)
                            .font(TextStyle::new(10.0, 500.0))
                            .color(srgba(0xffffff, 0.75)),
                    ),
            );
            // Uppercase group label (upstream `text-[10px] uppercase
            // tracking-widest opacity-50` beside the hint chip).
            title_row = title_row.child(
                text(hit.command.id.group().to_uppercase())
                    .font(TextStyle::new(10.0, 500.0))
                    .color(srgba(0xffffff, 0.5)),
            );
            let mut row_el = row()
                .key(format!("palette_row_{}", hit.command.upstream_id))
                .w_full()
                .items_center()
                .gap(12.0)
                .padding(12.0)
                .radius(16.0)
                .fill(bg)
                .child(
                    el()
                        .w(36.0)
                        .h(36.0)
                        .center()
                        .radius(18.0)
                        .border(1.0, srgba(0xffffff, 0.12))
                        .child(
                            text(match id {
                                PaletteCommandId::Queue => "☰",
                                PaletteCommandId::SearchOnline => "⌕",
                                PaletteCommandId::Volume => "♪",
                                PaletteCommandId::Next => "▷",
                                PaletteCommandId::Previous => "◁",
                                PaletteCommandId::Shuffle => "⇄",
                                PaletteCommandId::ToggleLoop => "↻",
                                _ => "⌘",
                            })
                                .font(TextStyle::new(15.0, 400.0))
                                .color(srgba(0xf4f4f5, 0.95)),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(title_row)
                        .child(text(description).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5))),
                );
            if active {
                row_el = row_el.child(
                    text(format!("↵ Run"))
                        .font(TextStyle::new(11.0, 400.0))
                        .color(srgba(0xffffff, 0.45)),
                );
            }
            row_el = row_el.on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    if requires_input && input_arg.is_empty() {
                        s.palette.input_command = Some(id);
                        let seed = match id {
                            PaletteCommandId::Volume => {
                                format!("{}", (s.settings.playback.volume * 100.0).round() as i64)
                            }
                            _ => String::new(),
                        };
                        s.palette.query = rune::TextEdit::new(seed);
                        s.palette.active_index = 0;
                    } else if crate::palette::execute(s, id, &input_arg) {
                        s.palette.close();
                    }
                });
            list = list.child(row_el);
        }
    }

    // Upstream overlay: one rounded-3xl glass panel whose first row is the
    // query input. A 1px divider separates it from the fixed-height results
    // body (`h-[min(496px,50vh)]` — 400px in the reference window).
    let close_button = el()
        .key("palette_close")
        .w(32.0)
        .h(32.0)
        .center()
        .radius(16.0)
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.palette.close())
        .child(text("×").font(TextStyle::new(16.0, 400.0)).color(srgba(0xffffff, 0.82)));
    let header = row()
        .key("palette_header")
        .w_full()
        .items_center()
        .gap(12.0)
        .px(16.0)
        .py(12.0)
        .child(text("⌕").font(TextStyle::new(17.0, 400.0)).color(srgba(0xffffff, 0.45)))
        .child(input.grow(1.0))
        .child(
            el().key("palette_help").w(32.0).h(32.0).center().radius(16.0)
                .child(text("?").font(TextStyle::new(14.0, 500.0)).color(srgba(0xffffff, 0.82))),
        )
        .child(close_button);
    let divider = el().key("palette_header_divider").w_full().h(1.0).fill(srgba(0xffffff, 0.10));
    let body = el()
        .key("palette_body")
        .w_full()
        .h(400.0)
        .clip_y()
        .padding(8.0)
        .child(list);
    let panel = col()
        .key("palette_panel")
        .w(PANEL_WIDTH)
        .fill(srgba(0x09090b, 0.70))
        .backdrop_blur(24.0)
        .border(1.0, srgba(0xffffff, 0.12))
        .radius(PANEL_RADIUS)
        .clip_x()
        .clip_y()
        .child(header)
        .child(divider)
        .child(body);
    // Upstream PinnedCommandRow: the three pinned slots in a grid under the
    // panel, rounded-full buttons of the same glass, empty slots keeping
    // their cell so the row never reshuffles. Hidden entirely when nothing
    // pinned resolves — upstream returns null in that case too.
    let pinned = crate::palette::pinned_commands(s);
    let mut content = col().key("palette_content").items_center().child(panel);
    if pinned.iter().any(Option::is_some) {
        let mut pin_row = row().key("palette_pinned_row").w(PANEL_WIDTH).px(20.0).pt(16.0).gap(12.0);
        for (slot, command) in pinned.iter().enumerate() {
            if let Some(command) = command {
                let title = command.title.to_string();
                let id = command.id;
                let requires_input = command.requires_input;
                pin_row = pin_row.child(
                    el().key(format!("pinned_{slot}"))
                        .grow(1.0)
                        .min_w(0.0)
                        .h(32.0)
                        .center()
                        .radius(16.0)
                        .border(1.0, srgba(0xffffff, 0.12))
                        .fill(srgba(0x09090b, 0.70))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            if requires_input {
                                s.palette.input_command = Some(id);
                                let seed = match id {
                                    PaletteCommandId::Volume => {
                                        format!("{}", (s.settings.playback.volume * 100.0).round() as i64)
                                    }
                                    _ => String::new(),
                                };
                                s.palette.query = rune::TextEdit::new(seed);
                                s.palette.active_index = 0;
                            } else if crate::palette::execute(s, id, "") {
                                s.palette.close();
                            }
                        })
                        .child(
                            text(title).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.9)),
                        ),
                );
            } else {
                pin_row = pin_row.child(el().key(format!("pinned_empty_{slot}")).grow(1.0).min_w(0.0));
            }
        }
        content = content.child(pin_row);
    }

    // Clicking anywhere outside the panel closes — upstream's backdrop. The
    // panel is pinned top-center inside a full-window scrim.
    let _ = cx;
    // `.absolute` is load-bearing: without it the scrim is a normal-flow
    // child of root and lands one window-width to the right (x=1280 —
    // verified in the layout dump), carrying the whole palette offscreen.
    // Same pattern as settings_overlay.
    Some(
        el()
            .key("palette_scrim")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(srgba(0x000000, 0.48))
            .backdrop_blur(12.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.palette.close())
            .child(
                // pin(left, top, right, bottom): stretching left+right to 0
                // makes the column window-wide so items_center truly centers
                // the panel; TOP_GAP is the top edge. The pre-fix argument
                // order had TOP_GAP in the left slot and no stretch, leaving
                // the panel pinned at x=96 uncentered (layout-verified).
                col().key("palette_center").pin(Some(0.0), Some(TOP_GAP), Some(0.0), None).items_center().child(content),
            ),
    )
}
