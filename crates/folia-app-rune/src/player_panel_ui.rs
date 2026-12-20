//! The player panel host surface (upstream `UnifiedPanel.tsx`): a glass panel
//! of a song header, a tab body and a bottom tab dock, anchored bottom-right of
//! the player view. Geometry and tab assembly follow `player_panel.rs` verbatim;
//! the unfold motion, obstacle registration and pointer-capture drag are the
//! shell-boundary contract recorded in REPORT.md — this is the open/closed
//! surface with the cover and queue tab bodies live.
use rune::{col, el, row, text, Color, El, TextStyle, Tx};

use crate::state::AppState;

fn ink(alpha: f32) -> Color {
    Color { r: 0.96, g: 0.95, b: 0.94, a: alpha }
}

/// The cover image of the playing local song. Playback tracks point at the
/// audio file itself; the extracted cover lives on the matching library row.
fn current_cover_path(s: &AppState) -> Option<&std::path::Path> {
    let playing = s.playback.current()?;
    s.library_rows
        .iter()
        .find(|track| track.id == playing.id)
        .and_then(|track| track.cover.as_deref())
}

/// The tabs this host assembles: the single-library port always splices the
/// local source tab at index 1 while a song plays; FM and online/navidrome
/// kinds do not exist here yet.
pub fn panel_tabs() -> Vec<folia_ui_rune::player_panel::PanelTabEntry> {
    folia_ui_rune::player_panel::assemble_panel_tabs(
        false,
        folia_ui_rune::player_panel::PanelSongKind { is_stage: false, is_local: true, is_navidrome: false, is_online: false },
        &[],
    )
}

/// Panel tabs for the current song's source kind (local, Navidrome or online lyrics).
pub fn panel_tabs_for(s: &AppState) -> Vec<folia_ui_rune::player_panel::PanelTabEntry> {
    let track = s.playback.current();
    let online = track.and_then(|track| track.online.as_ref());
    let is_navidrome = online.is_some_and(|online| online.provider == "navidrome");
    let is_online = online.is_some();
    let is_local = online.is_none();
    folia_ui_rune::player_panel::assemble_panel_tabs(
        false,
        folia_ui_rune::player_panel::PanelSongKind { is_stage: false, is_local, is_navidrome, is_online },
        &[],
    )
}

fn dock_chip(s: &AppState, id: &str, label: String) -> El {
    let active = s.player_panel_tab == id;
    let id = id.to_owned();
    el()
        .key(format!("pp_dock_{id}"))
        .padding(5.0)
        .radius(8.0)
        .fill(if active { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.16 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 } })
        .child(text(label).font(TextStyle::new(10.5, 500.0)).color(ink(if active { 0.95 } else { 0.55 })))
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.player_panel_tab = id.clone();
        })
}

fn cover_body(s: &AppState, width: f32) -> El {
    use folia_ui_rune::player_panel as pp;
    let inner = width as f64 - pp::PANEL_PADDING_PX * 2.0;
    let header_room = 400.0; // measured-height motion is the shell contract; a fixed roomy slice here
    let cover_h = pp::panel_cover_height_px(header_room, 0.0, inner) as f32;
    let mut cover = el()
        .key("pp_cover")
        .w(cover_h)
        .h(cover_h)
        .radius(12.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
        .center()
        .child(text("♪").font(TextStyle::new(36.0, 400.0)).color(ink(0.3)));
    if let Some(cover_path) = current_cover_path(s) {
        if let Some(cache) = &s.images {
            let image = cache.file_scaled(cover_path, cover_h, s.collection.scale.max(1.0));
            cover = el()
                .key("pp_cover")
                .w(cover_h)
                .h(cover_h)
                .radius(12.0)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
        }
    }
    el().key("pp_cover_body").center().child(cover)
}

fn queue_body(s: &AppState) -> El {
    let mut body = col().key("pp_queue").gap(2.0);
    let current = s.queue_index.unwrap_or(0);
    for (index, id) in s.queue.iter().enumerate() {
        let Some(track) = s.library_tracks.iter().find(|track| track.id == *id) else { continue };
        let is_current = Some(index) == s.queue_index;
        let dimmed = index < current;
        body = body.child(
            row()
                .key(format!("pp_qrow_{index}"))
                .gap(8.0)
                .child(
                    el()
                        .key(format!("pp_qplay_{index}"))
                        .child(
                            col()
                                .key(format!("pp_qmeta_{index}"))
                                .child(
                                    text(if is_current { format!("▶ {}", track.title) } else { track.title.clone() })
                                        .font(TextStyle::new(12.0, 500.0))
                                        .color(ink(if dimmed { 0.45 } else { 0.9 })),
                                )
                                .child(text(track.artist.clone().unwrap_or_default()).font(TextStyle::new(10.5, 400.0)).color(ink(0.5))),
                        )
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.play_collection_track(index);
                        }),
                )
                .child(el().key(format!("pp_qgap_{index}")).grow(1.0))
                .child(if is_current {
                    el().key(format!("pp_qnext_off_{index}"))
                } else {
                    el()
                        .key(format!("pp_qnext_{index}"))
                        .padding(3.0)
                        .child(text("↪").font(TextStyle::new(11.0, 500.0)).color(ink(0.55)))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            s.queue_move_item_to_next(index);
                        })
                }),
        );
    }
    body
}

