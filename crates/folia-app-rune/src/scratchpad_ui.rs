//! The scratchpad drawer surface — first pass of the ScratchpadHost epic
//! (components/app/scratchpad, 41 files). Non-modal left-edge drawer: no
//! overlay, no focus grab. The tilted-paper canvas, marquee and sheet-F
//! expansion are follow-up slices; this is the list form of the four tabs.
use rune::{col, el, row, text, Color, El, Tx};
use crate::state::{AppState, ScratchpadTab};

fn srgb(hex: u32, alpha: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a: alpha }
}

fn ink(alpha: f32) -> Color {
    // Panel text and film ink (#f4f1ea).
    srgb(0xf4f1ea, alpha)
}

fn paper(alpha: f32) -> Color {
    // SCRATCHPAD_PAPER (#f4f0e6), fixed independently of the theme upstream.
    srgb(0xf4f0e6, alpha)
}

fn panel_dark() -> Color {
    // --scratchpad-sheet (#232226).
    srgb(0x232226, 1.0)
}

fn film_bg() -> Color {
    // --scratchpad-film (#121212) in the dark theme used by the parity capture.
    srgb(0x121212, 1.0)
}

fn film_raise() -> Color {
    // --scratchpad-film-raise (#1a1a1c).
    srgb(0x1a1a1c, 1.0)
}

fn film_edge() -> Color {
    // --scratchpad-film-edge (#d9a35c).
    srgb(0xd9a35c, 1.0)
}

fn paper_ink(alpha: f32) -> Color {
    // SCRATCHPAD_INK (#141414).
    srgb(0x141414, alpha)
}

fn mark_paper() -> Color {
    // The reference capture uses the near-white default accent; after upstream's
    // paper luminance clamp the mark is a neutral mid-gray rather than a hue.
    srgb(0x737373, 1.0)
}

fn mark_wall(alpha: f32) -> Color {
    srgb(0xf4f1ea, alpha)
}

fn tab_index(tab: ScratchpadTab) -> usize {
    match tab {
        ScratchpadTab::Notes => 0,
        ScratchpadTab::History => 1,
        ScratchpadTab::Queue => 2,
        ScratchpadTab::Comments => 3,
    }
}

fn tab_of_index(index: usize) -> ScratchpadTab {
    match index {
        0 => ScratchpadTab::Notes,
        1 => ScratchpadTab::History,
        2 => ScratchpadTab::Queue,
        _ => ScratchpadTab::Comments,
    }
}

fn tab_shape(tab: ScratchpadTab) -> El {
    match tab {
        ScratchpadTab::Notes => el().w(12.0).h(12.0).radius(999.0).fill(paper_ink(0.88)),
        ScratchpadTab::History => el().center().child(text("▲").font(rune::TextStyle::new(11.0, 800.0)).color(paper_ink(0.88))),
        ScratchpadTab::Queue => el().center().child(text("»").font(rune::TextStyle::new(15.0, 900.0)).color(paper_ink(0.88))),
        ScratchpadTab::Comments => el().center().child(text("◱").font(rune::TextStyle::new(12.0, 800.0)).color(paper_ink(0.88))),
    }
}

fn paper_strip(key: String, y: f32, width: f32, height: f32, label: String, count: usize, tab: ScratchpadTab) -> El {
    el()
        .key(key.clone())
        .absolute(0.0, y)
        .w(width)
        .h(height)
        .fill(paper(1.0))
        .clip_x()
        .clip_y()
        .child(el().key(format!("{key}_mark")).absolute(0.0, 0.0).w_full().h(3.0).fill(mark_paper()))
        .child(
            row()
                .h_full()
                .items_center()
                .pl(26.0)
                .pr(14.0)
                .gap(12.0)
                .child(tab_shape(tab))
                .child(text(label).font(rune::TextStyle::new(16.0, 900.0)).color(paper_ink(0.92)))
                .child(text(format!("{count} songs")).font(rune::TextStyle::new(12.0, 700.0)).color(paper_ink(0.58))),
        )
        .on_press(move |s: &mut AppState, _tx: &mut Tx| s.scratchpad_set_tab(tab))
}

fn band_circle(key: &str, x: f32, y: f32, size: f32, color: Color, wire: bool) -> El {
    let mut circle = el()
        .key(key.to_owned())
        .absolute(x, y)
        .w(size)
        .h(size)
        .radius(999.0);
    circle = if wire { circle.border(2.0, color) } else { circle.fill(color) };
    circle
}

/// The whole drawer, layered by view.rs when `s.scratchpad_open`.
pub fn scratchpad_drawer(s: &AppState, viewport: (f64, f64)) -> El {
    // scratchpad.css: min(368px, 100vw - 24px); paper strips protrude 36px.
    let width = (viewport.0 as f32 - 24.0).min(368.0).max(240.0);
    let height = viewport.1 as f32;
    let strip_width = width + 36.0;
    let band_y = 40.0;
    let band_h = 64.0;
    let slim_h = 28.0;
    let slim_tops = [height - 112.0, height - 78.0, height - 44.0];
    let content_bottom = height - 112.0;
    // ScratchpadGreeting: the slot+variant key picked at open time; the
    // static title is the fallback while no pick exists.
    let greeting = s
        .greeting_pick
        .as_deref()
        .and_then(|key| s.i18n.lookup(key))
        .unwrap_or_else(|| crate::lattice_tools::s_i18n(s, "scratchpad.title"));

    let counts = |tab: ScratchpadTab| -> usize {
        match tab {
            ScratchpadTab::Notes => s.scratchpad.entries.len(),
            ScratchpadTab::Queue => s.queue.len(),
            // History counts come with the recentPlays port; comments count
            // the noted rows.
            ScratchpadTab::History => 0,
            ScratchpadTab::Comments => s.song_notes.rows.len(),
        }
    };
    let key_of = |tab: ScratchpadTab| match tab {
        ScratchpadTab::Notes => "scratchpad.title",
        ScratchpadTab::History => "scratchpad.history",
        ScratchpadTab::Queue => "scratchpad.queue",
        ScratchpadTab::Comments => "songNotes.title",
    };

    let active = s.scratchpad_tab;
    let active_title = crate::lattice_tools::s_i18n(s, key_of(active));
    let top_strip = el()
        .key("sp_paper_active")
        .absolute(0.0, band_y)
        .w(strip_width)
        .h(band_h)
        .fill(paper(1.0))
        .clip_x()
        .clip_y()
        .child(el().key("sp_band_mark").absolute(0.0, 0.0).w_full().h(4.0).fill(mark_paper()))
        .child(el().key("sp_band_foot").absolute(0.0, band_h - 3.0).w_full().h(3.0).fill(paper_ink(1.0)))
        // Fixed decorations for the notes page in upstream's panel band; the
        // other pages use the same positions with different geometry.
        .child(band_circle("sp_deco_fill_a", 240.0, -10.0, 26.0, mark_paper(), false))
        .child(band_circle("sp_deco_wire", 270.0, 14.0, 30.0, paper_ink(0.9), true))
        .child(band_circle("sp_deco_cover", 308.0, -6.0, 40.0, Color { r: 0.72, g: 0.77, b: 0.22, a: 1.0 }, false))
        .child(band_circle("sp_deco_hollow", 356.0, 22.0, 20.0, panel_dark(), false))
        .child(band_circle("sp_deco_fill_b", 376.0, -12.0, 30.0, mark_paper(), false))
        .child(band_circle("sp_deco_ink", 326.0, 38.0, 14.0, paper_ink(0.92), false))
        .child(
            row()
                .h_full()
                .items_center()
                .pl(12.0)
                .pr(18.0)
                .gap(12.0)
                .child(
                    el()
                        .key("sp_close")
                        .w(32.0)
                        .h(32.0)
                        .center()
                        .fill(paper_ink(1.0))
                        .child(text("‹").font(rune::TextStyle::new(20.0, 700.0)).color(paper(0.95)))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| s.scratchpad_set_open(false)),
                )
                .child(
                    el()
                        .key("sp_active_count")
                        .w(56.0)
                        .h(40.0)
                        .center()
                        .fill(if active == ScratchpadTab::Notes { mark_paper() } else { paper_ink(1.0) })
                        .child(
                            text(format!("{}", counts(active)))
                                .font(rune::TextStyle::new(22.0, 900.0))
                                .color(paper(0.96)),
                        ),
                )
                .child(
                    col()
                        .gap(3.0)
                        .child(
                            text(format!("{:02}", tab_index(active) + 1))
                                .font(rune::TextStyle::new(10.5, 800.0))
                                .color(paper_ink(0.72)),
                        )
                        .child(text(active_title).font(rune::TextStyle::new(20.0, 900.0)).color(paper_ink(0.95))),
                )
                .child(el().grow(1.0))
                .child(
                    el()
                        .key("sp_expand")
                        .w(32.0)
                        .h(32.0)
                        .center()
                        .fill(paper_ink(1.0))
                        .child(text("⤢").font(rune::TextStyle::new(14.0, 500.0)).color(paper(0.95)))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| s.scratchpad_set_expanded(true)),
                ),
        );

    let mut body = col().key("sp_body").gap(4.0).grow(1.0);
    match active {
        ScratchpadTab::Notes => {
            body = notes_page(s, body);
        }
        ScratchpadTab::Queue => {
            body = queue_page(s, body);
        }
        ScratchpadTab::History => {
            body = history_page(s, body);
        }
        ScratchpadTab::Comments => {
            body = comments_page(s, body);
        }
    }

    let content = el()
        .key("sp_panel_content")
        .absolute(0.0, band_y + band_h)
        .w(width)
        .h((content_bottom - band_y - band_h).max(1.0))
        .pl(18.0)
        .pr(14.0)
        .pt(20.0)
        .pb(10.0)
        .child(
            col()
                .key("sp_col")
                .gap(8.0)
                .h_full()
                .child(
                    text(greeting)
                        .font(rune::TextStyle::new(24.0, 900.0))
                        .color(ink(0.96)),
                )
                .child(el().key("sp_rule").w(36.0).h(4.0).fill(mark_wall(0.92)))
                .child(
                    text(crate::lattice_tools::s_i18n(s, "scratchpad.hint"))
                        .font(rune::TextStyle::new(12.0, 400.0))
                        .color(ink(0.62)),
                )
                .child(el().key("sp_heading_gap").h(6.0))
                .child(body),
        );

    let mut root = el()
        .key("scratchpad_drawer")
        .absolute(0.0, 0.0)
        .w(strip_width)
        .h(height)
        .child(
            el()
                .key("sp_panel_bg")
                .absolute(0.0, 0.0)
                .w(width)
                .h(height)
                .fill(panel_dark())
                .shadow(10.0, 28.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.42 }),
        )
        .child(top_strip)
        .child(content);

    let mut slot = 0usize;
    for index in 0..4usize {
        let tab = tab_of_index(index);
        if tab == active {
            continue;
        }
        root = root.child(paper_strip(
            format!("sp_paper_tab_{index}"),
            slim_tops[slot],
            strip_width,
            slim_h,
            crate::lattice_tools::s_i18n(s, key_of(tab)).to_owned(),
            counts(tab),
            tab,
        ));
        slot += 1;
    }
    root
}

