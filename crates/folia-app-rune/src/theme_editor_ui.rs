//! The quick theme editor dialog — port of panelTab/ThemeQuickEditor.tsx:
//! sample strip, light/dark mode switch, the four color wells with a hex
//! input for the active one, per-side names, save/cancel. The sample strip
//! uses the draft's own colors so edits preview live.
use rune::{col, el, row, text, Color, El, Tx};
use crate::state::{AppState, ThemeEditorKind};

fn hex_color(hex: &str, fallback: Color) -> Color {
    let hex = hex.trim_start_matches('#');
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0) as f32 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0) as f32 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0) as f32 / 255.0;
        Color { r, g, b, a: 1.0 }
    } else {
        fallback
    }
}

const COLOR_KEYS: [(&str, usize); 4] = [
    ("background", 0),
    ("primary", 1),
    ("accent", 2),
    ("secondary", 3),
];

fn color_of(mode_theme: &folia_ui_rune::theme::ModeTheme, index: usize) -> &str {
    match index {
        0 => &mode_theme.background_color,
        1 => &mode_theme.primary_color,
        2 => &mode_theme.accent_color,
        _ => &mode_theme.secondary_color,
    }
}

fn set_color(mode_theme: &mut folia_ui_rune::theme::ModeTheme, index: usize, value: String) {
    match index {
        0 => mode_theme.background_color = value,
        1 => mode_theme.primary_color = value,
        2 => mode_theme.accent_color = value,
        _ => mode_theme.secondary_color = value,
    }
}