/// A labelled row of the panel's tab bodies: title text left, controls right.
fn panel_row(key: &str, title: String, controls: El) -> El {
    row()
        .key(format!("pp_row_{key}"))
        .items_center()
        .gap(8.0)
        .child(text(title).font(TextStyle::new(11.5, 500.0)).color(ink(0.75)))
        .child(el().key(format!("pp_row_{key}_sp")).grow(1.0))
        .child(controls)
}

fn chip_button(key: &str, label: String, active: bool, action: impl Fn(&mut AppState, &mut Tx) + Send + Sync + 'static) -> El {
    el()
        .key(format!("pp_btn_{key}"))
        .role("button")
        .padding(5.0)
        .radius(7.0)
        .fill(if active { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.18 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 } })
        .center()
        .child(text(label).font(TextStyle::new(10.5, 500.0)).color(ink(if active { 0.95 } else { 0.6 })))
        .on_press(action)
}

fn quick_tile(key: &str, icon: &str, label: String, lit: bool, open: bool, action: impl Fn(&mut AppState, &mut Tx) + Send + Sync + 'static) -> El {
    use folia_ui_rune::tokens_upstream::settings as st;
    el()
        .key(format!("pp_tile_{key}"))
        .grow(1.0)
        .min_h(64.0)
        .radius(10.0)
        .fill(if lit { st::raise_dark() } else { st::fill() })
        .hover_fill(if lit { st::raise_dark() } else { st::fill2() })
        .pl(10.0)
        .pr(10.0)
        .pt(10.0)
        .pb(9.0)
        .on_press(action)
        .child(
            col()
                .h_full()
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(text(icon).font(TextStyle::new(17.0, 500.0)).color(srgba_tile(if lit { 0.95 } else { 0.42 })))
                        .child(el().grow(1.0))
                        .child(if open {
                            text("›").font(TextStyle::new(13.0, 500.0)).color(srgba_tile(0.42))
                        } else {
                            text("").font(TextStyle::new(13.0, 500.0)).color(srgba_tile(0.0))
                        }),
                )
                .child(el().grow(1.0))
                .child(text(label).font(TextStyle::new(12.0, 400.0)).color(ink(if lit { 0.94 } else { 0.62 }))),
        )
}

fn srgba_tile(alpha: f32) -> Color {
    Color { r: 1.0, g: 1.0, b: 1.0, a: alpha }
}