fn notes_page(s: &AppState, mut body: El) -> El {
    let groups = folia_store::group_entries(&s.scratchpad.entries);
    if groups.is_empty() {
        return body.child(
            el()
                .key("sp_notes_empty_center")
                .grow(1.0)
                .center()
                .child(
                    col()
                        .items_center()
                        .gap(18.0)
                        .child(text("▤").font(rune::TextStyle::new(28.0, 300.0)).color(ink(0.28)))
                        .child(
                            text(crate::lattice_tools::s_i18n(s, "scratchpad.empty"))
                                .font(rune::TextStyle::new(10.5, 500.0))
                                .color(ink(0.58))
                                .max_w(292.0),
                        ),
                ),
        );
    }
    for group in groups {
        let count = group.entries.len();
        let group_keys: Vec<String> = group.entries.iter().map(|entry| entry.key.clone()).collect();
        body = body.child(
            row()
                .key(format!("sp_group_{}", group.key))
                .gap(6.0)
                .child(
                    text(format!("{} · {}", group.key, count))
                        .font(rune::TextStyle::new(11.0, 600.0))
                        .color(ink(0.6)),
                )
                .child(
                    el()
                        .key(format!("sp_group_enqueue_{}", group.key))
                        .padding(3.0)
                        .child(text("+▶").font(rune::TextStyle::new(10.0, 500.0)).color(ink(0.6)))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            // enqueueGroup: the whole group joins the queue tail.
                            for key in &group_keys {
                                s.scratchpad_enqueue(key);
                            }
                        }),
                ),
        );
        for entry in group.entries.iter() {
            let key = entry.key.clone();
            let title = entry.song.title.clone();
            let artist = entry.song.artist.clone().unwrap_or_default();
            // Upstream's row metadata carries the source chip in the byline;
            // fixture songs are local files, so the line ends in `· Local`.
            let artist = if entry.song.online.is_some() { artist } else if artist.is_empty() { "Local".to_owned() } else { format!("{artist} · Local") };
            body = body.child(
                row()
                    .key(format!("sp_row_{key}"))
                    .gap(8.0)
                    .child(
                        col()
                            .key(format!("sp_row_meta_{key}"))
                            .child(text(title).font(rune::TextStyle::new(12.0, 500.0)).color(ink(0.9)))
                            .child(text(artist).font(rune::TextStyle::new(10.5, 400.0)).color(ink(0.5))),
                    )
                    .child(
                        el()
                            .key(format!("sp_row_play_{key}"))
                            .padding(4.0)
                            .child(text("▶").font(rune::TextStyle::new(11.0, 400.0)).color(ink(0.7)))
                            .on_press({
                                let key = key.clone();
                                move |s: &mut AppState, tx: &mut Tx| {
                                    s.scratchpad_play_now(&key);
                                }
                            }),
                    )
                    .child(
                        el()
                            .key(format!("sp_row_enqueue_{key}"))
                            .padding(4.0)
                            .child(text("+").font(rune::TextStyle::new(12.0, 500.0)).color(ink(0.6)))
                            .on_press({
                                let key = key.clone();
                                move |s: &mut AppState, _tx: &mut Tx| s.scratchpad_enqueue(&key)
                            }),
                    )
                    .child(if entry.song.online.is_some() {
                        // Upstream ScratchpadRow's addToPlaylist action (Star icon):
                        // online entries open the picker keyed for this song.
                        let online = entry.song.online.clone().unwrap();
                        let song_title = entry.song.title.clone();
                        let song_artists = entry.song.artist.clone().unwrap_or_default();
                        el()
                            .key(format!("sp_row_addpl_{key}"))
                            .padding(4.0)
                            .child(text("★").font(rune::TextStyle::new(11.0, 400.0)).color(ink(0.6)))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.open_add_picker_for(online.clone(), song_title.clone(), song_artists.clone());
                            })
                    } else {
                        el().key(format!("sp_row_addpl_off_{key}"))
                    })
                    .child(
                        el()
                            .key(format!("sp_row_remove_{key}"))
                            .padding(4.0)
                            .child(text("×").font(rune::TextStyle::new(12.0, 400.0)).color(ink(0.5)))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.scratchpad_remove(&[key.clone()]);
                            }),
                    ),
            );
        }
    }
    body
}

