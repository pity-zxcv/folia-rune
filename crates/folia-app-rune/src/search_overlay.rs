//! The search workspace overlay — upstream `SearchWorkspace` +
//! `SearchResultsList`/`SearchResultRow` ported for online song search.
//!
//! Upstream truths preserved:
//! - the draft input sits on top, Enter submits (upstream onSubmitSearch);
//! - result rows play on press with the whole result list as the queue, and
//!   carry the three row actions of upstream's SearchResultRow: collect to
//!   scratchpad (NotebookPen), save to playlist (Star), add to queue (Plus);
//! - paging appends through a "load more" affordance while `hasMore` holds;
//! - outside press dismisses without acting.
//!
//! D3-3/D3-4 completion: source tabs cover the active online provider, other
//! shown providers, local songs and configured Navidrome; kind tabs cover
//! songs/albums/playlists; recent search history rows render with pick/forget/
//! clear actions. Remaining visual divergence: no SearchComposition
//! suprematist backdrop and row actions stay always-visible rather than
//! hover-only (rune rows do not gate child visibility on hover).

use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::AppState;

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label(content: &str, size: f32, weight: f32, color: Color) -> El {
    text(content).font(TextStyle::new(size, weight)).color(color)
}

const ROW_H: f32 = 76.0;

fn format_duration(seconds: f64) -> String {
    let total = seconds.round() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// The overlay: an outside-press catcher under a window-filling card with the
/// input on top and the result rows below. Upstream's workspace covers the
/// nav rather than floating as a small dialog, so the card fills the window
/// with a margin.
pub fn search_workspace_overlay(s: &AppState, viewport: (f64, f64)) -> Option<El> {
    if !s.search_workspace.open {
        return None;
    }
    let ws = &s.search_workspace;
    let (vw, vh) = (viewport.0 as f32, viewport.1 as f32);
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 1.0);
    let accent = crate::capsule_host::current_theme_accent(s).unwrap_or_else(|| srgba(0x93c5fd, 1.0));

    let input = rune::text_input(&ws.edit, TextStyle::new(22.0, 700.0))
        .key("search_input")
        .single_line()
        .autofocus()
        .h(50.0)
        .w_full()
        .padding(4.0)
        .color(ink)
        .on_edit(|s: &mut AppState| &mut s.search_workspace.edit)
        .on_input_key(|s: &mut AppState, key: &rune::KeyEvent, _tx: &mut Tx| {
            if key.key == rune::Key::Enter {
                s.search_workspace_submit();
                return true;
            }
            if key.key == rune::Key::Escape {
                s.search_workspace_close();
                return true;
            }
            false
        });

    let active_source = ws.provider.clone();
    let sources: Vec<String> = s.search_workspace_sources();
    let mut source_row = row().key("search_source_tabs").gap(22.0).items_center();
    for source in sources {
        let active = source == active_source;
        let source_key = source.clone();
        let source_label = s.search_workspace_source_label(&source);
        source_row = source_row.child(
            el()
                .key(format!("search_source_{source}"))
                .h(24.0)
                .radius(12.0)
                .fill(if active { srgba(0xf0abfc, 0.2) } else { srgba(0xffffff, 0.04) })
                .padding(6.0)
                .child(label(&source_label, 11.0, if active { 600.0 } else { 400.0 }, if active { srgba(0xf0abfc, 1.0) } else { faint }))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_set_source(&source_key)),
        );
    }

    let kind = ws.kind;
    let mut tabs_row = row().key("search_kind_tabs").gap(28.0).items_end();
    for (number, tab_kind, tab_label) in [
        ("01", crate::online_host::SearchKind::Song, "Songs"),
        ("02", crate::online_host::SearchKind::Album, "Albums"),
        ("03", crate::online_host::SearchKind::Playlist, "Playlists"),
    ] {
        let active = kind == tab_kind;
        tabs_row = tabs_row.child(
            el()
                .key(format!("search_kind_{tab_label}"))
                .h(38.0)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_set_kind(tab_kind))
                .child(
                    row()
                        .gap(8.0)
                        .items_end()
                        .child(label(if active { "■" } else { "" }, 11.0, 700.0, accent))
                        .child(label(number, 11.0, 700.0, faint))
                        .child(label(tab_label, 30.0, 900.0, if active { ink } else { faint })),
                ),
        );
    }

    let chrome_rows: f32 = 3.0;
    let capacity = (((vh - 28.0 * 2.0 - 28.0 - 40.0) / ROW_H).floor() as usize).saturating_sub(chrome_rows as usize).max(4);
    let start = ws.scroll_rows.min(ws.results.len().saturating_sub(capacity));
    let end = (start + capacity).min(ws.results.len());
    let mut list = col().key("search_results").gap(0.0);
    for (index, track) in ws.results.iter().enumerate().take(end).skip(start) {
        let credits: Vec<String> = track
            .online_info
            .as_ref()
            .map(|info| info.artists.iter().map(|artist| artist.name.clone()).collect())
            .unwrap_or_default();
        let has_album = track.online_info.as_ref().is_some_and(|info| !info.album_id.is_empty());
        let album_name = track.album.clone().unwrap_or_default();
        let title = track.title.clone();
        let duration = format_duration(track.duration);
        let actions = row()
            .gap(6.0)
            .items_center()
            .child(
                el()
                    .key(format!("search_collect_{index}"))
                    .w(26.0)
                    .h(26.0)
                    .radius(6.0)
                    .fill(srgba(0xffffff, 0.05))
                    .padding(5.0)
                    .child(label("◈", 12.0, 400.0, faint))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_collect(index)),
            )
            .child(
                el()
                    .key(format!("search_save_{index}"))
                    .w(26.0)
                    .h(26.0)
                    .radius(6.0)
                    .fill(srgba(0xffffff, 0.05))
                    .padding(5.0)
                    .child(label("★", 12.0, 400.0, faint))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_save(index)),
            )
            .child(
                el()
                    .key(format!("search_enqueue_{index}"))
                    .w(26.0)
                    .h(26.0)
                    .radius(6.0)
                    .fill(srgba(0xffffff, 0.05))
                    .padding(5.0)
                    .child(label("+", 13.0, 500.0, faint))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_enqueue(index)),
            );
        let show_actions = ws.hovered_row == Some(index);
        let cover_hue = (track.id.unsigned_abs() % 360) as f32;
        let cover_fallback = folia_ui_rune::card::fallback_color(cover_hue, false, 0.95);
        let cover = el()
            .key(format!("search_cover_{index}"))
            .w(48.0)
            .h(48.0)
            .fill(cover_fallback)
            .center()
            .child(label("◉", 20.0, 400.0, Color { a: 0.42, ..ink }));
        let mut row_content = row()
            .gap(14.0)
            .items_center()
            .child(label(&format!("{:02}", index + 1), 12.0, 700.0, faint))
            .child(cover)
            .child(
                col()
                    .gap(3.0)
                    .w_full()
                    .child(label(&title, 15.0, 700.0, ink))
                    .child({
                        // Upstream SearchResultRow: the byline is per-artist
                        // link chips plus the album link, not plain text.
                        let mut byline = row().gap(4.0).items_center();
                        if credits.is_empty() {
                            byline = byline.child(label(&track.artist.clone().unwrap_or_default(), 12.0, 400.0, faint));
                        }
                        for (artist_index, name) in credits.iter().enumerate() {
                            byline = byline.child(
                                el()
                                    .key(format!("search_artist_{index}_{artist_index}"))
                                    .radius(4.0)
                                    .padding(1.0)
                                    .child(label(name, 12.0, 400.0, faint))
                                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_open_artist(index, artist_index)),
                            );
                        }
                        if has_album && !album_name.is_empty() {
                            byline = byline.child(
                                el()
                                    .key(format!("search_album_{index}"))
                                    .radius(4.0)
                                    .padding(1.0)
                                    .child(label(&format!("/ {album_name}"), 12.0, 400.0, faint))
                                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_open_album(index)),
                            );
                        }
                        byline
                    }),
            )
            .child(label(&duration, 12.0, 400.0, faint));
        if show_actions {
            row_content = row_content.child(actions);
        }
        list = list.child({
            let mut result_row = el()
                .key(format!("search_row_{index}"))
                .h(ROW_H)
                .w_full()
                .pl(18.0)
                .pr(14.0)
                .child(row_content)
                .on_hover_change(move |s: &mut AppState, inside: bool, _tx: &mut Tx| {
                    if inside {
                        s.search_workspace.hovered_row = Some(index);
                    } else if s.search_workspace.hovered_row == Some(index) {
                        s.search_workspace.hovered_row = None;
                    }
                })
                .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_play(index));
            if show_actions {
                result_row = result_row.fill(srgba(0xffffff, 0.04));
            }
            result_row
        });
    }

    if kind != crate::online_host::SearchKind::Song {
        for (index, collection) in ws.collections.iter().enumerate().take(end).skip(start) {
            let is_album = matches!(collection.kind, folia_omni::CollectionKind::Album);
            let byline = if is_album {
                collection.creator.clone().unwrap_or_default()
            } else {
                collection.creator.clone().unwrap_or_else(|| collection.provider.clone())
            };
            let name = collection.name.clone();
            let count = collection.track_count.map(|n| format!("{n} tracks")).unwrap_or_default();
            let art_hue = (collection.wall_id().unsigned_abs() % 360) as f32;
            let art_fallback = folia_ui_rune::card::fallback_color(art_hue, false, 0.95);
            let art = el()
                .key(format!("search_coll_art_{index}"))
                .w(58.0)
                .h(58.0)
                .fill(art_fallback)
                .center()
                .child(label(if is_album { "◉" } else { "▤" }, 22.0, 400.0, Color { a: 0.40, ..ink }));
            let row_content = row()
                .gap(14.0)
                .items_center()
                .child(label(&format!("{:02}", index + 1), 12.0, 700.0, faint))
                .child(art)
                .child(
                    col()
                        .gap(3.0)
                        .w_full()
                        .child(label(&name, 15.0, 700.0, ink))
                        .child(label(&byline, 12.0, 400.0, faint)),
                )
                .child(label(&count, 12.0, 400.0, faint))
                .child(label("↗", 14.0, 400.0, faint));
            list = list.child(
                el()
                    .key(format!("search_coll_row_{index}"))
                    .h(84.0)
                    .w_full()
                    .pl(18.0)
                    .pr(14.0)
                    .child(row_content)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_open_collection(index)),
            );
        }
    }

    // Recent searches: shown above an empty result list (most recent first), each
    // chip searches again and the × forgets it; the header's Clear empties all.
    if ws.edit.text.trim().is_empty() && ws.results.is_empty() && ws.collections.is_empty() && !s.settings.search.history.is_empty() {
        let history_title = s.i18n.lookup("home.searchHistory").unwrap_or("Recent searches");
        let clear_label = s.i18n.lookup("home.searchHistoryClear").unwrap_or("Clear");
        let mut chips = row().key("search_history_chips").gap(6.0).items_center();
        for (index, query) in s.settings.search.history.iter().enumerate() {
            let pick = query.clone();
            let forget = query.clone();
            chips = chips.child(
                el()
                    .key(format!("search_history_chip_{index}"))
                    .h(26.0)
                    .radius(13.0)
                    .fill(srgba(0xffffff, 0.07))
                    .padding(6.0)
                    .child(
                        row().gap(4.0).items_center()
                            .child(
                                el().key(format!("search_history_pick_{index}"))
                                    .padding(3.0)
                                    .child(label(query, 11.5, 400.0, ink))
                                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_workspace_pick_history(&pick)),
                            )
                            .child(
                                el().key(format!("search_history_forget_{index}"))
                                    .padding(3.0)
                                    .child(label("×", 11.0, 400.0, faint))
                                    .on_press(move |s: &mut AppState, _tx: &mut Tx| s.search_history_forget(&forget)),
                            ),
                    ),
            );
        }
        list = list
            .child(
                row().key("search_history_header").w_full().items_center().gap(8.0)
                    .child(label(history_title, 11.0, 500.0, faint))
                    .child(el().grow(1.0))
                    .child(
                        el().key("search_history_clear").padding(4.0)
                            .child(label(clear_label, 11.0, 500.0, accent))
                            .on_press(|s: &mut AppState, _tx: &mut Tx| s.search_history_clear()),
                    ),
            )
            .child(chips);
    }

    if ws.searching {
        list = list.child(el().key("search_busy").h(30.0).padding(8.0).child(label("Searching…", 12.0, 400.0, faint)));
    }
    if let Some(error) = ws.error.as_ref() {
        list = list.child(el().key("search_error").h(30.0).padding(8.0).child(label(error, 12.0, 400.0, srgba(0xfca5a5, 1.0))));
    }
    if ws.has_more && !ws.searching {
        let text_label = if ws.loading_more { "Loading…" } else { "Load more" };
        list = list.child(
            el()
                .key("search_more")
                .h(34.0)
                .w_full()
                .radius(8.0)
                .fill(srgba(0xffffff, 0.04))
                .padding(9.0)
                .child(label(text_label, 12.0, 500.0, accent))
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.search_workspace_load_more()),
        );
    }

    let header = row()
        .gap(14.0)
        .items_center()
        .child(el().key("search_field_mark").w(12.0).h(12.0).fill(accent))
        .child(
            el()
                .key("search_field")
                .grow(1.0)
                .border(2.0, ink)
                .child(input),
        )
        .child(
            el()
                .key("search_close")
                .w(44.0)
                .h(44.0)
                .border(1.5, ink)
                .center()
                .child(label("✕", 18.0, 400.0, ink))
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.search_workspace_close()),
        );

    let content_w = (vw - 176.0).max(420.0).min(1024.0);
    let content_x = ((vw - content_w) / 2.0).max(0.0);
    let results_y = 177.0;
    let results_h = (vh - 28.0 - results_y - 20.0).max(160.0);
    let scroll = el()
        .key("search_scroll")
        .w_full()
        .h_full()
        .child(list)
        .on_wheel(move |s: &mut AppState, ev: rune::WheelEvent, _tx: &mut Tx| {
            s.search_workspace_wheel(ev.dy as f64, capacity);
            true
        });
    let page = el()
        .key("search_page")
        .absolute(content_x, 28.0)
        .w(content_w)
        .h((vh - 56.0).max(200.0))
        .child(col().key("search_header").gap(14.0).child(header).child(source_row).child(tabs_row))
        .child(
            el()
                .key("search_results_plane")
                .absolute(0.0, results_y)
                .w_full()
                .h(results_h)
                .fill(srgba(0x08080a, 0.88))
                .child(scroll),
        );

    // SearchComposition's static end-state: accent slab, hollow disc, dot,
    // thick bar, hairlines, hatch and the faint oversized query. Rune has no
    // clip-path/repeating-gradient primitive, so the slab and hatch use their
    // bounding geometry; the large masses carry most of the composition.
    let mut composition = el().key("search_composition").w_full().h_full();
    composition = composition
        .child(el().key("search_slab").absolute(vw - 500.0, -30.0).w(560.0).h(330.0).fill(Color { a: 0.92, ..accent }))
        .child(el().key("search_disc").absolute(-80.0, vh - 300.0).w(430.0).h(430.0).radius(215.0).border(1.5, Color { a: 0.22, ..ink }))
        .child(el().key("search_dot").absolute(195.0, vh - 210.0).w(70.0).h(70.0).radius(35.0).fill(Color { a: 0.85, ..ink }))
        .child(el().key("search_bar").absolute(vw - 500.0, 275.0).w(520.0).h(14.0).fill(ink))
        .child(el().key("search_line_a").absolute(-80.0, 224.0).w(vw + 160.0).h(1.0).rotate(-0.157).fill(Color { a: 0.14, ..ink }))
        .child(el().key("search_line_b").absolute(-80.0, 576.0).w(vw + 160.0).h(1.0).rotate(0.07).fill(Color { a: 0.14, ..ink }))
        .child(el().key("search_hatch").absolute(vw - 110.0, 460.0).w(64.0).h(64.0).fill(Color { a: 0.16, ..ink }));
    if !ws.submitted.trim().is_empty() {
        let vertical_word = ws.submitted.trim().chars().take(12).collect::<Vec<_>>().into_iter().map(|ch| ch.to_string()).collect::<Vec<_>>().join("\n");
        composition = composition.child(
            text(vertical_word)
                .key("search_vertical_word")
                .font(TextStyle::new(58.0, 900.0))
                .color(Color { a: 0.05, ..ink })
                .absolute(4.0, 72.0),
        );
    }

    Some(
        el()
            .key("search_stack")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .fill(srgba(0x08080a, 0.98))
            .child(composition)
            .child(page),
    )
}