fn mode_row(key: &str, caption: String, value: String, glyph: &str) -> El {
    use folia_ui_rune::tokens_upstream::settings as st;
    row()
        .key(format!("pp_mode_{key}"))
        .h(48.0)
        .items_center()
        .gap(4.0)
        .child(
            el()
                .key(format!("pp_mode_{key}_prev"))
                .w(28.0)
                .h(28.0)
                .radius(8.0)
                .center()
                .hover_fill(st::fill())
                .child(text("‹").font(TextStyle::new(14.0, 500.0)).color(ink(0.48))),
        )
        .child(
            row()
                .key(format!("pp_mode_{key}_body"))
                .grow(1.0)
                .h(48.0)
                .items_center()
                .gap(10.0)
                .pl(6.0)
                .pr(8.0)
                .radius(10.0)
                .hover_fill(st::fill())
                .child(
                    el()
                        .w(48.0)
                        .h(30.0)
                        .radius(6.0)
                        .fill(st::fill())
                        .border(1.0, st::line())
                        .center()
                        .child(text(glyph).font(TextStyle::new(16.0, 500.0)).color(ink(0.62))),
                )
                .child(
                    col()
                        .child(text(caption).font(TextStyle::new(11.5, 400.0)).color(ink(0.42)))
                        .child(
                            row()
                                .gap(4.0)
                                .items_center()
                                .child(text(value).font(TextStyle::new(14.0, 400.0)).color(ink(0.9)))
                                .child(text("⌄").font(TextStyle::new(11.0, 400.0)).color(ink(0.42))),
                        ),
                ),
        )
        .child(
            el()
                .key(format!("pp_mode_{key}_next"))
                .w(28.0)
                .h(28.0)
                .radius(8.0)
                .center()
                .hover_fill(st::fill())
                .child(text("›").font(TextStyle::new(14.0, 500.0)).color(ink(0.48))),
        )
}

fn group_line(key: &str) -> El {
    use folia_ui_rune::tokens_upstream::settings as st;
    el().key(format!("pp_group_{key}")).h(17.0).center().child(el().w_full().h(1.0).fill(st::line()))
}

/// The controls tab, reduced to what the rune host already drives: volume
/// (mute + step) and the loop mode. Upstream's appearance/theme sections are
/// the settings host's area — recorded in REPORT.md.
fn controls_body(s: &AppState) -> El {
    use folia_ui_rune::tokens_upstream::settings as st;
    let volume_pct = (s.settings.playback.volume * 100.0).round() as i32;
    let muted = s.settings.playback.muted;
    let volume_icon = if muted || s.settings.playback.volume == 0.0 { "◌" } else if s.settings.playback.volume < 0.5 { "◖" } else { "◉" };
    let slider_style = crate::widgets::SliderStyle {
        track: st::track(),
        active: st::accent_dark(),
        knob: Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
    };
    let volume_slider = crate::widgets::slider(
        "pp_volume_slider",
        0.0,
        1.0,
        None,
        s.settings.playback.volume,
        slider_style,
        |s: &mut AppState, value, _tx| s.set_volume(value),
        |s: &mut AppState, value, _tx| s.set_volume(value),
    );
    let volume_row = row()
        .key("pp_volume_row")
        .h(40.0)
        .items_center()
        .gap(8.0)
        .child(
            el()
                .key("pp_volume_mute")
                .w(32.0)
                .h(32.0)
                .radius(8.0)
                .center()
                .hover_fill(st::fill())
                .on_press(|s: &mut AppState, _tx: &mut Tx| s.toggle_mute())
                .child(text(volume_icon).font(TextStyle::new(17.0, 500.0)).color(ink(0.72))),
        )
        .child(el().key("pp_volume_slider_box").grow(1.0).h(24.0).child(volume_slider))
        .child(
            el().w(38.0).child(
                text(format!("{volume_pct}%")).font(TextStyle::new(12.0, 400.0)).color(ink(0.62)),
            ),
        );

    use folia_ui_rune::slots::LoopMode;
    let (loop_label, loop_icon) = match s.loop_mode {
        LoopMode::Off => (crate::lattice_tools::s_i18n(s, "player.loopOff").to_string(), "↻"),
        LoopMode::All => (crate::lattice_tools::s_i18n(s, "player.loopAll").to_string(), "↻"),
        LoopMode::One => (crate::lattice_tools::s_i18n(s, "player.loopOne").to_string(), "↺"),
    };
    let tiles = row()
        .key("pp_sound_tiles")
        .gap(8.0)
        .pt(8.0)
        .child(quick_tile("loop", loop_icon, loop_label, s.loop_mode != LoopMode::Off, false, |s, _tx| s.cycle_loop_mode()))
        .child(quick_tile(
            "automix",
            "⇄",
            crate::lattice_tools::s_i18n(s, "ui.automix").to_string(),
            s.settings.audio.automix.enabled,
            false,
            |s, _tx| {
                let next = !s.settings.audio.automix.enabled;
                s.set_automix_enabled(next);
            },
        ))
        .child(quick_tile(
            "equalizer",
            "≋",
            crate::lattice_tools::s_i18n(s, "ui.equalizerTitle").to_string(),
            s.settings.audio.equalizer.enabled,
            true,
            |s, _tx| {
                let next = !s.settings.audio.equalizer.enabled;
                s.set_equalizer_enabled(next);
            },
        ));

    let style_name = match s.settings.appearance.visualizer.as_str() {
        "classic" => "Luminous".to_owned(),
        other => other.to_owned(),
    };
    let background_name = match s.settings.appearance.stored_background_mode().unwrap_or("latent") {
        "latent" => "Latent".to_owned(),
        "common" => crate::lattice_tools::s_i18n(s, "options.visualizerBackgroundModeCommon").to_string(),
        other => other.to_owned(),
    };
    let appearance = col()
        .key("pp_appearance_rows")
        .child(mode_row(
            "scene",
            crate::lattice_tools::s_i18n(s, "ui.scene").to_string(),
            crate::lattice_tools::s_i18n(s, "ui.sceneNone").to_string(),
            "▦",
        ))
        .child(mode_row(
            "lyrics",
            crate::lattice_tools::s_i18n(s, "options.lyricsStyleSettings").to_string(),
            style_name,
            "A",
        ))
        .child(mode_row(
            "background",
            crate::lattice_tools::s_i18n(s, "options.visualizerBackgroundMode").to_string(),
            background_name,
            "◒",
        ))
        .child(
            row()
                .key("pp_transparent_bg")
                .h(36.0)
                .items_center()
                .child(text(crate::lattice_tools::s_i18n(s, "options.transparentPlayerBackground")).font(TextStyle::new(13.0, 400.0)).color(ink(0.78)))
                .child(el().grow(1.0))
                .child(crate::widgets::toggle("pp_transparent_bg_toggle", s.settings.theme.transparent_player_background, |s: &mut AppState, _tx| {
                    s.settings.theme.transparent_player_background = !s.settings.theme.transparent_player_background;
                    s.settings.save_theme();
                })),
        );

    col()
        .key("pp_controls")
        .child(volume_row)
        .child(tiles)
        .child(group_line("sound"))
        .child(appearance)
        .child(group_line("appearance"))
        .child(theme_source_row(s))
        .child(theme_name_row(s))
}