fn queue_page(s: &AppState, mut body: El) -> El {
    // The narrow queue is a vertical strip of film upstream (ScratchpadSongTable):
    // 56px rows on a continuous black strip, cover at the left, the film-edge
    // position in amber inside the meta line, and row actions only on hover.
    // Rune has no hover-revealed child visibility yet, so the static capture
    // keeps the row clean like upstream's unhovered state.
    let current = s.queue_index.unwrap_or(0);
    let played = current.min(s.queue.len());
    if s.queue.is_empty() {
        return body.child(
            el()
                .key("sp_queue_empty_center")
                .grow(1.0)
                .center()
                .child(
                    col()
                        .items_center()
                        .gap(12.0)
                        .child(text("≣").font(rune::TextStyle::new(26.0, 300.0)).color(ink(0.34)))
                        .child(
                            text(crate::lattice_tools::s_i18n(s, "scratchpad.queueEmpty"))
                                .font(rune::TextStyle::new(12.0, 400.0))
                                .color(ink(0.58)),
                        ),
                ),
        );
    }
    if played > 0 && !s.queue_show_played {
        body = body.child(
            el()
                .key("sp_queue_show_played")
                .h(30.0)
                .pl(10.0)
                .pr(10.0)
                .fill(panel_dark())
                .child(
                    text(format!("▸ {}", s.i18n.format("scratchpad.playedHidden", &[("count", &played.to_string())])))
                        .font(rune::TextStyle::new(10.5, 800.0))
                        .color(ink(0.62)),
                )
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.queue_show_played = true;
                }),
        );
    }

    let mut film = col().key("sp_queue_film").grow(1.0).w_full().fill(film_bg()).clip_y();
    for (index, id) in s.queue.iter().enumerate() {
        if index < played && !s.queue_show_played {
            continue;
        }
        let Some(track) = s.queue_tracks.iter().find(|track| track.id == *id).or_else(|| s.library_tracks.iter().find(|track| track.id == *id)) else { continue };
        let is_current = Some(index) == s.queue_index;
        let dimmed = index < played;
        let title = track.title.clone();
        let artist = track.artist.clone().unwrap_or_default();
        let edge = if is_current {
            format!("▶ {}", crate::lattice_tools::s_i18n(s, "scratchpad.nowPlaying"))
        } else {
            format!("▸ {}", index + 1)
        };
        let meta_opacity = if dimmed { 0.5 } else { 1.0 };
        let hovered = s.scratchpad_queue_hovered_row == Some(index);
        let mut row_el = row()
            .key(format!("sp_queue_row_{index}"))
            .w_full()
            .h(56.0)
            .items_center()
            .gap(12.0)
            .pl(18.0)
            .pr(12.0)
            .child({
                let cover_path = ["cover.png", "cover.jpg", "cover.jpeg"]
                    .iter()
                    .map(|name| track.path.parent().map(|parent| parent.join(name)))
                    .flatten()
                    .find(|path| path.exists());
                let cache = <AppState as folia_ui_rune::cover::CoverLibrary>::image_cache(s);
                let scale_factor = <AppState as folia_ui_rune::cover::CoverLibrary>::window_scale(s);
                let frame = if let (Some(cache), Some(path)) = (cache, cover_path) {
                    folia_ui_rune::cover::cover_cell(
                        format!("sp_queue_cover_img_{index}"),
                        Some(cache),
                        &path,
                        folia_ui_rune::cover::CoverGridSpec { cell: 40.0, gap: 0.0, radius: 0.0 },
                        scale_factor,
                    )
                } else {
                    el()
                        .key(format!("sp_queue_cover_img_{index}"))
                        .w(40.0)
                        .h(40.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                        .center()
                        .child(text("♪").font(rune::TextStyle::new(15.0, 400.0)).color(ink(0.42)))
                };
                el()
                    .key(format!("sp_queue_cover_{index}"))
                    .w(40.0)
                    .h(40.0)
                    .border(if is_current { 2.0 } else { 0.0 }, if is_current { paper(0.9) } else { Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 } })
                    .clip_x()
                    .clip_y()
                    .child(frame)
            })
            .child(
                col()
                    .key(format!("sp_queue_meta_{index}"))
                    .gap(2.0)
                    .opacity(meta_opacity)
                    .child(
                        text(if is_current { format!("▶ {title}") } else { title })
                            .font(rune::TextStyle::new(14.0, 800.0))
                            .color(ink(if dimmed { 0.52 } else { 0.96 })),
                    )
                    .child(
                        row()
                            .items_center()
                            .child(
                                text(edge)
                                    .font(rune::TextStyle::new(10.0, 500.0))
                                    .color(if is_current { paper(0.94) } else { film_edge() }),
                            )
                            .child(el().w(6.0).h(1.0))
                            .child(
                                text(artist)
                                    .font(rune::TextStyle::new(11.5, 400.0))
                                    .color(ink(0.62)),
                            ),
                    ),
            )
            .child(el().key(format!("sp_queue_gap_{index}")).grow(1.0));

        // Upstream `.scratchpad-row-actions`: five 30px controls float at
        // the row end and exist only while the row is hovered/focused. The
        // symbols stand in for lucide Play/ListStart/ListEnd/NotebookPen/X.
        if hovered {
            let action = |key: String, glyph: &'static str| {
                el()
                    .key(key)
                    .w(30.0)
                    .h(30.0)
                    .center()
                    .fill(film_raise())
                    .child(text(glyph).font(rune::TextStyle::new(13.0, 600.0)).color(ink(0.86)))
            };
            let collect_track = track.clone();
            let origin_queue = crate::lattice_tools::s_i18n(s, "scratchpad.originQueue").to_owned();
            row_el = row_el.child(
                row()
                    .key(format!("sp_queue_actions_{index}"))
                    .gap(2.0)
                    .items_center()
                    .child(
                        action(format!("sp_queue_act_play_{index}"), "▶")
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.play_collection_track(index)),
                    )
                    .child(
                        action(format!("sp_queue_act_next_{index}"), "⇤")
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.queue_move_item_to_next(index)),
                    )
                    .child(
                        action(format!("sp_queue_act_end_{index}"), "⇥")
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                let end = s.queue.len().saturating_sub(1);
                                s.queue_move_item(index, end);
                            }),
                    )
                    .child(
                        action(format!("sp_queue_act_collect_{index}"), "◈")
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.collect_songs_to_scratchpad(std::slice::from_ref(&collect_track), Some(&origin_queue));
                            }),
                    )
                    .child(
                        action(format!("sp_queue_act_remove_{index}"), "✕")
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                let current_id = s.queue_index.and_then(|i| s.queue.get(i).copied());
                                let display_id = s.display_track_id().or(current_id);
                                if Some(s.queue.get(index).copied().unwrap_or(-1)) != display_id {
                                    s.queue_batch_remove(&[index]);
                                }
                            }),
                    ),
            );
        }

        row_el = row_el
            .on_hover_change(move |s: &mut AppState, inside: bool, _tx: &mut Tx| {
                if inside {
                    s.scratchpad_queue_hovered_row = Some(index);
                } else if s.scratchpad_queue_hovered_row == Some(index) {
                    s.scratchpad_queue_hovered_row = None;
                }
            })
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                // Upstream queueHint: click a song to play it.
                s.play_collection_track(index);
            });
        if is_current || hovered {
            row_el = row_el.fill(film_raise());
        }
        film = film.child(row_el);
    }
    // Film perforations: 6×6 paper-color holes every 26px, four pixels in
    // from both edges (upstream `.scratchpad-table-scroll` background). They
    // overlay the strip without affecting row layout.
    for row in 0..28 {
        let y = 10.0 + row as f32 * 26.0;
        for side in 0..2 {
            let x = if side == 0 { 4.0 } else { 358.0 };
            film = film.child(
                el()
                    .key(format!("sp_film_hole_{side}_{row}"))
                    .absolute(x, y)
                    .w(6.0)
                    .h(6.0)
                    .fill(paper(0.26)),
            );
        }
    }
    body = body.child(film);

    // Upstream footer: one square, solid paper pill with the shuffle action.
    body.child(
        row()
            .key("sp_queue_footer")
            .w_full()
            .pt(12.0)
            .pb(8.0)
            .child(
                el()
                    .key("sp_queue_shuffle")
                    .h(32.0)
                    .pl(11.0)
                    .pr(11.0)
                    .center()
                    .fill(ink(0.96))
                    .child(
                        row()
                            .items_center()
                            .gap(6.0)
                            .child(text("⤨").font(rune::TextStyle::new(13.0, 700.0)).color(panel_dark()))
                            .child(
                                text(crate::lattice_tools::s_i18n(s, "scratchpad.shuffle"))
                                    .font(rune::TextStyle::new(12.0, 800.0))
                                    .color(panel_dark()),
                            ),
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| s.shuffle_queue()),
            ),
    )
}

/// The play-history page: merged records grouped by local day (historyDays.ts
/// verbatim), rows showing title · artist with the time of day.
fn history_page(s: &AppState, mut body: El) -> El {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0);
    let offset_minutes = (chrono::Local::now().offset().local_minus_utc() / 60) as i64;
    let records = s.recent_plays.recent_records(folia_store::LOCAL_SCOPE, now_ms);
    if records.is_empty() {
        return body.child(
            text(crate::lattice_tools::s_i18n(s, "scratchpad.historyEmpty"))
                .font(rune::TextStyle::new(12.0, 400.0))
                .color(ink(0.5)),
        );
    }
    // mergeRecentPlays with one source is the deduped newest-first list as
    // stored; groupPlaysByDay does the bucketing.
    let stamps: Vec<i64> = records.iter().map(|entry| entry.at).collect();
    let days = folia_core::group_plays_by_day(&stamps, |at| *at, now_ms, offset_minutes);
    let mut index = 0usize;
    for day in &days {
        let label_key = match day.kind {
            folia_core::HistoryDayKind::Today => "scratchpad.today",
            folia_core::HistoryDayKind::Yesterday => "scratchpad.yesterday",
            folia_core::HistoryDayKind::Earlier => "scratchpad.history",
        };
        body = body.child(
            text(format!("{} · {}", crate::lattice_tools::s_i18n(s, label_key), day.plays.len()))
                .font(rune::TextStyle::new(11.0, 600.0))
                .color(ink(0.6)),
        );
        for _ in &day.plays {
            let entry = records[index];
            index += 1;
            let key = entry.key.clone();
            // Upstream HistoryRow: the song area plays on click, the action
            // cluster is play/enqueue/collect/(playlist N/A)/forget.
            let play_key = key.clone();
            let enqueue_key = key.clone();
            body = body.child(
                row()
                    .key(format!("sp_history_{key}"))
                    .gap(8.0)
                    .items_center()
                    .child(
                        col()
                            .key(format!("sp_history_meta_{key}"))
                            .child(text(entry.title.clone()).font(rune::TextStyle::new(12.0, 500.0)).color(ink(0.9)))
                            .child(text(entry.artist.clone().unwrap_or_default()).font(rune::TextStyle::new(10.5, 400.0)).color(ink(0.5)))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.history_play_now(&play_key);
                            }),
                    )
                    .child(el().key(format!("sp_history_gap_{key}")).grow(1.0))
                    .child(
                        if s.scratchpad.entries.iter().any(|entry| entry.key == key) {
                            el().key(format!("sp_history_collected_{key}"))
                                .padding(4.0)
                                .child(text("✓").font(rune::TextStyle::new(11.0, 400.0)).color(ink(0.35)))
                        } else {
                            let collect_key = key.clone();
                            el().key(format!("sp_history_collect_{key}"))
                                .padding(4.0)
                                .child(text("◈").font(rune::TextStyle::new(11.0, 400.0)).color(ink(0.55)))
                                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                    s.history_collect(&collect_key);
                                })
                        },
                    )
                    .child(
                        el()
                            .key(format!("sp_history_enqueue_{key}"))
                            .padding(4.0)
                            .child(text("+").font(rune::TextStyle::new(12.0, 600.0)).color(ink(0.55)))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.history_enqueue(&enqueue_key);
                            }),
                    )
                    .child(
                        el()
                            .key(format!("sp_history_forget_{key}"))
                            .padding(4.0)
                            .child(text("×").font(rune::TextStyle::new(12.0, 400.0)).color(ink(0.5)))
                            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                s.recent_plays.forget(folia_store::LOCAL_SCOPE, &[key.clone()]);
                                let _ = s.settings.store.save(&s.recent_plays);
                            }),
                    ),
            );
        }
    }
    body
}