pub fn theme_editor_dialog(s: &AppState, viewport: (f64, f64)) -> El {
    let Some(draft) = s.theme_editor_draft.clone() else {
        return el().key("theme_editor_empty");
    };
    let dark = s.theme_editor_mode_dark;
    let mode_theme = if dark { &draft.dark } else { &draft.light };
    let bg = hex_color(&mode_theme.background_color, Color { r: 0.1, g: 0.1, b: 0.12, a: 1.0 });
    let fg = hex_color(&mode_theme.primary_color, Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 });
    let accent = hex_color(&mode_theme.accent_color, Color { r: 0.4, g: 0.6, b: 1.0, a: 1.0 });
    let secondary = hex_color(&mode_theme.secondary_color, Color { r: 0.6, g: 0.6, b: 0.65, a: 1.0 });

    let width = 460.0f32;
    let x = (viewport.0 as f32 - width) / 2.0;
    let y = (viewport.1 as f32) * 0.14;

    // Upstream ThemeParkPreview + useThemeParkPreviewClock:
    // looping 24s sample clock (or live playback feed when preview_live is on),
    // theme name + description header, lyric line with accent/word-color highlight,
    // now-playing sample card, progress bar + mm:ss readout, Play/Pause & Sample/Live switch.
    const SAMPLE_DURATION: f64 = 24.0;
    const SAMPLE_LINES: [(&str, &str, &str, f64); 4] = [
        ("the night ", "awaits", "夜が待っている", 0.0),
        ("soft lights ", "drift", "柔らかな光が漂う", 6.0),
        ("every chord ", "echoes", "すべての響きが反響する", 12.0),
        ("until the ", "morning", "朝が来るまで", 18.0),
    ];
    let (clock_secs, duration_secs, line_pre, line_active, line_tr, song_title, song_artist) =
        if s.theme_preview_live {
            let status = s.playback.status();
            let cur = s.playback.current();
            let title = cur.map(|t| t.title.clone()).unwrap_or_else(|| "No track playing".to_string());
            let artist = cur.and_then(|t| t.artist.clone()).unwrap_or_else(|| "Live feed".to_string());
            let active_idx = s.playback.lyrics().lines.iter().rposition(|l| l.start <= status.position);
            let active_line = active_idx.and_then(|i| s.playback.lyrics().lines.get(i));
            let text_line = active_line.map(|l| l.text.as_str()).unwrap_or("…");
            let tr_line = active_line.and_then(|l| l.translation.as_deref()).unwrap_or("");
            (
                status.position,
                status.duration.max(1.0),
                String::new(),
                text_line.to_string(),
                tr_line.to_string(),
                title,
                artist,
            )
        } else {
            let secs = if s.theme_preview_paused {
                s.theme_preview_frozen_secs
            } else {
                (s.theme_preview_frozen_secs + s.theme_preview_started_at.elapsed().as_secs_f64()) % SAMPLE_DURATION
            };
            let idx = SAMPLE_LINES.iter().rposition(|(_, _, _, t)| *t <= secs).unwrap_or(0);
            let (pre, act, tr, _) = SAMPLE_LINES[idx];
            (
                secs,
                SAMPLE_DURATION,
                pre.to_string(),
                act.to_string(),
                tr.to_string(),
                "Theme Park Preview".to_string(),
                if dark { "Dark mode sample" } else { "Light mode sample" }.to_string(),
            )
        };
    let progress = if duration_secs.is_finite() && duration_secs > 0.0 && clock_secs.is_finite() {
        (clock_secs / duration_secs).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let whole_secs = if clock_secs.is_finite() { clock_secs.max(0.0).floor() as u64 } else { 0 };
    let time_label = format!("{}:{:02}", whole_secs / 60, whole_secs % 60);
    let active_name = if dark {
        s.theme_editor_name_dark.text.trim()
    } else {
        s.theme_editor_name_light.text.trim()
    };
    let theme_name_display = if active_name.is_empty() {
        if dark { "Untitled Dark" } else { "Untitled Light" }.to_string()
    } else {
        active_name.to_string()
    };

    let sample = el()
        .key("te_sample")
        .w_full()
        .radius(12.0)
        .fill(bg)
        .padding(14.0)
        .child(
            col()
                .key("te_sample_col")
                .w_full()
                .gap(8.0)
                .child(
                    row()
                        .key("te_preview_hdr")
                        .w_full()
                        .items_center()
                        .gap(6.0)
                        .child(
                            text(theme_name_display)
                                .font(rune::TextStyle::new(11.5, 600.0))
                                .color(Color { a: 0.85, ..fg }),
                        )
                        .child(el().grow(1.0))
                        .child(
                            el().key("te_preview_src")
                                .px(8.0)
                                .h(22.0)
                                .center()
                                .radius(11.0)
                                .fill(Color { a: 0.14, ..fg })
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    s.theme_preview_live = !s.theme_preview_live;
                                })
                                .child(
                                    text(if s.theme_preview_live { "Live" } else { "Sample" })
                                        .font(rune::TextStyle::new(10.0, 600.0))
                                        .color(fg),
                                ),
                        )
                        .child(
                            el().key("te_preview_pause")
                                .px(8.0)
                                .h(22.0)
                                .center()
                                .radius(11.0)
                                .fill(accent)
                                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                                    if s.theme_preview_paused {
                                        s.theme_preview_started_at = std::time::Instant::now();
                                        s.theme_preview_paused = false;
                                    } else {
                                        s.theme_preview_frozen_secs = (s.theme_preview_frozen_secs
                                            + s.theme_preview_started_at.elapsed().as_secs_f64())
                                            % 24.0;
                                        s.theme_preview_paused = true;
                                    }
                                })
                                .child(
                                    text(if s.theme_preview_paused { "Play" } else { "Pause" })
                                        .font(rune::TextStyle::new(10.0, 600.0))
                                        .color(bg),
                                ),
                        ),
                )
                .child(
                    row()
                        .key("te_sample_line")
                        .child(text(line_pre).font(rune::TextStyle::new(16.0, 600.0)).color(Color { a: 0.42, ..fg }))
                        .child(text(line_active).font(rune::TextStyle::new(16.0, 600.0)).color(accent)),
                )
                .child(
                    text(line_tr)
                        .font(rune::TextStyle::new(11.0, 400.0))
                        .color(secondary),
                )
                .child(
                    row()
                        .key("te_preview_card")
                        .w_full()
                        .items_center()
                        .gap(8.0)
                        .child(
                            el().w(28.0)
                                .h(28.0)
                                .radius(6.0)
                                .fill(Color { a: 0.22, ..accent }),
                        )
                        .child(
                            col()
                                .gap(1.0)
                                .child(text(song_title).font(rune::TextStyle::new(11.0, 600.0)).color(fg))
                                .child(text(song_artist).font(rune::TextStyle::new(9.5, 400.0)).color(secondary)),
                        )
                        .child(el().grow(1.0))
                        .child(
                            el().w(84.0)
                                .h(4.0)
                                .radius(2.0)
                                .fill(Color { a: 0.25, ..secondary })
                                .child(
                                    el().w((84.0 * progress) as f32)
                                        .h(4.0)
                                        .radius(2.0)
                                        .fill(accent),
                                ),
                        )
                        .child(
                            text(time_label)
                                .font(rune::TextStyle::new(10.0, 500.0))
                                .color(secondary),
                        ),
                ),
        );

    // Target switch (useThemeParkDraft): ai / custom chips — each target
    // keeps its own draft, switching never loses work.
    let mut targets = row().key("te_targets").gap(6.0);
    for (kind, label) in [(crate::state::ThemeEditorKind::Ai, "ai"), (crate::state::ThemeEditorKind::Custom, "custom")] {
        let active = s.theme_editor_kind == Some(kind);
        targets = targets.child(
            el()
                .key(format!("te_target_{label}"))
                .padding(5.0)
                .radius(8.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: if active { 0.18 } else { 0.05 } })
                .child(text(label.to_string()).font(rune::TextStyle::new(10.5, 600.0)).color(Color { a: if active { 0.95 } else { 0.5 }, ..fg }))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.theme_editor_switch_target(kind);
                }),
        );
    }

    // Mode switch: light / dark chips.
    let mut modes = row().key("te_modes").gap(6.0);
    for (label, is_dark) in [("light", false), ("dark", true)] {
        let active = dark == is_dark;
        modes = modes.child(
            el()
                .key(format!("te_mode_{label}"))
                .padding(6.0)
                .radius(8.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: if active { 0.16 } else { 0.05 } })
                .child(text(label.to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: if active { 0.95 } else { 0.55 }, ..fg }))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.theme_editor_mode_dark = is_dark;
                }),
        );
    }

    // The four wells; the active one takes the hex input.
    let mut wells = row().key("te_wells").gap(8.0);
    for (label, index) in COLOR_KEYS {
        let active = s.theme_editor_active_color == index;
        let well_color = hex_color(color_of(mode_theme, index), accent);
        wells = wells.child(
            el()
                .key(format!("te_well_{label}"))
                .w(36.0)
                .h(36.0)
                .radius(8.0)
                .fill(well_color)
                .child(
                    el()
                        .key(format!("te_well_ring_{label}"))
                        .w_full()
                        .h_full()
                        .radius(8.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: if active { 0.25 } else { 0.0 } }),
                )
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.theme_editor_active_color = index;
                    if let Some(draft) = &s.theme_editor_draft {
                        let theme = if s.theme_editor_mode_dark { &draft.dark } else { &draft.light };
                        let current = color_of(theme, index).to_string();
                        s.theme_editor_hex_input = rune::TextEdit::default();
                        s.theme_editor_hex_input.text = current;
                    }
                }),
        );
    }
    let hex_input = rune::text_input(&s.theme_editor_hex_input, rune::TextStyle::new(12.0, 400.0))
        .key("te_hex_input")
        .single_line()
        .w(110.0)
        .padding(6.0)
        .radius(8.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
        .color(fg)
        .on_edit(|s: &mut AppState| &mut s.theme_editor_hex_input)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| {
            // Live write: valid hexes land in the draft at once (upstream's
            // picker writes live; the hex box validates per char).
            let value = s.theme_editor_hex_input.text.trim().to_string();
            let normalized = value.trim_start_matches('#');
            if normalized.len() == 6 && normalized.chars().all(|c| c.is_ascii_hexdigit()) {
                if let Some(draft) = s.theme_editor_draft.as_mut() {
                    let theme = if s.theme_editor_mode_dark { &mut draft.dark } else { &mut draft.light };
                    set_color(theme, s.theme_editor_active_color, format!("#{normalized}"));
                }
            }
        });

    // The name of the side being edited (themeParkDraft isThemeNameValid
    // gates saves upstream; the port stores no names on ModeTheme yet — the
    // input edits the stored pair's name on save, documented).
    let name_input = rune::text_input(
        if s.theme_editor_mode_dark { &s.theme_editor_name_dark } else { &s.theme_editor_name_light },
        rune::TextStyle::new(12.0, 400.0),
    )
        .key("te_name_input")
        .single_line()
        .w(200.0)
        .padding(6.0)
        .radius(8.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
        .color(fg)
        .on_edit(|s: &mut AppState| {
            if s.theme_editor_mode_dark { &mut s.theme_editor_name_dark } else { &mut s.theme_editor_name_light }
        });

    // Upstream ThemeParkAiPanel: copy the generation prompt (the manual
    // round trip — paste it into any AI model) and copy the current draft
    // as JSON. Both land on the clipboard verbatim.
    let copy_chip = |key: &'static str, label_key: &'static str, action: fn(&mut AppState, &mut Tx)| {
        el()
            .key(key)
            .padding(7.0)
            .radius(9.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .child(text(crate::lattice_tools::s_i18n(s, label_key).to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.6, ..fg }))
            .on_press(action)
    };
    let copy_prompt = copy_chip("te_copy_prompt", "aiHelp.copyPrompt", |s: &mut AppState, tx: &mut Tx| {
        // useThemeQuickEditorContext: the source is the title for pure
        // instrumentals, otherwise every lyric line joined; it falls back
        // to the lyrics when the title is missing.
        let all_text = {
            let lyrics = s.playback.lyrics();
            let joined = lyrics.lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join("
");
            if joined.is_empty() { None } else { Some(joined) }
        };
        let pure = s.playback.track_pure_music;
        let title = s.playback.current().map(|track| track.title.as_str());
        let snippet = if pure { title.map(str::to_string).or(all_text.clone()) } else { all_text.clone() }.or(all_text).unwrap_or_default();
        let prompt = folia_ai::manual_theme_prompt(&snippet, pure, title);
        tx.copy_formats(rune::ClipboardOffer::new().text(prompt));
    });
    let copy_json = copy_chip("te_copy_json", "options.copyThemeJson", |s: &mut AppState, tx: &mut Tx| {
        if let Some(draft) = s.theme_editor_draft.as_ref() {
            tx.copy_formats(rune::ClipboardOffer::new().text(draft_json(draft)));
        }
    });

    // The footer wraps upstream (`flex flex-wrap`): rune rows do not wrap, so
    // the transfer chips and the dialog actions are separate rows. One row's
    // natural width overflowed the fixed sheet and put Cancel/Apply outside
    // the hit-testable dialog.
    let utility_actions = row()
        .key("te_utility_actions")
        .w_full()
        .gap(8.0)
        .child(import_section(s))
        .child(copy_prompt)
        .child(copy_json);
    let actions = row()
        .key("te_actions")
        .w_full()
        .gap(8.0)
        .child(
            el()
                .key("te_reset")
                .padding(7.0)
                .radius(9.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
                .child(text(crate::lattice_tools::s_i18n(s, "ui.resetToDefaultTheme").to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.6, ..fg }))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    // handleReset verbatim: custom takes ONLY the colors of
                    // the base preset on both sides (names/word colors stay);
                    // ai returns to the initial draft wholesale.
                    match s.theme_editor_kind {
                        Some(crate::state::ThemeEditorKind::Custom) => {
                            if let Some(draft) = s.theme_editor_draft.as_mut() {
                                let base = folia_ui_rune::theme::base_dual_theme();
                                draft.light.background_color = base.light.background_color.clone();
                                draft.light.primary_color = base.light.primary_color.clone();
                                draft.light.accent_color = base.light.accent_color.clone();
                                draft.light.secondary_color = base.light.secondary_color.clone();
                                draft.dark.background_color = base.dark.background_color.clone();
                                draft.dark.primary_color = base.dark.primary_color.clone();
                                draft.dark.accent_color = base.dark.accent_color.clone();
                                draft.dark.secondary_color = base.dark.secondary_color.clone();
                            }
                        }
                        _ => {
                            crate::theme_editor_ui::reseed_draft(s);
                        }
                    }
                }),
        )
        .child(
            el()
                .key("te_cancel")
                .padding(7.0)
                .radius(9.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
                .child(text(crate::lattice_tools::s_i18n(s, "ui.cancel").to_string()).font(rune::TextStyle::new(11.5, 500.0)).color(Color { a: 0.7, ..fg }))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    s.theme_editor_close();
                    s.theme_editor_draft = None;
                }),
        )
        .child(
            el()
                .key("te_save")
                .padding(7.0)
                .radius(9.0)
                .fill(accent)
                .child(text(crate::lattice_tools::s_i18n(s, "ui.apply").to_string()).font(rune::TextStyle::new(11.5, 600.0)).color(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.95 }))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    crate::theme_editor_ui::save_theme_editor(s);
                }),
        );

    el()
        .key("theme_editor_dialog")
        .absolute(x, y)
        .w(width)
        .radius(16.0)
        .fill(Color { r: 0.09, g: 0.09, b: 0.11, a: 0.98 })
        .padding(16.0)
        .child(
            col()
                .key("te_col")
                .gap(12.0)
                .child(sample)
                .child(targets)
                .child(modes)
                .child(wells)
                .child(hex_input)
                .child(recommended_row(s, &draft))
                .child(name_input)
                .child(content_section(s, fg, accent))
                .child(utility_actions)
                .child(actions),
        )
}


