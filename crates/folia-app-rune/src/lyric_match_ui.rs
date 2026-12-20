//! The lyric match window's rune rendering — upstream `LyricMatchWindow.tsx`'s layout:
//! source tabs and the search box over the results on the left, the chosen result with
//! its cover, the kind's dot switches, names, status pill and lyric preview on the right,
//! the footer with "no match", the pure-music mark, cancel and save.

use folia_ui_rune::lyric_match_window::{
    resolve_dot_switches, resolve_lyrics_source_label, resolve_preview_names, resolve_status_tone, save_enabled, LyricSourceLabel,
    PreviewNames, StatusTone,
};
use rune::{Color, El, TextStyle, col, el, row, text};

use crate::lyric_match_host::LyricMatchState;
use crate::state::AppState;

fn srgba(hex: u32, a: f32) -> Color {
    Color { r: ((hex >> 16) & 0xff) as f32 / 255.0, g: ((hex >> 8) & 0xff) as f32 / 255.0, b: (hex & 0xff) as f32 / 255.0, a }
}

const INK: u32 = 0xffffff;
const BLUE: u32 = 0x60a5fa;
const VIOLET: u32 = 0xa78bfa;

fn label(text_value: &str, size: f32, weight: f32, color: Color) -> El {
    text(text_value).font(TextStyle::new(size, weight)).color(color)
}

/// One of the three dot switches — upstream's dotSwitch: a dot and its name, the dot
/// blue when on, both dimmed when the switch is disabled.
fn dot_switch(key: &str, label_text: &str, is_on: bool, disabled: bool, track: ()) -> El {
    let key_owned = key.to_string();
    let dot_color = if is_on { srgba(BLUE, 1.0) } else { srgba(0x71717a, 0.8) };
    let text_color = if is_on { srgba(0x93c5fd, 1.0) } else { srgba(0xa1a1aa, 0.8) };
    let alpha = if disabled { 0.4 } else { 1.0 };
    let _ = track;
    row()
        .key(format!("lm_switch_{key}"))
        .gap(6.0)
        .items_center()
        .padding(3.0)
        .child(el().w(8.0).h(8.0).radius(4.0).fill(dot_color))
        .child(label(label_text, 11.0, if is_on { 500.0 } else { 400.0 }, Color { a: text_color.a * alpha, ..text_color }))
        .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
            if disabled {
                return;
            }
            if let Some(state) = s.lyric_match.as_mut() {
                match key_owned.as_str() {
                    "cover" => {
                        let current = resolve_dot_switches(
                            state.cover_switch,
                            state.metadata_switch,
                            state.song_use_online_cover,
                            None,
                            state.title_origin_is_import,
                        );
                        state.cover_switch = Some(!current.use_online_cover);
                    }
                    "metadata" => {
                        let current = resolve_dot_switches(
                            state.cover_switch,
                            state.metadata_switch,
                            state.song_use_online_cover,
                            None,
                            state.title_origin_is_import,
                        );
                        state.metadata_switch = Some(!current.use_online_metadata);
                    }
                    _ => {
                        state.lyrics_source = if state.lyrics_source.as_deref() == Some("online") { None } else { Some("online".to_owned()) };
                    }
                }
            }
        })
}

fn pill(key: &str, label_text: &str, bg: Color, fg: Color) -> El {
    row()
        .key(key)
        .radius(999.0)
        .fill(bg)
        .padding(4.0)
        .child(label(label_text, 11.0, 400.0, fg))
}