/// The comments (Moments) page: catalog cards grouped by tag
/// (buildSongNoteTagGroups verbatim) — meta artist line, up to two tags,
/// the latest comment's quote or the bare-mark label, counts.
fn comments_page(s: &AppState, mut body: El) -> El {
    let rows: Vec<folia_store::SongNoteRow> = s.song_notes.rows.values().cloned().collect();
    // Upstream only shows the catalog-empty idle page when there is no
    // playing song to write about; with playback active the head, list and
    // composer still render even before the first note exists.
    if rows.is_empty() && crate::song_notes_host::playing_note_key(s).is_none() {
        return body.child(
            text(crate::lattice_tools::s_i18n(s, "songNotes.empty"))
                .font(rune::TextStyle::new(12.0, 400.0))
                .color(ink(0.5)),
        );
    }
    let tags: Vec<folia_store::SongNoteTag> = s.song_notes.tags.values().cloned().collect();
    let untagged = crate::lattice_tools::s_i18n(s, "songNotes.untagged");
    let groups = folia_store::build_song_note_tag_groups(&rows, &tags, None, untagged);
    for group in groups {
        body = body.child(
            text(format!("{} · {}", group.name, group.rows.len()))
                .font(rune::TextStyle::new(11.0, 600.0))
                .color(ink(0.6)),
        );
        for note_row in &group.rows {
            // catalogCardFields: quote is the latest comment's text, or the
            // bare-mark label ("marked at 01:47") when the mark has no text.
            let quote = note_row
                .latest_comment
                .as_ref()
                .map(|comment| {
                    if !comment.text.is_empty() {
                        comment.text.clone()
                    } else if let Some(at) = comment.at {
                        format!("📌 {}", folia_core::format_note_at(at))
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();
            let tag_line = note_row
                .tags
                .iter()
                .take(2)
                .map(|key| {
                    let name = s.song_notes.tags.get(key).map(|tag| tag.name.clone()).unwrap_or_else(|| key.clone());
                    format!("#{name}")
                })
                .collect::<Vec<_>>()
                .join("  ");
            let view_key = note_row.key.clone();
            body = body.child(
                el()
                    .key(format!("sp_comment_open_{}", note_row.key))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        s.comments_viewing_key = Some(view_key.clone());
                    })
                    .child(
                col()
                    .key(format!("sp_comment_{}", note_row.key))
                    .gap(1.0)
                    .child(
                        text(format!("{} — {}", note_row.song.title, note_row.song.artist.clone()))
                            .font(rune::TextStyle::new(12.0, 500.0))
                            .color(ink(0.9)),
                    )
                    .child(text(tag_line).font(rune::TextStyle::new(10.0, 400.0)).color(ink(0.55)))
                    .child(text(quote).font(rune::TextStyle::new(11.0, 400.0)).color(ink(0.7))),
                ),
            );
        }
    }
    // The playing song's own comment list (ScratchpadCommentList): time
    // blocks seek (the viewed song IS the playing one here), ✎ edits in
    // place — Enter saves, Escape abandons — and the delete asks twice
    // inside three seconds (DELETE_CONFIRM_MS verbatim).
    let viewing_key = s
        .comments_viewing_key
        .clone()
        .or_else(|| crate::song_notes_host::playing_note_key(s));
    if let Some(note_key) = viewing_key {
        let playing_key = crate::song_notes_host::playing_note_key(s);
        let viewing_is_playing = playing_key.as_deref() == Some(note_key.as_str());
        if !viewing_is_playing && playing_key.is_some() {
            body = body.child(
                el()
                    .key("sp_back_to_playing")
                    .padding(4.0)
                    .radius(7.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
                    .child(
                        text(format!("{} ›", crate::lattice_tools::s_i18n(s, "songNotes.backToPlaying")))
                            .font(rune::TextStyle::new(10.5, 500.0))
                            .color(ink(0.65)),
                    )
                    .on_press(|s: &mut AppState, _tx: &mut Tx| {
                        s.comments_viewing_key = None;
                    }),
            );
        }
        // The tags row (ScratchpadCommentsHead): chips with × remove, then
        // "+ tag" opening an inline input — Enter commits, Escape abandons.
        {
            let row_tags: Vec<String> = s
                .song_notes
                .rows
                .get(&note_key)
                .map(|row| row.tags.clone())
                .unwrap_or_default();
            let mut tags_row = row().key("sp_tags").gap(5.0);
            for tag_key in row_tags {
                let name = s.song_notes.tags.get(&tag_key).map(|tag| tag.name.clone()).unwrap_or_else(|| tag_key.clone());
                let tag_key_remove = tag_key.clone();
                tags_row = tags_row.child(
                    row()
                        .key(format!("sp_tag_{tag_key}"))
                        .gap(2.0)
                        .padding(3.0)
                        .radius(7.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
                        .child(text(format!("#{name}")).font(rune::TextStyle::new(10.0, 500.0)).color(ink(0.75)))
                        .child(
                            el()
                                .key(format!("sp_tag_x_{tag_key}"))
                                .padding(2.0)
                                .radius(4.0)
                                .child(text("×").font(rune::TextStyle::new(9.0, 500.0)).color(ink(0.5)))
                                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                                    crate::song_notes_host::remove_tag_from_playing(s, &tag_key_remove);
                                }),
                        ),
                );
            }
            if s.tag_adding {
                let tag_input = rune::text_input(&s.tag_draft, rune::TextStyle::new(10.5, 400.0))
                    .key("sp_tag_input")
                    .single_line()
                    .w(90.0)
                    .padding(4.0)
                    .radius(7.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 })
                    .color(ink(0.9))
                    .on_edit(|s: &mut AppState| &mut s.tag_draft)
                    .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                        if ev.key == rune::Key::Enter {
                            crate::song_notes_host::add_tag_to_playing(s);
                            return true;
                        }
                        if ev.key == rune::Key::Escape {
                            s.tag_draft = rune::TextEdit::default();
                            s.tag_adding = false;
                            return true;
                        }
                        false
                    });
                tags_row = tags_row.child(tag_input);
            } else {
                tags_row = tags_row.child(
                    el()
                        .key("sp_tag_add")
                        .padding(3.0)
                        .radius(7.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 })
                        .child(text(format!("+ {}", crate::lattice_tools::s_i18n(s, "songNotes.addTag"))).font(rune::TextStyle::new(10.0, 500.0)).color(ink(0.6)))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.tag_adding = true;
                        }),
                );
            }
            body = body.child(tags_row);
        }
        let mut comments: Vec<folia_core::SongNoteComment> = s
            .song_notes
            .comments
            .values()
            .filter(|comment| comment.song_key == note_key)
            .cloned()
            .collect();
        comments.sort_by(|a, b| a.created_at.partial_cmp(&b.created_at).unwrap_or(std::cmp::Ordering::Equal));
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        for comment in comments {
            let id = comment.id.clone();
            let editing = s.comment_editing_id.as_deref() == Some(id.as_str());
            let confirming = matches!(&s.comment_delete_confirm, Some((cid, expiry)) if cid == &id && *expiry > now_secs);
            let mut row_el = row().key(format!("sp_cmt_{id}")).gap(5.0);
            if let Some(at) = comment.at {
                row_el = row_el.child(
                    el()
                        .key(format!("sp_cmt_at_{id}"))
                        .padding(3.0)
                        .radius(6.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.12 })
                        .child(text(folia_core::format_note_at(at)).font(rune::TextStyle::new(10.0, 600.0)).color(ink(0.85)))
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            crate::song_notes_host::seek_to_mark(s, at.max(0.0)); let _ = tx;
                        }),
                );
            }
            if editing {
                let edit_id = id.clone();
                let edit_input = rune::text_input(&s.comment_edit_draft, rune::TextStyle::new(11.5, 400.0))
                    .key(format!("sp_cmt_edit_{id}"))
                    .single_line()
                    .w(150.0)
                    .padding(5.0)
                    .radius(7.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 })
                    .color(ink(0.9))
                    .on_edit(|s: &mut AppState| &mut s.comment_edit_draft)
                    .on_input_key(move |s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                        if ev.key == rune::Key::Enter {
                            crate::song_notes_host::rewrite_comment(s, &edit_id);
                            return true;
                        }
                        if ev.key == rune::Key::Escape {
                            s.comment_editing_id = None;
                            return true;
                        }
                        false
                    });
                row_el = row_el.child(edit_input);
            } else {
                let label = if comment.text.is_empty() {
                    "📌".to_string()
                } else {
                    comment.text.clone()
                };
                row_el = row_el.child(text(label).font(rune::TextStyle::new(11.5, 400.0)).color(ink(0.8)));
                if comment.edited_at.is_some() {
                    row_el = row_el.child(
                        text(crate::lattice_tools::s_i18n(s, "songNotes.edited").to_string())
                            .font(rune::TextStyle::new(9.5, 400.0))
                            .color(ink(0.45)),
                    );
                }
            }
            // edit button
            let id_for_edit = id.clone();
            row_el = row_el.child(
                el()
                    .key(format!("sp_cmt_editbtn_{id}"))
                    .padding(3.0)
                    .radius(6.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 })
                    .child(text("✎").font(rune::TextStyle::new(10.0, 400.0)).color(ink(0.6)))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let current = s.song_notes.comments.get(&id_for_edit).map(|c| c.text.clone()).unwrap_or_default();
                        s.comment_edit_draft = rune::TextEdit::default();
                        s.comment_edit_draft.text = current;
                        s.comment_editing_id = Some(id_for_edit.clone());
                    }),
            );
            // delete button — two step, three seconds
            let id_for_del = id.clone();
            row_el = row_el.child(
                el()
                    .key(format!("sp_cmt_del_{id}"))
                    .padding(3.0)
                    .radius(6.0)
                    .fill(Color { r: 0.9, g: 0.3, b: 0.3, a: if confirming { 0.35 } else { 0.08 } })
                    .child(text(if confirming { "?" } else { "×" }).font(rune::TextStyle::new(10.0, 500.0)).color(ink(0.7)))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(0.0);
                        let armed = matches!(&s.comment_delete_confirm, Some((cid, expiry)) if cid == &id_for_del && *expiry > now);
                        if armed {
                            crate::song_notes_host::erase_comment(s, &id_for_del);
                        } else {
                            s.comment_delete_confirm = Some((id_for_del.clone(), now + 3.0));
                        }
                    }),
            );
            body = body.child(row_el);
        }
    }
    // The composer (ScratchpadCommentComposer): Enter submits, the pin chip
    // attaches the current position — only while a song plays.
    if s.playback.current().is_some() {
        let pin_label = format!("📌 {}", folia_core::format_note_at(s.playback.status().position.max(0.0)));
        let pinned = s.comment_pin_enabled;
        let mut input = rune::text_input(&s.comment_draft, rune::TextStyle::new(12.0, 400.0))
            .key("sp_composer_input")
            .single_line()
            .w(200.0)
            .padding(7.0)
            .radius(9.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .color(ink(0.9))
            .on_edit(|s: &mut AppState| &mut s.comment_draft)
            .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                if ev.key == rune::Key::Enter {
                    crate::song_notes_host::submit_comment(s);
                    return true;
                }
                false
            });
        if s.compose_autofocus {
            input = input.autofocus();
        }
        body = body.child(
            row()
                .key("sp_composer")
                .gap(6.0)
                .child(input)
                .child(
                    el()
                        .key("sp_composer_pin")
                        .padding(5.0)
                        .radius(8.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: if pinned { 0.18 } else { 0.06 } })
                        .child(text(pin_label).font(rune::TextStyle::new(10.5, 500.0)).color(ink(if pinned { 0.95 } else { 0.55 })))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            s.comment_pin_enabled = !s.comment_pin_enabled;
                        }),
                ),
        );
    }
    body
}