/// The content section — upstream ThemeParkContentPanel: emotion word colors
/// (swatch + word + hex + remove, capped at WORD_COLOR_LIMIT 40, new entries
/// seeded with the accent), lyrics icon chips (capped at LYRICS_ICON_LIMIT 12;
/// upstream validates names against the lucide resolver — the port keeps the
/// names verbatim without validation, documented divergence) and the
/// description input. All of it is SHARED across both modes.
fn content_section(s: &AppState, fg: Color, accent: Color) -> El {
    let mut section = col().key("te_content").gap(6.0);

    section = section.child(
        text(crate::lattice_tools::s_i18n(s, "theme.wordColors").to_string())
            .font(rune::TextStyle::new(11.5, 600.0))
            .color(Color { a: 0.75, ..fg }),
    );

    for index in 0..s.theme_editor_word_colors.len() {
        let (word_edit, color_edit) = &s.theme_editor_word_colors[index];
        let swatch = hex_color(color_edit.text.trim(), accent);
        let word_input = rune::text_input(word_edit, rune::TextStyle::new(11.5, 400.0))
            .key(format!("te_wc_word_{index}"))
            .single_line()
            .w(110.0)
            .padding(4.0)
            .radius(6.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .color(fg)
            .on_edit(move |s: &mut AppState| &mut s.theme_editor_word_colors[index].0);
        let color_input = rune::text_input(color_edit, rune::TextStyle::new(11.0, 400.0))
            .key(format!("te_wc_color_{index}"))
            .single_line()
            .w(72.0)
            .padding(4.0)
            .radius(6.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .color(fg)
            .on_edit(move |s: &mut AppState| &mut s.theme_editor_word_colors[index].1);
        section = section.child(
            row()
                .key(format!("te_wc_row_{index}"))
                .gap(6.0)
                .items_center()
                .child(el().key(format!("te_wc_sw_{index}")).w(20.0).h(20.0).radius(5.0).fill(swatch))
                .child(word_input)
                .child(color_input)
                .child(
                    el()
                        .key(format!("te_wc_rm_{index}"))
                        .padding(4.0)
                        .radius(6.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.05 })
                        .child(text("×".to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.6, ..fg }))
                        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                            if index < s.theme_editor_word_colors.len() {
                                s.theme_editor_word_colors.remove(index);
                            }
                        }),
                ),
        );
    }

    if s.theme_editor_word_colors.len() < 40 {
        let accent_hex = s
            .theme_editor_draft
            .as_ref()
            .map(|draft| {
                if s.theme_editor_mode_dark { draft.dark.accent_color.clone() } else { draft.light.accent_color.clone() }
            })
            .unwrap_or_else(|| "#888888".to_string());
        section = section.child(
            el()
                .key("te_wc_add")
                .padding(5.0)
                .radius(7.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 })
                .child(text("+ word color".to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.65, ..fg }))
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let mut word = rune::TextEdit::default();
                    word.text = String::new();
                    let mut color = rune::TextEdit::default();
                    color.text = accent_hex.clone();
                    s.theme_editor_word_colors.push((word, color));
                }),
        );
    }

    // Lyrics icons as removable chips plus the add input.
    if !s.theme_editor_icons.is_empty() {
        let mut chips = row().key("te_icons").gap(4.0);
        for (index, name) in s.theme_editor_icons.iter().enumerate() {
            chips = chips.child(
                el()
                    .key(format!("te_icon_{index}"))
                    .padding(4.0)
                    .radius(6.0)
                    .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
                    .child(text(format!("{name} ×")).font(rune::TextStyle::new(10.5, 400.0)).color(Color { a: 0.75, ..fg }))
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        if index < s.theme_editor_icons.len() {
                            s.theme_editor_icons.remove(index);
                        }
                    }),
            );
        }
        section = section.child(chips);
    }
    if s.theme_editor_icons.len() < 12 {
        let icon_input = rune::text_input(&s.theme_editor_icon_draft, rune::TextStyle::new(11.0, 400.0))
            .key("te_icon_input")
            .single_line()
            .w(140.0)
            .padding(4.0)
            .radius(6.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .color(fg)
            .on_edit(|s: &mut AppState| &mut s.theme_editor_icon_draft);
        section = section.child(
            row()
                .key("te_icon_add_row")
                .gap(6.0)
                .child(icon_input)
                .child(
                    el()
                        .key("te_icon_add")
                        .padding(5.0)
                        .radius(7.0)
                        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.06 })
                        .child(text("+ icon".to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.65, ..fg }))
                        .on_press(|s: &mut AppState, _tx: &mut Tx| {
                            let name = s.theme_editor_icon_draft.text.trim().to_string();
                            if !name.is_empty() && !s.theme_editor_icons.contains(&name) && s.theme_editor_icons.len() < 12 {
                                s.theme_editor_icons.push(name);
                                s.theme_editor_icon_draft.text = String::new();
                            }
                        }),
                ),
        );
    }

    // The description input (THEME_DESCRIPTION_MAX_LENGTH 120 upstream).
    let description = rune::text_input(&s.theme_editor_description, rune::TextStyle::new(11.5, 400.0))
        .key("te_description")
        .single_line()
        .w(280.0)
        .padding(5.0)
        .radius(7.0)
        .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
        .color(Color { a: 0.85, ..fg })
        .on_edit(|s: &mut AppState| &mut s.theme_editor_description);
    section = section.child(description);

    section
}