pub fn lyric_match_overlay(s: &AppState, viewport: (f64, f64)) -> Option<El> {
    let state = s.lyric_match.as_ref()?;
    let ink = srgba(INK, 0.92);
    let dim = srgba(INK, 0.55);
    let faint = srgba(INK, 0.38);
    let border = srgba(INK, 0.1);

    // ---- left: source tabs, the search box, the results ----
    let mut tabs = row().key("lm_tabs").gap(14.0).items_end();
    for id in &state.sources {
        let active = *id == state.source;
        let color = if active { srgba(0x93c5fd, 1.0) } else { srgba(INK, 0.45) };
        let id_owned = id.clone();
        tabs = tabs.child(
            col()
                .key(format!("lm_tab_{id}"))
                .gap(3.0)
                .padding(4.0)
                .child(label(id, 13.0, if active { 600.0 } else { 400.0 }, color))
                .child(el().h(2.0).w_full().fill(if active { srgba(BLUE, 1.0) } else { Color::default() }))
                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                    if let Some(state) = s.lyric_match.as_mut() {
                        state.source = id_owned.clone();
                    }
                    s.kick_lyric_match_search(true);
                }),
        );
    }

    let search_row = row()
        .key("lm_search_row")
        .gap(10.0)
        .items_center()
        .child(
            row()
                .key("lm_query_shell")
                .w(430.0)
                .child(
                    rune::text_input(&state.query, TextStyle::new(14.0, 400.0))
                        .key("lm_query")
                        .single_line()
                        .autofocus()
                        .w_full()
                        .padding(10.0)
                        .radius(12.0)
                        .fill(srgba(INK, 0.06))
                        .color(ink)
                        .on_edit(|s: &mut AppState| {
                            // The dialog is open whenever this input is mounted.
                            &mut s.lyric_match.as_mut().unwrap().query
                        })
                        .on_input_change(|_s: &mut AppState, _tx: &mut rune::Tx| {}),
                ),
        )
        .child(
            row()
                .key("lm_search_button")
                .radius(12.0)
                .fill(srgba(0x3b82f6, 0.25))
                .padding(8.0)
                .child(label(if state.searching { "…" } else { "Search" }, 13.0, 500.0, srgba(0x93c5fd, 1.0)))
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| {
                    // A hand search: the stopped automatic search goes again.
                    s.lyric_match_forget_misses();
                    s.kick_lyric_match_search(false);
                }),
        );

    let mut results = col().key("lm_results").gap(6.0).w_full();
    if state.searching {
        results = results.child(label("Searching…", 13.0, 400.0, dim));
    } else if state.rows.is_empty() {
        let message = if state.search_failed { "The search could not be reached" } else { "No results" };
        results = results.child(label(message, 13.0, 400.0, faint));
    } else {
        for row_item in state.rows.iter() {
            let selected = state.selected_key.as_deref() == Some(row_item.key.as_str());
            let fill = if selected { srgba(0x3b82f6, 0.22) } else { srgba(INK, 0.05) };
            let edge = if selected { srgba(0x3b82f6, 0.5) } else { srgba(INK, 0.06) };
            let key = row_item.key.clone();
            let subtitle = [row_item.artists.as_str(), row_item.album.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let duration_badge = match row_item.duration_matched {
                Some(true) => " [=]",
                Some(false) => " [≠]",
                None => "",
            };
            results = results.child(
                row()
                    .key(format!("lm_row_{key}"))
                    .w_full()
                    .radius(8.0)
                    .fill(fill)
                    .border(1.0, edge)
                    .padding(8.0)
                    .gap(8.0)
                    .items_center()
                    .child(
                        col()
                            .key(format!("lm_row_text_{key}"))
                            .w(380.0)
                            .gap(2.0)
                            .child(
                                row()
                                    .key(format!("lm_row_title_{key}"))
                                    .gap(6.0)
                                    .items_center()
                                    .child(label(&row_item.title, 13.0, 600.0, ink))
                                    .child(pill(&format!("lm_score_{key}"), &format!("{}%", row_item.score), srgba(0x3b82f6, 0.15), srgba(0x93c5fd, 1.0)))
                                    .child(label(duration_badge, 10.0, 400.0, dim)),
                            )
                            .child(label(&subtitle, 11.0, 400.0, dim)),
                    )
                    .child(if selected { label("✓", 14.0, 600.0, srgba(0x93c5fd, 1.0)) } else { el().w(10.0) })
                    .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                        s.lyric_match_select(&key);
                    }),
            );
        }
    }

    let left = col()
        .key("lm_left")
        .w(520.0)
        .h_full()
        .padding(14.0)
        .gap(12.0)
        .child(tabs)
        .child(search_row)
        .child(results);

    // ---- right: cover stand-in, the three switches, names, status, the preview ----
    let switches = resolve_dot_switches(
        state.cover_switch,
        state.metadata_switch,
        state.song_use_online_cover,
        None,
        state.title_origin_is_import,
    );
    // AMLL provides no song metadata of its own — the cover and metadata switches are
    // disabled exactly as upstream disables them for a source without either.
    // Upstream OnlineSongLyricMatch: only the lyrics are matched — the cover and metadata
    // switches belong to the local kind and the online kind never shows them.
    let online_kind = state.online.is_some();
    let mut controls = row()
        .key("lm_controls")
        .gap(14.0)
        .items_center();
    if !online_kind {
        controls = controls
            .child(dot_switch("cover", "Cover", switches.use_online_cover, true, ()))
            .child(dot_switch("metadata", "Metadata", switches.use_online_metadata, true, ()));
    }
    controls = controls
        .child(dot_switch("lyrics", "Lyrics", state.lyrics_source.as_deref() == Some("online"), false, ()));

    let preview_names = resolve_preview_names(state.metadata_switch, false, state.selected_key.is_some());
    let selected_row = state.selected_key.as_deref().and_then(|key| state.rows.iter().find(|row| row.key == key));
    let (title, artist, album) = match (preview_names, selected_row) {
        (PreviewNames::Result, Some(row)) => (row.title.clone(), row.artists.clone(), row.album.clone()),
        _ => (state.song_line.clone(), state.artist.clone(), state.album.clone()),
    };

    let label_kind = resolve_lyrics_source_label(
        state.lyrics_source.as_deref(),
        state.selected_key.is_some(),
        state.marked_pure_music,
        state.has_local_lyrics,
        state.has_embedded_lyrics,
    );
    let status_text = match label_kind {
        LyricSourceLabel::Online => "AMLL DB",
        LyricSourceLabel::Embedded => "Embedded",
        LyricSourceLabel::Local => "Local file",
        LyricSourceLabel::PureMusic => "Instrumental",
        LyricSourceLabel::HasLocal => "Local file",
        LyricSourceLabel::HasEmbedded => "Embedded",
        LyricSourceLabel::None => "None",
    };
    let tone = resolve_status_tone(state.lyrics_source.as_deref(), state.has_local_lyrics || state.has_embedded_lyrics);
    let (tone_bg, tone_fg) = match tone {
        StatusTone::Blue => (srgba(0x3b82f6, 0.2), srgba(0x93c5fd, 1.0)),
        StatusTone::Green => (srgba(0x22c55e, 0.2), srgba(0x86efac, 1.0)),
        StatusTone::Muted => (srgba(INK, 0.1), srgba(INK, 0.5)),
    };

    let mut preview = col().key("lm_preview").w_full().h(120.0).gap(4.0).padding(6.0).radius(8.0).fill(srgba(INK, 0.04));
    preview = match (&state.preview_lines, state.selected_key.is_some()) {
        (Some(lines), true) if !lines.is_empty() => {
            let mut list = preview;
            for line in lines.iter().take(4) {
                list = list.child(label(line, 11.0, 400.0, dim));
            }
            if state.preview_pure_music {
                list.child(label("(marked instrumental by the source)", 10.0, 400.0, faint))
            } else {
                list
            }
        }
        (Some(_), true) => preview.child(label(if state.preview_failed { "The lyric could not be fetched" } else { "No lyric lines" }, 11.0, 400.0, faint)),
        (None, true) => preview.child(label("Fetching the lyric…", 11.0, 400.0, faint)),
        _ => preview.child(label("Choose a result to preview its lyric", 11.0, 400.0, faint)),
    };

    let right = col()
        .key("lm_right")
        .w(300.0)
        .h_full()
        .padding(14.0)
        .gap(10.0)
        .items_center()
        .child(el().key("lm_cover").w(110.0).h(110.0).radius(14.0).fill(srgba(INK, 0.08)))
        .child(controls)
        .child(label(&title, 15.0, 700.0, ink))
        .child(label(&artist, 12.0, 500.0, dim))
        .child(label(&album, 11.0, 400.0, faint))
        .child(
            row()
                .key("lm_status")
                .gap(6.0)
                .items_center()
                .child(label("Lyrics source", 11.0, 400.0, faint))
                .child(pill("lm_status_pill", status_text, tone_bg, tone_fg)),
        )
        .child(preview);

    // ---- footer: no-match + pure-music on the left, cancel + save on the right ----
    let pure_label = if state.marked_pure_music { "Unmark instrumental" } else { "Mark instrumental" };
    let pure_bg = if state.marked_pure_music { srgba(VIOLET, 0.3) } else { srgba(VIOLET, 0.12) };
    let mut footer_left = row()
        .key("lm_footer_left")
        .gap(10.0);
    if !online_kind {
        footer_left = footer_left
        .child(
            folia_ui_rune::micro_motion::pressable(row()
                .key("lm_no_match")
                .radius(8.0)
                .fill(srgba(0xef4444, 0.12))
                .padding(8.0)
                .child(label("Don't use online data", 12.0, 400.0, srgba(0xf87171, 1.0)))
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.lyric_match_no_match())),
        )
        .child(
            folia_ui_rune::micro_motion::pressable(row()
                .key("lm_pure_music")
                .radius(8.0)
                .fill(pure_bg)
                .padding(8.0)
                .child(label(pure_label, 12.0, 400.0, srgba(0xc4b5fd, 1.0)))
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.lyric_match_toggle_pure_music())),
        );
    }

    let can_save = save_enabled(state.selected_key.is_some(), state.saving);
    let footer_right = row()
        .key("lm_footer_right")
        .gap(10.0)
        .child(
            folia_ui_rune::micro_motion::pressable(row()
                .key("lm_cancel")
                .radius(8.0)
                .fill(srgba(INK, 0.07))
                .padding(8.0)
                .child(label("Cancel", 12.0, 400.0, ink))
                .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.close_lyric_match())),
        )
        .child(
            folia_ui_rune::micro_motion::pressable(row()
                .key("lm_save")
                .radius(8.0)
                .fill(if can_save { srgba(0x3b82f6, 0.9) } else { srgba(0x3b82f6, 0.35) })
                .padding(8.0)
                .child(label(if state.saving { "Matching…" } else { "Save" }, 12.0, 500.0, srgba(INK, 1.0)))
                .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| {
                    if can_save {
                        s.lyric_match_save();
                    }
                })),
        );

    let footer = row()
        .key("lm_footer")
        .w_full()
        .padding(12.0)
        .child(footer_left)
        .child(el().grow(1.0).min_w(0.0))
        .child(footer_right);

    let width = 840.0f32.min(viewport.0 as f32 - 48.0);
    let height = 560.0f32.min(viewport.1 as f32 - 48.0);
    let x = ((viewport.0 as f32) - width) / 2.0;
    let y = ((viewport.1 as f32) - height) / 2.0;

    let header = col()
        .key("lm_header")
        .w_full()
        .gap(3.0)
        .padding(12.0)
        .child(
            row()
                .key("lm_title_row")
                .w_full()
                .items_center()
                .child(label("Match lyrics", 16.0, 700.0, ink))
                .child(el().grow(1.0).min_w(0.0))
                .child(
                    label("✕", 14.0, 400.0, dim)
                        .key("lm_close")
                        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.close_lyric_match()),
                ),
        )
        .child(label(&state.song_line, 12.0, 500.0, dim))
        .child(label(&state.file_name, 10.5, 400.0, faint));

    let body = row().key("lm_body").w_full().h(height - 150.0).child(left).child(right);

    let window = col()
        .key("lyric_match_window")
        .w(width)
        .h(height)
        .pin(Some(x), Some(y), None, None)
        .radius(16.0)
        .fill(srgba(0x18181b, 0.98))
        .border(1.0, border)
        .child(header)
        .child(body)
        .child(footer);

    // The dimmed page around the window; a press on it closes (upstream
    // closesOnBackdropClick — a press that began inside the window does not, and
    // rune's hit routing gives the same because the window eats its own presses).
    let backdrop = el()
        .key("lyric_match_backdrop")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(srgba(0x000000, 0.55))
        // Upstream modal scrims are backdrop-blur-xl.
        .backdrop_blur(24.0)
        .on_press(|s: &mut AppState, _tx: &mut rune::Tx| s.close_lyric_match());

    Some(el().key("lyric_match_overlay").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(backdrop).child(window))
}