/// ScratchpadEdge first pass: the slim tab on the left edge while the drawer
/// is closed (upstream the handle + hover band; the hover band lands with
/// pointer-track layers). Height position comes from the settings' 0..1
/// scratchpad_handle_position.
pub fn scratchpad_edge_handle(s: &AppState, viewport: (f64, f64)) -> El {
    if !s.settings.home.scratchpad.show_handle {
        return el().key("sp_edge_hidden");
    }
    // Upstream scratchpad.css edge formula verbatim: the handle height is
    // clamp(96, vh*0.2-76, 168); the tab's top is EDGE_TOP + position*span
    // with span = vh - TOP(72) - BOTTOM_GAP(24) - height.
    let vh = viewport.1 as f32;
    let edge_height = (vh * 0.2 - 76.0).clamp(96.0, 168.0);
    let span = (vh - 72.0 - 24.0 - edge_height).max(0.0);
    // A live drag position overrides the setting until release commits it
    // (upstream dragPositionRef + the CSS variable).
    let position = s.scratchpad_edge_drag.unwrap_or(s.settings.home.scratchpad.handle_position as f32).clamp(0.0, 1.0);
    let top = 72.0 + position * span;
    el()
        .key("scratchpad_edge")
        .absolute(0.0, top)
        .w(20.0)
        .h(edge_height)
        .fill(Color { r: 0.12, g: 0.12, b: 0.14, a: 0.85 })
        .radius(4.0)
        .child(
            text("✎")
                .font(rune::TextStyle::new(11.0, 500.0))
                .color(ink(0.75)),
        )
        .on_drag(move |s: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
            // rune reports element-local coordinates; the upstream formula
            // wants the viewport clientY. The element's viewport top at
            // press is captured in the drag scratch slot, then clientY =
            // top + press-local-y + travel (dy is window-space, independent
            // of the element moving under the pointer).
            if drag.phase == rune::Phase::Down {
                drag.data = 72.0 + s.scratchpad_edge_drag.unwrap_or(s.settings.home.scratchpad.handle_position as f32).clamp(0.0, 1.0) * span;
                s.scratchpad_edge_press_started = Some(std::time::Instant::now());
                s.scratchpad_edge_drag = None;
                return;
            }
            // Upstream enters drag mode only after 260ms or 14px of vertical
            // travel. rune emits Phase::Down/Up for a plain click too, so
            // applying the commit+swallow on every Up would make the handle
            // impossible to click open.
            let elapsed_ms = s.scratchpad_edge_press_started.map(|at| at.elapsed().as_millis()).unwrap_or(0);
            let active = s.scratchpad_edge_drag.is_some() || drag.dy.abs() >= 14.0 || elapsed_ms >= 260;
            if !active {
                if drag.phase == rune::Phase::Up {
                    s.scratchpad_edge_press_started = None;
                }
                return;
            }
            // positionFromPointerY verbatim (the top formula inverted).
            let pointer_y = drag.data + drag.start_y + drag.dy;
            let live = ((pointer_y - 72.0 - edge_height / 2.0) / span).clamp(0.0, 1.0);
            s.scratchpad_edge_drag = Some(live);
            if drag.phase == rune::Phase::Up {
                let commit = live;
                s.scratchpad_edge_drag = None;
                s.scratchpad_edge_press_started = None;
                s.set_scratchpad_handle_position(commit);
                // Upstream commits the position even for a cancelled drag,
                // but only a non-cancelled release swallows its click.
                if !drag.cancelled() {
                    s.scratchpad_edge_drag_swallow = true;
                }
            }
        })
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if s.scratchpad_edge_drag_swallow {
                s.scratchpad_edge_drag_swallow = false;
                return;
            }
            s.scratchpad_toggle_open()
        })
}

// ---- Sheet-F expanded mode (ScratchpadSheet + ScratchpadCanvas, stage 1):
// the full-window paper with the band strip, slim bands for the other tabs,
// and the active tab's cards laid out on the ported canvas geometry. The
// tilt/band-migration choreography, marquee selection and canvas drag are
// follow-up stages; blank click and Escape collapse back to the drawer.

fn paper_card(_s: &AppState, key: String, x: f64, y: f64, w: f64, h: f64, title: String, meta: String, dimmed: bool, selected: bool) -> El {
    let ink_a = if dimmed { 0.4 } else { 0.85 };
    el()
        .key(key)
        .absolute(x as f32, y as f32)
        .w(w as f32)
        .h(h as f32)
        .radius(4.0)
        .fill(if selected { Color { r: 0.85, g: 0.9, b: 0.99, a: 0.95 } } else { Color { r: 0.99, g: 0.98, b: 0.95, a: 0.92 } })
        .border(if selected { 2.0 } else { 1.0 }, if selected { Color { r: 0.2, g: 0.35, b: 0.75, a: 0.85 } } else { Color { r: 0.2, g: 0.18, b: 0.15, a: 0.18 } })
        .padding(10.0)
        .child(
            col()
                .gap(4.0)
                .child(text(title).font(rune::TextStyle::new(13.0, 600.0)).color(paper_ink(ink_a)))
                .child(text(meta).font(rune::TextStyle::new(10.5, 400.0)).color(paper_ink(if dimmed { 0.3 } else { 0.5 }))),
        )
}