/// The AI JSON round trip (aiThemeTransfer.tsx): a toggle chip, the paste
/// box, an apply chip. A valid paste sanitizes against the fallback pair and
/// loads the draft wholesale; an invalid one flags the error line.
fn import_section(s: &AppState) -> El {
    let fg = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    let mut section = col().key("te_import").gap(6.0).child(
        el()
            .key("te_import_toggle")
            .padding(6.0)
            .radius(9.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .child(text(crate::lattice_tools::s_i18n(s, "options.manualImportAiTheme").to_string()).font(rune::TextStyle::new(11.0, 500.0)).color(Color { a: 0.6, ..fg }))
            .on_press(|s: &mut AppState, _tx: &mut Tx| {
                s.theme_editor_import_open = !s.theme_editor_import_open;
            }),
    );
    if s.theme_editor_import_open {
        let input = rune::text_input(&s.theme_editor_import_text, rune::TextStyle::new(11.0, 400.0))
            .key("te_import_input")
            .single_line()
            .w(320.0)
            .padding(7.0)
            .radius(8.0)
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.07 })
            .color(fg)
            .on_edit(|s: &mut AppState| &mut s.theme_editor_import_text);
        section = section.child(input);
        if s.theme_editor_import_error {
            section = section.child(
                text(crate::lattice_tools::s_i18n(s, "options.invalidJsonFormat").to_string())
                    .font(rune::TextStyle::new(11.0, 400.0))
                    .color(Color { r: 0.95, g: 0.4, b: 0.4, a: 1.0 }),
            );
        }
        section = section.child(
            el()
                .key("te_import_apply")
                .padding(6.0)
                .radius(9.0)
                .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.14 })
                .child(text(crate::lattice_tools::s_i18n(s, "ui.apply").to_string()).font(rune::TextStyle::new(11.0, 600.0)).color(fg))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    let text_in = s.theme_editor_import_text.text.trim().to_string();
                    if text_in.is_empty() {
                        return;
                    }
                    match folia_ui_rune::theme_park_draft::parse_ai_theme_json_input(&text_in) {
                        Some(parsed) => {
                            let fallback = folia_ui_rune::theme::fallback_ai_dual_theme();
                            let theme = folia_ui_rune::theme_park_draft::sanitize_dual_theme(&parsed, &fallback);
                            let (light_name, dark_name) = folia_ui_rune::theme_park_draft::imported_theme_names(&parsed);
                            if let Some(name) = light_name {
                                s.theme_editor_name_light.text = name;
                            }
                            if let Some(name) = dark_name {
                                s.theme_editor_name_dark.text = name;
                            }
                            s.theme_editor_draft = Some(theme);
                            s.theme_editor_import_text = rune::TextEdit::default();
                            s.theme_editor_import_error = false;
                            s.theme_editor_import_open = false;
                        }
                        None => {
                            s.theme_editor_import_error = true;
                        }
                    }
                }),
        );
    }
    section
}