fn segment_button(key: &str, label: String, active: bool, action: impl Fn(&mut AppState, &mut Tx) + Send + Sync + 'static) -> El {
    el()
        .key(format!("pp_seg_{key}"))
        .grow(1.0)
        .h(34.0)
        .radius(8.0)
        .fill(if active { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.16 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.055 } })
        .hover_fill(if active { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.16 } } else { Color { r: 1.0, g: 1.0, b: 1.0, a: 0.09 } })
        .center()
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(ink(if active { 0.94 } else { 0.58 })))
        .on_press(action)
}

fn set_theme_source(s: &mut AppState, source: folia_store::ThemeSource) {
    s.settings.theme.source = source;
    s.settings.save_theme();
    s.apply_settings_to_config();
}

/// Upstream ThemeSourceRow: one segmented control for Default / AI Theme /
/// Custom, not a textual status row.
fn theme_source_row(s: &AppState) -> El {
    use folia_store::ThemeSource;
    row()
        .key("pp_theme_source")
        .h(48.0)
        .items_center()
        .gap(6.0)
        .child(segment_button("default", crate::lattice_tools::s_i18n(s, "ui.default").to_string(), s.settings.theme.source == ThemeSource::Default, |s, _tx| set_theme_source(s, ThemeSource::Default)))
        .child(segment_button("ai", crate::lattice_tools::s_i18n(s, "ui.aiTheme").to_string(), s.settings.theme.source == ThemeSource::Ai, |s, _tx| set_theme_source(s, ThemeSource::Ai)))
        .child(segment_button("custom", crate::lattice_tools::s_i18n(s, "options.customTheme").to_string(), s.settings.theme.source == ThemeSource::Custom, |s, _tx| set_theme_source(s, ThemeSource::Custom)))
}