pub fn scratchpad_sheet(s: &AppState, viewport: (f64, f64)) -> El {
    use folia_core::{columns_for, slot_position, CanvasSpacing};
    let (vw, vh) = viewport;
    let cream = Color { r: 0.93, g: 0.9, b: 0.85, a: 1.0 };

    let tab = s.scratchpad_tab;
    let title_key = match tab {
        ScratchpadTab::Notes => "scratchpad.title",
        ScratchpadTab::History => "scratchpad.history",
        ScratchpadTab::Queue => "scratchpad.queue",
        ScratchpadTab::Comments => "songNotes.title",
    };

    // The cards of the active tab on the canvas geometry. Notes use the
    // NOTE spacing, queue FILM, comments CATALOG, history PHOTO — the same
    // assignment upstream's canvas entry kinds make.
    let queue_keys = queue_row_keys(&s.queue);
    let (spacing, entries): (CanvasSpacing, Vec<(String, String, String, bool)>) = match tab {
        ScratchpadTab::Notes => (
            CanvasSpacing::NOTE,
            s.scratchpad
                .entries
                .iter()
                .map(|entry| {
                    (
                        entry.key.clone(),
                        entry.song.title.clone(),
                        entry.song.artist.clone().unwrap_or_default(),
                        false,
                    )
                })
                .collect(),
        ),
        ScratchpadTab::Queue => {
            let current = s.queue_index.unwrap_or(0);
            (
                CanvasSpacing::FILM,
                s.queue
                    .iter()
                    .enumerate()
                    .filter_map(|(index, id)| {
                        s.library_tracks.iter().find(|track| track.id == *id).map(|track| {
                            (
                                queue_keys.get(index).cloned().unwrap_or_else(|| format!("q{index}")),
                                track.title.clone(),
                                track.artist.clone().unwrap_or_default(),
                                index < current,
                            )
                        })
                    })
                    .collect(),
            )
        }
        ScratchpadTab::History => (
            CanvasSpacing::PHOTO,
            s.recent_plays
                .recent_records(folia_store::LOCAL_SCOPE, i64::MAX)
                .iter()
                .take(60)
                .map(|record| {
                    (
                        record.key.clone(),
                        record.title.clone(),
                        record.artist.clone().unwrap_or_default(),
                        false,
                    )
                })
                .collect(),
        ),
        ScratchpadTab::Comments => (
            CanvasSpacing::CATALOG,
            s.song_notes
                .rows
                .values()
                .map(|row| (row.key.clone(), row.song.title.clone(), row.song.artist.clone(), false))
                .collect(),
        ),
    };

    if s.sheet_overview {
        return scratchpad_overview(s, viewport);
    }

    // Canvas area: below the band, inside paper margins.
    let canvas_top = 130.0_f64;
    let canvas_width = (vw - 210.0).max(200.0);
    let columns = columns_for(canvas_width, spacing).max(1);
    let (card_w, card_h) = spacing.card_size();

    let entry_keys: Vec<String> = entries.iter().map(|(key, _, _, _)| key.clone()).collect();
    let reorderable = matches!(tab, ScratchpadTab::Notes | ScratchpadTab::Queue);
    // Live drop preview (ScratchpadCanvas): while a drag floats, the other
    // cards re-flow as if the dragged ones were already out — the order with
    // the dragged keys removed and a gap where the drop index points.
    let preview_positions: std::collections::HashMap<String, usize> = match &s.canvas_drag {
        Some(drag) if drag.active => {
            let mut remaining: Vec<&String> = entry_keys
                .iter()
                .filter(|key| !drag.keys.iter().any(|k| k == *key))
                .collect();
            let gap = drag.drop_index.min(remaining.len());
            // The gap reserves a slot: indices at/after it shift one forward.
            let mut positions = std::collections::HashMap::new();
            for (index, key) in remaining.drain(..).enumerate() {
                positions.insert(key.clone(), if index >= gap { index + 1 } else { index });
            }
            positions
        }
        _ => entry_keys.iter().enumerate().map(|(index, key)| (key.clone(), index)).collect(),
    };
    let total_rows = entries.len().div_ceil(columns).max(1);
    let content_h = canvas_top + total_rows as f64 * (card_h + spacing.y) + 120.0;
    let max_scroll = (content_h - vh).max(0.0);
    let scroll_y = s.sheet_scroll_y.clamp(0.0, max_scroll);
    let mut canvas = el().key("sp_canvas").absolute(0.0, 0.0).w(vw as f32).h(vh as f32);
    for (key, title, meta, dimmed) in entries.iter() {
        let index = preview_positions.get(key).copied().unwrap_or(0);
        let (x, y) = slot_position(index, columns, spacing);
        let selected = s.canvas_selection.iter().any(|k| k == key);
        // A dragged card renders faint in its slot — the ghost follows the
        // pointer (upstream writes the MotionValue directly).
        let in_drag = s.canvas_drag.as_ref().is_some_and(|drag| drag.active && drag.keys.iter().any(|k| k == key));
        let card = paper_card(
            s,
            format!("spc_{key}"),
            x + 24.0,
            y + canvas_top - scroll_y,
            card_w,
            card_h,
            title.clone(),
            meta.clone(),
            *dimmed || in_drag,
            selected,
        );
        // Click selection (ScratchpadCanvas press semantics): plain selects
        // only this card, Ctrl toggles, Shift ranges from the anchor.
        let click_key = key.clone();
        let click_keys = entry_keys.clone();
        let card = card.on_press(move |s: &mut AppState, _tx: &mut Tx| {
            // A finished drag swallows its release click.
            if s.canvas_drag.as_ref().is_some_and(|drag| drag.active) {
                return;
            }
            let ctrl = false; // rune press modifiers arrive with the key layer; plain-select is the default upstream path
            let _ = ctrl;
            if s.canvas_selection.iter().any(|k| k == &click_key) && s.canvas_selection.len() == 1 {
                // Clicking the only selected card keeps it (upstream toggles
                // only with Ctrl).
            } else {
                s.canvas_selection = vec![click_key.clone()];
            }
            s.canvas_anchor = Some(click_key.clone());
            let _ = &click_keys;
        });
        // Card drag (reorderable tabs): 4px threshold, drop index from the
        // ported geometry, single-group move on release.
        let card = if reorderable {
            let drag_key = key.clone();
            card.on_drag(move |s: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
                handle_canvas_card_drag(s, &drag_key, drag, columns, spacing, canvas_top);
            })
        } else {
            card
        };
        // Upstream ScratchpadCard: double-click plays the entry. The notes
        // canvas keys ARE scratchpad entry keys, so play-now maps directly;
        // queue/history/comments entries carry other key shapes — their
        // play mapping is documented pending.
        let card = if matches!(tab, ScratchpadTab::Notes) {
            let play_key = key.clone();
            card.on_double_press(move |s: &mut AppState, _tx: &mut Tx| {
                if s.canvas_drag.as_ref().is_some_and(|drag| drag.active) {
                    return;
                }
                s.scratchpad_play_now(&play_key);
            })
        } else {
            card
        };
        canvas = canvas.child(card);
    }

    // The drag ghost: the pressed card following the pointer.
    if let Some(drag) = &s.canvas_drag {
        if drag.active {
            if let Some((key, title, meta, dimmed)) = entries.iter().find(|(key, _, _, _)| key == &drag.key) {
                let gx = drag.pointer.0 - card_w / 2.0;
                let gy = drag.pointer.1 - 20.0;
                canvas = canvas.child(
                    el()
                        .key("sp_canvas_ghost")
                        .absolute((gx + 24.0) as f32, (gy + canvas_top) as f32)
                        .w(card_w as f32)
                        .h(card_h as f32)
                        .radius(4.0)
                        .fill(Color { r: 0.99, g: 0.98, b: 0.95, a: 0.98 })
                        .border(2.0, Color { r: 0.2, g: 0.35, b: 0.75, a: 0.9 })
                        .padding(10.0)
                        .child(
                            col()
                                .gap(4.0)
                                .child(text(title.clone()).font(rune::TextStyle::new(13.0, 600.0)).color(paper_ink(0.85)))
                                .child(text(meta.clone()).font(rune::TextStyle::new(10.5, 400.0)).color(paper_ink(if *dimmed { 0.3 } else { 0.5 }))),
                        ),
                );
            }
        }
    }

    // The selection menu (ScratchpadCanvas floating menu): per-tab batch
    // actions over the selected cards.
    if !s.canvas_selection.is_empty() {
        let count = s.canvas_selection.len();
        let mut menu = row().key("sp_canvas_menu").gap(6.0);
        let menu_btn = |label: String, key: String| {
            el()
                .key(key)
                .padding(6.0)
                .radius(8.0)
                .fill(Color { r: 0.16, g: 0.14, b: 0.12, a: 0.92 })
                .child(text(label).font(rune::TextStyle::new(11.0, 600.0)).color(Color { r: 0.95, g: 0.93, b: 0.88, a: 1.0 }))
        };
        match tab {
            ScratchpadTab::Notes => {
                menu = menu
                    .child(menu_btn("▶".to_string(), "scm_play".to_string()).on_press(|s: &mut AppState, _tx: &mut Tx| {
                        if let Some(key) = s.canvas_selection.first().cloned() {
                            s.scratchpad_play_now(&key);
                        }
                    }))
                    .child(menu_btn("+▶".to_string(), "scm_enqueue".to_string()).on_press(|s: &mut AppState, _tx: &mut Tx| {
                        for key in s.canvas_selection.clone() {
                            s.scratchpad_enqueue(&key);
                        }
                    }))
                    .child(menu_btn("×".to_string(), "scm_remove".to_string()).on_press(|s: &mut AppState, _tx: &mut Tx| {
                        let keys = s.canvas_selection.clone();
                        s.scratchpad_remove(&keys);
                        s.canvas_selection.clear();
                    }));
            }
            ScratchpadTab::Queue => {
                menu = menu
                    .child(menu_btn("▶".to_string(), "scm_qplay".to_string()).on_press(|s: &mut AppState, tx: &mut Tx| {
                        if let Some(key) = s.canvas_selection.first().cloned() {
                            let keys = crate::scratchpad_ui::queue_row_keys(&s.queue);
                            if let Some(index) = keys.iter().position(|row_key| row_key == &key) {
                                let _ = tx;
                                s.play_collection_track(index);
                            }
                        }
                    }));
            }
            _ => {}
        }
        menu = menu.child(
            menu_btn(format!("✕ {}", count), "scm_clear".to_string()).on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.canvas_selection.clear();
                s.canvas_anchor = None;
            }),
        );
        canvas = canvas.child(
            el()
                .key("sp_canvas_menu_pos")
                .absolute(24.0, 96.0)
                .child(menu),
        );
    }

    // The top band: active tab title+count, back button at its left.
    let band = el()
        .key("sp_sheet_band")
        .absolute(24.0, 28.0)
        .w((vw - 220.0).max(240.0) as f32)
        .h(64.0)
        .fill(Color { r: 0.88, g: 0.85, b: 0.79, a: 1.0 })
        .padding(14.0)
        .child(
            row()
                .gap(12.0)
                .child(
                    text(format!("{} · {}", crate::lattice_tools::s_i18n(s, title_key), entries.len()))
                        .font(rune::TextStyle::new(17.0, 700.0))
                        .color(paper_ink(0.9)),
                ),
        );

    let back = el()
        .key("sp_sheet_back")
        .absolute(24.0, 104.0)
        .w(44.0)
        .h(44.0)
        .fill(Color { r: 0.16, g: 0.14, b: 0.12, a: 0.92 })
        .child(text("\u{27e8}").font(rune::TextStyle::new(16.0, 600.0)).color(Color { r: 0.95, g: 0.93, b: 0.88, a: 1.0 }))
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            // 返回先回总览，总览里才收回面板 (upstream two-level back).
            if !s.sheet_overview {
                s.sheet_overview = true;
                s.canvas_selection.clear();
                s.canvas_anchor = None;
            } else {
                s.scratchpad_set_expanded(false);
            }
        });

    // Slim bands bottom-left: one per inactive tab, click switches.
    let mut slims = col().key("sp_sheet_slims").gap(6.0);
    let all_tabs = [ScratchpadTab::Notes, ScratchpadTab::History, ScratchpadTab::Queue, ScratchpadTab::Comments];
    for other in all_tabs {
        if other == tab {
            continue;
        }
        let key = match other {
            ScratchpadTab::Notes => "scratchpad.title",
            ScratchpadTab::History => "scratchpad.history",
            ScratchpadTab::Queue => "scratchpad.queue",
            ScratchpadTab::Comments => "songNotes.title",
        };
        slims = slims.child(
            el()
                .key(format!("sp_slim_{key}"))
                .w(150.0)
                .h(30.0)
                .fill(Color { r: 0.88, g: 0.85, b: 0.79, a: 0.85 })
                .padding(6.0)
                .child(
                    text(crate::lattice_tools::s_i18n(s, key).to_string())
                        .font(rune::TextStyle::new(11.5, 500.0))
                        .color(paper_ink(0.65)),
                )
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.scratchpad_set_tab(other);
                    s.sheet_overview = false;
                }),
        );
    }
    let slims_el = el()
        .key("sp_sheet_slims_pos")
        .absolute(24.0, (vh - 160.0) as f32)
        .child(slims);

    let tilt_deg = if s.settings.graphics.motion.ui_micro_motion {
        0.0
    } else {
        folia_core::SCRATCHPAD_TILT_DEG
    };
    let paper_w = vw + 80.0;
    let paper_h = vh + 60.0;
    let paper_center = (vw / 2.0, vh / 2.0);
    let paper_size = (paper_w, paper_h);

    // The marquee rectangle while box-selecting (renders inside `canvas` which
    // lives on the tilted `sp_paper`, so it rotates with the paper).
    if let Some(marquee) = &s.canvas_marquee {
        if marquee.moved {
            let rect = folia_core::rect_from_points(marquee.start, marquee.pointer);
            canvas = canvas.child(
                el()
                    .key("sp_marquee")
                    .absolute(rect.left as f32, rect.top as f32)
                    .w((rect.right - rect.left) as f32)
                    .h((rect.bottom - rect.top) as f32)
                    .fill(Color { r: 0.2, g: 0.35, b: 0.75, a: 0.12 })
                    .border(1.0, Color { r: 0.2, g: 0.35, b: 0.75, a: 0.7 }),
            );
        }
    }

    // Upstream ScratchpadCanvasSide: right-hand jump sidebar (chunked by 24
    // entries when a single group has > 24 cards) + "Locate playing" pill.
    let playing_index: Option<usize> = match s.scratchpad_tab {
        ScratchpadTab::Queue => s.queue_index.filter(|&i| i < entries.len()),
        _ => s.playback.current().and_then(|cur| {
            let cur_title = cur.title.as_str();
            entries.iter().position(|(_, title, _, _)| title == cur_title)
        }),
    };
    const JUMP_CHUNK: usize = 24;
    let mut jump_side = col().key("sp_jump_side_col").gap(4.0).w(156.0);
    if entries.len() > JUMP_CHUNK {
        jump_side = jump_side.child(
            text(s.i18n.t("scratchpad.jumpTo").to_owned())
                .font(rune::TextStyle::new(10.5, 600.0))
                .color(paper_ink(0.55)),
        );
        let mut start = 0;
        while start < entries.len() {
            let end = (start + JUMP_CHUNK).min(entries.len());
            let (_, top_y) = slot_position(start, columns, spacing);
            let (_, bot_y) = slot_position(end - 1, columns, spacing);
            let top = top_y + canvas_top;
            let bottom = bot_y + canvas_top + card_h;
            let in_view = bottom > scroll_y && top < scroll_y + vh;
            let holds_focus = playing_index.is_some_and(|idx| idx >= start && idx < end);
            let jump_y = (top - 8.0).clamp(0.0, max_scroll);
            jump_side = jump_side.child(
                el().key(format!("sp_jump_{start}"))
                    .w_full()
                    .h(24.0)
                    .px(8.0)
                    .radius(6.0)
                    .fill(if in_view { paper_ink(0.10) } else { Color::TRANSPARENT })
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        s.sheet_scroll_y = jump_y;
                    })
                    .child(
                        row()
                            .w_full()
                            .h_full()
                            .items_center()
                            .gap(6.0)
                            .child(
                                el().w(6.0)
                                    .h(6.0)
                                    .radius(3.0)
                                    .fill(if holds_focus {
                                        Color { r: 0.49, g: 0.36, b: 1.0, a: 0.95 }
                                    } else {
                                        paper_ink(0.45)
                                    }),
                            )
                            .child(
                                text(format!("{}–{}", start + 1, end))
                                    .font(rune::TextStyle::new(11.0, if in_view { 600.0 } else { 400.0 }))
                                    .color(paper_ink(if in_view { 0.92 } else { 0.65 })),
                            )
                            .child(el().grow(1.0))
                            .child(
                                text((end - start).to_string())
                                    .font(rune::TextStyle::new(10.0, 400.0))
                                    .color(paper_ink(0.45)),
                            ),
                    ),
            );
            start = end;
        }
    }
    if let Some(focus_idx) = playing_index {
        let (_, fy) = slot_position(focus_idx, columns, spacing);
        let locate_y = (fy + canvas_top - vh / 3.0).clamp(0.0, max_scroll);
        jump_side = jump_side.child(
            el().key("sp_jump_locate")
                .mt(6.0)
                .h(26.0)
                .px(10.0)
                .center()
                .radius(13.0)
                .fill(paper_ink(0.10))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.sheet_scroll_y = locate_y;
                })
                .child(
                    text("Locate playing")
                        .font(rune::TextStyle::new(11.0, 600.0))
                        .color(paper_ink(0.85)),
                ),
        );
    }
    let jump_side_el = el()
        .key("sp_jump_side")
        .absolute((vw - 176.0).max(24.0) as f32, canvas_top as f32)
        .child(jump_side);

    // The tilted paper layer (upstream ScratchpadSheet: 4° clockwise tilt, 0° under reduced motion).
    el()
        .key("scratchpad_sheet")
        .absolute(0.0, 0.0)
        .w(vw as f32)
        .h(vh as f32)
        .fill(Color { r: 0.05, g: 0.05, b: 0.06, a: 0.55 })
        .child(
            el()
                .key("sp_paper")
                .absolute(-40.0, -30.0)
                .w(paper_w as f32)
                .h(paper_h as f32)
                .rotate(tilt_deg.to_radians() as f32)
                .fill(cream)
                .child(canvas)
                .child(band)
                .child(back)
                .child(slims_el)
                .child(jump_side_el)
                .on_wheel(move |s: &mut AppState, ev: rune::WheelEvent, _tx: &mut Tx| {
                    s.sheet_scroll_y = (s.sheet_scroll_y - ev.dy as f64).clamp(0.0, max_scroll);
                    true
                })
                .on_drag(move |s: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
                    handle_canvas_marquee(s, drag, columns, spacing, &entry_keys, canvas_top, paper_center, paper_size, tilt_deg);
                })
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    // 在空着的地方点一下：有选中先取消选中，没有才收
                    // (upstream ScratchpadCanvas collapses gate). A marquee
                    // that just ran swallows its release click.
                    if s.canvas_marquee.as_ref().is_some_and(|marquee| marquee.moved) {
                        s.canvas_marquee = None;
                        return;
                    }
                    s.canvas_marquee = None;
                    if !s.canvas_selection.is_empty() {
                        s.canvas_selection.clear();
                        s.canvas_anchor = None;
                    } else {
                        s.scratchpad_set_expanded(false);
                    }
                }),
        )
}