/// The recommended swatches (useThemeRecommendedColors): the cover's own
/// palette first, then the eight colors of the initial theme, twelve at
/// most. A press writes the color into the active well.
fn recommended_row(s: &AppState, draft: &folia_ui_rune::theme::DualTheme) -> El {
    let cover_colors: Vec<String> = s
        .playback
        .current()
        .map(|track| crate::capsule_host::cover_swatches(s, track.id as u64))
        .unwrap_or_default();
    let theme_colors: [String; 8] = [
        draft.light.background_color.clone(),
        draft.light.primary_color.clone(),
        draft.light.accent_color.clone(),
        draft.light.secondary_color.clone(),
        draft.dark.background_color.clone(),
        draft.dark.primary_color.clone(),
        draft.dark.accent_color.clone(),
        draft.dark.secondary_color.clone(),
    ];
    let recommended = folia_ui_rune::theme_park_draft::build_recommended_colors(&theme_colors, &cover_colors);
    let mut row_el = row().key("te_recommended").gap(6.0);
    for (index, color) in recommended.into_iter().enumerate() {
        let swatch = hex_color(&color, Color { r: 0.5, g: 0.5, b: 0.5, a: 1.0 });
        let value = color.clone();
        row_el = row_el.child(
            el()
                .key(format!("te_swatch_{index}"))
                .w(20.0)
                .h(20.0)
                .radius(5.0)
                .fill(swatch)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    if let Some(draft) = s.theme_editor_draft.as_mut() {
                        let theme = if s.theme_editor_mode_dark { &mut draft.dark } else { &mut draft.light };
                        set_color(theme, s.theme_editor_active_color, value.clone());
                    }
                    s.theme_editor_hex_input.text = value.clone();
                }),
        );
    }
    row_el
}