/// Upstream ThemeNameRow: current theme name, daylight choice and the AI
/// generation affordance on one line.
fn theme_name_row(s: &AppState) -> El {
    let dark = s.settings.appearance.theme == folia_store::ThemeMode::Dark;
    let theme_name = match s.settings.theme.source {
        folia_store::ThemeSource::Default => crate::lattice_tools::s_i18n(s, if dark { "theme.midnightDefault" } else { "theme.daylightDefault" }).to_string(),
        folia_store::ThemeSource::Custom => s.settings.theme.custom_dual_theme.as_ref()
            .map(|pair| if dark { pair.dark.name.clone() } else { pair.light.name.clone() })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| crate::lattice_tools::s_i18n(s, "options.customTheme").to_string()),
        folia_store::ThemeSource::Ai => crate::lattice_tools::s_i18n(s, "ui.aiTheme").to_string(),
    };
    row()
        .key("pp_theme_name")
        .min_h(44.0)
        .items_center()
        .gap(8.0)
        .child(text(theme_name).font(TextStyle::new(13.0, 400.0)).color(ink(0.68)))
        .child(el().key("pp_theme_name_sp").grow(1.0))
        .child(segment_button(
            "daylight",
            if dark { "☾" } else { "☀" }.to_owned(),
            false,
            |s, _tx| {
                let next = if s.settings.appearance.theme == folia_store::ThemeMode::Dark { folia_store::ThemeMode::Light } else { folia_store::ThemeMode::Dark };
                s.set_theme_mode(next);
            },
        ))
        .child(chip_button(
            "generate_ai",
            crate::lattice_tools::s_i18n(s, "ui.generateAITheme").to_string(),
            false,
            |s, _tx| {
                s.settings.theme.source = folia_store::ThemeSource::Ai;
                s.settings.save_theme();
                s.apply_settings_to_config();
            },
        ))
}

/// The local song's tab, reduced to the live kernels: the lyric timeline
/// offset stepper (upstream LyricTimelineOffsetControl, 250ms steps) and the
/// replay gain mode choice. Lyrics-source/match/restore groups are the
/// library-DB wiring recorded in REPORT.md.
/// useLyricOffset persistence: the corrected shift is durable per track —
/// every adjustment writes the store row (zero removes it) and saves.
fn persist_lyric_offset(s: &mut AppState) {
    if let Some(key) = s.playback.current().and_then(folia_store::lyric_offset_key) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if s.lyric_offsets.set(&key, s.playback.lyric_offset, now) {
            let _ = s.settings.store.save(&s.lyric_offsets);
        }
    }
}

fn local_body(s: &AppState) -> El {
    use folia_ui_rune::player_panel as pp;
    let offset_ms = pp::lyric_offset_round(s.playback.lyric_offset * 1000.0);
    let offset_controls = row()
        .key("pp_off_ctl")
        .gap(4.0)
        .items_center()
        .child(chip_button("off_down", "−".to_owned(), false, |s, _tx| {
            s.playback.lyric_offset -= pp::LYRIC_OFFSET_STEP_MS / 1000.0;
            persist_lyric_offset(s);
        }))
        .child(text(format!("{offset_ms:+.0}ms")).font(TextStyle::new(10.5, 500.0)).color(ink(0.8)))
        .child(chip_button("off_up", "+".to_owned(), false, |s, _tx| {
            s.playback.lyric_offset += pp::LYRIC_OFFSET_STEP_MS / 1000.0;
            persist_lyric_offset(s);
        }))
        .child(chip_button("off_reset", "0".to_owned(), offset_ms == 0.0, |s, _tx| {
            s.playback.lyric_offset = 0.0;
            persist_lyric_offset(s);
        }));

    use folia_store::ReplayGainMode;
    let modes = [
        (ReplayGainMode::Off, "off"),
        (ReplayGainMode::Auto, "auto"),
        (ReplayGainMode::Track, "track"),
        (ReplayGainMode::Album, "album"),
    ];
    let mut gain_controls = row().key("pp_gain_ctl").gap(4.0);
    for (mode, label) in modes {
        let active = s.settings.audio.replay_gain_mode == mode;
        gain_controls = gain_controls.child(chip_button(&format!("gain_{label}"), label.to_owned(), active, move |s, _tx| {
            s.set_replay_gain_mode(mode);
        }));
    }

    col()
        .key("pp_local")
        .gap(8.0)
        .child(panel_row("offset", crate::lattice_tools::s_i18n(s, "localMusic.lyricTimelineOffset").to_string(), offset_controls))
        .child(panel_row("gain", crate::lattice_tools::s_i18n(s, "localMusic.replayGain").to_string(), gain_controls))
}