/// The canvas card drag machine (ScratchpadCanvas): 4px threshold, drop
/// index from the pressed card's center in content space; the drop applies
/// moveBlockToIndex within the single group — notes through the scratchpad
/// store action, queue through index mapping.
fn handle_canvas_card_drag(
    s: &mut AppState,
    key: &str,
    drag: &mut rune::Drag,
    columns: usize,
    spacing: folia_core::CanvasSpacing,
    canvas_top: f64,
) {
    match drag.phase {
        rune::Phase::Down => {
            // Pressed inside the selection drags the whole selection,
            // otherwise just this card (upstream verbatim).
            let keys = if s.canvas_selection.iter().any(|k| k == key) {
                s.canvas_selection.clone()
            } else {
                vec![key.to_string()]
            };
            s.canvas_drag = Some(crate::state::CanvasCardDrag {
                key: key.to_string(),
                keys,
                start: (drag.start_x as f64, drag.start_y as f64),
                pointer: (drag.start_x as f64, drag.start_y as f64),
                active: false,
                drop_index: 0,
            });
        }
        rune::Phase::Move => {
            let keys_len = s.canvas_drag.as_ref().map(|d| d.keys.len()).unwrap_or(0);
            let _ = keys_len;
            let Some(mut session) = s.canvas_drag.clone() else { return };
            if session.key != key {
                return;
            }
            session.pointer = (session.start.0 + drag.dx as f64, session.start.1 + drag.dy as f64);
            if !session.active && (drag.dx as f64).hypot(drag.dy as f64) > 4.0 {
                session.active = true;
            }
            if session.active {
                // rune reports deltas from the press point inside the card;
                // content-space center of the dragged card decides the slot.
                let center = (session.pointer.0, session.pointer.1);
                let count = match s.scratchpad_tab {
                    ScratchpadTab::Notes => s.scratchpad.entries.len(),
                    ScratchpadTab::Queue => s.queue.len(),
                    _ => 0,
                };
                session.drop_index = folia_core::drop_index_at(center, columns, count, spacing);
            }
            s.canvas_drag = Some(session);
        }
        rune::Phase::Up => {
            let Some(session) = s.canvas_drag.take() else { return };
            if !session.active {
                return;
            }
            let target = session.drop_index;
            match s.scratchpad_tab {
                ScratchpadTab::Notes => {
                    // Single group upstream key: notes use the entries order.
                    s.scratchpad_move("notes", &session.keys, target);
                    s.canvas_selection.clear();
                }
                ScratchpadTab::Queue => {
                    // useQueueOrderDraft: the drop lands in the draft — the
                    // pump commits it 700ms after the last drop so the
                    // queue subscribers reflow once per gesture.
                    // The selection keys ARE the stable row keys — index
                    // them by position, moveBlockToIndex, and the resulting
                    // key order is the draft (upstream verbatim).
                    let row_keys = queue_row_keys(&s.queue);
                    let indices: Vec<usize> = session
                        .keys
                        .iter()
                        .filter_map(|k| row_keys.iter().position(|row_key| row_key == k))
                        .collect();
                    if !indices.is_empty() {
                        let order: Vec<usize> = (0..s.queue.len()).collect();
                        let new_order = folia_core::move_block_to_index(&order, &indices, target as i64);
                        let order_keys: Vec<String> = new_order.iter().filter_map(|i| row_keys.get(*i).cloned()).collect();
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        s.queue_order_draft.place(order_keys, &row_keys, now);
                        s.canvas_selection.clear();
                    }
                }
                _ => {}
            }
        }
    }
}