/// Re-seed the draft from the live themes exactly as opening does (the ai
/// reset path — upstream resets to normalizedInitialTheme).
pub fn reseed_draft(s: &mut AppState) {
    let draft = match s.theme_editor_kind {
        Some(crate::state::ThemeEditorKind::Custom) => s
            .settings
            .theme
            .custom_dual_theme
            .as_ref()
            .map(crate::capsule_host::stored_dual_theme)
            .unwrap_or_else(folia_ui_rune::theme::base_dual_theme),
        _ => s.theme_applied_ai.borrow().clone().unwrap_or_else(folia_ui_rune::theme::fallback_ai_dual_theme),
    };
    s.theme_editor_draft = Some(draft);
}

/// onSave verbatim: a custom theme writes the stored pair and switches the
/// source to custom; an ai theme writes the per-song cache entry for the
/// playing song (the applied cache is stateful upstream).
pub fn save_theme_editor(s: &mut AppState) {
    let Some(mut draft) = s.theme_editor_draft.clone() else { return };
    // Content fields apply to BOTH sides — upstream patchDualThemeShared:
    // word colors, icons and the description describe the song, not the surface.
    let word_colors: Vec<folia_core::WordColor> = s
        .theme_editor_word_colors
        .iter()
        .filter_map(|(word, color)| {
            let word = word.text.trim().to_string();
            let color = color.text.trim().to_string();
            if word.is_empty() || color.is_empty() {
                return None;
            }
            Some(folia_core::WordColor { word, color })
        })
        .take(40)
        .collect();
    let icons: Vec<String> = s.theme_editor_icons.iter().take(12).cloned().collect();
    let description = s.theme_editor_description.text.trim().to_string();
    draft.light.word_colors = word_colors.clone();
    draft.dark.word_colors = word_colors;
    draft.light.lyrics_icons = icons.clone();
    draft.dark.lyrics_icons = icons;
    draft.light.description = description.clone();
    draft.dark.description = description;
    match s.theme_editor_kind {
        Some(ThemeEditorKind::Custom) => {
            let existing = s.settings.theme.custom_dual_theme.clone();
            s.settings.theme.custom_dual_theme = Some(folia_store::DualTheme {
                light: folia_store::StoredTheme {
                    background: hex_rgb(&draft.light.background_color),
                    primary: hex_rgb(&draft.light.primary_color),
                    accent: hex_rgb(&draft.light.accent_color),
                    secondary: hex_rgb(&draft.light.secondary_color),
                    name: if s.theme_editor_name_light.text.trim().is_empty() { existing.as_ref().map(|pair| pair.light.name.clone()).unwrap_or_default() } else { s.theme_editor_name_light.text.trim().to_string() },
                    word_colors: draft.light.word_colors.clone(),
                    lyrics_icons: draft.light.lyrics_icons.clone(),
                    description: if draft.light.description.is_empty() { None } else { Some(draft.light.description.clone()) },
                    ..existing.as_ref().map(|pair| pair.light.clone()).unwrap_or_default()
                },
                dark: folia_store::StoredTheme {
                    background: hex_rgb(&draft.dark.background_color),
                    primary: hex_rgb(&draft.dark.primary_color),
                    accent: hex_rgb(&draft.dark.accent_color),
                    secondary: hex_rgb(&draft.dark.secondary_color),
                    name: if s.theme_editor_name_dark.text.trim().is_empty() { existing.as_ref().map(|pair| pair.dark.name.clone()).unwrap_or_default() } else { s.theme_editor_name_dark.text.trim().to_string() },
                    word_colors: draft.dark.word_colors.clone(),
                    lyrics_icons: draft.dark.lyrics_icons.clone(),
                    description: if draft.dark.description.is_empty() { None } else { Some(draft.dark.description.clone()) },
                    ..existing.as_ref().map(|pair| pair.dark.clone()).unwrap_or_default()
                },
            });
            s.settings.theme.source = folia_store::ThemeSource::Custom;
            let _ = s.settings.store.save(&s.settings.theme);
        }
        Some(ThemeEditorKind::Ai) => {
            if let Some(track) = s.playback.current() {
                let key = track.id as u64;
                s.theme_cache.borrow_mut().insert(key, draft.clone());
                *s.theme_applied_ai.borrow_mut() = Some(draft);
            }
        }
        None => {}
    }
    s.end_mod_theme_override_for_user_choice();
    s.theme_editor_close();
    s.theme_editor_draft = None;
}