/// Recompute the frozen player-overlay layout from the latest measured rects
/// (upstream playerOverlayLayout.measure): the panel surface is the 'player-panel'
/// obstacle, the round handle 'panel-toggle'. Value-equality memoized upstream;
/// here the snapshot is rebuilt only when a rect actually changed.
pub fn recompute_overlay_layout(s: &mut AppState) {
    use folia_ui_rune::overlay_layout as ol;
    let (vw, vh) = (s.collection.viewport.0 as f64, s.collection.viewport.1 as f64);
    if vw <= 0.0 || vh <= 0.0 {
        s.player_overlay_layout = None;
        return;
    }
    let bounds = ol::LayoutRect { left: 0.0, top: 0.0, width: vw, height: vh };
    let mut obstacles = Vec::new();
    if s.player_panel_open {
        if let Some([x, y, w, h]) = s.player_panel_rect {
            obstacles.push(ol::NativeObstacle {
                key: "player-panel",
                obstacle: ol::PlayerObstacle {
                    role: "panel",
                    kind: ol::ObstacleKind::Control,
                    rect: ol::LayoutRect { left: x as f64, top: y as f64, width: w as f64, height: h as f64 },
                },
            });
        }
    }
    if let Some([x, y, w, h]) = s.player_panel_handle_rect {
        obstacles.push(ol::NativeObstacle {
            key: "panel-toggle",
            obstacle: ol::PlayerObstacle {
                role: "toggle",
                kind: ol::ObstacleKind::Control,
                rect: ol::LayoutRect { left: x as f64, top: y as f64, width: w as f64, height: h as f64 },
            },
        });
    }
    let layout = ol::freeze_player_layout(bounds, &obstacles, ol::PlayerInsets::default());
    if !ol::same_player_layout(s.player_overlay_layout.as_ref(), Some(&layout)) {
        s.player_overlay_layout = Some(layout);
    }
}