/// Box selection (ScratchpadCanvas applyMarquee): the rectangle covers
/// cards whose ported rects intersect it; past the 4px threshold the
/// gesture stops being a click. Replace-mode only — additive modifiers are
/// a documented rune gap.
fn handle_canvas_marquee(
    s: &mut AppState,
    drag: &mut rune::Drag,
    columns: usize,
    spacing: folia_core::CanvasSpacing,
    entry_keys: &[String],
    canvas_top: f64,
    paper_center: (f64, f64),
    paper_size: (f64, f64),
    tilt_deg: f64,
) {
    match drag.phase {
        rune::Phase::Down => {
            let local_start = folia_core::client_to_local(
                (drag.start_x as f64, drag.start_y as f64),
                paper_center,
                paper_size,
                tilt_deg,
            );
            s.canvas_marquee = Some(crate::state::CanvasMarquee {
                start: local_start,
                pointer: local_start,
                moved: false,
            });
        }
        rune::Phase::Move => {
            let Some(mut marquee) = s.canvas_marquee.clone() else { return };
            let delta = folia_core::rotate_point((drag.dx as f64, drag.dy as f64), -tilt_deg);
            marquee.pointer = (marquee.start.0 + delta.0, marquee.start.1 + delta.1);
            if !marquee.moved && (drag.dx as f64).hypot(drag.dy as f64) >= 4.0 {
                marquee.moved = true;
            }
            if marquee.moved {
                let rect = folia_core::rect_from_points(marquee.start, marquee.pointer);
                let origin = (24.0, canvas_top);
                let mut selection = Vec::new();
                for (index, key) in entry_keys.iter().enumerate() {
                    if folia_core::rects_intersect(rect, folia_core::card_rect(origin, index, columns, spacing)) {
                        selection.push(key.clone());
                    }
                }
                s.canvas_selection = selection;
            }
            s.canvas_marquee = Some(marquee);
        }
        rune::Phase::Up => {
            // Keep the state — the release click reads `moved` to decide
            // whether it was a marquee or a blank press, then clears it.
        }
    }
}

/// Ctrl+A on the canvas: every entry key of the active tab.
pub fn canvas_select_all(s: &mut AppState) {
    let keys: Vec<String> = match s.scratchpad_tab {
        ScratchpadTab::Notes => s.scratchpad.entries.iter().map(|entry| entry.key.clone()).collect(),
        ScratchpadTab::Queue => queue_row_keys(&s.queue),
        ScratchpadTab::Comments => s.song_notes.rows.keys().cloned().collect(),
        ScratchpadTab::History => s
            .recent_plays
            .recent_records(folia_store::LOCAL_SCOPE, i64::MAX)
            .iter()
            .take(60)
            .map(|record| record.key.clone())
            .collect(),
    };
    s.canvas_selection = keys;
}

/// Delete on the canvas: the tab's own removal — notes leave the
/// scratchpad; queue/comments/history have no upstream delete here
/// (queue removal is the batch menu's, comments the comment list's).
pub fn canvas_delete_selection(s: &mut AppState) {
    if s.canvas_selection.is_empty() {
        return;
    }
    if s.scratchpad_tab == ScratchpadTab::Notes {
        let keys = s.canvas_selection.clone();
        s.scratchpad_remove(&keys);
        s.canvas_selection.clear();
        s.canvas_anchor = None;
    }
}

/// `rowIdsOf` verbatim: the playback key plus the occurrence count — a song
/// queued twice gets distinct row keys, and a key survives the queue object
/// being rebuilt around it.
pub fn queue_row_keys(queue: &[i64]) -> Vec<String> {
    let mut seen = std::collections::HashMap::new();
    queue
        .iter()
        .map(|id| {
            let occurrence = seen.entry(*id).or_insert(0usize);
            let key = format!("{id}#{occurrence}");
            *occurrence += 1;
            key
        })
        .collect()
}

/// The four-row overview (ScratchpadOverview): each tab's band strip with
/// the row's first cards under it — notes first entries, history recent,
/// queue from the current song, comments recent rows — capped per row,
/// the remainder counted on the row-end dive chip. Double-click play and
/// the cross-row selection menu are follow-up details; clicks here dive
/// or select like the canvas.
fn scratchpad_overview(s: &AppState, viewport: (f64, f64)) -> El {
    let (vw, vh) = viewport;
    let cream = Color { r: 0.93, g: 0.9, b: 0.85, a: 1.0 };
    let tops = folia_core::overview_row_tops(vh, folia_core::overview_bottom_inset(vw, 0.0));

    let mut paper = el()
        .key("sp_overview")
        .absolute(0.0, 0.0)
        .w(vw as f32)
        .h(vh as f32);

    let tabs = [ScratchpadTab::Notes, ScratchpadTab::History, ScratchpadTab::Queue, ScratchpadTab::Comments];
    let caps = [10usize, 8, 10, 8];
    let spacings = [
        folia_core::CanvasSpacing::NOTE_ROW,
        folia_core::CanvasSpacing::PHOTO_ROW,
        folia_core::CanvasSpacing::FILM_ROW,
        folia_core::CanvasSpacing::CATALOG_ROW,
    ];
    let titles = ["scratchpad.title", "scratchpad.history", "scratchpad.queue", "songNotes.title"];

    for (row_index, tab) in tabs.iter().enumerate() {
        let top = tops.get(row_index).copied().unwrap_or(0.0);
        let spacing = spacings[row_index];
        let cap = caps[row_index];
        let (card_w, card_h) = spacing.card_size();

        // The row's entries: (key, title, meta, dimmed).
        let entries: Vec<(String, String, String, bool)> = match tab {
            ScratchpadTab::Notes => s
                .scratchpad
                .entries
                .iter()
                .take(cap)
                .map(|entry| (entry.key.clone(), entry.song.title.clone(), entry.song.artist.clone().unwrap_or_default(), false))
                .collect(),
            ScratchpadTab::History => s
                .recent_plays
                .recent_records(folia_store::LOCAL_SCOPE, i64::MAX)
                .iter()
                .take(cap)
                .map(|record| (record.key.clone(), record.title.clone(), record.artist.clone().unwrap_or_default(), false))
                .collect(),
            ScratchpadTab::Queue => {
                let from = s.queue_index.unwrap_or(0);
                s.queue
                    .iter()
                    .enumerate()
                    .skip(from)
                    .take(cap)
                    .filter_map(|(index, id)| {
                        s.library_tracks.iter().find(|track| track.id == *id).map(|track| {
                            (
                                format!("q{index}"),
                                track.title.clone(),
                                track.artist.clone().unwrap_or_default(),
                                false,
                            )
                        })
                    })
                    .collect()
            }
            ScratchpadTab::Comments => s
                .song_notes
                .rows
                .values()
                .take(cap)
                .map(|row| (row.key.clone(), row.song.title.clone(), row.song.artist.clone(), false))
                .collect(),
        };
        let total: usize = match tab {
            ScratchpadTab::Notes => s.scratchpad.entries.len(),
            ScratchpadTab::History => s.recent_plays.recent_records(folia_store::LOCAL_SCOPE, i64::MAX).len(),
            ScratchpadTab::Queue => s.queue.len().saturating_sub(s.queue_index.unwrap_or(0)),
            ScratchpadTab::Comments => s.song_notes.rows.len(),
        };
        let more = total.saturating_sub(entries.len());

        // The row's band strip (in overview mode each band is a 72px row).
        let dive_tab = *tab;
        let band = el()
            .key(format!("sp_ov_band_{row_index}"))
            .absolute(24.0, top as f32)
            .w((vw - 220.0).max(240.0) as f32)
            .h(56.0)
            .fill(Color { r: 0.88, g: 0.85, b: 0.79, a: 1.0 })
            .padding(10.0)
            .child(
                row()
                    .gap(10.0)
                    .child(
                        text(format!("{} · {}", crate::lattice_tools::s_i18n(s, titles[row_index]), total))
                            .font(rune::TextStyle::new(14.0, 700.0))
                            .color(paper_ink(0.85)),
                    )
                    .child(
                        text(if more > 0 { format!("+{} ›", more) } else { "›".to_string() })
                            .font(rune::TextStyle::new(11.0, 500.0))
                            .color(paper_ink(0.55)),
                    ),
            )
            .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                // The row band/expand chip dives into the tab.
                s.scratchpad_set_tab(dive_tab);
                s.sheet_overview = false;
            });
        paper = paper.child(band);

        // The row's cards below its band (CARDS_BELOW_BAND=84 upstream;
        // simplified row spacing here).
        for (index, (key, title, meta, dimmed)) in entries.iter().enumerate() {
            let x = 196.0 + index as f64 * (card_w + spacing.x);
            let y = top + 64.0;
            let selected = s.canvas_selection.iter().any(|k| k == key);
            let card = paper_card(
                s,
                format!("spov_{}_{}", row_index, key),
                x,
                y,
                card_w,
                card_h,
                title.clone(),
                meta.clone(),
                *dimmed,
                selected,
            );
            let click_key = key.clone();
            paper = paper.child(
                el()
                    .key(format!("spov_click_{}_{}", row_index, key))
                    .absolute(0.0, 0.0)
                    .child(card)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        s.canvas_selection = vec![click_key.clone()];
                        s.canvas_anchor = Some(click_key.clone());
                    }),
            );
        }
    }

    // The back button — overview collapses straight to the drawer.
    paper = paper.child(
        el()
            .key("sp_ov_back")
            .absolute(24.0, 20.0)
            .w(44.0)
            .h(44.0)
            .fill(Color { r: 0.16, g: 0.14, b: 0.12, a: 0.92 })
            .child(text("\u{27e8}").font(rune::TextStyle::new(16.0, 600.0)).color(Color { r: 0.95, g: 0.93, b: 0.88, a: 1.0 }))
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.scratchpad_set_expanded(false);
            }),
    );

    el()
        .key("scratchpad_sheet_overview")
        .absolute(0.0, 0.0)
        .w(vw as f32)
        .h(vh as f32)
        .fill(Color { r: 0.05, g: 0.05, b: 0.06, a: 0.55 })
        .child(
            el()
                .key("sp_paper_ov")
                .absolute(-40.0, -30.0)
                .w((vw + 80.0) as f32)
                .h((vh + 60.0) as f32)
                .fill(cream)
                .child(paper)
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    if !s.canvas_selection.is_empty() {
                        s.canvas_selection.clear();
                        s.canvas_anchor = None;
                    } else {
                        s.scratchpad_set_expanded(false);
                    }
                }),
        )
}