fn hex_rgb(hex: &str) -> folia_core::Rgb {
    let hex = hex.trim_start_matches('#');
    let parse = |range: &str| u8::from_str_radix(range, 16).unwrap_or(0);
    if hex.len() == 6 {
        folia_core::Rgb { r: parse(&hex[0..2]), g: parse(&hex[2..4]), b: parse(&hex[4..6]) }
    } else {
        folia_core::Rgb { r: 0, g: 0, b: 0 }
    }
}

/// The draft serialized in the upstream DualTheme JSON shape — the exact
/// round-trip inverse of `parse_ai_theme_json_input`/`sanitize_dual_theme`
/// (backgroundColor/primaryColor/accentColor/secondaryColor camelCase,
/// wordColors entries, lyricsIcons, fontStyle/animationIntensity defaults),
/// two-space indented like `JSON.stringify(theme, null, 2)`.
fn draft_json(draft: &folia_ui_rune::theme::DualTheme) -> String {
    let side = |theme: &folia_ui_rune::theme::ModeTheme| {
        serde_json::json!({
            "name": "",
            "description": theme.description,
            "backgroundColor": theme.background_color,
            "primaryColor": theme.primary_color,
            "accentColor": theme.accent_color,
            "secondaryColor": theme.secondary_color,
            "wordColors": theme.word_colors.iter().map(|entry| serde_json::json!({"word": entry.word, "color": entry.color})).collect::<Vec<_>>(),
            "lyricsIcons": theme.lyrics_icons,
            "fontStyle": "sans",
            "animationIntensity": "normal",
        })
    };
    serde_json::to_string_pretty(&serde_json::json!({
        "light": side(&draft.light),
        "dark": side(&draft.dark),
    }))
    .unwrap_or_default()
}