/// The whole panel, layered by view.rs on the player surface while open.
/// Heights are measured: the tab content reports its laid-out height through
/// on_layout (upstream useMeasuredSize) and the surface follows on the next
/// frame, bottom-anchored above the handle's room. The enter/exit envelope is
/// upstream's `away = {opacity: 0, scale: 0.92}` with the kit unfold (0.3s) /
/// move (0.22s) tweens; the height-follow animation (upstream's CSS
/// transition-[height]) and the custom transform-origin at the handle are the
/// shell contract in REPORT.md — rune animates opacity/scale/offset only.
pub fn player_panel(s: &AppState, viewport: (f64, f64)) -> El {
    use folia_ui_rune::player_panel as pp;
    let width = pp::PANEL_WIDTH_PX as f32;
    let under = pp::panel_under_px(true, false);
    let max_height = pp::panel_max_height_px(viewport.1, 0.0, under) as f32;
    let header_room = pp::panel_header_room_px(viewport.1, 0.0, under);
    let tab_room = pp::panel_tab_room_px(header_room) as f32;

    // Song header: cover thumb, title, artist — upstream's folded 48px row.
    let mut header = row().key("pp_header").h(pp::SONG_HEADER_FOLDED_PX as f32).gap(10.0).items_center();
    if let Some(track) = s.playback.current() {
        let mut thumb = el()
            .key("pp_thumb")
            .w(40.0)
            .h(40.0)
            .radius(8.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.1 })
            .center()
            .child(text("♪").font(TextStyle::new(15.0, 400.0)).color(ink(0.35)));
        if let (Some(cover_path), Some(cache)) = (current_cover_path(s), s.images.as_ref()) {
            let image = cache.file_scaled(cover_path, 40.0, s.collection.scale.max(1.0));
            thumb = el().key("pp_thumb").w(40.0).h(40.0).radius(8.0).pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
        }
        let liked = s.current_liked.unwrap_or(false);
        let heart = el()
            .key("pp_like")
            .w(28.0)
            .h(28.0)
            .radius(14.0)
            .center()
            .hover_fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
            .child(text(if liked { "♥" } else { "♡" }).font(TextStyle::new(17.0, 400.0)).color(if liked { Color { r: 1.0, g: 0.42, b: 0.48, a: 0.95 } } else { ink(0.62) }))
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.toggle_liked());
        header = header.child(thumb).child(
            col()
                .key("pp_header_meta")
                .grow(1.0)
                .child(text(track.title.clone()).font(TextStyle::new(13.0, 600.0)).color(ink(0.92)))
                .child(text(track.artist.clone().unwrap_or_default()).font(TextStyle::new(11.0, 400.0)).color(ink(0.55))),
        ).child(heart);
    } else {
        header = header.child(text(crate::lattice_tools::s_i18n(s, "panel.cover")).font(TextStyle::new(12.0, 500.0)).color(ink(0.5)));
    }

    // The tab body. Controls/account/local bodies are contract follow-ups;
    // cover and queue are live. The content reports its natural height.
    let body = match s.player_panel_tab.as_str() {
        "cover" => cover_body(s, width),
        "queue" => queue_body(s),
        "controls" => controls_body(s),
        "local" => local_body(s),
        "navi" => el().key("pp_navi").padding(8.0).child(
            text(s.playback.current().map(|track| format!("Navidrome · {} — {}", track.title, track.artist.clone().unwrap_or_default())).unwrap_or_else(|| "Navidrome".to_owned()))
                .font(TextStyle::new(11.5, 400.0)).color(ink(0.8)),
        ),
        "onlineLyrics" => el().key("pp_online_lyrics").padding(8.0).child(
            text(
                s.playback.lyrics_snapshot()
                    .map(|lyrics| lyrics.lines.iter().take(12).map(|line| line.text.clone()).collect::<Vec<_>>().join(" / "))
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| "No lyrics loaded for this online song".to_owned()),
            )
            .font(TextStyle::new(11.5, 400.0)).color(ink(0.75)),
        ),
        other => el().key("pp_body_stub").padding(8.0).child(
            text(format!("{other} — host wiring pending"))
                .font(TextStyle::new(11.0, 400.0))
                .color(ink(0.45)),
        ),
    };
    let body = body.on_layout(|s: &mut AppState, layout: [f32; 4]| {
        s.player_panel_content_height = layout[3] as f64;
    });

    // The measured content height, capped at the tab's room: upstream's
    // bodyHeight = gap + hairline + under-gap + content, the list scrolling
    // inside when the window is short.
    let content_height = (s.player_panel_content_height as f32).min(tab_room);
    let body_height = pp::panel_body_height_px(false, content_height as f64) as f32;

    // The dock: assembled tabs in order, upstream's bottom bar.
    let mut dock = row().key("pp_dock").h(pp::PANEL_DOCK_HEIGHT_PX as f32).gap(6.0);
    for tab in panel_tabs_for(s) {
        let label = if tab.label_key.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            tab.label_key.to_string() // literal labels ('Navidrome')
        } else {
            crate::lattice_tools::s_i18n(s, tab.label_key).to_string()
        };
        dock = dock.child(dock_chip(s, &tab.id.clone(), label));
    }

    let content = col()
        .key("pp_content")
        .gap(10.0)
        .padding(pp::PANEL_PADDING_PX as f32)
        .child(header)
        .child(el().key("pp_dockline").h(1.0).fill(folia_ui_rune::tokens_upstream::settings::line()))
        .child(el().key("pp_body").h(body_height).child(body))
        .child(dock);

    // The surface height adds up from its parts (upstream: flex column capped
    // by maxHeight); bottom-anchored `under` px above the window's bottom edge.
    let total = 2.0 * pp::PANEL_PADDING_PX as f32
        + pp::SONG_HEADER_FOLDED_PX as f32
        + 10.0 + body_height
        + 10.0 + 1.0
        + 10.0 + pp::PANEL_DOCK_HEIGHT_PX as f32;
    let height = total.min(max_height);
    // Upstream uses a 32px right inset at the md width and above.
    let x = viewport.0 as f32 - width - 32.0;
    let y = (viewport.1 as f32 - height - under as f32).max(pp::PANEL_TOP_MARGIN_PX as f32);
    let surface = el()
        .key("player_panel")
        .absolute(x, y)
        .w(width)
        .h(height)
        .radius(20.0)
        .fill(folia_ui_rune::tokens_upstream::player_panel::glass(false))
        .border(1.0, folia_ui_rune::tokens_upstream::player_panel::edge(false))
        .shadow(30.0, 80.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 })
        .backdrop_blur(40.0)
        .child(content)
        .on_layout(|s: &mut AppState, layout: [f32; 4]| {
            s.player_panel_rect = Some(layout);
            recompute_overlay_layout(s);
        });
    // Upstream's envelope: away = scale 0.92 toward the handle, unfold 0.3s in /
    // move 0.22s out, both with the kit's ease-out.
    let enter = rune::Transition::scale(0.92);
    let unfold = rune::Curve::tween(0.3, rune::Easing::EASE_OUT);
    let exit = rune::Curve::tween(0.22, rune::Easing::EASE_OUT);
    surface.transition(enter).transition_motion(unfold, exit)
}

/// The round handle the panel grows out of (upstream's panel toggle). Click
/// toggles the panel; the slide-left drag opens the command palette through
/// the ported SlideDragSession — pointer capture is rune's on_drag, the
/// session machine and one-shot click suppression are upstream verbatim.
pub fn panel_handle(s: &AppState, viewport: (f64, f64)) -> El {
    use folia_ui_rune::player_panel as pp;
    let size = 44.0_f32;
    let x = viewport.0 as f32 - size - 16.0;
    let y = viewport.1 as f32 - size - (pp::PANEL_HANDLE_ROOM_PX as f32);
    let feedback = s.player_panel_slide.map(|session| pp::panel_slide_feedback(session.feedback_delta_x));
    let drag_x = feedback.map(|f| f.drag_x as f32).unwrap_or(0.0);
    let accent = feedback.map(|f| f.accent).unwrap_or(false);
    el()
        .key("pp_handle")
        .absolute(x + drag_x, y)
        .w(size)
        .h(size)
        .radius(size / 2.0)
        .fill(if accent {
            Color { r: 0.45, g: 0.6, b: 1.0, a: 0.5 }
        } else {
            Color { r: 1.0, g: 1.0, b: 1.0, a: if s.player_panel_open { 0.18 } else { 0.1 } }
        })
        .border(1.0, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.14 })
        .center()
        .child(text("▤").font(TextStyle::new(16.0, 500.0)).color(ink(0.8)))
        .on_layout(|s: &mut AppState, layout: [f32; 4]| {
            s.player_panel_handle_rect = Some(layout);
            recompute_overlay_layout(s);
        })
        .on_drag(|s: &mut AppState, drag: &mut rune::Drag, _tx: &mut Tx| {
            use folia_ui_rune::player_panel as pp;
            match drag.phase {
                rune::Phase::Down => {
                    let can_slide = pp::panel_can_slide_open_command_palette(s.player_panel_open, true, false);
                    // rune reports travel as deltas from the press point: the
                    // session's origin is the zero point of that space.
                    s.player_panel_slide = pp::SlideDragSession::down(can_slide, 0.0, 0.0);
                    s.player_panel_slide_suppress_click = false;
                }
                rune::Phase::Move => {
                    if let Some(session) = &mut s.player_panel_slide {
                        if session.pointer_move(drag.dx as f64, drag.dy as f64) == pp::SlideDragOutcome::OpenCommandPalette {
                            s.player_panel_slide_suppress_click = true;
                            s.palette.open = true;
                        }
                    }
                }
                rune::Phase::Up => {
                    // Upstream: the click after a triggered slide is swallowed
                    // once; every other release on the handle toggles the panel.
                    let triggered = s.player_panel_slide.map(|session| session.triggered).unwrap_or(false);
                    s.player_panel_slide = None;
                    let mut suppress = s.player_panel_slide_suppress_click;
                    let allowed = pp::panel_slide_click_allowed(&mut suppress);
                    s.player_panel_slide_suppress_click = suppress;
                    if allowed && !triggered {
                        s.player_panel_open = !s.player_panel_open;
                    }
                }
                _ => {
                    s.player_panel_slide = None;
                }
            }
        })
}
