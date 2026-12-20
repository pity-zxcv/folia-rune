//! The settings overlay: rune port of the original `SettingsModal` — a side
//! list of categories and a page of option cards, as a layer above the
//! visualizer in the same window.
//!
//! Slice 1 scope: the shell of the overlay (backdrop, panel, side
//! navigation across all seventeen sections) plus the **Appearance**
//! section's core rows with real store bindings. Everything mutation-side
//! lives in `AppState` methods so headless tests drive the exact path the
//! press handlers call; synthetic-input validation runs through
//! `HeadlessStepper::runtime_mut()` (see `tests/input.rs`).
//!
//! Faithfulness notes for matrix parity later: side width 212 and wide
//! width 768 match the original's constants; labels are English fallbacks
//! pending the i18n slice — `folia-i18n` is iced-free and drops in without
//! architectural change.

use folia_store::ThemeMode;
use folia_ui_rune::tokens_upstream::settings as st;
use folia_visualizer::Style;
use rune::{Cx, El, Tx, col, el, row, text};
use rune::{Color, TextStyle};

use crate::state::AppState;

/// The original modal's geometry constants (`settings.rs`).
const SIDE_WIDTH: f32 = 212.0;
const WIDE_WIDTH: f32 = 960.0;
const PANEL_HEIGHT: f32 = 880.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Remote,
    Appearance,
    Player,
    Home,
    Playback,
    Lyrics,
    LocalLibrary,
    Desktop,
    Mods,
    General,
    Shortcuts,
    Integration,
    Storage,
    Graphics,
    Developer,
    Sources,
    Ai,
    About,
}

impl SettingsSection {
    pub const ALL: [Self; 18] = [
        Self::Remote,
        Self::Appearance,
        Self::Player,
        Self::Home,
        Self::Playback,
        Self::Lyrics,
        Self::LocalLibrary,
        Self::Desktop,
        Self::Mods,
        Self::General,
        Self::Shortcuts,
        Self::Integration,
        Self::Storage,
        Self::Graphics,
        Self::Developer,
        Self::Sources,
        Self::Ai,
        Self::About,
    ];

    /// Stable id for element keys — the debug-API layout contract.
    pub fn id(self) -> &'static str {
        match self {
            Self::Remote => "remote",
            Self::Appearance => "appearance",
            Self::Player => "player",
            Self::Home => "home",
            Self::Playback => "playback",
            Self::Lyrics => "lyrics",
            Self::LocalLibrary => "localLibrary",
            Self::Desktop => "desktop",
            Self::Mods => "mods",
            Self::General => "general",
            Self::Shortcuts => "shortcuts",
            Self::Integration => "integration",
            Self::Storage => "storage",
            Self::Graphics => "graphics",
            Self::Developer => "developer",
            Self::Sources => "sources",
            Self::Ai => "ai",
            Self::About => "about",
        }
    }

    /// The original's i18n key (`settings.rs`'s `label_key`).
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Remote => "options.settingsPageRemote",
            Self::Appearance => "options.settingsPageAppearance",
            Self::Player => "options.settingsPagePlayer",
            Self::Home => "options.settingsPageHome",
            Self::Playback => "options.settingsPagePlayback",
            Self::Lyrics => "options.settingsPageLyrics",
            Self::LocalLibrary => "options.settingsPageLocalLibrary",
            Self::Desktop => "options.settingsPageDesktop",
            Self::Mods => "options.settingsPageMods",
            Self::General => "options.settingsPageGeneral",
            Self::Shortcuts => "options.settingsPageInteraction",
            Self::Integration => "options.settingsPageIntegration",
            Self::Storage => "options.settingsPageStorage",
            Self::Graphics => "options.settingsPageGraphics",
            Self::Developer => "options.settingsPageDeveloper",
            Self::Sources => "options.settingsPageSources",
            Self::Ai => "options.settingsPageAi",
            Self::About => "update.settingsPageAbout",
        }
    }
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

fn label_style() -> TextStyle {
    TextStyle::new(13.0, 400.0)
}

fn section_icon(section: SettingsSection) -> &'static str {
    match section {
        SettingsSection::Appearance => "◐",
        SettingsSection::Player => "▷",
        SettingsSection::Home => "▦",
        SettingsSection::Graphics => "↯",
        SettingsSection::Playback => "▶",
        SettingsSection::Lyrics => "≡",
        SettingsSection::LocalLibrary => "▱",
        SettingsSection::Sources => "⌁",
        SettingsSection::General => "☰",
        SettingsSection::Shortcuts => "⌘",
        SettingsSection::Integration => "↗",
        SettingsSection::Ai => "✦",
        SettingsSection::Storage => "▤",
        SettingsSection::Desktop => "▣",
        SettingsSection::Remote => "▥",
        SettingsSection::Mods => "▢",
        SettingsSection::Developer => "›",
        SettingsSection::About => "?",
    }
}

fn nav_row(section: SettingsSection, active: bool, label: String) -> El {
    el().key(format!("settings_nav_{}", section.id()))
        .role("button")
        .w_full()
        .h(32.0)
        .items_center()
        .gap(10.0)
        .pl(10.0)
        .pr(8.0)
        .radius(8.0)
        .fill(if active { st::fill2() } else { srgba(0xffffff, 0.0) })
        .hover_fill(st::fill())
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.select_settings_section(section);
        })
        .child(
            el().w(16.0).h(16.0).center().child(
                text(section_icon(section)).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, if active { 0.92 } else { 0.52 })),
            ),
        )
        .child(text(label).font(label_style()).color(srgba(0xffffff, if active { 0.95 } else { 0.64 })))
}

fn nav_group_header(key: &str, label: String) -> El {
    row().key(format!("settings_nav_group_{key}"))
        .w_full()
        .h(25.0)
        .items_center()
        .pl(10.0)
        .child(text(label).font(TextStyle::new(12.0, 400.0)).color(srgba(0xffffff, 0.42)))
}

fn settings_tab_keys(section: SettingsSection) -> &'static [&'static str] {
    match section {
        SettingsSection::Player => &[
            "options.settingsHeadingView",
            "options.settingsHeadingControlBar",
            "options.stageTrackPill",
            "options.videoLayerSettings",
            "options.labPlayerUiSection",
        ],
        SettingsSection::Home => &[
            "options.librarySuite",
            "options.settingsHeadingHome",
            "options.gridViewCardSettings",
            "options.scratchpadSettings",
        ],
        SettingsSection::Desktop => &["options.desktopTrayBehavior", "options.systemMediaControls"],
        SettingsSection::Graphics => &["options.labPerformanceSection", "options.reduceMotionSection"],
        SettingsSection::Sources => &[
            "sourcesSettings.groupList",
            "sourcesSettings.groupNotices",
            "sourcesSettings.groupInstall",
            "sourcesSettings.groupOther",
        ],
        _ => &[],
    }
}

fn settings_page_header(s: &AppState, active: SettingsSection) -> El {
    let close = el()
        .key("settings_header_close")
        .w(32.0)
        .h(32.0)
        .radius(8.0)
        .center()
        .hover_fill(srgba(0xffffff, 0.07))
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.close_settings())
        .child(text("×").font(TextStyle::new(18.0, 350.0)).color(srgba(0xffffff, 0.62)));
    let title = row()
        .key("settings_header_title")
        .w_full()
        .h(58.0)
        .items_center()
        .pl(32.0)
        .pr(16.0)
        .child(text(s.i18n.t(active.label_key())).font(TextStyle::new(20.0, 600.0)).color(srgba(0xffffff, 0.94)))
        .child(el().grow(1.0))
        .child(close);
    let mut header = col().key("settings_header").w_full().child(title);
    let keys = settings_tab_keys(active);
    if keys.is_empty() {
        header = header.child(el().key("settings_header_no_tabs").h(8.0));
    } else {
        let mut tabs = row().key("settings_header_tabs").w_full().h(35.0).items_center().gap(22.0).pl(32.0).pr(32.0);
        for (index, key) in keys.iter().enumerate() {
            tabs = tabs.child(
                text(s.i18n.t(key))
                    .font(TextStyle::new(13.0, if index == 0 { 600.0 } else { 400.0 }))
                    .color(srgba(0xffffff, if index == 0 { 0.9 } else { 0.48 })),
            );
        }
        header = header.child(tabs);
    }
    header.child(el().key("settings_header_line").w_full().h(1.0).fill(srgba(0xffffff, 0.08)))
}

fn choice_chip(key: String, label: &str, selected: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    // Upstream Chips.tsx: active:scale-[0.97] + st-t-fast colour/scale transitions.
    folia_ui_rune::micro_motion::pressable(el().key(key)
        .role("button")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(6.0)
        .fill(if selected { st::raise_dark() } else { srgba(0xffffff, 0.0) })
        .hover_fill(if selected { st::raise_dark() } else { st::fill2() })
        .on_press(f)
        .child(text(label).font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, if selected { 0.94 } else { st::TEXT2_ALPHA }))))
}

/// Settings labels resolve through i18n like upstream's `t(...)`: the exact
/// key first, then the `options.` nest most settings keys live in, then the
/// raw string so a literal still renders.
fn tr<'a>(s: &'a AppState, key: &'a str) -> &'a str {
    s.i18n.lookup(key).or_else(|| s.i18n.lookup(&format!("options.{key}"))).unwrap_or(key)
}

/// The row's description line — upstream SettingsRow renders the `<key>Desc`
/// string under the title at text-xs opacity-50. Absent when the key has no
/// description, exactly as upstream rows without a note.
fn tr_desc<'a>(s: &'a AppState, key: &str) -> Option<&'a str> {
    let bare = key.strip_prefix("options.").unwrap_or(key);
    s.i18n.lookup(&format!("{key}Desc")).or_else(|| s.i18n.lookup(&format!("options.{bare}Desc")))
}

/// Title block shared by both row kinds: the label, and the description
/// under it when the locale carries one (upstream's space-y-1 stack).
fn title_block(s: &AppState, key: &str) -> El {
    let mut block = col().gap(3.0).child(text(tr(s, key)).font(TextStyle::new(st::ROW_LABEL_SIZE, st::ROW_LABEL_WEIGHT)).color(srgba(0xffffff, 0.92)));
    if let Some(desc) = tr_desc(s, key) {
        block = block.child(
            text(desc).font(TextStyle::new(st::ROW_DESC_SIZE, 400.0)).color(srgba(0xffffff, st::TEXT2_ALPHA)).max_w(420.0),
        );
    }
    block
}

/// Upstream settings-kit Group heading: 13px semibold secondary text with
/// the card group separated from the previous one by a wide top margin.
fn settings_group_heading(s: &AppState, key: &'static str) -> El {
    el().w_full().pt(18.0).pb(8.0).pl(4.0).child(
        text(tr(s, key)).font(TextStyle::new(st::GROUP_TITLE_SIZE, st::GROUP_TITLE_WEIGHT)).color(srgba(0xffffff, st::TEXT2_ALPHA)),
    )
}

fn setting_row(s: &AppState, key: &'static str, title: &'static str, control: El) -> El {
    row().key(key)
        .w_full()
        .min_h(44.0)
        .pl(st::ROW_PAD_X)
        .pr(st::ROW_PAD_X)
        .pt(st::ROW_PAD_Y)
        .pb(st::ROW_PAD_Y)
        .items_center()
        .fill(st::card_dark())
        .child(title_block(s, title))
        .child(el().grow(1.0))
        .child(control)
}

/// Upstream AppearancePage.tsx's generation-source segmented — AI or the
/// cover colours. Upstream disables the AI side until a key is configured;
/// the port's AI configuration lives on the AI page, so the choice stays
/// available (documented divergence — the generation itself reports the
/// missing key when it runs).
fn theme_source_chips(s: &AppState) -> El {
    use folia_store::ThemeGenerationSource;
    let current = s.song_theme.generation_source;
    let modes = [
        (ThemeGenerationSource::Ai, "options.themeGenerationSourceAi"),
        (ThemeGenerationSource::Cover, "options.themeGenerationSourceCover"),
    ];
    chips_row(
        "appearance_theme_source_chips",
        modes
            .into_iter()
            .map(|(mode, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("appearance_theme_source_{key}"),
                    &label,
                    current == mode,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_song_theme_source(mode),
                )
            })
            .collect(),
    )
}

fn appearance_page(s: &AppState) -> El {
    let theme = s.settings.appearance.theme;
    let scale = s.settings.appearance.lyrics_font_scale;
    let style_id = s.settings.appearance.visualizer.clone();

    // Upstream daylight row: a system/light/dark three-way — following the
    // system is its own persisted flag, picking a side by hand clears it.
    let follow_system = s.settings.appearance.follow_system_theme;
    let theme_choice = row()
        .gap(8.0)
        .child(choice_chip(
            "appearance_theme_light".into(),
            s.i18n.t("options.daylightModeLight"),
            !follow_system && theme == ThemeMode::Light,
            |s: &mut AppState, _tx: &mut Tx| s.set_daylight_choice(Some(ThemeMode::Light)),
        ))
        .child(choice_chip(
            "appearance_theme_dark".into(),
            s.i18n.t("options.daylightModeDark"),
            !follow_system && theme == ThemeMode::Dark,
            |s: &mut AppState, _tx: &mut Tx| s.set_daylight_choice(Some(ThemeMode::Dark)),
        ))
        .child(choice_chip(
            "appearance_theme_system".into(),
            s.i18n.t("options.daylightModeSystem"),
            follow_system,
            |s: &mut AppState, _tx: &mut Tx| s.set_daylight_choice(None),
        ));

    let scale_stepper = row()
        .gap(8.0)
        .child(choice_chip("appearance_scale_down".into(), "-", false, |s: &mut AppState, _tx: &mut Tx| {
            let next = s.settings.appearance.lyrics_font_scale - 0.1;
            s.set_lyrics_font_scale(next);
        }))
        .child(
            text(format!("{scale:.1}"))
                .font(TextStyle::new(13.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        )
        .child(choice_chip("appearance_scale_up".into(), "+", false, |s: &mut AppState, _tx: &mut Tx| {
            let next = s.settings.appearance.lyrics_font_scale + 0.1;
            s.set_lyrics_font_scale(next);
        }));

    let mut styles = col().gap(4.0);
    for style in Style::ENABLED {
        let id = style.id();
        let selected = style_id == id;
        styles = styles.child(
            choice_chip(format!("appearance_style_{id}"), id, selected, move |s: &mut AppState, _tx: &mut Tx| {
                s.set_visualizer_style(id);
            }),
        );
    }

    let mut page = col().key("settings_page_appearance")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(setting_row(s, "appearance_row_theme", "options.daylightMode", theme_choice))
        .child(setting_row(s, "appearance_row_font_scale", "Lyrics font scale", scale_stepper))
        .child(text("Visualizer style").font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(styles)
        .child(toggle_row(s, "appearance_auto_switch_theme", "options.autoSwitchSongTheme", s.song_theme.auto_switch, |st: &mut AppState, _tx: &mut Tx| {
            let next = !st.song_theme.auto_switch;
            st.set_song_theme_auto_switch(next);
        }))
;
    // Upstream's Reveal: the auto-generate row only shows while auto-switch
    // is on — the chain splits here so it lands in the song-theme group.
    if s.song_theme.auto_switch {
        page = page.child(toggle_row(s, "appearance_auto_generate_theme", "options.autoGenerateSongTheme", s.song_theme.auto_generate, |st: &mut AppState, _tx: &mut Tx| {
            let next = !st.song_theme.auto_generate;
            st.set_song_theme_auto_generate(next);
        }));
    }
    let edit_row = {
        let open_button = el()
            .key("appearance_open_theme_editor_btn")
            .padding(6.0)
            .radius(8.0)
            .fill(rune::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
            .child(
                text(crate::lattice_tools::s_i18n(s, "options.editTheme").to_string())
                    .font(rune::TextStyle::new(11.5, 500.0)),
            )
            .on_press(|st: &mut AppState, _tx: &mut rune::Tx| {
                // The control panel's theme row opens the editor for the
                // active source's kind (upstream ThemeSourceRow).
                let kind = if matches!(st.settings.theme.source, folia_store::ThemeSource::Custom) {
                    crate::state::ThemeEditorKind::Custom
                } else {
                    crate::state::ThemeEditorKind::Ai
                };
                st.theme_editor_open_with(Some(kind));
            });
        page.child(setting_row(s, "appearance_row_theme_edit", "options.editTheme", open_button))
    };
    edit_row
        .child(background_rows(s))
        .child(scene_rows(s))
}

/// The background mode picker — upstream's AppearancePage background row.
/// Sora is still selectable, matching upstream's picker, but paints nothing
/// until its slice lands; latent, monet/common, nomand and direct-image URL
/// backgrounds are wired.
fn background_rows(s: &AppState) -> El {
    use folia_visualizer::Background;
    let current = Background::resolve(s.settings.appearance.stored_background_mode());
    let mut choice = row().gap(8.0);
    for (mode, id, label) in [
        (Background::Common, "common", "Common"),
        (Background::Latent, "latent", "Latent"),
        (Background::Sora, "sora", "Sora"),
        (Background::Monet, "monet", "Monet"),
        (Background::Nomand, "nomand", "Nomand"),
        (Background::Url, "url", "URL"),
    ] {
        let selected = current == mode;
        choice = choice.child(choice_chip(format!("background_mode_{id}"), label, selected, move |st: &mut AppState, _tx: &mut Tx| {
            st.set_background_mode(id);
        }));
    }

    let mut out = col().gap(4.0)
        .child(text("Background").font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(choice);
    if current == Background::Common {
        out = out.child(toggle_row(s, "background_cover_color", "theme.addCoverColor", s.settings.appearance.use_cover_color_bg, |st: &mut AppState, _tx: &mut Tx| {
            let next = !st.settings.appearance.use_cover_color_bg;
            st.settings.appearance.use_cover_color_bg = next;
            st.settings.save_appearance();
            st.apply_settings_to_config();
        }));
    }
    if current == Background::Url {
        out = out.child(url_background_settings(s));
    }
    out
}

fn url_action_button(
    key: String,
    label: &str,
    primary: bool,
    enabled: bool,
    f: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let button = el().key(key)
        .role("button")
        .h(28.0)
        .px(10.0)
        .center()
        .radius(7.0)
        .fill(if primary { srgba(0xf4f4f5, 0.85) } else { srgba(0xffffff, 0.08) })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(text(label).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.9)));
    if enabled { button.on_press(f) } else { button.aria_disabled(true) }
}

fn url_draft_input(
    key: &'static str,
    current: &rune::TextEdit,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
) -> El {
    rune::text_input(current, TextStyle::new(13.0, 400.0))
        .key(key)
        .single_line()
        .w_full()
        .padding(7.0)
        .radius(7.0)
        .fill(srgba(0xffffff, 0.07))
        .color(srgba(0xffffff, 0.92))
        .on_edit(edit)
}

fn url_draft_row(s: &AppState, key: &'static str) -> El {
    let can_save = !s.url_bg_draft_url.text.trim().is_empty();
    let cancel = tr(s, "ui.cancel").to_owned();
    let save = tr(s, "options.save").to_owned();
    col().key(key)
        .w_full()
        .gap(6.0)
        .padding(8.0)
        .child(url_draft_input("url_background_draft_url", &s.url_bg_draft_url, |st| &mut st.url_bg_draft_url))
        .child(url_draft_input("url_background_draft_note", &s.url_bg_draft_note, |st| &mut st.url_bg_draft_note))
        .child(
            row().w_full().items_center()
                .child(el().grow(1.0))
                .child(url_action_button("url_background_draft_cancel".into(), &cancel, false, true, |st, _tx| st.reset_url_background_draft()))
                .child(el().w(6.0))
                .child(url_action_button("url_background_draft_save".into(), &save, true, can_save, |st, _tx| st.save_url_background_draft())),
        )
}

/// `UrlBackgroundSettingsCard`: every stored page as a radio row, then the add/draft row.
/// Icons are text buttons in this settings kit adaptation; action ordering, draft lifecycle,
/// validation, selection and deletion semantics are upstream's.
fn url_background_settings(s: &AppState) -> El {
    let items = s.url_background_list();
    let selected = s.url_background_selected_id();
    let mut list = col().key("url_background_group")
        .w_full()
        .gap(3.0)
        .padding(8.0)
        .radius(10.0)
        .fill(srgba(0xffffff, 0.035))
        .child(text(tr(s, "options.urlBackgroundSettings")).font(label_style()).color(srgba(0xffffff, 0.85)));

    for item in items.iter() {
        if s.url_bg_editing.as_deref() == Some(item.id.as_str()) {
            list = list.child(url_draft_row(s, "url_background_edit_row"));
            continue;
        }
        let id = item.id.clone();
        let edit_id = item.id.clone();
        let delete_id = item.id.clone();
        let is_selected = selected.as_deref() == Some(item.id.as_str());
        let radio = el().w(16.0).h(16.0).radius(8.0)
            .border(1.5, if is_selected { srgba(0xf4f4f5, 0.95) } else { srgba(0xffffff, 0.38) })
            .fill(if is_selected { srgba(0xf4f4f5, 0.75) } else { srgba(0xffffff, 0.0) });
        let select = row().grow(1.0).min_w(0.0).h(38.0).items_center().gap(9.0)
            .on_press(move |st: &mut AppState, _tx: &mut Tx| st.select_url_background(Some(&id)))
            .child(radio)
            .child(
                col().min_w(0.0)
                    .child(text(item.note.clone()).font(TextStyle::new(12.5, 500.0)).color(srgba(0xffffff, 0.88)))
                    .child(text(item.url.clone()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48))),
            );
        let edit_label = tr(s, "options.urlBackgroundEdit").to_owned();
        let delete_label = tr(s, "options.urlBackgroundDelete").to_owned();
        list = list.child(
            row().w_full().items_center()
                .child(select)
                .child(url_action_button(format!("url_background_edit_{}", item.id), &edit_label, false, true, move |st, _tx| st.start_url_background_edit(&edit_id)))
                .child(el().w(4.0))
                .child(url_action_button(format!("url_background_delete_{}", item.id), &delete_label, false, true, move |st, _tx| st.delete_url_background(&delete_id))),
        );
    }

    if s.url_bg_adding {
        list = list.child(url_draft_row(s, "url_background_add_row"));
    } else {
        let add_label = tr(s, "options.urlBackgroundAdd").to_owned();
        let empty = items.is_empty().then(|| tr(s, "options.urlBackgroundEmpty").to_owned());
        let mut add_row = row().w_full().h(38.0).items_center();
        if let Some(empty) = empty {
            add_row = add_row.child(text(empty).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.45)));
        }
        list = list.child(
            add_row
                .child(el().grow(1.0))
                .child(url_action_button("url_background_add".into(), &add_label, false, true, |st, _tx| st.start_url_background_add())),
        );
    }
    list.child(
        text(tr(s, "options.urlBackgroundSettingsDesc")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.42)).max_w(460.0),
    )
}


/// The cinema seat picker — upstream's SeatMap.tsx: the hall from above with
/// the screen at the top. The layout math is verified in seat_map.rs; the
/// rendering uses the settings panel's palette in place of upstream's theme
/// variables (the panel's chips already do). Width is fixed at 300 — upstream
/// stretches with the popover; the fractional layout is identical either way.
fn cinema_seat_map(s: &AppState) -> El {
    let width = 300.0_f32;
    let layout = crate::seat_map::layout_seat_map(
        folia_visualizer::cinema::seats(),
        s.settings.scene.scene_options.cinema.viewpoint.as_deref(),
    );
    let height = width * layout.aspect as f32;
    let size = layout.size_frac as f32 * width;
    let accent = srgba(0xf4f4f5, 0.95);
    let mut map = el().key("cinema_seat_map_box").w(width).h(height);
    for cell in layout.seats {
        let cx = cell.left as f32 * width;
        let cy = cell.top as f32 * height;
        let x = cx - size / 2.0;
        let y = cy - size / 2.0;
        let (fill, hover) = if cell.chosen {
            (accent, accent)
        } else if cell.occupied {
            (srgba(0xffffff, 0.04), srgba(0xffffff, 0.04))
        } else {
            (srgba(0xffffff, 0.12), srgba(0xffffff, 0.28))
        };
        let id = cell.id.clone();
        let mut seat = el()
            .key(format!("cinema_seat_{}", cell.id))
            .absolute(x, y)
            .w(size)
            .h(size)
            .radius(3.0)
            .fill(fill)
            .hover_fill(hover);
        if !cell.occupied {
            seat = seat.on_press(move |st: &mut AppState, _tx: &mut Tx| {
                st.set_cinema_viewpoint(Some(id.clone()));
            });
        }
        // The best seat is ringed: a slightly larger accent outline behind it.
        if cell.preferred {
            map = map.child(
                el().key(format!("cinema_seat_ring_{}", cell.id))
                    .absolute(x - 1.5, y - 1.5)
                    .w(size + 3.0)
                    .h(size + 3.0)
                    .radius(4.0)
                    .fill(srgba(0xf4f4f5, 0.9)),
            );
        }
        map = map.child(seat);
    }
    col().gap(4.0)
        .child(text(s.i18n.t("ui.sceneSeat")).font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(
            col().gap(2.0)
                .child(el().key("seat_screen_bar").w(width * 0.75).h(4.0).radius(2.0).fill(srgba(0xffffff, 0.25)))
                .child(text(s.i18n.t("ui.sceneSeatScreen")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45))),
        )
        .child(map)
        .child(
            row().gap(12.0)
                .child(text(format!("■ {}", s.i18n.t("ui.sceneSeatYours"))).font(TextStyle::new(11.0, 400.0)).color(accent))
                .child(text(format!("□ {}", s.i18n.t("ui.sceneSeatBest"))).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.6)))
                .child(text(format!("■ {}", s.i18n.t("ui.sceneSeatTaken"))).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.25))),
        )
}

/// The scene rows — upstream's AppearancePage scene row and the scene window's
/// own rows (house lights / curtains on pause / quality) and the viewpoint
/// seat map — upstream's SeatMap ported in cinema_seat_map.
fn scene_rows(s: &AppState) -> El {
    let cinema_active = s.cinema_scene_active();
    let mut scene_choice = row().gap(8.0);
    for (id, label, active) in [
        ("none", "None", !cinema_active),
        ("cinema", "Cinema", cinema_active),
    ] {
        scene_choice = scene_choice.child(choice_chip(format!("scene_{id}"), label, active, move |st: &mut AppState, _tx: &mut Tx| {
            st.set_scene(if id == "cinema" { Some(folia_core::SceneId::Cinema) } else { None });
        }));
    }

    let mut out = col().gap(4.0)
        .child(text("Scene").font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(scene_choice);

    if cinema_active {
        let cinema = &s.settings.scene.scene_options.cinema;
        let mut quality_choice = row().gap(8.0);
        for (id, label, q) in [
            ("low", "Low", folia_core::SceneQuality::Low),
            ("medium", "Medium", folia_core::SceneQuality::Medium),
            ("high", "High", folia_core::SceneQuality::High),
        ] {
            let selected = cinema.quality == q;
            quality_choice = quality_choice.child(choice_chip(format!("cinema_quality_{id}"), label, selected, move |st: &mut AppState, _tx: &mut Tx| {
                st.set_cinema_quality(q);
            }));
        }
        out = out
            .child(setting_row(s, "cinema_row_quality", "Cinema quality", quality_choice))
            .child(toggle_row(s, "cinema_house_lights", "ui.cinemaHouseLights", cinema.house_lights, |st: &mut AppState, _tx: &mut Tx| {
                let on = !st.settings.scene.scene_options.cinema.house_lights;
                st.set_cinema_house_lights(on);
            }))
            .child(toggle_row(s, "cinema_curtains", "ui.cinemaCurtainsOnPause", cinema.curtains_on_pause, |st: &mut AppState, _tx: &mut Tx| {
                let on = !st.settings.scene.scene_options.cinema.curtains_on_pause;
                st.set_cinema_curtains_on_pause(on);
            }))
            .child(cinema_seat_map(s));
    }
    out
}


fn toggle_row(s: &AppState, key: &'static str, label_key: &'static str, on: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    let has_desc = tr_desc(s, label_key).is_some();
    let r = row().key(format!("{key}_row"))
        .w_full()
        .min_h(44.0)
        .pl(st::ROW_PAD_X)
        .pr(st::ROW_PAD_X)
        .pt(st::ROW_PAD_Y)
        .pb(st::ROW_PAD_Y)
        .items_center()
        .fill(st::card_dark())
        .child(title_block(s, label_key))
        .child(el().grow(1.0))
        .child(crate::widgets::toggle(key, on, f).label(tr(s, label_key)));
    if has_desc { r.padding(10.0) } else { r.h(44.0) }
}

fn chips_row(key: impl Into<String>, options: Vec<El>) -> El {
    let mut r = row().gap(0.0).radius(8.0).fill(st::fill()).padding(2.0);
    for o in options {
        r = r.child(o);
    }
    let _ = key.into();
    r
}

/// Lyrics section — the eight rows of the original's LYRIC_SOURCE /
/// LYRIC_ADJUST / LYRIC_WORDS / LYRIC_FORMATS groups that the store domain
/// carries. Deferred with notes: the filter-regex rule editor (a full
/// sub-dialog in the original) and the drag-reorderable format list (needs
/// rune drag-payload reordering; chips toggle membership for now).
/// Upstream LyricsPage.tsx's localLyricFormatOrder editor. Upstream drags
/// rows; the port moves them with up/down chips — same resulting order,
/// documented divergence. `.fia` always outranks everything and is not in
/// the orderable list, exactly as the store comment says.
fn format_order_editor(s: &AppState) -> El {
    use folia_store::LocalLyricFormat;
    let order = &s.settings.lyrics.local_format_order;
    let is_default = **order == LocalLyricFormat::ALL.to_vec();
    let mut list = col().gap(2.0);
    for (index, format) in order.iter().enumerate() {
        let format = *format;
        let ext = format.extension();
        let mut line = row()
            .gap(6.0)
            .items_center()
            .child(
                text(format!(".{ext}")).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85)).w(52.0),
            );
        if index > 0 {
            line = line.child(choice_chip(
                format!("format_order_up_{ext}"),
                "↑",
                false,
                move |st: &mut AppState, _tx: &mut Tx| st.move_local_format_order(format, -1),
            ));
        }
        if index + 1 < order.len() {
            line = line.child(choice_chip(
                format!("format_order_down_{ext}"),
                "↓",
                false,
                move |st: &mut AppState, _tx: &mut Tx| st.move_local_format_order(format, 1),
            ));
        }
        list = list.child(line);
    }
    col()
        .gap(6.0)
        .child(list)
        .child(choice_chip(
            "format_order_reset".to_string(),
            s.i18n.t("options.localLyricFormatOrderReset"),
            false,
            move |st: &mut AppState, _tx: &mut Tx| st.reset_local_format_order(),
        ))
}

fn lyrics_page(s: &AppState) -> El {
    use folia_store::LocalLyricsPriority;
    let ly = &s.settings.lyrics;

    let priority = chips_row(
        "lyrics_priority_chips",
        [LocalLyricsPriority::Local, LocalLyricsPriority::Online]
            .into_iter()
            .map(|p| {
                let id = format!("{p:?}").to_lowercase();
                choice_chip(
                    format!("lyrics_priority_{id}"),
                    &id,
                    ly.local_priority == p,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_local_lyrics_priority(p),
                )
            })
            .collect(),
    );

    let offset = row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "lyrics_offset_slider",
                -2000.0,
                2000.0,
                Some(10.0),
                ly.global_timeline_offset_ms as f32,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_global_lyric_timeline_offset(v as i32),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_global_lyric_timeline_offset(v as i32),
            )),
        )
        .child(
            text(format!("{}ms", ly.global_timeline_offset_ms))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        );

    col().key("settings_page_lyrics")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(toggle_row(s, "lyrics_auto_best", "options.autoUseBestLyric", ly.auto_use_best_lyric, |s, _| {
            let next = !s.settings.lyrics.auto_use_best_lyric;
            s.set_auto_use_best_lyric(next);
        }))
        .child(toggle_row(s, "lyrics_keep_word_timing", "options.keepProviderWordTiming", ly.keep_provider_word_timing, |s, _| {
            let next = !s.settings.lyrics.keep_provider_word_timing;
            s.set_keep_provider_word_timing(next);
        }))
        .child(setting_row(s, "lyrics_row_priority", "localLyricsPriority", priority))
        .child(setting_row(s, "lyrics_row_offset", "globalLyricTimelineOffset", offset))
        .child(toggle_row(s, "lyrics_ai_segmentation", "options.autoAiLyricSegmentation", ly.auto_ai_segmentation, |s, _| {
            let next = !s.settings.lyrics.auto_ai_segmentation;
            s.set_auto_ai_segmentation(next);
        }))
        .child(toggle_row(s, "lyrics_title_credit_filter", "options.lyricTitleCreditFilter", ly.title_credit_filter, |s, _| {
            let next = !s.settings.lyrics.title_credit_filter;
            s.set_title_credit_filter(next);
        }))
        .child(input_row(
            "lyrics_filter_input",
            "lyricFilterRegex",
            &s.edits.lyric_filter_regex,
            |s| &mut s.edits.lyric_filter_regex,
            |s, _tx| s.apply_lyric_filter_edit(),
        ))
        .child(text(tr(s, "options.localLyricFormatOrderList")).font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(format_order_editor(s))
}

/// Playback section — the BEHAVIOR_SETTINGS group plus volume. Deferred:
/// the hifi engine picker and audio device selector (Stage 6 engine
/// surfaces), ReplayGain mode and transition settings (hifi.toml rows).
/// Transition mode chips — upstream transitionMode: crossfade is the
/// predictable fixed-length blend, automix the analyzing planner.
fn transition_mode_chips(s: &AppState) -> El {
    let automix = matches!(s.settings.audio.transition_mode, folia_store::TransitionMode::Automix);
    chips_row(
        "playback_transition_mode_chips",
        [
            choice_chip("playback_tm_crossfade".into(), &s.i18n.t("options.transitionCrossfade").to_string(), !automix, |s, _| {
                s.set_transition_mode(false);
            }),
            choice_chip("playback_tm_automix".into(), &s.i18n.t("options.transitionAutomix").to_string(), automix, |s, _| {
                s.set_transition_mode(true);
            }),
        ]
        .into_iter()
        .collect(),
    )
}

/// The output device picker — upstream AudioOutputDeviceRow: one choice per
/// attached device plus the system default, the pick persisting through
/// `audioOutputDeviceId`. Upstream renders a dropdown; the port uses the
/// same chip row the other single-choice settings use (documented
/// presentation divergence — options.audioOutputDevice semantics unchanged).
fn output_device_chips(s: &AppState) -> El {
    let current = s.settings.audio.output_device.clone();
    let mut chips: Vec<El> = vec![choice_chip(
        "playback_output_device_default".into(),
        &s.i18n.t("options.audioOutputDeviceDefault").to_string(),
        current.is_empty(),
        |s, _| s.set_output_device(String::new()),
    )];
    for device in &s.output_devices_cache {
        if device.is_default {
            continue;
        }
        let name = device.name.clone();
        chips.push(choice_chip(
            format!("playback_output_device_{name}"),
            &name,
            current == name,
            {
                let name = name.clone();
                move |s, _| s.set_output_device(name.clone())
            },
        ));
    }
    chips_row("playback_output_device_chips", chips)
}

/// The crossfade ceiling slider — upstream clamps whole seconds into 1..=25
/// (CROSSFADE_MIN_SEC..CROSSFADE_MAX_SEC).
fn crossfade_seconds_slider(s: &AppState) -> El {
    let seconds = s.settings.audio.automix.duration_seconds;
    row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "playback_crossfade_slider",
                1.0,
                25.0,
                None,
                seconds,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_crossfade_max_seconds(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_crossfade_max_seconds(v),
            )),
        )
        .child(
            text(format!("{:.0}s", seconds))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        )
}

/// One equalizer band row: frequency label, slider over the ±12 dB range,
/// gain readout — the horizontal adaptation of upstream's vertical faders
/// (the dialog shape is a documented adaptation; the settings page carries
/// the section in the rune port).
fn eq_band_row(s: &AppState, index: usize) -> El {
    const LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
    let gain = s.settings.audio.equalizer.heard_gains().get(index).copied().unwrap_or(0.0);
    row().key(format!("eq_band_row_{index}"))
        .w_full()
        .h(28.0)
        .items_center()
        .gap(8.0)
        .child(text(LABELS[index]).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.6)).w(30.0))
        .child(el().grow(1.0).h(24.0).child(crate::widgets::slider(
            format!("eq_band_slider_{index}"),
            folia_core::EQUALIZER_MIN_GAIN_DB,
            folia_core::EQUALIZER_MAX_GAIN_DB,
            None,
            gain,
            crate::widgets::SliderStyle::default(),
            move |s: &mut AppState, v: f32, _tx: &mut Tx| s.drag_equalizer_band(index, v),
            move |s: &mut AppState, v: f32, _tx: &mut Tx| s.edit_equalizer_band(index, v),
        )))
        .child(text(format!("{:+.0} dB", gain)).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85)).w(48.0))
}

/// The equalizer's preset chips: the six built-ins plus the two custom
/// slots, upstream's PresetChips row.
fn eq_preset_chips(s: &AppState) -> El {
    let active = s.settings.audio.equalizer.preset.clone();
    let mut chips = row().key("eq_preset_chips").gap(8.0);
    for id in ["flat", "lofi", "radio", "hall", "vocal", "bass", "custom1", "custom2"] {
        let selected = active == id;
        let label = s.i18n.t(&format!("ui.equalizerPreset.{id}")).to_string();
        chips = chips.child(choice_chip(
            format!("eq_preset_{id}"),
            &label,
            selected,
            move |s: &mut AppState, _tx: &mut Tx| s.apply_equalizer_preset(id),
        ));
    }
    chips
}

/// Upstream ModCurveNotice: whose curve is kept, the way back to the listener's
/// sound, and the two custom-slot saves; while the owning mod is absent only the
/// discard action remains.
fn eq_mod_curve_notice(s: &AppState) -> El {
    let Some(curve) = s.settings.audio.equalizer.mod_curve.clone() else {
        return el().key("eq_mod_curve_notice_empty").w(0.0).h(0.0);
    };
    let suspended = s.settings.audio.equalizer.mod_curve_suspended;
    let title_key = if suspended { "ui.equalizerModCurveDormant" } else { "ui.equalizerModCurve" };
    let title = s.i18n.format(title_key, &[("name", &curve.mod_name)]);
    let release_label = s.i18n.t(if suspended { "ui.equalizerModCurveDiscard" } else { "ui.equalizerModCurveRelease" }).to_string();
    let mut actions = row().key("eq_mod_curve_actions").gap(6.0).child(choice_chip(
        "eq_mod_curve_release".to_owned(),
        &release_label,
        false,
        |s: &mut AppState, _tx: &mut Tx| {
            s.release_mod_equalizer_curve();
        },
    ));
    if !suspended {
        for slot in [0usize, 1usize] {
            let slot_id = format!("custom{}", slot + 1);
            let slot_name = s.i18n.t(&format!("ui.equalizerPreset.{slot_id}")).to_string();
            let label = s.i18n.format("ui.equalizerModCurveSave", &[("slot", &slot_name)]);
            actions = actions.child(choice_chip(
                format!("eq_mod_curve_save_{slot}"),
                &label,
                false,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.save_mod_equalizer_curve_to_slot(slot);
                },
            ));
        }
    }
    let mut body = col().key("eq_mod_curve_notice_body").gap(4.0)
        .child(text(title).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.86)));
    if !suspended {
        body = body.child(text(s.i18n.t("ui.equalizerModCurveHint")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.56)));
    }
    body = body.child(actions);
    el().key("eq_mod_curve_notice")
        .w_full()
        .radius(10.0)
        .px(12.0)
        .py(10.0)
        .fill(srgba(0xffffff, 0.055))
        .child(body)
}

/// One stem gain row: the stem's name, a 0–2× slider, the readout.
fn stem_gain_row(s: &AppState, index: usize, stem: &str) -> El {
    let gain = s.settings.audio.stem_mixer.gains.get(index).copied().unwrap_or(1.0);
    row().key(format!("stem_gain_row_{stem}"))
        .w_full()
        .h(28.0)
        .items_center()
        .gap(8.0)
        .child(text(s.i18n.t(&format!("ui.stemMixer.stem.{stem}"))).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.6)).w(56.0))
        .child(el().grow(1.0).h(24.0).child(crate::widgets::slider(
            format!("stem_gain_slider_{stem}"),
            0.0,
            2.0,
            None,
            gain,
            crate::widgets::SliderStyle::default(),
            move |s: &mut AppState, v: f32, _tx: &mut Tx| s.drag_stem_mixer_gain(index, v),
            move |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_stem_mixer_gain(index, v),
        )))
        .child(text(format!("{gain:.2}×")).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85)).w(48.0))
}

/// The audio effects section — upstream's panelTab equalizer dialog as a
/// settings-page section (documented adaptation): the processing switch,
/// preset chips, the ten bands, and the stem mixer.
fn audio_effects_section(s: &AppState) -> El {
    let mut bands = col().key("eq_bands").gap(2.0);
    for index in 0..10 {
        bands = bands.child(eq_band_row(s, index));
    }
    let mut stems = col().key("stem_gains").gap(2.0);
    for (index, stem) in ["drums", "bass", "other", "vocals"].iter().enumerate() {
        stems = stems.child(stem_gain_row(s, index, stem));
    }
    col().key("audio_effects_section")
        .w_full()
        .gap(4.0)
        .child(text(s.i18n.t("ui.equalizerTitle")).font(TextStyle::new(13.0, 600.0)).color(srgba(0xffffff, 0.9)).padding(12.0))
        .child(toggle_row(s, "eq_enabled", "ui.equalizerEnabled", s.settings.audio.equalizer.enabled, |s, _| {
            let next = !s.settings.audio.equalizer.enabled;
            s.set_equalizer_enabled(next);
        }))
        .child(eq_mod_curve_notice(s))
        .child(eq_preset_chips(s))
        .child(bands)
        .child(text(s.i18n.t("ui.stemMixer.title")).font(TextStyle::new(13.0, 600.0)).color(srgba(0xffffff, 0.9)).padding(12.0))
        .child(toggle_row(s, "stem_mixer_enabled", "ui.stemMixer.toggle", s.settings.audio.stem_mixer.enabled, |s, _| {
            let next = !s.settings.audio.stem_mixer.enabled;
            s.set_stem_mixer_enabled(next);
        }))
        .child(stems)
}

/// Upstream PlayerPage's stageTrackPill group: the mode segmented control
/// (auto/always/never). The reposition row waits on the drag-positioning
/// slice; the OBS toggle does not exist locally.
/// Upstream's reposition row: a button row that enters the positioning
/// session — disabled without a song on screen, carrying the unavailable
/// hint. The session itself lives in the overlay.
fn pill_reposition_row(s: &AppState) -> El {
    let can_position = s.playback.current().is_some();
    let label = if can_position {
        s.i18n.t("options.stageTrackPillReposition").to_string()
    } else {
        format!("{} — {}", s.i18n.t("options.stageTrackPillReposition"), s.i18n.t("options.stageTrackPillRepositionUnavailable"))
    };
    row()
        .key("playback_pill_reposition_row")
        .w_full()
        .items_center()
        .child(
            el().grow(1.0).child(
                text(label).font(label_style()).color(srgba(0xffffff, if can_position { 0.85 } else { 0.4 })),
            ),
        )
        .child(
            el()
                .key("playback_pill_reposition_button")
                .h(28.0)
                .radius(14.0)
                .px(12.0)
                .fill(srgba(0xffffff, if can_position { 0.08 } else { 0.03 }))
                .center()
                .child(text("↔").font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, if can_position { 0.8 } else { 0.3 })))
                .on_press(|s: &mut AppState, _tx: &mut Tx| {
                    if s.playback.current().is_some() {
                        // Upstream closes the settings modal so the card is
                        // visible to drag — the request only makes sense with
                        // the overlay out of the way.
                        s.settings_open = None;
                        s.begin_toast_positioning();
                    }
                }),
        )
}

fn pill_mode_row(s: &AppState) -> El {
    let mode = s.settings.stage.track_pill_mode;
    let chips = [
        (folia_store::TrackPillMode::Auto, "options.stageTrackPillMode_auto", "playback_pill_mode_auto"),
        (folia_store::TrackPillMode::Always, "options.stageTrackPillMode_always", "playback_pill_mode_always"),
        (folia_store::TrackPillMode::Never, "options.stageTrackPillMode_never", "playback_pill_mode_never"),
    ];
    row()
        .key("playback_pill_mode_row")
        .w_full()
        .items_center()
        .child(
            el().grow(1.0).child(
                text(s.i18n.t("options.stageTrackPillMode")).font(label_style()).color(srgba(0xffffff, 0.85)),
            ),
        )
        .child(chips_row(
            "playback_pill_mode_chips",
            chips.into_iter()
                .map(|(value, label_key, key)| {
                    let label = s.i18n.t(label_key).to_string();
                    choice_chip(key.into(), &label, mode == value, move |s: &mut AppState, _tx: &mut Tx| {
                        s.set_track_pill_mode(value);
                    })
                })
                .collect(),
        ))
}

/// The auto-only timeout slider — upstream Reveal when=mode==='auto',
/// Slider min 3 max 60 formatted `${value}s`. In always/never the row
/// collapses to nothing (upstream unmounts it).
fn pill_timeout_row(s: &AppState) -> El {
    if s.settings.stage.track_pill_mode != folia_store::TrackPillMode::Auto {
        return el().key("playback_pill_timeout_empty").w(0.0).h(0.0);
    }
    let seconds = s.settings.stage.track_pill_timeout_sec as f32;
    row()
        .key("playback_pill_timeout_row")
        .w_full()
        .items_center()
        .child(
            el().grow(1.0).child(
                text(s.i18n.t("options.stageTrackPillTimeout")).font(label_style()).color(srgba(0xffffff, 0.85)),
            ),
        )
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "playback_pill_timeout_slider",
                3.0,
                60.0,
                None,
                seconds,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_track_pill_timeout(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_track_pill_timeout(v),
            )),
        )
        .child(
            text(format!("{seconds:.0}s"))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        )
}

/// Upstream PlaybackPage.tsx's ReplayGain row — the four-way choice the
/// decoder lanes already consume (engine.rs maps the mode onto
/// NormalizationMode; Auto is the smart-balance subsystem, so its lane gain
/// stays neutral exactly as upstream leaves the deck gain to balancePlay).
fn replay_gain_chips(s: &AppState) -> El {
    use folia_store::ReplayGainMode;
    let current = s.settings.audio.replay_gain_mode;
    let modes = [
        (ReplayGainMode::Off, "localMusic.replayGainOff"),
        (ReplayGainMode::Auto, "localMusic.replayGainAuto"),
        (ReplayGainMode::Track, "localMusic.replayGainTrack"),
        (ReplayGainMode::Album, "localMusic.replayGainAlbum"),
    ];
    chips_row(
        "playback_replaygain_chips",
        modes
            .into_iter()
            .map(|(mode, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("playback_replaygain_{key}"),
                    &label,
                    current == mode,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_replay_gain_mode(mode),
                )
            })
            .collect(),
    )
}

fn hifi_runtime_line(s: &AppState) -> String {
    let Some(host) = s.hifi.as_ref() else {
        return s.i18n.t("hifi.settings.runtimeChecking").to_owned();
    };
    let runtime = host.runtime_status();
    if runtime.available {
        let source_key = match runtime.source {
            Some(folia_hifi::RuntimeSource::Manual) => "hifi.settings.sourceManual",
            Some(folia_hifi::RuntimeSource::Downloaded) => "hifi.settings.sourceDownloaded",
            _ => "hifi.settings.sourceSystem",
        };
        let source = s.i18n.t(source_key).to_owned();
        let version = runtime.version.clone().unwrap_or_default();
        s.i18n.format("hifi.settings.runtimeFound", &[("version", &version), ("source", &source)])
    } else if runtime.version.is_some() && !runtime.supported {
        let version = runtime.version.clone().unwrap_or_default();
        s.i18n.format("hifi.settings.runtimeTooOld", &[("version", &version)])
    } else {
        s.i18n.t("hifi.settings.runtimeNotFound").to_owned()
    }
}

fn hifi_engine_chips(s: &AppState) -> El {
    let enabled = s.settings.hifi.enabled;
    chips_row(
        "hifi_engine_chips",
        [
            choice_chip("hifi_engine_web".into(), &s.i18n.t("hifi.settings.engineWeb").to_string(), !enabled, |s, _| {
                s.request_hifi_enabled(false);
            }),
            choice_chip("hifi_engine_mpv".into(), &s.i18n.t("hifi.settings.engineMpv").to_string(), enabled, |s, _| {
                s.request_hifi_enabled(true);
            }),
        ]
        .into_iter()
        .collect(),
    )
}

fn hifi_confirm_rows(s: &AppState) -> El {
    if !s.hifi_volume_confirm_open {
        return el().key("hifi_confirm_closed").w(0.0).h(0.0);
    }
    col().key("hifi_volume_confirm")
        .w_full()
        .padding(10.0)
        .gap(7.0)
        .child(text(s.i18n.t("hifi.settings.confirmTitle")).font(TextStyle::new(13.0, 600.0)).color(srgba(0xffffff, 0.92)))
        .child(text(s.i18n.t("hifi.settings.confirmDesc")).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.58)).max_w(520.0))
        .child(row().gap(8.0)
            .child(url_action_button("hifi_confirm_action".into(), &s.i18n.t("hifi.settings.confirmAction").to_string(), true, true, |s, _| {
                s.confirm_hifi_volume();
            }))
            .child(url_action_button("hifi_confirm_cancel".into(), &s.i18n.t("ui.cancel").to_string(), false, true, |s, _| {
                s.cancel_hifi_volume_confirm();
            })))
}

fn hifi_install_reading(s: &AppState) -> (f32, String) {
    let Some(progress) = folia_hifi::install_progress() else {
        return (0.0, s.i18n.t("hifi.settings.installStarting").to_owned());
    };
    const MIB: f64 = 1024.0 * 1024.0;
    match progress.phase.as_str() {
        "verifying" => (1.0, s.i18n.t("hifi.settings.installVerifying").to_owned()),
        "extracting" => (1.0, s.i18n.t("hifi.settings.installExtracting").to_owned()),
        "downloading" if progress.total_bytes > 0 => {
            let received = format!("{:.1}", progress.received_bytes as f64 / MIB);
            let total = format!("{:.1}", progress.total_bytes as f64 / MIB);
            (
                (progress.received_bytes as f32 / progress.total_bytes as f32).clamp(0.0, 1.0),
                s.i18n.format("hifi.settings.installBytes", &[("received", &received), ("total", &total)]),
            )
        }
        _ => (0.0, s.i18n.t("hifi.settings.installStarting").to_owned()),
    }
}

fn open_outside_link(url: &'static str) {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(error) = result {
        tracing::warn!(%error, url, "opening an outside link failed");
    }
}

fn hifi_runtime_rows(s: &AppState) -> El {
    let line = hifi_runtime_line(s);
    let download = s.hifi.as_ref().map(|host| host.runtime_status().download.clone()).unwrap_or_default();
    let progress_active = folia_hifi::install_progress().is_some_and(|progress| matches!(progress.phase.as_str(), "downloading" | "verifying" | "extracting"));
    let installing = s.hifi.as_ref().is_some_and(|host| host.install_in_flight()) || download.installing || progress_active;
    let linux = cfg!(target_os = "linux");
    let offer_download = !linux
        && download.supported
        && !installing
        && (download.installed_version.is_none() || download.update_available);
    let install_error = s.hifi.as_ref().and_then(|host| host.install_error().map(str::to_owned)).or_else(|| {
        folia_hifi::install_progress().and_then(|progress| (progress.phase == "error").then_some(progress.error_code).flatten())
    });
    let mut main = row().w_full().items_center()
        .child(title_block(s, "hifi.settings.runtime"))
        .child(el().grow(1.0))
        .child(text(line).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.72)))
        .child(el().w(8.0));
    if installing {
        let (progress_value, reading) = hifi_install_reading(s);
        main = main
            .child(row().w(110.0).h(4.0).radius(2.0).fill(srgba(0xffffff, 0.12))
                .child(el().w((110.0 * progress_value).max(if progress_value > 0.0 { 2.0 } else { 0.0 })).h(4.0).radius(2.0).fill(srgba(0xf4f4f5, 0.9))))
            .child(el().w(8.0))
            .child(text(reading).font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.68)))
            .child(el().w(8.0))
            .child(url_action_button("hifi_install_cancel".into(), &s.i18n.t("hifi.settings.cancelInstall").to_string(), false, true, |s, _| {
                if let Some(host) = s.hifi.as_mut() {
                    host.cancel_install();
                }
            }));
    } else if offer_download {
        let version = download.version.clone().unwrap_or_default();
        let key = if download.installed_version.is_some() { "hifi.settings.update" } else { "hifi.settings.download" };
        let label = s.i18n.format(key, &[("version", &version)]);
        main = main.child(url_action_button("hifi_install_download".into(), &label, !s.hifi.as_ref().is_some_and(|host| host.runtime_status().available), true, |s, _| {
            if let Some(host) = s.hifi.as_mut() {
                host.install_runtime();
            }
        })).child(el().w(8.0));
    }
    main = main.child(url_action_button("hifi_runtime_refresh".into(), "↻", false, !installing, |s, _| {
        if let Some(host) = s.hifi.as_mut() {
            host.refresh_runtime();
        }
    }));

    let mut rows = col().key("hifi_runtime_rows")
        .w_full()
        .gap(3.0)
        .child(main);
    if s.hifi.as_ref().is_some_and(|host| host.runtime_status().manual_path_rejected) {
        rows = rows.child(text(s.i18n.t("hifi.settings.manualPathRejected")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffb35c, 0.8)).padding(3.0));
    }
    let has_install_error = install_error.is_some();
    if let Some(code) = install_error.filter(|code| code != "INSTALL_CANCELLED") {
        let key = format!("hifi.errors.{code}");
        rows = rows.child(text(s.i18n.lookup(&key).unwrap_or(code.as_str())).font(TextStyle::new(11.0, 400.0)).color(srgba(0xff6b6b, 0.9)).padding(3.0));
    }
    let offer_drive = !linux
        && download.supported
        && (!s.hifi.as_ref().is_some_and(|host| host.runtime_status().available) || installing || has_install_error);
    if offer_drive {
        let version = download.version.clone().unwrap_or_default();
        let hint_key = if cfg!(target_os = "macos") { "hifi.settings.driveDownloadHintMac" } else { "hifi.settings.driveDownloadHint" };
        let hint = s.i18n.format(hint_key, &[("version", &version)]);
        rows = rows.child(col().gap(4.0).padding(3.0)
            .child(row().w_full().items_center()
                .child(col().gap(3.0)
                    .child(text(s.i18n.t("hifi.settings.driveDownload")).font(label_style()).color(srgba(0xffffff, 0.82)))
                    .child(text(hint).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).max_w(420.0)))
                .child(el().grow(1.0))
                .child(url_action_button("hifi_drive_quark".into(), tr(s, "options.quarkDrive"), false, true, |_, _| open_outside_link("https://pan.quark.cn/s/c6c57fff6d32")))
                .child(el().w(6.0))
                .child(url_action_button("hifi_drive_baidu".into(), tr(s, "options.baiduDrive"), false, true, |_, _| open_outside_link("https://pan.baidu.com/s/1VyUD0pgXam3fgd0Xqug9yg?pwd=9zcw")))));
    }
    if linux && s.hifi.is_some() && !s.hifi.as_ref().is_some_and(|host| host.runtime_status().available) {
        for (index, (distro, command)) in [
            ("Arch Linux", "sudo pacman -S mpv"),
            ("Debian / Ubuntu", "sudo apt install mpv"),
            ("Fedora", "sudo dnf install mpv"),
        ].into_iter().enumerate() {
            rows = rows.child(row().w_full().items_center().padding(3.0)
                .child(text(distro).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.65)))
                .child(el().grow(1.0))
                .child(copy_value_chip(match index { 0 => "hifi_linux_copy_arch", 1 => "hifi_linux_copy_debian", _ => "hifi_linux_copy_fedora" }, command.to_owned())));
        }
    }
    rows
}

fn hifi_mpv_path_row(s: &AppState) -> El {
    let path = if s.settings.hifi.mpv_path.is_empty() {
        s.i18n.t("hifi.settings.mpvPathAuto").to_owned()
    } else {
        s.settings.hifi.mpv_path.clone()
    };
    col().key("hifi_mpv_path_control")
        .gap(5.0)
        .child(text(path).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.65)).max_w(300.0))
        .child(row().gap(8.0)
            .child(url_action_button("hifi_mpv_pick".into(), &s.i18n.t("hifi.settings.pickPath").to_string(), false, true, |s, _| {
                s.pick_hifi_mpv_path();
            }))
            .child(url_action_button("hifi_mpv_clear".into(), &s.i18n.t("hifi.settings.clearPath").to_string(), false, !s.settings.hifi.mpv_path.is_empty(), |s, _| {
                s.set_hifi_mpv_path(None);
            })))
}

fn hifi_device_control(s: &AppState) -> El {
    let current = s.settings.hifi.audio_device.clone();
    let mut choices = col().key("hifi_device_choices").gap(4.0);
    choices = choices.child(choice_chip("hifi_device_auto".into(), &s.i18n.t("hifi.settings.deviceAuto").to_string(), current == "auto", |s, _| {
        s.set_hifi_audio_device("auto".to_owned(), String::new());
    }));
    if let Some(host) = s.hifi.as_ref() {
        let mut listed = host.devices().iter().filter(|device| device.name != "auto").cloned().collect::<Vec<_>>();
        if current != "auto" && !listed.iter().any(|device| device.name == current) {
            listed.push(folia_hifi::HifiDevice {
                name: current.clone(),
                description: s.settings.hifi.audio_device_label.clone(),
                driver: String::new(),
                direct: false,
            });
        }
        for device in listed {
            let name = if device.description.is_empty() { device.name.clone() } else { device.description.clone() };
            let label = if cfg!(target_os = "linux") && device.direct {
                format!("{} · {}", s.i18n.t("hifi.settings.deviceDirect"), name)
            } else {
                name
            };
            let selected = current == device.name;
            let device_name = device.name.clone();
            let device_label = device.description.clone();
            choices = choices.child(choice_chip(format!("hifi_device_{device_name}"), &label, selected, move |s, _| {
                s.set_hifi_audio_device(device_name.clone(), device_label.clone());
            }));
        }
    }
    let refresh_label = if s.hifi.as_ref().is_some_and(|host| host.devices_loading()) { "…" } else { "↻" };
    col().key("hifi_device_control")
        .gap(5.0)
        .child(row().gap(6.0).child(url_action_button("hifi_devices_refresh".into(), refresh_label, false, true, |s, _| {
            if let Some(host) = s.hifi.as_mut() {
                host.refresh_devices();
            }
        })).child(text(s.i18n.t("hifi.settings.devicesRefresh")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5))))
        .child(choices)
}

fn hifi_dsd_chips(s: &AppState) -> El {
    let mode = s.settings.hifi.dsd_mode;
    chips_row(
        "hifi_dsd_chips",
        [
            choice_chip("hifi_dsd_pcm".into(), &s.i18n.t("hifi.settings.dsdPcm").to_string(), mode == folia_store::HifiDsdMode::Pcm, |s, _| {
                s.set_hifi_dsd_mode(folia_store::HifiDsdMode::Pcm);
            }),
            choice_chip("hifi_dsd_dop".into(), &s.i18n.t("hifi.settings.dsdDop").to_string(), mode == folia_store::HifiDsdMode::Dop, |s, _| {
                s.set_hifi_dsd_mode(folia_store::HifiDsdMode::Dop);
            }),
        ]
        .into_iter()
        .collect(),
    )
}

/// Upstream HifiSettings: the playback-engine group first on the playback
/// page, then mpv output only while mpv is selected. Runtime download is a
/// separate still-unported Electron-main service; manual/system detection and
/// all playback-affecting rows are live here.
fn hifi_settings_section(s: &AppState) -> El {
    let enabled = s.settings.hifi.enabled;
    let mut section = col().key("hifi_settings_section")
        .w_full()
        .gap(4.0)
        .child(text(s.i18n.t("hifi.settings.groupEngine")).font(TextStyle::new(13.0, 600.0)).color(srgba(0xffffff, 0.9)).padding(12.0))
        .child(setting_row(s, "hifi_row_engine", "hifi.settings.engine", hifi_engine_chips(s)))
        .child(hifi_confirm_rows(s));
    if enabled {
        section = section
            .child(text(s.i18n.t("hifi.settings.engineMpvNotice")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)).padding(6.0))
            .child(hifi_runtime_rows(s))
            .child(url_action_button("hifi_signal_open".into(), &s.i18n.t("hifi.signal.title").to_string(), false, s.hifi.is_some(), |s, _| {
                s.hifi_signal_panel_open = true;
            }))
            .child(setting_row(s, "hifi_row_mpv_path", "hifi.settings.mpvPath", hifi_mpv_path_row(s)))
            .child(toggle_row(s, "hifi_navidrome", "hifi.settings.navidrome", s.settings.hifi.navidrome, |s, _| {
                let next = !s.settings.hifi.navidrome;
                s.set_hifi_navidrome(next);
            }))
            .child(text(s.i18n.t("hifi.settings.groupOutput")).font(TextStyle::new(13.0, 600.0)).color(srgba(0xffffff, 0.9)).padding(12.0))
            .child(setting_row(s, "hifi_row_device", "hifi.settings.device", hifi_device_control(s)));
        if !cfg!(target_os = "linux") {
            section = section.child(toggle_row(s, "hifi_exclusive", "hifi.settings.exclusive", s.settings.hifi.exclusive, |s, _| {
                let next = !s.settings.hifi.exclusive;
                s.set_hifi_exclusive(next);
            }));
        }
        section = section.child(toggle_row(s, "hifi_software_volume", "hifi.settings.softwareVolume", s.settings.hifi.software_volume, |s, _| {
            let next = !s.settings.hifi.software_volume;
            s.set_hifi_software_volume(next);
        }));
        let is_dop = s.settings.hifi.dsd_mode == folia_store::HifiDsdMode::Dop;
        if cfg!(windows) || is_dop {
            section = section
                .child(setting_row(s, "hifi_row_dsd", "hifi.settings.dsdMode", hifi_dsd_chips(s)))
                .child(text(s.i18n.t("hifi.settings.dopWarning")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)).padding(6.0));
            if cfg!(windows) {
                if let Some(host) = s.hifi.as_ref() {
                    let key = if host.runtime_status().dop_capable { "hifi.settings.dopCapable" } else { "hifi.settings.dopNotCapable" };
                    section = section.child(text(s.i18n.t(key)).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)).padding(3.0));
                }
            } else if is_dop {
                section = section.child(text(s.i18n.t("hifi.settings.dopNotOnThisSystem")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)).padding(3.0));
            }
            if is_dop && cfg!(windows) && !s.settings.hifi.exclusive {
                section = section.child(text(s.i18n.t("hifi.settings.dopNeedsExclusive")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)).padding(3.0));
            }
        }
    }
    section
}

fn playback_page(s: &AppState) -> El {
    use folia_store::QueueAddBehavior;
    let pb = &s.settings.playback;

    let behavior = chips_row(
        "playback_behavior_chips",
        [QueueAddBehavior::Append, QueueAddBehavior::Next]
            .into_iter()
            .map(|b| {
                let id = format!("{b:?}").to_lowercase();
                choice_chip(
                    format!("playback_behavior_{id}"),
                    &id,
                    pb.queue_add_behavior == b,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_queue_add_behavior(b),
                )
            })
            .collect(),
    );

    let volume = row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "playback_volume_slider",
                0.0,
                1.0,
                None,
                pb.volume,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_volume(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_volume(v),
            )),
        )
        .child(
            text(format!("{:.0}%", pb.volume * 100.0))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        );

    col().key("settings_page_playback")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(hifi_settings_section(s))
        .child(setting_row(s, "playback_row_volume", "volume", volume))
        .child(setting_row(s, "playback_row_behavior", "queueDefaultBehavior", behavior))
        .child(setting_row(s, "playback_row_replaygain", "replayGainMode", replay_gain_chips(s)))
        .child(toggle_row(s, "playback_auto_skip", "options.autoSkipUnplayable", pb.auto_skip_unplayable, |s, _| {
            let next = !s.settings.playback.auto_skip_unplayable;
            s.set_auto_skip_unplayable(next);
        }))
        .child(toggle_row(s, "playback_shuffle_no_repeat", "options.shuffleRoundNoRepeat", pb.shuffle_round_no_repeat, |s, _| {
            let next = !s.settings.playback.shuffle_round_no_repeat;
            s.set_shuffle_round_no_repeat(next);
        }))
        .child(toggle_row(s, "playback_fade", "options.playbackFade", pb.playback_fade_enabled, |s, _| {
            let next = !s.settings.playback.playback_fade_enabled;
            s.set_playback_fade(next);
        }))
        // Smart transitions — upstream exposes these in the SoundTiles panel
        // rather than the settings modal; the rune port has no panel yet, so
        // the playback page carries them (documented divergence). Live either
        // way: the arming loop reads the settings every frame.
        .child(toggle_row(s, "playback_automix", "options.automix", s.settings.audio.automix.enabled, |s, _| {
            let next = !s.settings.audio.automix.enabled;
            s.set_automix_enabled(next);
        }))
        .child(setting_row(s, "playback_output_device", "audioOutputDevice", output_device_chips(s)))
        .child(setting_row(s, "playback_transition_mode", "transitionMode", transition_mode_chips(s)))
        .child(setting_row(s, "playback_crossfade_seconds", "crossfadeMaxSeconds", crossfade_seconds_slider(s)))
        .child(toggle_row(s, "playback_transition_performance", "options.transitionPerformance", s.settings.audio.transition_performance, |s, _| {
            let next = !s.settings.audio.transition_performance;
            s.set_transition_performance(next);
        }))
        .child(toggle_row(s, "playback_transition_animation_ring", "options.transitionAnimationRing", s.settings.audio.transition_animation_ring, |s, _| {
            let next = !s.settings.audio.transition_animation_ring;
            s.set_transition_animation_ring(next);
        }))
        .child(toggle_row(s, "playback_transition_animation_card", "options.transitionAnimationCard", s.settings.audio.transition_animation_card, |s, _| {
            let next = !s.settings.audio.transition_animation_card;
            s.set_transition_animation_card(next);
        }))
        .child(pill_mode_row(s))
        .child(pill_timeout_row(s))
        .child(toggle_row(s, "playback_pill_on_home", "options.stageTrackPillOnHome", s.settings.stage.track_pill_on_home, |s, _| {
            s.toggle_track_pill_on_home();
        }))
        .child(pill_reposition_row(s))
        .child(toggle_row(s, "playback_transcode", "options.transcodeFallback", pb.transcode_fallback, |s, _| {
            let next = !s.settings.playback.transcode_fallback;
            s.set_transcode_fallback(next);
        }))
        .child(audio_effects_section(s))
}


/// Desktop section — the original's WINDOW group: tray behavior, song
/// notifications, screen awake. Hotkey capture, wallpaper mode and the
/// zoom rows are later slices (they need key-capture and windowing).
fn ui_zoom_step_chips(s: &AppState) -> El {
    const STEPS: [u16; 8] = [50, 67, 75, 80, 90, 110, 125, 150];
    chips_row(
        "desktop_ui_zoom_steps",
        STEPS
            .into_iter()
            .map(|step| {
                choice_chip(
                    format!("desktop_ui_zoom_{step}"),
                    &format!("{step}%"),
                    s.settings.desktop.ui_zoom_step == step,
                    move |st: &mut AppState, _tx: &mut Tx| {
                        st.settings.desktop.ui_zoom_step = step;
                        st.settings.save_desktop();
                    },
                )
            })
            .collect(),
    )
}

fn titlebar_side_chips(s: &AppState) -> El {
    use folia_store::TitlebarSide;
    let current = s.settings.desktop.titlebar_side;
    chips_row(
        "desktop_titlebar_side_chips",
        [(TitlebarSide::Left, "options.titlebarSideLeft"), (TitlebarSide::Right, "options.titlebarSideRight")]
            .into_iter()
            .map(|(side, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("desktop_titlebar_{key}"),
                    &label,
                    current == side,
                    move |st: &mut AppState, _tx: &mut Tx| {
                        st.settings.desktop.titlebar_side = side;
                        st.settings.save_desktop();
                    },
                )
            })
            .collect(),
    )
}

/// Wallpaper display chips: Automatic or a connected display. Shown only when
/// there is a choice to draw (more than one display), matching upstream.
fn wallpaper_display_chips(s: &AppState, displays: &[crate::wallpaper_host::WallpaperDisplayInfo]) -> El {
    let chosen = s
        .settings
        .desktop
        .wallpaper_display
        .as_ref()
        .and_then(crate::wallpaper_host::normalize_display_choice)
        .and_then(|choice| crate::wallpaper_host::resolve_wallpaper_display(displays, Some(&choice)))
        .map(|display| display.id);
    let auto_label = s.i18n.t("options.wallpaperDisplayAuto").to_string();
    let primary_label = s.i18n.t("options.wallpaperDisplayPrimary").to_string();
    let mut chips = vec![choice_chip(
        "desktop_wallpaper_display_auto".into(),
        &auto_label,
        chosen.is_none(),
        |s: &mut AppState, _tx: &mut Tx| s.set_wallpaper_display_choice(None),
    )];
    for display in displays {
        let label = if display.primary { format!("{} ({primary_label})", display.label) } else { display.label.clone() };
        let choice = display.to_choice();
        chips.push(choice_chip(
            format!("desktop_wallpaper_display_{}", display.id),
            &label,
            chosen == Some(display.id),
            move |s: &mut AppState, _tx: &mut Tx| s.set_wallpaper_display_choice(Some(choice.clone())),
        ));
    }
    chips_row("desktop_wallpaper_display_chips", chips)
}

fn local_group_title(s: &AppState, key: &'static str) -> El {
    text(tr(s, key).to_owned()).key(format!("local_group_title_{key}")).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.48))
}

fn local_fill_status_text(s: &AppState) -> String {
    let fill = &s.local_metadata_fill;
    if fill.active {
        return format!("Filling in the background: {} in progress, {} queued", fill.running, fill.pending);
    }
    let key = crate::local_library_host::fill_idle_status_key(s);
    let base = tr(s, key).to_owned();
    if let Some(at) = fill.last_finished_at {
        base.replace("{{time}}", &format!("{}s", at / 1000))
    } else {
        base
    }
}

fn local_library_page(s: &AppState) -> El {
    use crate::local_library_host::LocalAutoMatchField;
    let l = &s.settings.local_library;
    let mut page = col().key("settings_page_localLibrary").grow(1.0).min_w(0.0).padding(20.0).gap(10.0);
    let mut fill = col().key("local_fill_group").w_full().gap(4.0).child(local_group_title(s, "options.localLibraryOnlineFill"));
    fill = fill
        .child(toggle_row(s, "local_auto_match_lyrics", "options.localLibraryAutoMatchLyrics", l.auto_match_lyrics, |st, _| {
            st.toggle_local_auto_match(LocalAutoMatchField::Lyrics);
        }))
        .child(toggle_row(s, "local_auto_match_title", "options.localLibraryAutoMatchTitle", l.auto_match_title, |st, _| {
            st.toggle_local_auto_match(LocalAutoMatchField::Title);
        }))
        .child(toggle_row(s, "local_auto_match_artists", "options.localLibraryAutoMatchArtists", l.auto_match_artists, |st, _| {
            st.toggle_local_auto_match(LocalAutoMatchField::Artists);
        }))
        .child(toggle_row(s, "local_auto_match_album", "options.localLibraryAutoMatchAlbum", l.auto_match_album, |st, _| {
            st.toggle_local_auto_match(LocalAutoMatchField::Album);
        }))
        .child(toggle_row(s, "local_auto_match_cover", "options.localLibraryAutoMatchCover", l.auto_match_cover, |st, _| {
            st.toggle_local_auto_match(LocalAutoMatchField::Cover);
        }));
    if !l.any_metadata_field_on() {
        fill = fill.child(text(tr(s, "options.localLibraryAllOff").to_owned()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.55)));
    }
    let mut status_row = row()
        .key("local_fill_status")
        .w_full()
        .padding(10.0)
        .items_center()
        .gap(8.0)
        .child(text(local_fill_status_text(s)).font(TextStyle::new(12.0, 400.0)).color(srgba(0xffffff, 0.72)));
    if s.local_metadata_fill.active {
        status_row = status_row.child(el().grow(1.0)).child(url_action_button(
            "local_fill_cancel".into(),
            &tr(s, "options.localLibraryFillCancel").to_string(),
            false,
            true,
            |st, _| st.cancel_local_metadata_fill(),
        ));
    }
    if let Some(error) = s.local_metadata_fill.last_error.clone() {
        status_row = status_row.child(text(error).font(TextStyle::new(11.0, 400.0)).color(srgba(0xff8b8b, 0.95)));
    }
    fill = fill.child(status_row);
    let can_fill = s.settings.local_library.any_metadata_field_on() && s.online.is_some();
    fill = fill.child(setting_row(
        s,
        "local_fill_missing",
        "options.localLibraryFillMissing",
        url_action_button(
            "local_fill_missing_action".into(),
            &tr(s, "options.localLibraryFillMissingAction").to_string(),
            true,
            can_fill && !s.local_metadata_fill.active,
            |st, _| st.start_local_metadata_fill_with_toast(),
        ),
    ));
    let can_restore = s.library_db.is_some();
    fill = fill.child(setting_row(
        s,
        "local_restore_all",
        "options.localLibraryRestoreAll",
        url_action_button(
            "local_restore_action".into(),
            &tr(s, "options.localLibraryRestoreAllAction").to_string(),
            false,
            can_restore,
            |st, _| st.request_restore_all_local_metadata(),
        ),
    ));
    if s.local_restore_confirm_open {
        fill = fill.child(crate::local_library_host::confirm_panel(
            "local_restore_confirm",
            "Restore all to file metadata",
            tr(s, "options.localLibraryRestoreAllConfirm"),
            &tr(s, "options.localLibraryRestoreAllAction").to_string(),
            &tr(s, "ui.cancel").to_string(),
            |st, _| {
                st.confirm_restore_all_local_metadata();
            },
            |st, _| st.cancel_restore_all_local_metadata(),
        ));
    }
    page = page.child(fill);

    let mut local_lyrics = chips_row(
        "local_lyrics_priority_chips",
        [folia_store::LocalLyricsPriority::Local, folia_store::LocalLyricsPriority::Online]
            .into_iter()
            .map(|priority| {
                let id = format!("{priority:?}").to_lowercase();
                let label = if priority == folia_store::LocalLyricsPriority::Local {
                    tr(s, "options.localLyricsPriorityLocal").to_owned()
                } else {
                    tr(s, "options.localLyricsPriorityOnline").to_owned()
                };
                choice_chip(
                    format!("local_lyrics_priority_{id}"),
                    &label,
                    s.settings.lyrics.local_priority == priority,
                    move |st: &mut AppState, _tx: &mut Tx| st.set_local_lyrics_priority(priority),
                )
            })
            .collect(),
    );
    let _ = &mut local_lyrics;
    page = page
        .child(col().key("local_lyrics_group").w_full().gap(4.0).child(local_group_title(s, "options.localLibraryLyrics")).child(local_lyrics));

    let mut watch = col().key("local_watch_group").w_full().gap(4.0).child(local_group_title(s, "options.localLibraryWatch")).child(toggle_row(
        s,
        "local_auto_scan",
        "options.localLibraryAutoScan",
        s.settings.home.local_library_auto_scan,
        |st, _| {
            st.settings.home.local_library_auto_scan = !st.settings.home.local_library_auto_scan;
            st.settings.save_home();
        },
    ));
    if s.settings.home.local_library_auto_scan {
        if s.local_watch.roots.is_empty() {
            watch = watch.child(text(tr(s, "options.localLibraryWatchNoFolders").to_owned()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.5)));
        }
        for (index, root) in s.local_watch.roots.iter().enumerate() {
            let state_text = if let Some(error) = &root.error {
                format!("Watch failed: {error}")
            } else if root.watching {
                tr(s, "options.localLibraryWatchActive").to_owned()
            } else {
                tr(s, if root.skip_reason.as_deref() == Some("disabled") { "options.localLibraryWatchStarting" } else { "options.localLibraryWatchRootOnly" }).to_owned()
            };
            watch = watch.child(
                row().key(format!("local_watch_root_{index}")).w_full().padding(8.0).gap(8.0).items_center()
                    .child(text(root.root_name.clone()).font(TextStyle::new(12.5, 500.0)).color(srgba(0xffffff, 0.88)))
                    .child(el().grow(1.0))
                    .child(text(state_text).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.55))),
            );
        }
        let activity = if s.local_watch.scanning {
            tr(s, "options.localLibraryWatchScanning").to_owned()
        } else if let Some(at) = s.local_watch.last_scan_at {
            format!("{}: {}s", tr(s, "options.localLibraryWatchLastScan"), at / 1000)
        } else {
            tr(s, "options.localLibraryWatchNeverScanned").to_owned()
        };
        watch = watch.child(
            row().key("local_watch_activity").w_full().padding(8.0).gap(8.0).items_center()
                .child(text(activity).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.6)))
                .child(el().grow(1.0))
                .child(url_action_button(
                    "local_watch_recheck".into(),
                    &tr(s, "options.localLibraryWatchRecheck").to_string(),
                    false,
                    true,
                    |st, _| st.recheck_local_watch(),
                )),
        );
        if let Some(error) = s.local_watch.last_error.clone() {
            watch = watch.child(text(error).font(TextStyle::new(11.0, 400.0)).color(srgba(0xff8b8b, 0.95)));
        }
    }
    page = page.child(watch);

    let mut ignore = col().key("local_ignore_group").w_full().gap(4.0).child(local_group_title(s, "options.localLibraryIgnoreRules"));
    ignore = ignore.child(text(tr(s, "options.localLibraryIgnoreFilesDesc").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)));
    if let Some(notice) = s.local_ignore_notice.clone() {
        ignore = ignore.child(
            row().key("local_ignore_notice").w_full().padding(8.0).gap(8.0).items_center()
                .child(text(notice).font(TextStyle::new(11.5, 400.0)).color(srgba(0xc9b8ff, 0.95)))
                .child(el().grow(1.0))
                .child(url_action_button("local_ignore_notice_close".into(), &tr(s, "ui.close").to_string(), false, true, |st, _| st.clear_local_ignore_notice())),
        );
    }
    if s.local_ignore_roots.is_empty() {
        ignore = ignore.child(text(tr(s, "options.localLibraryIgnoreNoFolders").to_owned()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.5)));
    }
    for (root_index, root) in s.local_ignore_roots.iter().enumerate() {
        let mut root_col = col().key(format!("local_ignore_root_{root_index}")).w_full().gap(3.0).padding(8.0).radius(8.0)
            .fill(srgba(0xffffff, 0.035))
            .child(text(root.root_name.clone()).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.86)));
        if root.ignore_files.is_empty() {
            root_col = root_col.child(text(tr(s, "options.localLibraryIgnoreNoFiles").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)));
        }
        for (file_index, file_path) in root.ignore_files.iter().enumerate() {
            let path_for_click = file_path.clone();
            root_col = root_col.child(
                row().key(format!("local_ignore_file_{root_index}_{file_index}")).w_full().items_center().gap(8.0)
                    .child(text(file_path.clone()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.76)))
                    .child(el().grow(1.0))
                    .child(url_action_button(
                        format!("local_ignore_edit_{root_index}_{file_index}"),
                        &tr(s, "options.localLibraryIgnoreEdit").to_string(),
                        false,
                        true,
                        move |st, _| st.start_edit_ignore_file(&path_for_click),
                    )),
            );
        }
        let root_name = root.root_name.clone();
        root_col = root_col.child(row().key(format!("local_ignore_new_row_{root_index}")).w_full().items_center().gap(8.0)
            .child(el().grow(1.0))
            .child(url_action_button(
                format!("local_ignore_new_{root_index}"),
                &tr(s, "options.localLibraryIgnoreNewCreate").to_string(),
                false,
                true,
                move |st, _| st.start_new_ignore_file(&root_name),
            )));
        if !root.ignored_folders.is_empty() {
            root_col = root_col.child(text(tr(s, "options.localLibraryIgnoredFolders").to_owned()).font(TextStyle::new(11.5, 600.0)).color(srgba(0xffffff, 0.55)));
            for (folder_index, folder_path) in root.ignored_folders.iter().enumerate() {
                let folder_for_click = folder_path.clone();
                root_col = root_col.child(
                    row().key(format!("local_ignore_folder_{root_index}_{folder_index}")).w_full().items_center().gap(8.0)
                        .child(text(folder_path.clone()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.72)))
                        .child(el().grow(1.0))
                        .child(url_action_button(
                            format!("local_ignore_unignore_{root_index}_{folder_index}"),
                            &tr(s, "options.localLibraryUnignore").to_string(),
                            false,
                            true,
                            move |st, _| st.unignore_local_folder(&folder_for_click),
                        )),
                );
            }
        }
        ignore = ignore.child(root_col);
    }
    if let Some(editor) = s.local_ignore_editor.as_ref() {
        let input = rune::text_input(&editor.edit, TextStyle::new(12.0, 400.0))
            .key("local_ignore_editor_input")
            .w_full()
            .h(120.0)
            .padding(8.0)
            .radius(8.0)
            .fill(srgba(0x000000, 0.28))
            .color(srgba(0xffffff, 0.9))
            .on_edit(|st: &mut AppState| &mut st.local_ignore_editor.as_mut().expect("ignore editor open").edit);
        let mut panel = col().key("local_ignore_editor").w_full().gap(6.0).padding(10.0).radius(8.0).fill(srgba(0xffffff, 0.05))
            .child(text(editor.path.clone()).font(TextStyle::new(12.0, 600.0)).color(srgba(0xffffff, 0.88)))
            .child(text(tr(s, "options.localLibraryIgnorePlaceholder").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)))
            .child(input);
        if let Some(error) = editor.error.clone() {
            panel = panel.child(text(error).font(TextStyle::new(11.0, 400.0)).color(srgba(0xff8b8b, 0.95)));
        }
        panel = panel.child(row().gap(8.0).child(url_action_button(
            "local_ignore_save".into(),
            &tr(s, "options.localLibraryIgnoreSave").to_string(),
            true,
            true,
            |st, _| st.request_save_ignore_editor(),
        )).child(url_action_button("local_ignore_close".into(), &tr(s, "options.localLibraryIgnoreClose").to_string(), false, true, |st, _| st.cancel_ignore_editor())));
        ignore = ignore.child(panel);
    }
    if let Some(preview) = s.local_ignore_save_preview.as_ref() {
        let description = if preview.in_playlist_count > 0 {
            tr(s, "options.localLibraryIgnoreRemovalConfirm")
                .replace("{{count}}", &preview.removed_count.to_string())
                .replace("{{inPlaylists}}", &preview.in_playlist_count.to_string())
        } else {
            tr(s, "options.localLibraryIgnoreRemovalConfirmNoPlaylists").replace("{{count}}", &preview.removed_count.to_string())
        };
        ignore = ignore.child(crate::local_library_host::confirm_panel(
            "local_ignore_removal_confirm",
            tr(s, "options.localLibraryIgnoreRemovalTitle"),
            &description,
            &tr(s, "options.localLibraryIgnoreRemovalAction").to_string(),
            &tr(s, "ui.cancel").to_string(),
            |st, _| st.confirm_save_ignore_editor(),
            |st, _| st.cancel_save_ignore_editor(),
        ));
    }
    page = page.child(ignore);
    page
}

fn desktop_page(s: &AppState) -> El {
    let d = &s.settings.desktop;
    let mut page = col().key("settings_page_desktop")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(settings_group_heading(s, "options.desktopTrayBehavior"))
        .child(toggle_row(s, "desktop_ui_zoom", "options.uiZoom", d.ui_zoom_enabled, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.ui_zoom_enabled = !st.settings.desktop.ui_zoom_enabled;
            st.settings.save_desktop();
        }));
    if d.ui_zoom_enabled {
        page = page.child(setting_row(s, "desktop_row_ui_zoom_step", "options.uiZoomStep", ui_zoom_step_chips(s)));
    }
    page = page
        .child(toggle_row(s, "desktop_minimize_tray", "options.minimizeToTray", d.minimize_to_tray, |s, _| {
            let next = !s.settings.desktop.minimize_to_tray;
            s.set_minimize_to_tray(next);
        }))
        .child(toggle_row(s, "desktop_close_tray", "options.closeToTray", d.close_to_tray, |s, _| {
            let next = !s.settings.desktop.close_to_tray;
            s.set_close_to_tray(next);
        }))
        .child(toggle_row(s, "desktop_hide_taskbar", "options.hideTaskbarIcon", d.hide_taskbar_icon, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.hide_taskbar_icon = !st.settings.desktop.hide_taskbar_icon;
            st.settings.save_desktop();
        }))
        .child(setting_row(s, "desktop_row_titlebar_side", "options.titlebarSide", titlebar_side_chips(s)))
        .child(toggle_row(s, "desktop_hide_fullscreen_button", "options.hideFullscreenButton", d.hide_fullscreen_button, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.hide_fullscreen_button = !st.settings.desktop.hide_fullscreen_button;
            st.settings.save_desktop();
        }))
        .child(settings_group_heading(s, "options.systemMediaControls"))
        .child(toggle_row(s, "desktop_song_notifications", "options.songNotifications", d.song_notifications, |s, _| {
            let next = !s.settings.desktop.song_notifications;
            s.set_song_notifications(next);
        }))
        .child(toggle_row(s, "desktop_keep_awake", "options.keepScreenAwake", d.keep_screen_awake, |s, _| {
            let next = !s.settings.desktop.keep_screen_awake;
            s.set_keep_screen_awake(next);
        }))
        .child(toggle_row(s, "desktop_lyrics", "options.desktopLyrics", d.desktop_lyrics, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.desktop_lyrics = !st.settings.desktop.desktop_lyrics;
            st.settings.save_desktop();
        }))
        .child(toggle_row(s, "desktop_lyrics_click_through", "options.desktopLyricsClickThrough", d.desktop_lyrics_click_through, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.desktop_lyrics_click_through = !st.settings.desktop.desktop_lyrics_click_through;
            st.settings.save_desktop();
        }));
    if cfg!(windows) {
        let displays = crate::wallpaper_host::live_displays();
        page = page
            .child(toggle_row(s, "desktop_wallpaper_mode", "options.wallpaperMode", d.wallpaper_mode, |st: &mut AppState, _tx: &mut Tx| {
                let next = !st.settings.desktop.wallpaper_mode;
                st.request_wallpaper_mode(next);
            }))
            .child(toggle_row(
                s,
                "desktop_wallpaper_forward_mouse",
                "options.wallpaperForwardMouse",
                d.wallpaper_forward_mouse,
                |st: &mut AppState, _tx: &mut Tx| {
                    st.settings.desktop.wallpaper_forward_mouse = !st.settings.desktop.wallpaper_forward_mouse;
                    st.settings.save_desktop();
                },
            ))
            .child(toggle_row(s, "desktop_wallpaper_zguard", "options.wallpaperZguard", d.wallpaper_zguard, |st: &mut AppState, _tx: &mut Tx| {
                st.settings.desktop.wallpaper_zguard = !st.settings.desktop.wallpaper_zguard;
                st.settings.save_desktop();
            }));
        if displays.len() > 1 {
            page = page.child(setting_row(
                s,
                "desktop_wallpaper_display",
                "options.wallpaperDisplay",
                wallpaper_display_chips(s, &displays),
            ));
        }
    }
    page
}

/// General section — the original's LANGUAGE and NETWORK groups. The
/// custom proxy URL row needs a text input, which is the next widget-slice
/// after the slider; the mode picker is here.

/// Upstream GeneralPage.tsx's ponder group — the three-way visibility choice
/// plus the touch button toggle, verbatim options.
fn ponder_chips(s: &AppState) -> El {
    use folia_store::PonderHintVisibility;
    let current = s.settings.ponder.hint_visibility;
    let modes = [
        (PonderHintVisibility::Always, "options.ponderHintsAlways"),
        (PonderHintVisibility::Unseen, "options.ponderHintsUnseen"),
        (PonderHintVisibility::Off, "options.ponderHintsOff"),
    ];
    chips_row(
        "general_ponder_chips",
        modes
            .into_iter()
            .map(|(mode, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("general_ponder_{key}"),
                    &label,
                    current == mode,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.settings.ponder.hint_visibility = mode;
                        s.settings.save_ponder();
                    },
                )
            })
            .collect(),
    )
}

fn general_page(s: &AppState) -> El {
    use folia_core::{Language, LanguagePreference};
    use folia_store::ProxyMode;

    let current = s.settings.general.language;
    let mut language_chips = row().gap(8.0);
    let options: [(LanguagePreference, &str); 4] = [
        (LanguagePreference::System, "system"),
        (LanguagePreference::Fixed(Language::En), "en"),
        (LanguagePreference::Fixed(Language::Ja), "ja"),
        (LanguagePreference::Fixed(Language::ZhCn), "zh-CN"),
    ];
    for (pref, id) in options {
        language_chips = language_chips.child(choice_chip(
            format!("general_language_{id}"),
            id,
            current == pref,
            move |s: &mut AppState, _tx: &mut Tx| s.set_language(pref),
        ));
    }

    let proxy = chips_row(
        "general_proxy_chips",
        [ProxyMode::System, ProxyMode::Off, ProxyMode::Custom]
            .into_iter()
            .map(|m| {
                let id = format!("{m:?}").to_lowercase();
                choice_chip(
                    format!("general_proxy_{id}"),
                    &id,
                    s.settings.network.proxy_mode == m,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_proxy_mode(m),
                )
            })
            .collect(),
    );

    col().key("settings_page_general")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(setting_row(s, "general_row_language", "appLanguage", language_chips))
        .child(setting_row(s, "general_row_proxy", "proxyMode", proxy))
        .child(input_row(
            "general_proxy_url_input",
            "customProxyUrl",
            &s.edits.proxy_url,
            |s| &mut s.edits.proxy_url,
            |s, _tx| s.apply_proxy_url_edit(),
        ))
        .child(setting_row(s, "general_row_ponder_hints", "ponderHints", ponder_chips(s)))
        .child(toggle_row(s, "general_ponder_touch", "ponderTouchButton", s.settings.ponder.touch_button, |s, _| {
            s.settings.ponder.touch_button = !s.settings.ponder.touch_button;
            s.settings.save_ponder();
        }))
        .child(toggle_row(s, "general_auto_play_launch", "options.autoPlayOnLaunch", s.settings.playback.auto_play_on_launch, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.playback.auto_play_on_launch = !st.settings.playback.auto_play_on_launch;
            st.settings.save_playback();
        }))
        .child(toggle_row(s, "general_open_player_launch", "options.openPlayerOnLaunch", s.settings.desktop.open_player_on_launch, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.desktop.open_player_on_launch = !st.settings.desktop.open_player_on_launch;
            st.settings.save_desktop();
        }))
}


/// A single-line text-input row: rune's `text_input` bound through
/// `on_edit`, with per-keystroke write-through via `on_input_change` — the
/// iced shell's live `text_input` semantics. IME preedit, caret,
/// selection and clipboard come from rune's input system unchanged.
/// `current` renders the field; `edit` is the mutable accessor the input
/// system uses through `on_edit` — one field path, two borrow shapes,
/// matching how rune examples wire `text_input` in a pure view.
fn input_row(
    key: &'static str,
    label: &str,
    current: &rune::TextEdit,
    edit: fn(&mut AppState) -> &mut rune::TextEdit,
    on_change: fn(&mut AppState, &mut Tx),
) -> El {
    let input = rune::text_input(current, TextStyle::new(13.0, 400.0))
        .key(key)
        .single_line()
        .w(220.0)
        .padding(6.0)
        .radius(6.0)
        .fill(srgba(0xffffff, 0.07))
        .color(srgba(0xffffff, 0.92))
        .on_edit(edit)
        .on_input_change(on_change);
    row().key(format!("{key}_row"))
        .w_full()
        .h(44.0)
        .items_center()
        .child(text(label).font(label_style()).color(srgba(0xffffff, 0.85)))
        .child(el().grow(1.0))
        .child(input)
}

/// Ai section — protocol picker, endpoint/model inputs, temperature
/// slider, system-proxy toggle. The API key row is deferred: the original
/// stores it in the OS credential store, not ai.toml, and that surface is
/// its own slice.
fn ai_page(s: &AppState) -> El {
    use folia_store::AiProtocol;
    let ai = &s.settings.ai;

    let protocol = chips_row(
        "ai_protocol_chips",
        [AiProtocol::Gemini, AiProtocol::Openai, AiProtocol::Anthropic]
            .into_iter()
            .map(|p| {
                let id = format!("{p:?}").to_lowercase();
                choice_chip(
                    format!("ai_protocol_{id}"),
                    &id,
                    ai.protocol == p,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_ai_protocol(p),
                )
            })
            .collect(),
    );

    let temperature = row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "ai_temperature_slider",
                0.0,
                2.0,
                Some(0.1),
                ai.temperature,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_ai_temperature(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_ai_temperature(v),
            )),
        )
        .child(
            text(format!("{:.1}", ai.temperature))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        );

    let endpoint = input_row(
        "ai_endpoint_input",
        "aiApiUrl",
        &s.edits.ai_endpoint,
        |s| &mut s.edits.ai_endpoint,
        |s, _tx| s.apply_ai_endpoint_edit(),
    );
    let model = input_row(
        "ai_model_input",
        "aiModel",
        &s.edits.ai_model,
        |s| &mut s.edits.ai_model,
        |s, _tx| s.apply_ai_model_edit(),
    );

    col().key("settings_page_ai")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(setting_row(s, "ai_row_protocol", "aiProvider", protocol))
        .child(endpoint)
        .child(model)
        .child(setting_row(s, "ai_row_temperature", "openaiApiTemperature", temperature))
        .child(toggle_row(s, "ai_system_proxy", "options.useSystemProxyAI", ai.use_system_proxy, |s, _| {
            let next = !s.settings.ai.use_system_proxy;
            s.set_ai_system_proxy(next);
        }))
}


/// Developer section — log capture, memory monitor. The file-log mode
/// picker and interval rows follow the same domains; the diag-export rows
/// are action buttons, not settings.
fn developer_page(s: &AppState) -> El {
    let d = &s.settings.developer;
    col().key("settings_page_developer")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(toggle_row(s, "dev_console_capture", "options.consoleLogCapture", d.console_capture_enabled, |s, _| {
            let next = !s.settings.developer.console_capture_enabled;
            s.set_console_capture(next);
        }))
        .child(toggle_row(s, "dev_runtime_log", "options.debugLogsToFile", d.runtime_log_enabled, |s, _| {
            let next = !s.settings.developer.runtime_log_enabled;
            s.set_runtime_log(next);
        }))
        .child(toggle_row(s, "dev_memory_monitor", "options.memoryMonitor", d.memory_monitor_enabled, |s, _| {
            let next = !s.settings.developer.memory_monitor_enabled;
            s.set_memory_monitor(next);
        }))
}

/// Integration section — the netease scrobble toggle lives in
/// playback.toml. The lastfm/listenbrainz/discord rows are presence-service
/// surfaces (`folia_presence` connections, not plain settings) and land
/// with the service adapter slice.
fn copy_value_chip(key: &'static str, value: String) -> El {
    let display = value.clone();
    folia_ui_rune::micro_motion::pressable(el().key(key)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(14.0)
        .fill(srgba(0xffffff, 0.08))
        .hover_fill(srgba(0xffffff, 0.14))
        .on_press(move |_s: &mut AppState, tx: &mut Tx| {
            tx.copy_formats(rune::ClipboardOffer::new().text(value.clone()));
        })
        .child(text(display).font(TextStyle::new(10.0, 500.0)).color(srgba(0xffffff, 0.82))))
}

fn obs_guide_row(s: &AppState) -> El {
    let mut guide = col().key("integration_obs_guide")
        .w_full()
        .padding(10.0)
        .gap(4.0)
        .child(text(tr(s, "options.obsBrowserSourceGuideTitle")).font(label_style()).color(srgba(0xffffff, 0.85)));
    for step in 1..=6 {
        guide = guide.child(
            text(format!("{step}. {}", tr(s, &format!("options.obsBrowserSourceGuideStep{step}"))))
                .font(TextStyle::new(11.0, 400.0))
                .color(srgba(0xffffff, 0.48))
                .max_w(690.0),
        );
    }
    guide
}

fn integration_page(s: &AppState) -> El {
    let scrobble = s.settings.playback.netease_scrobble_enabled;
    let mut page = col().key("settings_page_integration")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(toggle_row(s, "integration_netease_scrobble", "options.neteaseScrobble", scrobble, |s, _| {
            let next = !s.settings.playback.netease_scrobble_enabled;
            s.set_netease_scrobble(next);
        }))
        .child(toggle_row(s, "integration_obs_browser_source", "options.obsBrowserSource", s.settings.obs.browser_source_enabled, |s, _| {
            let next = !s.settings.obs.browser_source_enabled;
            s.set_obs_browser_source(next);
        }));

    if s.settings.obs.browser_source_enabled {
        let status = s.obs_host.server().map(|server| server.status());
        let url = status.as_ref().and_then(|status| status.url.clone()).unwrap_or_else(|| "http://127.0.0.1".to_owned());
        let client_count = status.as_ref().map_or(0, |status| status.client_count);
        let regenerate_label = s.i18n.t("options.regenerateObsBrowserSourceToken").to_string();
        page = page
            .child(setting_row(
                s,
                "integration_obs_address",
                "options.obsBrowserSourceAddress",
                row()
                    .gap(6.0)
                    .child(copy_value_chip("integration_obs_copy_url", url))
                    .child(choice_chip(
                        "integration_obs_regenerate_token".into(),
                        &regenerate_label,
                        false,
                        |s: &mut AppState, _tx: &mut Tx| s.regenerate_obs_browser_source_token(),
                    )),
            ))
            .child(setting_row(
                s,
                "integration_obs_clients",
                "options.obsBrowserSourceClients",
                text(client_count.to_string())
                    .font(TextStyle::new(12.0, 600.0))
                    .color(if client_count > 0 { srgba(0x4ade80, 0.95) } else { srgba(0xffffff, 0.55) }),
            ))
            .child(toggle_row(
                s,
                "integration_obs_keep_animation",
                "options.obsKeepMainWindowAnimation",
                s.settings.stage.obs_keep_main_window_animation,
                |s, _| {
                    let next = !s.settings.stage.obs_keep_main_window_animation;
                    s.settings.stage.set_obs_keep_main_window_animation(next);
                    s.settings.save_stage();
                },
            ))
            .child(obs_guide_row(s));
    }
    let discord_status = if !s.settings.presence.discord_enabled {
        s.i18n.t("options.discordPresenceDisabled").to_owned()
    } else if folia_presence::discord::client_id().is_none() {
        "Discord client id unavailable".to_owned()
    } else if crate::presence_host::snapshot()["running"].as_bool() == Some(true) {
        "Enabled".to_owned()
    } else {
        "Waiting for Discord".to_owned()
    };
    page = page
        .child(toggle_row(s, "integration_discord_enabled", "options.discordRichPresence", s.settings.presence.discord_enabled, |s, _| {
            let next = !s.settings.presence.discord_enabled;
            s.set_discord_presence_enabled(next);
        }))
        .child(toggle_row(s, "integration_discord_when_paused", "When paused", s.settings.presence.discord_when_paused, |s, _| {
            let next = !s.settings.presence.discord_when_paused;
            s.set_discord_presence_when_paused(next);
        }))
        .child(toggle_row(s, "integration_discord_buttons", "Show source buttons", s.settings.presence.discord_buttons, |s, _| {
            let next = !s.settings.presence.discord_buttons;
            s.set_discord_presence_buttons(next);
        }))
        .child(setting_row(
            s,
            "integration_discord_status",
            "Discord status",
            text(discord_status).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.68)),
        ));
    page
}

/// Upstream ModCostLines: the cost section of the runtime tab. `describe_mod_cost` reduces
/// the runtime registries' instrumentation; the lines render upstream's copy verbatim, the
/// slow marks beside the lines they convict.
fn mod_cost_lines(s: &AppState, mod_id: &str) -> Option<El> {
    let inputs = s.mods.as_ref().and_then(|mods| mods.cost_inputs(mod_id))?;
    let cost = folia_mods::describe_mod_cost(
        inputs.get("start"),
        inputs.get("stats"),
        &inputs["issues"].as_array().cloned().unwrap_or_default(),
        inputs.get("main"),
    );
    // A mod without a client running in this window has no start and nothing to speak of.
    let start = cost.get("start").filter(|value| !value.is_null())?;
    let ink = srgba(0xffffff, 0.75);
    let slow_fg = srgba(0xfcd34d, 1.0);
    let mut lines = col().gap(4.0);
    lines = lines.child(mod_detail_heading(s.i18n.t("mods.view.costTitle").to_owned()));
    let slow_word = s.i18n.t("mods.view.costSlow").to_owned();
    let line = |text_value: String, slow: bool, slow_word: &str| {
        let mut row = row().gap(6.0).items_center();
        row = row.child(text(text_value).font(TextStyle::new(11.0, 400.0)).color(ink).max_w(460.0));
        if slow {
            row = row.child(text(slow_word.to_owned()).font(TextStyle::new(10.0, 500.0)).color(slow_fg));
        }
        row
    };
    let state = start.get("state").and_then(serde_json::Value::as_str).unwrap_or("");
    let start_text = match state {
        "failed" => s.i18n.t("mods.view.costStartFailed").to_owned(),
        "starting" => {
            if start.get("late").and_then(serde_json::Value::as_bool) == Some(true) {
                s.i18n.format("mods.view.costStartLate", &[("seconds", "5")])
            } else {
                s.i18n.t("mods.view.costStartPending").to_owned()
            }
        }
        _ => {
            let ms = start.get("ms").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            if ms < 10.0 {
                s.i18n.t("mods.view.costStartQuick").to_owned()
            } else {
                s.i18n.format("mods.view.costStart", &[("seconds", &format!("{:.2}", ms / 1000.0))])
            }
        }
    };
    let slow_start = cost["slowStart"].as_bool() == Some(true);
    lines = lines.child(line(start_text, slow_start, &slow_word));
    let running_ms = cost["runningMs"].as_f64();
    let running_text = match running_ms {
        None => s.i18n.t("mods.view.costRunningNone").to_owned(),
        Some(ms) if ms < 0.1 => s.i18n.t("mods.view.costRunningQuick").to_owned(),
        Some(ms) => s.i18n.format("mods.view.costRunning", &[("ms", &format!("{ms:.1}"))]),
    };
    lines = lines.child(line(running_text, cost["slowRunning"].as_bool() == Some(true), &slow_word));
    if let Some(main) = cost.get("main").filter(|value| !value.is_null()) {
        let total = main["totalMs"].as_f64().unwrap_or(0.0);
        let longest = main["longestMs"].as_f64().unwrap_or(0.0);
        let main_text = s.i18n.format("mods.view.costMain", &[("total", &format!("{total:.1}")), ("longest", &format!("{longest:.1}"))]);
        lines = lines.child(line(main_text, cost["slowMain"].as_bool() == Some(true), &slow_word));
    }
    let failures = cost["failures"].as_f64().unwrap_or(0.0);
    let places = cost["failurePlaces"].as_u64().unwrap_or(0);
    let failure_text = if failures == 0.0 {
        s.i18n.t("mods.view.costNoFailures").to_owned()
    } else {
        s.i18n.format("mods.view.costFailures", &[("count", &format!("{}", failures as u64)), ("places", &places.to_string())])
    };
    lines = lines.child(line(failure_text, false, &slow_word));
    Some(lines)
}

fn mod_status(s: &AppState, summary: &crate::mod_runtime::ModSummary) -> String {
    if summary.active {
        s.i18n.t("mods.view.statusActive").to_owned()
    } else if summary.trust_stale {
        s.i18n.t("mods.view.statusTrustStale").to_owned()
    } else if summary.community_blocked {
        s.i18n.t("mods.view.statusCommunityOff").to_owned()
    } else if summary.enabled {
        s.i18n.t("mods.view.statusEnabled").to_owned()
    } else {
        s.i18n.t("mods.view.statusDisabled").to_owned()
    }
}

fn mod_detail_line(content: String) -> El {
    text(content).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)).max_w(500.0)
}

fn mod_detail_heading(content: String) -> El {
    text(content).font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.62)).max_w(500.0)
}

fn override_notice_parts(summary: &crate::mod_runtime::ModSummary) -> Option<(String, String, bool)> {
    let version = summary
        .alternate
        .as_ref()
        .map(|alternate| alternate.version.clone())
        .or_else(|| summary.version.clone())
        .unwrap_or_else(|| "?".to_owned());
    if summary.pending_override.is_some() {
        return Some(("sourcesSettings.notice_override-unconfirmed".to_owned(), version, true));
    }
    summary
        .alternate
        .as_ref()
        .and_then(|alternate| alternate.reason.as_ref())
        .map(|reason| (format!("sourcesSettings.notice_{reason}"), version, false))
}

fn override_confirmation_details(s: &AppState, summary: &crate::mod_runtime::ModSummary, pending: &crate::mod_runtime::ModOverrideConfirmation) -> El {
    let mut details = col().gap(4.0).pt(4.0);
    details = details.child(mod_detail_heading(s.i18n.t("mods.confirm.overrideTitle").to_owned()));
    details = details.child(mod_detail_line(s.i18n.format(
        "mods.confirm.overrideMessage",
        &[
            ("name", summary.name.as_str()),
            ("id", pending.mod_id.as_str()),
            ("version", pending.version.as_str()),
            ("builtinVersion", pending.builtin_version.as_deref().unwrap_or("-")),
        ],
    )));
    details = details.child(mod_detail_line(s.i18n.t("mods.confirm.overrideDetail").to_owned()));
    if let Some(key) = &pending.signature_key {
        details = details.child(mod_detail_line(s.i18n.format("mods.confirm.overrideSignature", &[("key", key)])));
    }
    details = details.child(mod_detail_line(s.i18n.format("mods.view.location", &[("path", &pending.dir_path.display().to_string())])));
    details = details.child(mod_detail_line(s.i18n.format("mods.view.digest", &[("digest", &folia_mods::short_digest(&pending.digest))])));
    details = details.child(mod_detail_line(s.i18n.t("mods.confirm.overrideRebind").to_owned()));
    let cancel_label = s.i18n.t("mods.confirm.cancel").to_owned();
    let confirm_label = s.i18n.t("mods.confirm.overrideConfirm").to_owned();
    details.child(
        row()
            .gap(8.0)
            .child(url_action_button(format!("mod_override_decline_{}", pending.mod_id), &cancel_label, false, true, |st, _tx| {
                st.mod_override_confirm_cancel();
            }))
            .child(url_action_button(format!("mod_override_accept_{}", pending.mod_id), &confirm_label, true, true, |st, _tx| {
                st.mod_override_confirm_accept();
            })),
    )
}

fn mod_command_value(s: &AppState, command: &crate::mod_runtime::ModCommandSummary, key: &str) -> serde_json::Value {
    let stored = s
        .mod_command_values
        .get(&command.id)
        .map(|values| serde_json::Value::Object(values.clone().into_iter().collect()))
        .unwrap_or(serde_json::Value::Null);
    let merged = folia_mods::merge_folium_param_values(&command.params, Some(&stored));
    merged.get(key).cloned().unwrap_or(serde_json::Value::Null)
}

fn mod_command_param_field(s: &AppState, command: &crate::mod_runtime::ModCommandSummary, param: &serde_json::Value) -> Option<El> {
    let key = param.get("key").and_then(serde_json::Value::as_str)?.to_owned();
    let type_ = param.get("type").and_then(serde_json::Value::as_str).unwrap_or_default();
    let language = s.i18n.language().code();
    let label = folia_mods::resolve_folium_label(param.get("label"), language, &key);
    let value = mod_command_value(s, command, &key);
    let command_id = command.id.clone();
    let field_key = format!("mod_command_{}_{key}", command.id.replace(':', "_"));
    match type_ {
        "boolean" => {
            let on = value.as_bool().unwrap_or(false);
            let toggle_label = if on { s.i18n.t("mods.enabled").to_owned() } else { s.i18n.t("mods.disabled").to_owned() };
            let param_key = key.clone();
            Some(
                row().key(field_key.clone()).w_full().items_center().gap(8.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(el().grow(1.0))
                    .child(choice_chip(format!("{field_key}_toggle"), &toggle_label, on, move |st, _tx| {
                        st.mod_command_set_value(&command_id, &param_key, serde_json::json!(!on));
                    })),
            )
        }
        "number" => {
            let min = param.get("min").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let max = param.get("max").and_then(serde_json::Value::as_f64).unwrap_or(100.0);
            let step = folia_mods::resolve_folium_param_step(param);
            let number = value.as_f64().unwrap_or(min);
            let param_key = key.clone();
            let command_for_slide = command_id.clone();
            let command_for_release = command_id.clone();
            let key_for_slide = param_key.clone();
            Some(
                col().key(field_key.clone()).w_full().gap(3.0)
                    .child(
                        row().w_full().items_center()
                            .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                            .child(el().grow(1.0))
                            .child(text(folia_mods::format_folium_param_number(number)).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42))),
                    )
                    .child(
                        el().w_full().h(22.0).child(crate::widgets::slider(
                            format!("{field_key}_slider"),
                            min as f32,
                            max as f32,
                            Some(step as f32),
                            number as f32,
                            crate::widgets::SliderStyle::default(),
                            move |st: &mut AppState, next: f32, _tx: &mut Tx| {
                                st.mod_command_set_value(&command_for_slide, &key_for_slide, serde_json::json!(next as f64));
                            },
                            move |st: &mut AppState, next: f32, _tx: &mut Tx| {
                                st.mod_command_set_value(&command_for_release, &param_key, serde_json::json!(next as f64));
                            },
                        )),
                    ),
            )
        }
        "select" => {
            let current = folia_mods::resolve_folium_select_display_value(param, &value);
            let mut chips = Vec::new();
            for option in param.get("options").and_then(serde_json::Value::as_array).into_iter().flatten() {
                let Some(option_value) = option.get("value").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
                let option_label = folia_mods::resolve_folium_label(option.get("label"), language, &option_value);
                let selected = option_value == current;
                let command_for_option = command_id.clone();
                let param_key = key.clone();
                let option_key = option_value.clone();
                chips.push(choice_chip(
                    format!("{field_key}_option_{option_value}"),
                    &option_label,
                    selected,
                    move |st, _tx| st.mod_command_set_value(&command_for_option, &param_key, serde_json::json!(option_key)),
                ));
            }
            Some(
                col().key(field_key.clone()).w_full().gap(3.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(chips_row(&format!("{field_key}_options"), chips)),
            )
        }
        "text" | "color" => {
            let edit_key = format!("{}:{key}", command.token);
            let edit_state = s.mod_command_text_edits.get(&edit_key).cloned().unwrap_or_else(|| rune::TextEdit::new(value.as_str().unwrap_or_default().to_owned()));
            let edit_key_for_edit = edit_key.clone();
            let edit_key_for_change = edit_key.clone();
            let command_for_change = command_id.clone();
            let param_key = key.clone();
            let input = rune::text_input(&edit_state, TextStyle::new(11.5, 400.0))
                .key(format!("{field_key}_input"))
                .single_line()
                .w(170.0)
                .padding(5.0)
                .radius(6.0)
                .fill(srgba(0xffffff, 0.07))
                .color(srgba(0xffffff, 0.92))
                .on_edit(move |st: &mut AppState| {
                    st.mod_command_text_edits.entry(edit_key_for_edit.clone()).or_insert_with(|| rune::TextEdit::new(String::new()));
                    st.mod_command_text_edits.get_mut(&edit_key_for_edit).unwrap()
                })
                .on_input_change(move |st: &mut AppState, _tx: &mut Tx| {
                    let text_value = st.mod_command_text_edits.get(&edit_key_for_change).map(|edit| edit.text.clone()).unwrap_or_default();
                    st.mod_command_set_value(&command_for_change, &param_key, serde_json::json!(text_value));
                });
            Some(
                row().key(field_key).w_full().items_center().gap(8.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(el().grow(1.0))
                    .child(input),
            )
        }
        _ => None,
    }
}

fn mod_settings_param_field(s: &AppState, section: &crate::mod_runtime::ModSettingsSectionSummary, param: &serde_json::Value) -> Option<El> {
    let key = param.get("key").and_then(serde_json::Value::as_str)?.to_owned();
    let type_ = param.get("type").and_then(serde_json::Value::as_str).unwrap_or_default();
    let language = s.i18n.language().code();
    let label = folia_mods::resolve_folium_label(param.get("label"), language, &key);
    let host_values = s.mods.as_ref().and_then(|mods| mods.snapshot().settings_values.get(&section.id)).cloned().unwrap_or(serde_json::Value::Null);
    let value = host_values.get(&key).cloned().unwrap_or_else(|| folia_mods::resolve_folium_param_default(param));
    let command_id = section.id.clone();
    let field_key = format!("mod_setting_{}_{key}", section.id.replace(':', "_"));
    match type_ {
        "boolean" => {
            let on = value.as_bool().unwrap_or(false);
            let toggle_label = if on { s.i18n.t("mods.enabled").to_owned() } else { s.i18n.t("mods.disabled").to_owned() };
            let param_key = key.clone();
            Some(
                row().key(field_key.clone()).w_full().items_center().gap(8.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(el().grow(1.0))
                    .child(choice_chip(format!("{field_key}_toggle"), &toggle_label, on, move |st, _tx| {
                        st.mod_setting_set_value(&command_id, &param_key, serde_json::json!(!on));
                    })),
            )
        }
        "number" => {
            let min = param.get("min").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let max = param.get("max").and_then(serde_json::Value::as_f64).unwrap_or(100.0);
            let step = folia_mods::resolve_folium_param_step(param);
            let number = value.as_f64().unwrap_or(min);
            let param_key = key.clone();
            let command_for_slide = command_id.clone();
            let command_for_release = command_id.clone();
            let key_for_slide = param_key.clone();
            Some(
                col().key(field_key.clone()).w_full().gap(3.0)
                    .child(
                        row().w_full().items_center()
                            .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                            .child(el().grow(1.0))
                            .child(text(folia_mods::format_folium_param_number(number)).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42))),
                    )
                    .child(
                        el().w_full().h(22.0).child(crate::widgets::slider(
                            format!("{field_key}_slider"),
                            min as f32,
                            max as f32,
                            Some(step as f32),
                            number as f32,
                            crate::widgets::SliderStyle::default(),
                            move |st: &mut AppState, next: f32, _tx: &mut Tx| {
                                st.mod_setting_set_value(&command_for_slide, &key_for_slide, serde_json::json!(next as f64));
                            },
                            move |st: &mut AppState, next: f32, _tx: &mut Tx| {
                                st.mod_setting_set_value(&command_for_release, &param_key, serde_json::json!(next as f64));
                            },
                        )),
                    ),
            )
        }
        "select" => {
            let current = folia_mods::resolve_folium_select_display_value(param, &value);
            let mut chips = Vec::new();
            for option in param.get("options").and_then(serde_json::Value::as_array).into_iter().flatten() {
                let Some(option_value) = option.get("value").and_then(serde_json::Value::as_str).map(str::to_owned) else { continue };
                let option_label = folia_mods::resolve_folium_label(option.get("label"), language, &option_value);
                let selected = option_value == current;
                let command_for_option = command_id.clone();
                let param_key = key.clone();
                let option_key = option_value.clone();
                chips.push(choice_chip(
                    format!("{field_key}_option_{option_value}"),
                    &option_label,
                    selected,
                    move |st, _tx| st.mod_setting_set_value(&command_for_option, &param_key, serde_json::json!(option_key)),
                ));
            }
            Some(
                col().key(field_key.clone()).w_full().gap(3.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(chips_row(&format!("{field_key}_options"), chips)),
            )
        }
        "text" | "color" => {
            let edit_key = format!("{}:{key}", section.token);
            let edit_state = s.mod_command_text_edits.get(&edit_key).cloned().unwrap_or_else(|| rune::TextEdit::new(value.as_str().unwrap_or_default().to_owned()));
            let edit_key_for_edit = edit_key.clone();
            let edit_key_for_change = edit_key.clone();
            let command_for_change = command_id.clone();
            let param_key = key.clone();
            let input = rune::text_input(&edit_state, TextStyle::new(11.5, 400.0))
                .key(format!("{field_key}_input"))
                .single_line()
                .w(170.0)
                .padding(5.0)
                .radius(6.0)
                .fill(srgba(0xffffff, 0.07))
                .color(srgba(0xffffff, 0.92))
                .on_edit(move |st: &mut AppState| {
                    st.mod_command_text_edits.entry(edit_key_for_edit.clone()).or_insert_with(|| rune::TextEdit::new(String::new()));
                    st.mod_command_text_edits.get_mut(&edit_key_for_edit).unwrap()
                })
                .on_input_change(move |st: &mut AppState, _tx: &mut Tx| {
                    let text_value = st.mod_command_text_edits.get(&edit_key_for_change).map(|edit| edit.text.clone()).unwrap_or_default();
                    st.mod_setting_set_value(&command_for_change, &param_key, serde_json::json!(text_value));
                });
            Some(
                row().key(field_key).w_full().items_center().gap(8.0)
                    .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                    .child(el().grow(1.0))
                    .child(input),
            )
        }
        _ => None,
    }
}

pub(crate) fn mod_command_card(s: &AppState, command: &crate::mod_runtime::ModCommandSummary) -> El {
    let language = s.i18n.language().code();
    let fallback = command.id.rsplit_once(':').map(|(_, name)| name).unwrap_or(&command.id);
    let title = folia_mods::resolve_folium_label(Some(&command.label), language, fallback);
    let description = folia_mods::resolve_folium_label(Some(&command.description), language, "");
    let state = s.mods.as_ref().and_then(|mods| mods.snapshot().command_states.get(&command.id));
    let running = state.is_some_and(|state| state.running);
    let command_id = command.id.clone();
    let params = command.params.clone();
    let run_label = if running { s.i18n.t("mods.running").to_owned() } else { s.i18n.t("mods.runCommand").to_owned() };
    let mut card = col()
        .key(format!("mod_command_card_{}", command.id.replace(':', "_")))
        .w_full()
        .gap(5.0)
        .padding(8.0)
        .radius(8.0)
        .fill(srgba(0xffffff, 0.045))
        .child(
            row().w_full().items_center().gap(8.0)
                .child(
                    col().gap(2.0)
                        .child(text(title).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.84)))
                        .child(if description.is_empty() { el() } else { text(description).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.45)).into() }),
                )
                .child(el().grow(1.0))
                .child(url_action_button(format!("mod_command_run_{}", command.id.replace(':', "_")), &run_label, false, !running, move |st, _tx| {
                    st.mod_command_run(&command_id, &params);
                })),
        );
    for param in &command.params {
        if let Some(field) = mod_command_param_field(s, command, param) {
            card = card.child(field);
        }
    }
    if let Some(state) = state {
        if let Some(error) = &state.last_error {
            card = card.child(text(error.clone()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xff756d, 0.9)));
        } else if let Some(result) = &state.last_result {
            if let Some(summary) = result.get("summary").and_then(serde_json::Value::as_str).filter(|summary| !summary.is_empty()) {
                card = card.child(text(summary.to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0x5ee1a1, 0.9)));
            }
            for warning in result.get("warnings").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(serde_json::Value::as_str) {
                card = card.child(text(warning.to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffc861, 0.9)));
            }
        }
    }
    card
}


fn mod_secret_field(s: &AppState, section: &crate::mod_runtime::ModSettingsSectionSummary, param: &serde_json::Value) -> Option<El> {
    let key = param.get("key").and_then(serde_json::Value::as_str)?.to_owned();
    let language = s.i18n.language().code();
    let label = folia_mods::resolve_folium_label(param.get("label"), language, &key);
    let stored_key = format!("{}:{key}", section.mod_id);
    let is_set = s.mods.as_ref().and_then(|mods| mods.snapshot().secret_stored.get(&stored_key)).copied().unwrap_or(false);
    let edit_key = format!("secret:{}:{key}", section.mod_id);
    let edit_state = s.mod_command_text_edits.get(&edit_key).cloned().unwrap_or_else(|| rune::TextEdit::new(String::new()));
    let edit_key_for_edit = edit_key.clone();
    let input = rune::text_input(&edit_state, TextStyle::new(11.5, 400.0))
        .key(format!("mod_secret_input_{}_{key}", section.id.replace(':', "_")))
        .single_line()
        .secure()
        .w(170.0)
        .padding(5.0)
        .radius(6.0)
        .fill(srgba(0xffffff, 0.07))
        .color(srgba(0xffffff, 0.92))
        .placeholder(if is_set { s.i18n.t("mods.secretReplacePlaceholder").to_owned() } else { s.i18n.t("mods.secretPlaceholder").to_owned() }, srgba(0xffffff, 0.32))
        .on_edit(move |st: &mut AppState| {
            st.mod_command_text_edits.entry(edit_key_for_edit.clone()).or_insert_with(|| rune::TextEdit::new(String::new()));
            st.mod_command_text_edits.get_mut(&edit_key_for_edit).unwrap()
        });
    let mod_for_save = section.mod_id.clone();
    let key_for_save = key.clone();
    let edit_key_for_save = edit_key.clone();
    let mod_for_clear = section.mod_id.clone();
    let key_for_clear = key.clone();
    let draft_nonempty = !edit_state.text.trim().is_empty();
    let status = if is_set { s.i18n.t("mods.secretSet").to_owned() } else { s.i18n.t("mods.secretUnset").to_owned() };
    let mut row_el = row()
        .key(format!("mod_secret_{}_{key}", section.id.replace(':', "_")))
        .w_full()
        .items_center()
        .gap(8.0)
        .child(
            col().gap(1.0)
                .child(text(label).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.58)))
                .child(text(status).font(TextStyle::new(10.0, 400.0)).color(srgba(0xffffff, 0.38))),
        )
        .child(el().grow(1.0))
        .child(input)
        .child(url_action_button(
            format!("mod_secret_save_{}_{key}", section.id.replace(':', "_")),
            s.i18n.t("mods.secretSave"),
            false,
            draft_nonempty,
            move |st, _tx| {
                let draft = st.mod_command_text_edits.get(&edit_key_for_save).map(|edit| edit.text.trim().to_owned()).unwrap_or_default();
                if !draft.is_empty() && st.mod_secret_set_value(&mod_for_save, &key_for_save, Some(draft)) {
                    st.mod_command_text_edits.insert(edit_key_for_save.clone(), rune::TextEdit::new(String::new()));
                }
            },
        ));
    if is_set {
        row_el = row_el.child(url_action_button(
            format!("mod_secret_clear_{}_{key}", section.id.replace(':', "_")),
            s.i18n.t("mods.secretClear"),
            false,
            true,
            move |st, _tx| {
                let _ = st.mod_secret_set_value(&mod_for_clear, &key_for_clear, None);
            },
        ));
    }
    Some(row_el)
}

fn mod_settings_section_card(s: &AppState, section: &crate::mod_runtime::ModSettingsSectionSummary) -> El {
    let language = s.i18n.language().code();
    let fallback = section.id.rsplit_once(':').map(|(_, name)| name).unwrap_or(&section.id);
    let title = folia_mods::resolve_folium_label(Some(&section.label), language, fallback);
    let description = folia_mods::resolve_folium_label(Some(&section.description), language, "");
    let section_id = section.id.clone();
    let has_plain_fields = section.settings.iter().any(|param| param.get("type").and_then(serde_json::Value::as_str) != Some("secret"));
    let mut card = col()
        .key(format!("mod_settings_card_{}", section.id.replace(':', "_")))
        .w_full()
        .gap(5.0)
        .padding(8.0)
        .radius(8.0)
        .fill(srgba(0xffffff, 0.045))
        .child(
            col().w_full().gap(2.0)
                .child(text(title).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.84)))
                .child(if description.is_empty() { el() } else { text(description).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.45)).into() }),
        );
    for param in &section.settings {
        if param.get("type").and_then(serde_json::Value::as_str) == Some("secret") {
            if let Some(field) = mod_secret_field(s, section, param) {
                card = card.child(field);
            }
            continue;
        }
        if let Some(field) = mod_settings_param_field(s, section, param) {
            card = card.child(field);
        }
    }
    if has_plain_fields {
        card = card.child(url_action_button(
            format!("mod_settings_reset_{}", section.id.replace(':', "_")),
            s.i18n.t("mods.settingsReset"),
            false,
            true,
            move |st, _tx| st.mod_setting_reset(&section_id),
        ));
    }
    card
}

fn mod_settings_surface(s: &AppState, summary: &crate::mod_runtime::ModSummary) -> Option<El> {
    if !summary.active {
        return None;
    }
    let sections: Vec<_> = s
        .mods
        .as_ref()?
        .snapshot()
        .settings_sections
        .iter()
        .filter(|section| section.mod_id == summary.id)
        .collect();
    if sections.is_empty() {
        return None;
    }
    let mut out = col().key(format!("mod_settings_{}", summary.id)).w_full().gap(5.0);
    for section in sections {
        out = out.child(mod_settings_section_card(s, section));
    }
    Some(out)
}

fn mod_commands_surface(s: &AppState, summary: &crate::mod_runtime::ModSummary) -> Option<El> {
    if !summary.active {
        return None;
    }
    let commands: Vec<_> = s
        .mods
        .as_ref()?
        .snapshot()
        .commands
        .iter()
        .filter(|command| command.mod_id == summary.id)
        .collect();
    if commands.is_empty() {
        return None;
    }
    let mut out = col().key(format!("mod_commands_{}", summary.id)).w_full().gap(5.0);
    for command in commands {
        out = out.child(mod_command_card(s, command));
    }
    Some(out)
}


/// Upstream ModDetailSections `platformGrantsOf`: the platforms the mod may call as the
/// user through experimental platform.raw (`platform.<id>.read` / `.write`).
fn platform_grants_of(permissions: &[String], access: &str) -> Vec<String> {
    permissions
        .iter()
        .filter_map(|permission| {
            let rest = permission.strip_prefix("platform.")?;
            let (platform, kind) = rest.rsplit_once('.')?;
            if kind == access { Some(platform.to_owned()) } else { None }
        })
        .collect()
}

/// Upstream `PERMISSION_HINTS`: the permissions whose meaning gets a sentence of its own,
/// in upstream order.
const PERMISSION_HINTS: [(&str, &str); 9] = [
    ("playback.queue", "queueReplaceHint"),
    ("equalizer.control", "equalizerControlHint"),
    ("visualizer.renderQuality", "renderQualityHint"),
    ("visualizer.mode", "visualizerModeHint"),
    ("visualizer.tuning", "visualizerTuningHint"),
    ("visualizer.beatEffects", "visualizerBeatEffectsHint"),
    ("visualizer.background", "visualizerBackgroundHint"),
    ("visualizer.animationIntensity", "visualizerAnimationIntensityHint"),
    ("theme.write", "themeWriteHint"),
];

/// One permission row in upstream shape: the human sentence first, the machine id after it
/// in small monospace — upstream falls back to the raw id when no sentence exists.
pub(crate) fn mod_permission_lines(s: &AppState, permissions: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    for permission in permissions {
        let key = format!("mods.view.permissions.{}", permission.replace('.', "_"));
        let human = s.i18n.t(&key).to_owned();
        let label = if human == key { permission.clone() } else { human };
        lines.push(format!("{label}  ·  {permission}"));
    }
    lines
}

/// The hint sentences and platform grant lines that follow the list, upstream order.
fn mod_permission_hint_lines(s: &AppState, permissions: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    for (permission, hint_key) in PERMISSION_HINTS {
        if permissions.iter().any(|held| held == permission) {
            lines.push(s.i18n.t(&format!("mods.view.hints.{hint_key}")).to_owned());
        }
    }
    let read_platforms = platform_grants_of(permissions, "read");
    let write_platforms = platform_grants_of(permissions, "write");
    if !read_platforms.is_empty() {
        let mut line = s.i18n.format("mods.view.hints.platformReadHint", &[("platforms", &read_platforms.join(" / "))]);
        if !write_platforms.is_empty() {
            line.push(' ');
            line.push_str(&s.i18n.format("mods.view.hints.platformWriteHint", &[("platforms", &write_platforms.join(" / "))]));
        }
        lines.push(line);
    }
    lines
}

fn mod_details(s: &AppState, summary: &crate::mod_runtime::ModSummary) -> El {
    let mut details = col().gap(4.0).pt(4.0);
    // Upstream ModDetailPane's tab strip, applied to the installed row: the action prompts
    // (enable/override/range/uninstall confirmations and alert notices) stay always visible as
    // upstream keeps them in the header area; the informational sections split into tabs.
    let tab = match s.mod_detail_tab.as_str() {
        "settings" | "runtime" | "version" => s.mod_detail_tab.clone(),
        _ => "permissions".to_owned(),
    };
    let in_version = tab == "version";
    let in_permissions = tab == "permissions";
    let in_settings = tab == "settings";
    let in_runtime = tab == "runtime";
    let mut strip = row().gap(6.0);
    for (tab_id, key) in [
        ("permissions", "mods.view.tabPermissions"),
        ("settings", "mods.view.tabSettings"),
        ("runtime", "mods.view.tabRuntime"),
        ("version", "mods.view.tabVersion"),
    ] {
        let picked = tab_id.to_owned();
        let active = tab == tab_id;
        strip = strip.child(choice_chip(format!("mod_tab_{}_{tab_id}", summary.id), s.i18n.t(key), active, move |st, _tx| {
            st.mod_detail_tab_set(&picked);
        }));
    }
    details = details.child(strip);
    if in_version {
        let mut meta = Vec::new();
        if let Some(author) = &summary.author {
            meta.push(s.i18n.format("mods.view.author", &[("author", author)]));
        }
        meta.push(s.i18n.format("mods.view.tier", &[("tier", &format!("{:?}", summary.tier).to_lowercase())]));
        if let Some(order) = summary.load_order {
            meta.push(s.i18n.format("mods.view.loadOrder", &[("order", &(order + 1).to_string())]));
        }
        details = details.child(mod_detail_line(meta.join(" · ")));

        let signature = match (summary.signature_status.as_deref(), &summary.signature_key) {
            (Some("verified"), Some(key)) => s.i18n.format("mods.view.signatureVerified", &[("key", key)]),
            (Some("beta"), Some(key)) => s.i18n.format("mods.view.signatureBeta", &[("key", key)]),
            (Some("invalid"), _) => s.i18n.t("mods.view.signatureInvalid").to_owned(),
            (Some("unsigned"), _) => s.i18n.t("mods.view.signatureUnsigned").to_owned(),
            (Some(status), _) => status.to_owned(),
            (None, _) => s.i18n.t("mods.view.signatureBuiltin").to_owned(),
        };
        details = details.child(mod_detail_line(signature));
        if let Some(digest) = &summary.digest {
            details = details.child(mod_detail_line(s.i18n.format("mods.view.digest", &[("digest", &folia_mods::short_digest(digest))])));
        } else if let Some(error) = &summary.digest_error {
            details = details.child(mod_detail_line(s.i18n.format("mods.view.digestError", &[("error", error)])));
        }
        details = details.child(mod_detail_line(s.i18n.format("mods.view.location", &[("path", &summary.dir_path.display().to_string())])));


    }
        if in_permissions {
    details = details.child(mod_detail_heading(s.i18n.t("mods.view.permissionsHeading").to_owned()));
        if summary.permissions.is_empty() {
            details = details.child(mod_detail_line(s.i18n.t("mods.view.noPermissions").to_owned()));
        } else {
            // Upstream ModPermissionsSection: human sentence with the machine id after it, then
            // the hint sentences of the dangerous permissions and the platform.raw grant lines.
            for line in mod_permission_lines(s, &summary.permissions) {
                details = details.child(mod_detail_line(format!("• {line}")));
            }
            if summary.has_main {
                details = details.child(mod_detail_line(s.i18n.t("mods.view.hints.hasMain").to_owned()));
            }
            for line in mod_permission_hint_lines(s, &summary.permissions) {
                details = details.child(mod_detail_line(line));
            }
        }

    }
    if in_version {
        if !summary.experimental.is_empty() {
            details = details.child(mod_detail_heading(s.i18n.t("mods.view.experimentalHeading").to_owned()));
            details = details.child(mod_detail_line(summary.experimental.join(", ")));
        }
        if !summary.embed_origins.is_empty() {
            details = details.child(mod_detail_heading(s.i18n.t("mods.view.embedHeading").to_owned()));
            details = details.child(mod_detail_line(summary.embed_origins.join(", ")));
        }
        if let Some(folia) = &summary.folia {
            details = details.child(mod_detail_line(s.i18n.format("mods.view.foliaRange", &[("range", folia)])));
        }

    }
    if in_settings {
        if !summary.sources.is_empty() {
            details = details.child(mod_detail_heading(s.i18n.t("mods.view.sourcesHeading").to_owned()));
            details = details.child(mod_detail_line(s.i18n.t("mods.view.sourceSwitchHint").to_owned()));
            for source in &summary.sources {
                details = details.child(mod_detail_line(format!("{} · {}", source.name, source.id)));
                let mut chips = Vec::new();
                let can_match = source.can_match_only;
                for (state, key) in [("enabled", "sourcesSettings.stateEnabled"), ("matching", "sourcesSettings.stateMatching"), ("disabled", "sourcesSettings.stateDisabled")] {
                    if state == "matching" && !can_match {
                        continue;
                    }
                    let source_id = source.id.clone();
                    let state = state.to_owned();
                    chips.push(choice_chip(
                        format!("mod_source_{}_{}", source.id, state),
                        s.i18n.t(key),
                        source.state == state,
                        move |st, _tx| st.mod_set_source_state(&source_id, &state),
                    ));
                }
                details = details.child(chips_row("mod_source_state_chips", chips));
            }
        }

    }
    if let Some((key, version, actionable)) = override_notice_parts(summary) {
        details = details.child(mod_detail_line(s.i18n.format(&key, &[("version", &version), ("mod", &summary.name)])));
        if actionable {
            let mod_id = summary.id.clone();
            let label = s.i18n.t("sourcesSettings.actionConfirmOverride").to_owned();
            details = details.child(url_action_button(format!("mod_override_confirm_{}", summary.id), &label, true, true, move |st, _tx| {
                st.mod_confirm_override(&mod_id);
            }));
        }
    }
    if let Some(pending) = s.mods.as_ref().and_then(|mods| mods.snapshot().pending_override_confirm.clone())
        && pending.mod_id == summary.id
    {
        details = details.child(override_confirmation_details(s, summary, &pending));
    }
    if summary.tier == folia_mods::ModTier::Override {
        details = details.child(mod_detail_line(s.i18n.format(
            "sourcesSettings.notice_override-running",
            &[("mod", &summary.name), ("version", summary.version.as_deref().unwrap_or("?"))],
        )));
    }
    if let Some(other) = &summary.shadowed_by {
        details = details.child(mod_detail_line(s.i18n.format("sourcesSettings.notice_shadowed", &[("mod", &summary.name), ("other", other)])));
    }
    if in_settings {
        if let Some(settings) = mod_settings_surface(s, summary) {
            details = details.child(settings);
        }
        if let Some(commands) = mod_commands_surface(s, summary) {
            details = details.child(commands);
        }

    }
    if in_runtime {
        for warning in &summary.warnings {
            details = details.child(mod_detail_line(s.i18n.format("mods.view.warning", &[("warning", warning)])));
        }
        for error in summary.errors.iter().take(3) {
            details = details.child(mod_detail_line(s.i18n.format("mods.view.error", &[("error", error)])));
        }


    }
    if s.mods.as_ref().and_then(|mods| mods.snapshot().pending_enable.clone()).is_some_and(|pending| pending.id == summary.id)
        && let Some(pending) = s.mods.as_ref().and_then(|mods| mods.snapshot().pending_enable.clone())
    {
        details = details.child(mod_detail_heading(s.i18n.t("mods.confirm.title").to_owned()));
        details = details.child(mod_detail_line(s.i18n.format("mods.confirm.message", &[("name", &summary.name), ("id", &summary.id)])));
        // Upstream's approval copy shows what is being approved, not just that it is: the
        // signature standing, then every permission in human words, then the embed origins.
        let signature_copy = match (summary.signature_status.as_deref(), &summary.signature_key) {
            (Some("verified"), Some(key)) => s.i18n.format("mods.view.signatureVerified", &[("key", key)]),
            (Some("beta"), Some(key)) => s.i18n.format("mods.view.signatureBeta", &[("key", key)]),
            (Some("invalid"), _) => s.i18n.t("mods.view.signatureInvalid").to_owned(),
            (Some("unsigned"), _) => s.i18n.t("mods.view.signatureUnsigned").to_owned(),
            _ => s.i18n.t("mods.view.signatureBuiltin").to_owned(),
        };
        details = details.child(mod_detail_line(signature_copy));
        if summary.permissions.is_empty() {
            details = details.child(mod_detail_line(s.i18n.t("mods.view.noPermissions").to_owned()));
        } else {
            for line in mod_permission_lines(s, &summary.permissions) {
                details = details.child(mod_detail_line(format!("• {line}")));
            }
        }
        if !summary.embed_origins.is_empty() {
            details = details.child(mod_detail_line(format!("{}: {}", s.i18n.t("mods.view.embedHeading"), summary.embed_origins.join(", "))));
        }
        details = details.child(mod_detail_line(s.i18n.t("mods.confirm.risk").to_owned()));
        details = details.child(mod_detail_line(s.i18n.format("mods.view.digest", &[("digest", &folia_mods::short_digest(&pending.digest))])));
        let confirm_id = summary.id.clone();
        let cancel_label = s.i18n.t("mods.confirm.cancel").to_owned();
        let confirm_label = s.i18n.t("mods.confirm.enableAnyway").to_owned();
        details = details.child(
            row()
                .gap(8.0)
                .child(url_action_button(format!("mod_enable_cancel_{}", summary.id), &cancel_label, false, true, |st, _tx| st.mod_enable_cancel()))
                .child(url_action_button(format!("mod_enable_confirm_{}", summary.id), &confirm_label, true, true, move |st, _tx| {
                    st.mod_enable_confirm(&confirm_id);
                })),
        );
    }
    if summary.range_overridden {
        let revoke_id = summary.id.clone();
        let revoke_label = s.i18n.t("mods.view.revokeForced").to_owned();
        details = details.child(url_action_button(format!("mod_range_revoke_{}", summary.id), &revoke_label, false, true, move |st, _tx| {
            st.mod_range_override_revoke(&revoke_id);
        }));
    }
    if let Some(pending) = s.mods.as_ref().and_then(|mods| mods.snapshot().pending_range_override.clone())
        && pending.first().is_some_and(|id| id == &summary.id)
    {
        details = details.child(mod_detail_heading(s.i18n.t("mods.confirm.rangeTitle").to_owned()));
        let count = pending.len().to_string();
        details = details.child(mod_detail_line(if pending.len() == 1 {
            s.i18n.format("mods.confirm.rangeMessage", &[("name", &summary.name), ("id", &summary.id)])
        } else {
            s.i18n.format("mods.confirm.rangeBatchMessage", &[("count", &count)])
        }));
        let ranges = pending
            .iter()
            .filter_map(|id| s.mods.as_ref().and_then(|mods| mods.snapshot().rows.iter().find(|row| &row.id == id)))
            .filter_map(|row| row.folia.clone())
            .fold(Vec::<String>::new(), |mut all, range| {
                if !all.contains(&range) {
                    all.push(range);
                }
                all
            })
            .join(" / ");
        let ranges = if ranges.is_empty() { "-".to_owned() } else { ranges };
        details = details.child(mod_detail_line(s.i18n.format(
            "mods.confirm.rangeDetail",
            &[("range", &ranges), ("version", crate::mod_runtime::FOLIA_HOST_VERSION)],
        )));
        let cancel_label = s.i18n.t("mods.confirm.cancel").to_owned();
        let confirm_label = s.i18n.t("mods.confirm.rangeConfirm").to_owned();
        details = details.child(
            row()
                .gap(8.0)
                .child(url_action_button(format!("mod_range_cancel_{}", summary.id), &cancel_label, false, true, |st, _tx| {
                    st.mod_range_override_cancel();
                }))
                .child(url_action_button(format!("mod_range_confirm_{}", summary.id), &confirm_label, true, true, |st, _tx| {
                    st.mod_range_override_confirm();
                })),
        );
    }
    if s.mods.as_ref().is_some_and(|mods| mods.snapshot().pending_uninstall.as_deref() == Some(summary.id.as_str())) {
        details = details.child(mod_detail_heading(s.i18n.t("mods.view.uninstallTitle").to_owned()));
        details = details.child(mod_detail_line(s.i18n.format(
            "mods.view.uninstallMessage",
            &[("name", &summary.name), ("id", &summary.id)],
        )));
        details = details.child(mod_detail_line(s.i18n.t("mods.view.uninstallDetail").to_owned()));
        let confirm_id = summary.id.clone();
        let cancel_label = s.i18n.t("mods.confirm.cancel").to_owned();
        let confirm_label = s.i18n.t("mods.view.uninstall").to_owned();
        details = details.child(
            row()
                .gap(8.0)
                .child(url_action_button(format!("mod_uninstall_cancel_{}", summary.id), &cancel_label, false, true, |st, _tx| {
                    st.mod_uninstall_cancel();
                }))
                .child(url_action_button(format!("mod_uninstall_confirm_{}", summary.id), &confirm_label, true, true, move |st, _tx| {
                    st.mod_uninstall_confirm(&confirm_id);
                })),
        );
    }
    details
}

fn mod_row(s: &AppState, summary: &crate::mod_runtime::ModSummary) -> El {
    let status = mod_status(s, summary);
    // Upstream ModSlowMark rides the row's head whenever the running copy convicts itself.
    let slow = s.mods.as_ref().and_then(|mods| mods.cost_inputs(&summary.id)).is_some_and(|inputs| {
        let cost = folia_mods::describe_mod_cost(
            inputs.get("start"),
            inputs.get("stats"),
            &inputs["issues"].as_array().cloned().unwrap_or_default(),
            inputs.get("main"),
        );
        folia_mods::is_mod_slow(Some(&cost))
    });
    let version = summary.version.as_deref().unwrap_or("?");
    let label = if summary.version.is_some() { format!("{} {version}", summary.name) } else { summary.name.clone() };
    let hint = match (&summary.description, summary.errors.first()) {
        (Some(description), _) if !description.is_empty() => format!("{description} · {status}"),
        (_, Some(error)) => format!("{status} · {error}"),
        _ => status,
    };
    let id = summary.id.clone();
    let check_id = summary.id.clone();
    let selection_mode = s.mods_selection_mode;
    let checked = s.mods_checked_ids.contains(&summary.id);
    let uninstall_id = summary.id.clone();
    let uninstall_label = if s.mods.as_ref().is_some_and(|mods| mods.snapshot().uninstalling.as_deref() == Some(summary.id.as_str())) {
        s.i18n.t("mods.view.uninstalling").to_owned()
    } else {
        s.i18n.t("mods.view.uninstall").to_owned()
    };
    let range_expired = summary.errors.iter().any(|error| error == "host-range-expired");
    let has_update = s
        .mods
        .as_ref()
        .is_some_and(|mods| mods.market_update_ids(s.settings.desktop.mod_community_enabled).iter().any(|id| id == &summary.id));
    let control = if has_update {
        let update_id = summary.id.clone();
        let update_label = s.i18n.t("mods.view.update").to_owned();
        let busy = s.mods.as_ref().is_some_and(|mods| mods.snapshot().market_installing.iter().any(|id| id == &summary.id));
        url_action_button(format!("mod_update_{id}"), &update_label, true, !busy, move |st: &mut AppState, _tx: &mut Tx| {
            st.mod_market_install(&update_id);
        })
    } else if range_expired {
        let try_id = summary.id.clone();
        let try_label = s.i18n.t("mods.view.tryLoad").to_owned();
        url_action_button(format!("mod_try_load_{id}"), &try_label, true, true, move |st: &mut AppState, _tx: &mut Tx| {
            st.mod_range_override_request(&[try_id.clone()]);
        })
    } else if summary.enabled && !summary.sources_off {
        let switch_id = summary.id.clone();
        crate::widgets::toggle(format!("mod_enabled_{id}"), true, move |st: &mut AppState, _tx: &mut Tx| st.mod_switch_on(&switch_id, false))
    } else if summary.enabled && summary.sources_off {
        let switch_id = summary.id.clone();
        crate::widgets::toggle(format!("mod_enabled_{id}"), false, move |st: &mut AppState, _tx: &mut Tx| st.mod_switch_on(&switch_id, true))
    } else if !summary.can_enable() {
        crate::widgets::toggle(format!("mod_enabled_{id}"), false, |_st: &mut AppState, _tx: &mut Tx| {})
    } else if summary.tier == folia_mods::ModTier::Builtin {
        crate::widgets::toggle(format!("mod_enabled_{id}"), false, move |st: &mut AppState, _tx: &mut Tx| st.mod_enable_builtin(&id))
    } else {
        crate::widgets::toggle(format!("mod_enabled_{id}"), false, move |st: &mut AppState, _tx: &mut Tx| st.mod_enable_request(&id))
    };
    col()
        .key(format!("mod_row_{}", summary.id))
        .w_full()
        .padding(8.0)
        .gap(3.0)
        .on_press(move |st: &mut AppState, _tx: &mut Tx| {
            if selection_mode {
                st.mod_toggle_checked(&check_id);
            }
        })
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(if selection_mode {
                    el().key(format!("mod_check_{}", summary.id))
                        .w(18.0)
                        .h(18.0)
                        .center()
                        .radius(4.0)
                        .fill(if checked { srgba(0x8ab4ff, 0.85) } else { srgba(0xffffff, 0.08) })
                        .child(text(if checked { "✓" } else { "" }).font(TextStyle::new(11.0, 700.0)).color(srgba(0xffffff, 0.95)))
                } else {
                    el().w(0.0).h(0.0)
                })
                .child(
                    col()
                        .gap(3.0)
                        .child(if slow {
                            row()
                                .gap(6.0)
                                .items_center()
                                .child(text(label).font(label_style()).color(srgba(0xffffff, 0.85)))
                                .child(
                                    el()
                                        .radius(4.0)
                                        .fill(srgba(0xfbbf24, 0.15))
                                        .padding(2.0)
                                        .child(text(s.i18n.t("mods.view.costSlow").to_owned()).font(TextStyle::new(10.0, 500.0)).color(srgba(0xfcd34d, 1.0))),
                                )
                        } else {
                            row().child(text(label).font(label_style()).color(srgba(0xffffff, 0.85)))
                        })
                        .child(text(hint).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).max_w(430.0)),
                )
                .child(el().grow(1.0))
                .child(if summary.uninstallable {
                    url_action_button(
                        format!("mod_uninstall_{}", summary.id),
                        &uninstall_label,
                        false,
                        !s.mods.as_ref().is_some_and(|mods| mods.snapshot().uninstalling.is_some()),
                        move |st: &mut AppState, _tx: &mut Tx| st.mod_uninstall_request(&uninstall_id),
                    )
                } else {
                    el()
                })
                .child(control),
        )
        .child(mod_details(s, summary))
}


fn installed_mod_view_value(summary: &crate::mod_runtime::ModSummary) -> serde_json::Value {
    let tier = format!("{:?}", summary.tier).to_lowercase();
    let kind = if summary.source_ids.is_empty() { "standard" } else { "source" };
    let range_state = summary
        .folia
        .as_deref()
        .map(|range| folia_mods::classify_host_range(crate::mod_runtime::FOLIA_HOST_VERSION, range));
    let error = match range_state {
        Some(folia_mods::HostRangeClass::Expired) => Some("host-range-expired".to_owned()),
        Some(folia_mods::HostRangeClass::TooOld | folia_mods::HostRangeClass::Invalid) => Some("host-version-mismatch".to_owned()),
        _ => summary.errors.first().cloned(),
    };
    serde_json::json!({
        "id": &summary.id,
        "name": &summary.name,
        "version": &summary.version,
        "author": &summary.author,
        "description": &summary.description,
        "enabled": summary.enabled,
        "sourcesOff": summary.sources_off,
        "tier": tier,
        "kind": kind,
        "error": error,
        "signature": summary
            .signature_status
            .as_ref()
            .map(|status| serde_json::json!({ "status": status }))
            .unwrap_or(serde_json::Value::Null),
    })
}

fn mods_catalog_value(catalog: &folia_mods::MarketCatalog, community_on: bool) -> serde_json::Value {
    let mut value = serde_json::to_value(catalog).unwrap_or_else(|_| serde_json::json!({"mods": [], "awesome": [], "categories": []}));
    if let Some(mods) = value.get_mut("mods").and_then(serde_json::Value::as_array_mut) {
        for entry in mods {
            let host_range = entry
                .get("folia")
                .and_then(serde_json::Value::as_str)
                .map(|range| folia_mods::classify_host_range(crate::mod_runtime::FOLIA_HOST_VERSION, range))
                .unwrap_or(folia_mods::HostRangeClass::Ok);
            let host_range = match host_range {
                folia_mods::HostRangeClass::Ok => "ok",
                folia_mods::HostRangeClass::TooOld => "too-old",
                folia_mods::HostRangeClass::Expired => "expired",
                folia_mods::HostRangeClass::Invalid => "invalid",
            };
            let official_source = entry.get("origin").and_then(serde_json::Value::as_str) == Some("official")
                && entry.get("channel").and_then(serde_json::Value::as_str) == Some("release")
                && entry.get("kind").and_then(serde_json::Value::as_str) == Some("source");
            entry["hostRange"] = serde_json::Value::String(host_range.to_owned());
            entry["communityBlocked"] = serde_json::Value::Bool(!community_on && !official_source);
        }
    }
    if let Some(awesome) = value.get_mut("awesome").and_then(serde_json::Value::as_array_mut) {
        for entry in awesome {
            entry["communityBlocked"] = serde_json::Value::Bool(!community_on);
        }
    }
    value
}

fn mods_view_items(s: &AppState, snapshot: &crate::mod_runtime::ModsSnapshot) -> Vec<serde_json::Value> {
    let installed = snapshot.rows.iter().map(installed_mod_view_value).collect::<Vec<_>>();
    let catalog = snapshot
        .market_catalog
        .as_deref()
        .map(|catalog| mods_catalog_value(catalog, s.settings.desktop.mod_community_enabled));
    let zh = s.i18n.language().code().starts_with("zh");
    let category_label = |id: &str| {
        snapshot
            .market_catalog
            .as_deref()
            .and_then(|catalog| catalog.categories.iter().find(|category| category.id == id))
            .map(|category| if zh { category.label.zh_cn.clone() } else { category.label.en.clone() })
            .unwrap_or_else(|| if id == "other" { s.i18n.t("mods.view.categoryOther").to_owned() } else { id.to_owned() })
    };
    folia_mods::build_mod_view_items(&installed, catalog.as_ref(), &category_label)
}

fn mods_query_box(s: &AppState) -> El {
    let mut box_row = row()
        .key("mods_query_box")
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            rune::text_input(&s.mods_query, TextStyle::new(12.5, 400.0))
                .key("mods_query_input")
                .single_line()
                .w(280.0)
                .padding(7.0)
                .radius(7.0)
                .fill(srgba(0xffffff, 0.07))
                .color(srgba(0xffffff, 0.92))
                .on_edit(|st: &mut AppState| &mut st.mods_query),
        );
    if s.mods_query.text.is_empty() {
        box_row = box_row.child(
            text(s.i18n.t("mods.view.searchPlaceholder").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.36)),
        );
    } else {
        box_row = box_row.child(url_action_button("mods_query_clear".into(), "×", false, true, |st, _tx| {
            st.mods_query = rune::TextEdit::new(String::new());
        }));
    }
    let mut filters = row().key("mods_query_filters").w_full().gap(4.0);
    for filter in folia_mods::MODS_QUERY_FILTERS {
        let token = format!("@{filter}");
        let active = s.mods_query.text.split_whitespace().any(|part| part.eq_ignore_ascii_case(&token));
        let label = s.i18n.t(&format!("mods.view.filter.{filter}")).to_owned();
        filters = filters.child(choice_chip(format!("mods_filter_{filter}"), &label, active, move |st, _tx| {
            st.mods_query.text = folia_mods::toggle_mods_query_token(&st.mods_query.text, &token);
        }));
    }
    let zh = s.i18n.language().code().starts_with("zh");
    let categories = s
        .mods
        .as_ref()
        .and_then(|mods| mods.snapshot().market_catalog.as_ref().map(|catalog| {
            catalog
                .categories
                .iter()
                .map(|category| (category.id.clone(), if zh { category.label.zh_cn.clone() } else { category.label.en.clone() }))
                .collect::<Vec<_>>()
        }))
        .unwrap_or_default();
    for (id, label) in categories {
        let token = format!("@category:{id}");
        let active = s.mods_query.text.split_whitespace().any(|part| part.eq_ignore_ascii_case(&token));
        filters = filters.child(choice_chip(format!("mods_filter_category_{id}"), &label, active, move |st, _tx| {
            st.mods_query.text = folia_mods::toggle_mods_query_token(&st.mods_query.text, &token);
        }));
    }
    let mut sorts = row().key("mods_sorts").w_full().gap(4.0);
    for sort in ["updated", "name"] {
        let active = s.mods_sort == sort;
        let label = s.i18n.t(&format!("mods.view.sort.{sort}")).to_owned();
        sorts = sorts.child(choice_chip(format!("mods_sort_{sort}"), &label, active, move |st, _tx| {
            st.mods_sort = sort.to_owned();
        }));
    }
    col().key("mods_query_controls").w_full().gap(5.0).child(box_row).child(filters).child(sorts)
}

fn mod_view_item_row(s: &AppState, snapshot: &crate::mod_runtime::ModsSnapshot, item: &serde_json::Value) -> Option<El> {
    let id = item.get("id").and_then(serde_json::Value::as_str).unwrap_or_default();
    if !item.get("installed").is_none_or(serde_json::Value::is_null)
        && let Some(summary) = snapshot.rows.iter().find(|row| row.id == id)
    {
        return Some(mod_row(s, summary));
    }
    if !item.get("market").is_none_or(serde_json::Value::is_null)
        && let Some(catalog) = snapshot.market_catalog.as_deref()
        && let Some(entry) = catalog.mods.iter().find(|entry| entry.id == id)
    {
        return Some(market_entry_row(
            s,
            snapshot,
            &entry.id,
            &entry.name,
            &entry.version,
            entry.description.as_deref(),
            entry.folia.as_deref(),
            !(entry.origin == "official" && entry.channel == "release" && entry.kind == "source"),
            false,
            entry.readme_url.as_deref(),
            Some(folia_mods::MARKET_ORIGIN),
        ));
    }
    if !item.get("awesome").is_none_or(serde_json::Value::is_null)
        && let Some(catalog) = snapshot.market_catalog.as_deref()
        && let Some(entry) = catalog.awesome.iter().find(|entry| entry.id == id)
    {
        if let Some(download) = &entry.download {
            return Some(market_entry_row(
                s,
                snapshot,
                &entry.id,
                &entry.name,
                &download.version,
                entry.description.as_deref(),
                None,
                true,
                true,
                None,
                Some(folia_mods::MARKET_ORIGIN),
            ));
        }
        let url = entry.url.clone();
        let open_label = s.i18n.t("mods.view.openRepository").to_owned();
        let description = entry.description.as_deref().unwrap_or("");
        // Upstream's awesome-entry variant: the External mark beside the name, the owners
        // line, and the homepage header link when the entry carries one.
        let external = s.i18n.t("mods.view.markExternal").to_owned();
        let mut head = col()
            .gap(3.0)
            .child(
                row().gap(6.0).items_center()
                    .child(text(entry.name.clone()).font(label_style()).color(srgba(0xffffff, 0.85)))
                    .child(
                        el().px(5.0).py(1.0).radius(4.0).fill(srgba(0xffffff, 0.10))
                            .child(text(external).font(TextStyle::new(9.5, 500.0)).color(srgba(0xffffff, 0.6))),
                    ),
            )
            .child(text(description.to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).max_w(430.0));
        if !entry.owners.is_empty() {
            let names = entry.owners.iter().map(|owner| owner.login.as_str()).collect::<Vec<_>>().join(", ");
            head = head.child(text(names).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.5)));
        }
        let mut actions = row().gap(6.0).items_center();
        if let Some(homepage) = entry.homepage.clone().filter(|homepage| !homepage.is_empty()) {
            let home_label = s.i18n.t("mods.view.homepage").to_owned();
            actions = actions.child(url_action_button(format!("awesome_home_{id}"), &home_label, false, true, move |_st, _tx| {
                let _ = crate::external_url::open_external_url(&homepage);
            }));
        }
        actions = actions.child(url_action_button(format!("awesome_open_{id}"), &open_label, false, true, move |_st, _tx| {
            let _ = crate::external_url::open_external_url(&url);
        }));
        return Some(
            col()
                .key(format!("awesome_mod_row_{id}"))
                .w_full()
                .padding(8.0)
                .gap(3.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(head)
                        .child(el().grow(1.0))
                        .child(actions),
                ),
        );
    }
    None
}

fn mods_search_results(s: &AppState, snapshot: &crate::mod_runtime::ModsSnapshot) -> Option<El> {
    let parsed = folia_mods::parse_mods_query(&s.mods_query.text);
    if folia_mods::is_empty_mods_query(&parsed) {
        return None;
    }
    let items = mods_view_items(s, snapshot);
    let results = folia_mods::search_mod_view_items(&items, &parsed, &s.mods_sort);
    let mut list = col().key("mods_search_results").w_full().gap(2.0);
    if results.is_empty() {
        list = list.child(
            text(s.i18n.t("mods.view.noResults").to_owned()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.48)).padding(8.0),
        );
    }
    for item in results {
        if let Some(row) = mod_view_item_row(s, snapshot, &item) {
            list = list.child(row);
        }
    }
    Some(list)
}

fn mods_sectioned_results(s: &AppState, snapshot: &crate::mod_runtime::ModsSnapshot) -> El {
    let items = mods_view_items(s, snapshot);
    let catalog_value = snapshot
        .market_catalog
        .as_deref()
        .map(|catalog| mods_catalog_value(catalog, s.settings.desktop.mod_community_enabled));
    let categories = catalog_value
        .as_ref()
        .and_then(|catalog| catalog.get("categories"))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sections = folia_mods::section_mod_view_items(&items, &categories, &s.mods_sort);
    let zh = s.i18n.language().code().starts_with("zh");
    let category_label = |id: &str| {
        categories
            .iter()
            .find(|category| category.get("id").and_then(serde_json::Value::as_str) == Some(id))
            .and_then(|category| category.get("label"))
            .and_then(|label| {
                label
                    .get(if zh { "zh-CN" } else { "en" })
                    .and_then(serde_json::Value::as_str)
            })
            .map(str::to_owned)
            .unwrap_or_else(|| if id == "other" { s.i18n.t("mods.view.categoryOther").to_owned() } else { id.to_owned() })
    };
    let mut all = col().key("mods_sectioned_results").w_full().gap(8.0);
    if snapshot.market_catalog_loading {
        all = all.child(text(s.i18n.t("mods.view.marketLoading").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)));
    } else if snapshot.market_catalog_error.is_some() {
        let retry_label = s.i18n.t("mods.view.marketUnavailable").to_owned();
        all = all.child(url_action_button("mods_market_retry".into(), &retry_label, false, true, |st, _tx| st.mod_market_refresh(true)));
    } else if snapshot.market_catalog_stale {
        all = all.child(text(s.i18n.t("mods.view.marketStale").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)));
    }
    for section in sections {
        let section_id = section.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
        let title = if let Some(category) = section_id.strip_prefix("category:") {
            category_label(category)
        } else {
            s.i18n.t(&format!("mods.view.section.{section_id}")).to_owned()
        };
        let mut head = row()
            .key(format!("mods_section_head_{section_id}"))
            .w_full()
            .items_center()
            .child(text(title).font(TextStyle::new(11.0, 600.0)).color(srgba(0xffffff, 0.56)))
            .child(el().grow(1.0));
        if section_id == "updates" {
            let update_label = s.i18n.t("mods.view.updateAll").to_owned();
            head = head.child(url_action_button("mods_section_update_all".into(), &update_label, false, true, |st, _tx| {
                st.mod_market_update_all();
            }));
        } else if section_id == "expired" {
            let expired_ids = section
                .get("items")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|item| item.get("id").and_then(serde_json::Value::as_str).map(str::to_owned))
                .collect::<Vec<_>>();
            if !expired_ids.is_empty() {
                let try_label = s.i18n.t("mods.view.tryLoadAll").to_owned();
                head = head.child(url_action_button("mods_section_try_all".into(), &try_label, false, true, move |st, _tx| {
                    st.mod_range_override_request(&expired_ids);
                }));
            }
        }
        let mut body = col().key(format!("mods_section_{section_id}")).w_full().gap(2.0).child(head);
        if let Some(items) = section.get("items").and_then(serde_json::Value::as_array) {
            for item in items {
                if let Some(row) = mod_view_item_row(s, snapshot, item) {
                    body = body.child(row);
                }
            }
        }
        all = all.child(body);
    }
    all
}

fn readme_inline_text(nodes: &[serde_json::Value]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node.get("type").and_then(serde_json::Value::as_str) {
            Some("text") | Some("code") => out.push_str(node.get("text").and_then(serde_json::Value::as_str).unwrap_or("")),
            Some("strong") | Some("em") => {
                if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
                    out.push_str(&readme_inline_text(children));
                }
            }
            Some("link") => {
                if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
                    out.push_str(&readme_inline_text(children));
                }
                if let Some(href) = node.get("href").and_then(serde_json::Value::as_str) {
                    out.push_str(&format!(" ({href})"));
                }
            }
            Some("image") => {
                if let Some(alt) = node.get("alt").and_then(serde_json::Value::as_str).filter(|alt| !alt.is_empty()) {
                    out.push_str(&format!("[{alt}]"));
                }
            }
            _ => {}
        }
    }
    out
}


/// Upstream ReadmeView renders links as clickable runs opening in the system browser. Rune text
/// cannot mix pressable runs into a paragraph, so each block keeps its flattened reading text and
/// the links it carries are listed right under it as accent pressables — same targets, same order.
fn readme_links(nodes: &[serde_json::Value], out: &mut Vec<(String, String)>) {
    for node in nodes {
        match node.get("type").and_then(serde_json::Value::as_str) {
            Some("link") => {
                let label = node
                    .get("children")
                    .and_then(serde_json::Value::as_array)
                    .map(|children| readme_inline_text(children))
                    .unwrap_or_default();
                if let Some(href) = node.get("href").and_then(serde_json::Value::as_str) {
                    out.push((if label.is_empty() { href.to_owned() } else { label }, href.to_owned()));
                }
            }
            Some("strong") | Some("em") => {
                if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
                    readme_links(children, out);
                }
            }
            _ => {}
        }
    }
}

fn readme_link_rows(key_prefix: &str, nodes: &[serde_json::Value]) -> Vec<El> {
    let mut links = Vec::new();
    readme_links(nodes, &mut links);
    links.into_iter()
        .enumerate()
        .map(|(index, (label, href))| {
            let target: &'static str = Box::leak(href.into_boxed_str());
            el().key(format!("{key_prefix}_link_{index}"))
                .on_press(move |_st: &mut AppState, _tx: &mut Tx| open_outside_link(target))
                .child(text(format!("\u{2197} {label}"))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(srgba(0x9d8cff, 0.95)))
        })
        .collect()
}

/// README blocks are already trust-bounded by `parse_readme`. Rune text does not yet expose links,
/// images, or inline emphasis as separate runs, so this first reader preserves the exact block order
/// and textual content while flattening each inline tree.
fn market_readme_blocks(source: &str, base: Option<&str>, image_origin: Option<&str>) -> El {
    let blocks = folia_mods::parse_readme(source, base, image_origin);
    let mut view = col().w_full().gap(6.0);
    for block in blocks.iter().take(folia_mods::MAX_BLOCKS) {
        match block.get("type").and_then(serde_json::Value::as_str) {
            Some("heading") => {
                let level = block.get("level").and_then(serde_json::Value::as_u64).unwrap_or(4) as f32;
                let children = block.get("children").and_then(serde_json::Value::as_array);
                let body = children.map(|nodes| readme_inline_text(nodes)).unwrap_or_default();
                view = view.child(text(body).font(TextStyle::new((18.0 - level).max(12.0), 620.0)).color(srgba(0xffffff, 0.88)));
                if let Some(nodes) = children {
                    for link in readme_link_rows("readme_h", nodes) {
                        view = view.child(link);
                    }
                }
            }
            Some("paragraph") => {
                let children = block.get("children").and_then(serde_json::Value::as_array);
                let body = children.map(|nodes| readme_inline_text(nodes)).unwrap_or_default();
                view = view.child(text(body).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.62)));
                if let Some(nodes) = children {
                    for link in readme_link_rows("readme_p", nodes) {
                        view = view.child(link);
                    }
                }
            }
            Some("list") => {
                let ordered = block.get("ordered").and_then(serde_json::Value::as_bool).unwrap_or(false);
                if let Some(items) = block.get("items").and_then(serde_json::Value::as_array) {
                    for (index, item) in items.iter().enumerate() {
                        let marker = if ordered { format!("{}.", index + 1) } else { "•".to_owned() };
                        view = view.child(
                            text(format!("{marker} {}", item.as_array().map(|nodes| readme_inline_text(nodes)).unwrap_or_default()))
                                .font(TextStyle::new(11.5, 400.0))
                                .color(srgba(0xffffff, 0.62)),
                        );
                    }
                }
            }
            Some("quote") => {
                let body = block
                    .get("children")
                    .and_then(serde_json::Value::as_array)
                    .map(|children| readme_inline_text(children))
                    .unwrap_or_default();
                view = view.child(text(format!("│ {body}")).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.55)));
            }
            Some("code") => {
                let body = block.get("text").and_then(serde_json::Value::as_str).unwrap_or("");
                view = view.child(
                    el()
                        .w_full()
                        .padding(7.0)
                        .radius(6.0)
                        .fill(srgba(0xffffff, 0.055))
                        .child(text(body.to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.68))),
                );
            }
            Some("rule") => {
                view = view.child(el().w_full().h(1.0).fill(srgba(0xffffff, 0.09)));
            }
            _ => {}
        }
    }
    view
}

/// One label/value line of the version field list, upstream ModVersionSection's Field.
fn market_version_field(s: &AppState, label_key: &str, value: Option<&str>) -> Option<El> {
    let value = value.filter(|value| !value.is_empty())?;
    Some(
        row()
            .w_full()
            .gap(8.0)
            .child(text(s.i18n.t(label_key).to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).w(120.0))
            .child(text(value.to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.72))),
    )
}

fn market_detail_view(
    s: &AppState,
    snapshot: &crate::mod_runtime::ModsSnapshot,
    id: &str,
    readme_url: Option<&str>,
    image_origin: Option<&str>,
) -> El {
    let readme = snapshot.market_readmes.get(id);
    let loading = snapshot.market_readme_loading.iter().any(|active| active == id);
    let body = if let Some(text_readme) = readme.and_then(|readme| readme.text.as_deref()) {
        market_readme_blocks(text_readme, readme_url, image_origin)
    } else if let Some(error) = readme.and_then(|readme| readme.error.as_deref()) {
        col().child(text(format!("README: {error}")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)))
    } else if loading || readme_url.is_some() {
        col().child(text(s.i18n.t("mods.view.loading").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)))
    } else {
        col().child(text(s.i18n.t("mods.view.noReadme").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.48)))
    };

    // Upstream ModVersionSection: installed/market versions, tier, channel, signing and
    // package facts as a label/value list. The market entry carries every field already;
    // the installed row answers the installed side.
    let entry = snapshot
        .market_catalog
        .as_ref()
        .and_then(|catalog| catalog.mods.iter().find(|entry| entry.id == id));
    let installed = snapshot.rows.iter().find(|row| row.id == id);
    let mut fields = col().w_full().gap(2.0);
    let mut any_field = false;
    let tier_label = installed.map(|row| {
        let key = match row.tier {
            folia_mods::ModTier::Builtin => "mods.view.tierBuiltin",
            folia_mods::ModTier::Override => "mods.view.tierOverride",
            folia_mods::ModTier::User => "mods.view.tierUser",
            folia_mods::ModTier::Repo => "mods.view.tierRepo",
            folia_mods::ModTier::Resources => "mods.view.tierResources",
        };
        s.i18n.t(key).to_owned()
    });
    let channel_label = entry.map(|entry| {
        if entry.channel == "beta" {
            s.i18n.t("mods.signatureBeta").to_owned()
        } else if entry.origin == "official" {
            s.i18n.t("mods.view.originOfficial").to_owned()
        } else {
            s.i18n.t("mods.view.originCommunity").to_owned()
        }
    });
    let sha256 = entry.map(|entry| entry.download.sha256.as_str());
    let digest = entry.map(|entry| entry.digest.as_str());
    let key_label = installed.and_then(|row| row.signature_key.as_deref()).or(entry.and_then(|entry| entry.key_label.as_deref()));
    let signed_at = entry.and_then(|entry| entry.signed_at.as_deref());
    let updated_at = entry.and_then(|entry| entry.updated_at.as_deref());
    for field in [
        market_version_field(s, "mods.view.installedVersion", installed.and_then(|row| row.version.as_deref())),
        market_version_field(s, "mods.view.marketVersion", entry.map(|entry| entry.version.as_str())),
        market_version_field(s, "mods.view.where", tier_label.as_deref()),
        market_version_field(s, "mods.view.channel", channel_label.as_deref()),
        market_version_field(s, "mods.view.signedAt", signed_at),
        market_version_field(s, "mods.view.updatedAt", updated_at),
        market_version_field(s, "mods.view.key", key_label),
        market_version_field(s, "mods.view.digest", digest),
        market_version_field(s, "mods.view.sha256", sha256),
    ] {
        if let Some(field) = field {
            fields = fields.child(field);
            any_field = true;
        }
    }

    // The header links upstream shows beside the actions: repository, report issue, market
    // page. Links open in the system browser exactly like the settings url rows.
    let mut links = row().gap(10.0);
    let mut any_link = false;
    if let Some(repository) = entry.and_then(|entry| entry.repository.clone()) {
        let label = s.i18n.t("mods.view.repository").to_owned();
        let href = repository.clone();
        links = links.child(url_action_button(format!("market_repo_{id}"), &label, false, true, move |_st, _tx| {
            open_outside_link(Box::leak(href.clone().into_boxed_str()));
        }));
        any_link = true;
    }
    if let Some(bugs) = entry.and_then(|entry| entry.bugs.clone()) {
        let label = s.i18n.t("mods.view.reportIssue").to_owned();
        let href = bugs.clone();
        links = links.child(url_action_button(format!("market_bugs_{id}"), &label, false, true, move |_st, _tx| {
            open_outside_link(Box::leak(href.clone().into_boxed_str()));
        }));
        any_link = true;
    }
    if let Some(page) = entry.map(|entry| entry.page.clone()).filter(|page| !page.is_empty()) {
        let label = s.i18n.t("mods.view.marketPage").to_owned();
        let href = page.clone();
        links = links.child(url_action_button(format!("market_page_{id}"), &label, false, true, move |_st, _tx| {
            open_outside_link(Box::leak(href.clone().into_boxed_str()));
        }));
        any_link = true;
    }

    // Upstream ModDetailPane's tab strip: the header links stay beside the actions, and the
    // body sections are tabs — Details (the README), Version (the field list), Status (the
    // installed copy's errors and warnings, only when there is an installed copy).
    let has_status = installed.is_some();
    let mut tabs: Vec<(&str, &str)> = vec![("readme", "mods.view.tabReadme"), ("version", "mods.view.tabVersion")];
    if has_status {
        tabs.push(("runtime", "mods.view.tabRuntime"));
    }
    let valid = tabs.iter().any(|(tab, _)| *tab == s.mod_market_tab);
    let current = if valid { s.mod_market_tab.clone() } else { "readme".to_owned() };
    let mut strip = row().gap(6.0);
    for (tab, key) in &tabs {
        let tab = tab.to_string();
        let active = *tab == current;
        let chip = choice_chip(
            format!("market_tab_{id}_{tab}"),
            s.i18n.t(key),
            active,
            move |st, _tx| st.mod_market_tab_set(&tab),
        );
        strip = strip.child(chip);
    }

    let mut detail = col().w_full().gap(6.0);
    if any_link {
        detail = detail.child(links);
    }
    detail = detail.child(strip);
    match current.as_str() {
        "version" => {
            if any_field {
                detail = detail.child(fields);
            } else {
                detail = detail.child(mod_detail_line(s.i18n.t("mods.view.noPermissions").to_owned()));
            }
        }
        "runtime" => {
            let mut any_status = false;
            if let Some(row) = installed {
                if row.active {
                    detail = detail.child(mod_detail_line(s.i18n.format("mods.view.stateRunning", &[])));
                    any_status = true;
                }
                for warning in row.warnings.iter().take(3) {
                    detail = detail.child(mod_detail_line(s.i18n.format("mods.view.warning", &[("warning", warning)])));
                    any_status = true;
                }
                for error in row.errors.iter().take(3) {
                    detail = detail.child(mod_detail_line(s.i18n.format("mods.view.error", &[("error", error)])));
                    any_status = true;
                }
                if row.trust_stale {
                    detail = detail.child(mod_detail_line(s.i18n.t("mods.trustRevoked").to_owned()));
                    any_status = true;
                }
                if let Some(cost) = mod_cost_lines(s, &row.id) {
                    detail = detail.child(cost);
                    any_status = true;
                }
            }
            if !any_status {
                detail = detail.child(mod_detail_line(s.i18n.t("mods.view.statusClean").to_owned()));
            }
        }
        _ => {
            detail = detail.child(body);
        }
    }
    el()
        .w_full()
        .padding(7.0)
        .radius(7.0)
        .fill(srgba(0xffffff, 0.035))
        .child(detail)
}

fn market_phase_label(s: &AppState, phase: &str) -> String {
    s.i18n.t(&format!("mods.view.phase.{phase}")).to_owned()
}

#[allow(clippy::too_many_arguments)]
fn market_entry_row(
    s: &AppState,
    snapshot: &crate::mod_runtime::ModsSnapshot,
    id: &str,
    name: &str,
    version: &str,
    description: Option<&str>,
    folia_range: Option<&str>,
    requires_community: bool,
    awesome_release: bool,
    readme_url: Option<&str>,
    image_origin: Option<&str>,
) -> El {
    let installed = snapshot.rows.iter().find(|row| row.id == id);
    let installed_version = installed.and_then(|row| row.version.as_deref());
    let host_range = folia_range.map(|range| folia_mods::classify_host_range(crate::mod_runtime::FOLIA_HOST_VERSION, range));
    let host_blocks = matches!(host_range, Some(folia_mods::HostRangeClass::TooOld | folia_mods::HostRangeClass::Invalid));
    let awesome_can_replace = !awesome_release
        || installed.is_none()
        || installed.is_some_and(|row| {
            row.tier == folia_mods::ModTier::User
                && matches!(row.signature_status.as_deref(), Some("unsigned" | "invalid"))
        });
    let update_available = !host_blocks
        && awesome_can_replace
        && installed_version.is_some_and(|installed| {
            folia_mods::compare_mod_versions(Some(version), Some(installed)) > 0
        });
    let already_current = installed_version.is_some_and(|installed| {
        folia_mods::compare_mod_versions(Some(version), Some(installed)) <= 0
    });
    let progress = snapshot.market_progress.get(id);
    let installing = snapshot.market_installing.iter().any(|active| active == id);
    let status = if let Some(progress) = progress {
        if let Some(error) = &progress.error {
            format!("{} · {error}", market_phase_label(s, &progress.phase))
        } else {
            market_phase_label(s, &progress.phase)
        }
    } else if update_available {
        s.i18n.format("mods.view.updateTo", &[("version", version)])
    } else if already_current {
        s.i18n.format("mods.view.installed", &[("name", name)])
    } else if host_blocks {
        s.i18n.t("mods.view.needsFolia").to_owned()
    } else if requires_community && !s.settings.desktop.mod_community_enabled {
        s.i18n.t("mods.view.enableCommunity").to_owned()
    } else {
        s.i18n.t("mods.view.install").to_owned()
    };
    let mut hint = match description {
        Some(description) if !description.is_empty() => format!("{description} · {status}"),
        _ => status,
    };
    if awesome_release {
        hint = format!("{} · {}", s.i18n.t("mods.view.markExternal"), hint);
    }
    let actionable = !already_current || update_available;
    let enabled = actionable
        && !installing
        && !host_blocks
        && s.settings.desktop.mod_system_enabled
        && (!requires_community || s.settings.desktop.mod_community_enabled);
    let action_label = if installing {
        progress.map(|progress| market_phase_label(s, &progress.phase)).unwrap_or_else(|| s.i18n.t("mods.view.installing").to_owned())
    } else if update_available {
        s.i18n.format("mods.view.updateTo", &[("version", version)])
    } else if host_blocks {
        s.i18n.t("mods.view.needsFolia").to_owned()
    } else {
        s.i18n.t("mods.view.install").to_owned()
    };
    let install_id = id.to_owned();
    let detail_id = id.to_owned();
    let detail_label = s.i18n.t("mods.view.tabReadme").to_owned();
    let mut card = col()
        .key(format!("market_mod_row_{id}"))
        .w_full()
        .padding(8.0)
        .gap(3.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(
                    col()
                        .gap(3.0)
                        .child(text(format!("{name} {version}")).font(label_style()).color(srgba(0xffffff, 0.85)))
                        .child(text(hint).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).max_w(430.0)),
                )
                .child(el().grow(1.0))
                .child(url_action_button(
                    format!("market_detail_{id}"),
                    &detail_label,
                    s.mod_market_detail.as_deref() == Some(id),
                    true,
                    move |st: &mut AppState, _tx: &mut Tx| st.mod_market_detail_toggle(&detail_id),
                ))
                .child(if actionable {
                    url_action_button(
                        format!("market_install_{id}"),
                        &action_label,
                        false,
                        enabled,
                        move |st: &mut AppState, _tx: &mut Tx| st.mod_market_install(&install_id),
                    )
                } else {
                    el()
                }),
        );
    if s.mod_market_detail.as_deref() == Some(id) {
        card = card.child(market_detail_view(s, snapshot, id, readme_url, image_origin));
    }
    card
}

fn market_catalog_section(s: &AppState, snapshot: &crate::mod_runtime::ModsSnapshot) -> El {
    let refresh_label = s.i18n.t("mods.view.refreshMarket").to_owned();
    let update_count = s
        .mods
        .as_ref()
        .map(|mods| mods.market_update_ids(s.settings.desktop.mod_community_enabled).len())
        .unwrap_or(0);
    let update_label = s.i18n.t("mods.view.updateAll").to_owned();
    let mut section = col()
        .key("mods_market_section")
        .w_full()
        .padding(8.0)
        .gap(4.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(text(s.i18n.t("mods.market")).font(label_style()).color(srgba(0xffffff, 0.82)))
                .child(el().grow(1.0))
                .child(if update_count > 0 {
                    url_action_button(
                        "mods_market_update_all".into(),
                        &update_label,
                        false,
                        s.settings.desktop.mod_system_enabled,
                        |st: &mut AppState, _tx: &mut Tx| st.mod_market_update_all(),
                    )
                } else {
                    el()
                })
                .child(url_action_button(
                    "mods_market_refresh".into(),
                    &refresh_label,
                    false,
                    !snapshot.market_catalog_loading,
                    |st: &mut AppState, _tx: &mut Tx| st.mod_market_refresh(true),
                )),
        );
    if snapshot.market_catalog_loading {
        section = section.child(mod_detail_line(s.i18n.t("mods.view.marketLoading").to_owned()));
    } else if snapshot.market_catalog.is_none() && snapshot.market_catalog_error.is_some() {
        section = section.child(mod_detail_line(s.i18n.t("mods.view.marketUnavailable").to_owned()));
    } else if snapshot.market_catalog_stale {
        section = section.child(mod_detail_line(s.i18n.t("mods.view.marketStale").to_owned()));
    }
    if let Some(error) = &snapshot.market_catalog_error {
        section = section.child(mod_detail_line(format!("market: {error}")));
    }
    let Some(catalog) = snapshot.market_catalog.as_ref() else { return section };
    let mut rows = col().key("mods_market_rows").w_full().gap(2.0);
    for entry in &catalog.mods {
        rows = rows.child(market_entry_row(
            s,
            snapshot,
            &entry.id,
            &entry.name,
            &entry.version,
            entry.description.as_deref(),
            entry.folia.as_deref(),
            !(entry.origin == "official" && entry.channel == "release" && entry.kind == "source"),
            false,
            entry.readme_url.as_deref(),
            Some(folia_mods::MARKET_ORIGIN),
        ));
    }
    for entry in &catalog.awesome {
        let Some(download) = &entry.download else { continue };
        rows = rows.child(market_entry_row(
            s,
            snapshot,
            &entry.id,
            &entry.name,
            &download.version,
            entry.description.as_deref(),
            None,
            true,
            true,
            None,
            Some(folia_mods::MARKET_ORIGIN),
        ));
    }
    section.child(rows)
}

/// Mods section — upstream's system switches plus installed-mod trust and
/// runtime management rows. The mod market is a browsing surface, not settings.
fn mods_page(s: &AppState) -> El {
    let d = &s.settings.desktop;
    let reload_label = s.i18n.t("mods.view.reloadMods").to_owned();
    let open_directory_label = s.i18n.t("mods.view.openDirectory").to_owned();
    let mod_installing = s.mods.as_ref().is_some_and(|mods| mods.snapshot().installing);
    let install_label = if mod_installing {
        s.i18n.t("mods.view.installing").to_owned()
    } else {
        s.i18n.t("mods.view.installZip").to_owned()
    };
    let mut page = col().key("settings_page_mods")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .on_drop_files(|st: &mut AppState, files, _tx| st.mod_install_zip_drop(files))
        .accepts_extensions(&["zip"])
        .on_drop_hover(|st: &mut AppState, over, _tx| st.mods_drop_hover = over);

    // Upstream's drag chrome: while files hover, the workbench surface is covered by a
    // dashed-accent target with the upload glyph and the hint (or the installing label).
    // Rune has no z-stacked overlay, so the target replaces the page top — same accent
    // border, same copy, same moment.
    if s.mods_drop_hover {
        let hint = if mod_installing {
            s.i18n.t("mods.view.installing").to_owned()
        } else {
            s.i18n.t("mods.dropZipHint").to_owned()
        };
        page = page.child(
            el().key("mods_drop_target")
                .w_full()
                .h(120.0)
                .center()
                .radius(10.0)
                .border(2.0, srgba(0xf4f4f5, 0.85))
                .fill(srgba(0xf4f4f5, 0.10))
                .child(
                    col().gap(4.0).center()
                        .child(text("\u{2b06}").font(TextStyle::new(20.0, 500.0)).color(srgba(0xffffff, 0.8)))
                        .child(text(hint).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85))),
                ),
        );
    }

    let mut page = page
        .child(toggle_row(s, "mods_system", "options.enableModSystem", d.mod_system_enabled, |s, _| {
            let next = !s.settings.desktop.mod_system_enabled;
            s.set_mod_system(next);
        }))
        .child(toggle_row(s, "mods_community", "options.enableCommunityMods", d.mod_community_enabled, |s, _| {
            let next = !s.settings.desktop.mod_community_enabled;
            s.set_mod_community(next);
        }))
        .child(
            row().w_full().items_center().gap(8.0)
                .child(el().grow(1.0))
                .child(url_action_button(
                    "mods_selection_mode".into(),
                    if s.mods_selection_mode { s.i18n.t("mods.selectionCancel") } else { s.i18n.t("mods.selectionMode") },
                    false,
                    true,
                    |st, _tx| st.mod_toggle_selection_mode(),
                ))
                .child(url_action_button(
                    "mods_open_directory".into(),
                    &open_directory_label,
                    false,
                    true,
                    |st, _tx| st.mod_open_directory(),
                ))
                .child(url_action_button(
                    "mods_install_zip".into(),
                    &install_label,
                    false,
                    d.mod_system_enabled && !mod_installing,
                    |st, _tx| st.mod_install_zip_pick(),
                ))
                .child(url_action_button(
                    "mods_reload".into(),
                    &reload_label,
                    false,
                    true,
                    |st, _tx| st.mod_reload(),
                )),
        )
        .child(mods_query_box(s));

    if s.mods_selection_mode {
        let count = s.mods_checked_ids.len().to_string();
        let enable_label = s.i18n.t("mods.batchEnable").to_owned();
        let disable_label = s.i18n.t("mods.batchDisable").to_owned();
        let cancel_label = s.i18n.t("mods.selectionCancel").to_owned();
        page = page.child(
            row().key("mods_selection_bar").w_full().items_center().gap(7.0).padding(5.0)
                .child(text(s.i18n.format("mods.selectionCount", &[("count", &count)])).font(TextStyle::new(11.5, 500.0)).color(srgba(0xffffff, 0.62)))
                .child(el().grow(1.0))
                .child(url_action_button("mods_batch_enable".into(), &enable_label, false, s.mods_checked_ids.is_empty() == false, |st, _tx| st.mod_apply_batch(true)))
                .child(url_action_button("mods_batch_disable".into(), &disable_label, false, s.mods_checked_ids.is_empty() == false, |st, _tx| st.mod_apply_batch(false)))
                .child(url_action_button("mods_selection_cancel_bar".into(), &cancel_label, false, true, |st, _tx| st.mod_toggle_selection_mode())),
        );
    }

    let snapshot = s.mods.as_ref().map(|mods| mods.snapshot().clone());
    if let Some(snapshot) = snapshot {
        if let Some(id) = &snapshot.install_notice {
            page = page.child(
                text(s.i18n.format("mods.view.installSuccess", &[("id", id)]))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(srgba(0x7dffa8, 0.85)),
            );
        }
        if let Some(id) = &snapshot.uninstall_notice {
            page = page.child(
                text(s.i18n.format("mods.view.uninstalled", &[("id", id)]))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(srgba(0x7dffa8, 0.85)),
            );
        }
        if let Some(error) = &snapshot.last_error {
            page = page.child(
                text(s.i18n.format("mods.view.installError", &[("error", error)]))
                    .font(TextStyle::new(11.0, 500.0))
                    .color(srgba(0xff8f8f, 0.9)),
            );
        }
        if let Some(results) = mods_search_results(s, &snapshot) {
            page = page.child(results);
        } else {
            if snapshot.rows.is_empty() && snapshot.market_catalog.is_none() {
                page = page.child(
                    col().padding(8.0).gap(3.0)
                        .child(text(s.i18n.t("mods.view.noMods")).font(label_style()).color(srgba(0xffffff, 0.8)))
                        .child(text(s.i18n.t("mods.view.noModsHint")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45))),
                );
            }
            page = page.child(mods_sectioned_results(s, &snapshot));
            if snapshot.market_catalog.is_some() || s.settings.desktop.mod_community_enabled {
                page = page.child(market_catalog_section(s, &snapshot));
            }
        }
        let directories = snapshot.directories.iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join(", ");
        let foot = if directories.is_empty() {
            s.i18n.t("mods.view.noDirectories").to_owned()
        } else {
            s.i18n.format("mods.view.scanDirectories", &[("directories", &directories)])
        };
        page = page.child(text(foot).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.35)).max_w(560.0));
    }
    page
}

/// Home section — grid view and scratchpad rows from home.toml. The
/// bravais/lattice wall rows are the lattice-surface slice; tab visibility
/// is a multi-toggle group deferred with it.
/// Upstream HomePage.tsx's card-style segmented — cover-only image cards
/// or the Polaroid-style card.
fn library_suite_chips(s: &AppState) -> El {
    let current = folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&s.settings.home.library_suite)
        .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais);
    chips_row(
        "home_library_suite_chips",
        [
            (folia_ui_rune::bravais::LibrarySuiteId::Bravais, "Bravais"),
            (folia_ui_rune::bravais::LibrarySuiteId::Grid, "Grid"),
        ]
        .into_iter()
        .map(|(suite, label)| {
            choice_chip(
                format!("home_library_suite_{}", suite.as_str()),
                label,
                current == suite,
                move |s: &mut AppState, _tx: &mut Tx| s.set_library_suite(suite.as_str()),
            )
        })
        .collect(),
    )
}

fn grid_card_style_chips(s: &AppState) -> El {
    use folia_store::GridCardStyle;
    let current = s.settings.home.grid3d_card_style;
    chips_row(
        "home_card_style_chips",
        [(GridCardStyle::Image, "options.grid3dCardStyleImage"), (GridCardStyle::Card, "options.grid3dCardStyleCard")]
            .into_iter()
            .map(|(mode, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("home_card_style_{key}"),
                    &label,
                    current == mode,
                    move |st: &mut AppState, _tx: &mut Tx| st.set_grid3d_card_style(mode),
                )
            })
            .collect(),
    )
}

/// Upstream HomePage.tsx's scratchpad handle-style choice — PictureChoice
/// upstream; the port uses the labelled chips like every other segmented
/// (the little pictures are the documented divergence).
fn scratchpad_style_chips(s: &AppState) -> El {
    use folia_store::ScratchpadHandleStyle;
    let current = s.settings.home.scratchpad.handle_style;
    chips_row(
        "home_scratchpad_style_chips",
        [
            (ScratchpadHandleStyle::Strip, "options.scratchpadHandleStyleStrip"),
            (ScratchpadHandleStyle::Line, "options.scratchpadHandleStyleLine"),
            (ScratchpadHandleStyle::Dot, "options.scratchpadHandleStyleDot"),
            (ScratchpadHandleStyle::Shapes, "options.scratchpadHandleStyleShapes"),
        ]
        .into_iter()
        .map(|(mode, key)| {
            let label = s.i18n.t(key).to_string();
            choice_chip(
                format!("home_scratchpad_style_{key}"),
                &label,
                current == mode,
                move |st: &mut AppState, _tx: &mut Tx| st.set_scratchpad_handle_style(mode),
            )
        })
        .collect(),
    )
}

/// A labelled percent slider control in the shape upstream rows put in the
/// control slot — 160px slider plus the formatted readout.
fn percent_slider(key: &'static str, min: f32, max: f32, value: f32, f: fn(&mut AppState, f32)) -> El {
    row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                key,
                min,
                max,
                Some(0.01),
                value,
                crate::widgets::SliderStyle::default(),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| f(s, v),
                move |s: &mut AppState, v: f32, _tx: &mut Tx| f(s, v),
            )),
        )
        .child(
            text(format!("{:.0}%", value * 100.0)).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.9)),
        )
}

/// Upstream BravaisWallGroup's wall-transparency segmented control.
fn wall_look_chips(s: &AppState) -> El {
    use folia_store::WallLook;
    let current = s.settings.appearance.wall.look;
    chips_row(
        "home_wall_look_chips",
        [
            (WallLook::Solid, "options.libraryWallLookSolid"),
            (WallLook::Partial, "options.libraryWallLookPartial"),
            (WallLook::Clear, "options.libraryWallLookClear"),
        ]
        .into_iter()
        .map(|(mode, key)| {
            let label = s.i18n.t(key).to_string();
            choice_chip(
                format!("home_wall_look_{key}"),
                &label,
                current == mode,
                move |st: &mut AppState, _tx: &mut Tx| {
                    st.settings.appearance.wall.look = mode;
                    st.settings.save_appearance();
                },
            )
        })
        .collect(),
    )
}

/// Upstream BravaisWallGroup's windows-per-block segmented control.
fn wall_windows_chips(s: &AppState) -> El {
    let current = s.settings.appearance.wall.windows_per_block.clamp(1, 6);
    chips_row(
        "home_wall_windows_chips",
        (1u8..=6)
            .map(|count| {
                choice_chip(
                    format!("home_wall_windows_{count}"),
                    &count.to_string(),
                    current == count,
                    move |st: &mut AppState, _tx: &mut Tx| {
                        st.settings.appearance.wall.windows_per_block = count;
                        st.settings.save_appearance();
                    },
                )
            })
            .collect(),
    )
}

/// Upstream HomePage's two-level capsule-entry chip rows. The port uses the
/// same chip control shape as its other multi-select rows; each chip toggles
/// one home entry independently.
fn home_entry_chips(s: &AppState, online: bool) -> El {
    let visibility = &s.settings.general.home_tabs_visibility;
    let entries: Vec<(&'static str, &'static str, bool)> = if online {
        vec![
            ("playlist", "home.playlists", visibility.playlist),
            ("radio", "home.radioTab", visibility.radio),
            ("explore", "home.explore", visibility.explore),
            ("albums", "home.albums", visibility.albums),
        ]
    } else {
        vec![
            ("folia", "home.foliaTab", visibility.folia),
            ("local", "localMusic.folder", visibility.local),
        ]
    };
    chips_row(
        if online { "home_online_entry_chips" } else { "home_entry_chips" },
        entries
            .into_iter()
            .map(|(id, label_key, checked)| {
                let label = s.i18n.t(label_key).to_string();
                choice_chip(
                    format!("home_entry_{id}"),
                    &label,
                    checked,
                    move |st: &mut AppState, _tx: &mut Tx| {
                        let visibility = &mut st.settings.general.home_tabs_visibility;
                        match id {
                            "folia" => visibility.folia = !visibility.folia,
                            "local" => visibility.local = !visibility.local,
                            "playlist" => visibility.playlist = !visibility.playlist,
                            "radio" => visibility.radio = !visibility.radio,
                            "explore" => visibility.explore = !visibility.explore,
                            "albums" => visibility.albums = !visibility.albums,
                            _ => {},
                        }
                        st.settings.save_general();
                    },
                )
            })
            .collect(),
    )
}

fn seam_direction_chips(s: &AppState) -> El {
    let current = s.settings.appearance.wall.seam_direction.clone();
    use folia_store::LibraryWallSeamDirection as Direction;
    let modes = [
        (Direction::Auto, "options.bravaisSeamDirectionAuto"),
        (Direction::AutoReverse, "options.bravaisSeamDirectionAutoReverse"),
        (Direction::Vertical, "options.bravaisSeamDirectionVertical"),
        (Direction::Horizontal, "options.bravaisSeamDirectionHorizontal"),
    ];
    chips_row(
        "home_seam_direction_chips",
        modes.into_iter().map(|(mode, key)| {
            let label = s.i18n.t(key).to_string();
            choice_chip(
                format!("home_seam_direction_{mode:?}"),
                &label,
                current == mode,
                move |st: &mut AppState, _tx: &mut Tx| {
                    st.settings.appearance.wall.seam_direction = mode;
                    st.settings.save_appearance();
                },
            )
        }).collect(),
    )
}

fn home_page(s: &AppState) -> El {
    let h = &s.settings.home;
    let wall = &s.settings.appearance.wall;
    let mut page = col().key("settings_page_home")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(setting_row(s, "home_row_library_suite", "options.librarySuite", library_suite_chips(s)))
        .child(settings_group_heading(s, "options.bravaisSettings"))
        .child(setting_row(s, "home_row_wall_look", "options.libraryWallLook", wall_look_chips(s)));
    if wall.look == folia_store::WallLook::Partial {
        page = page.child(setting_row(s, "home_row_wall_windows", "options.libraryWallWindows", wall_windows_chips(s)));
    }
    page = page
        .child(toggle_row(s, "home_wall_finite", "options.bravaisHomeFinite", h.library_wall_home_finite, |s, _| {
            let next = !s.settings.home.library_wall_home_finite;
            s.set_library_wall_home_finite(next);
        }))
        .child(toggle_row(s, "home_wall_stack_edges", "options.bravaisStackEdges", h.library_wall_stack_edges, |s, _| {
            let next = !s.settings.home.library_wall_stack_edges;
            s.set_library_wall_stack_edges(next);
        }))
        .child(toggle_row(s, "home_wall_collection_tilt", "options.bravaisCollectionTilt", h.library_wall_collection_tilt, |s, _| {
            let next = !s.settings.home.library_wall_collection_tilt;
            s.set_library_wall_collection_tilt(next);
        }))
        .child(setting_row(s, "home_row_seam_direction", "options.bravaisSeamDirection", seam_direction_chips(s)))
        .child(toggle_row(s, "home_wall_seam_clear", "options.bravaisSeamClear", wall.seam_clear, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.appearance.wall.seam_clear = !st.settings.appearance.wall.seam_clear;
            st.settings.save_appearance();
        }))
        .child(toggle_row(s, "home_wall_backdrop_lyrics", "options.bravaisBackdropLyrics", wall.backdrop_lyrics, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.appearance.wall.backdrop_lyrics = !st.settings.appearance.wall.backdrop_lyrics;
            st.settings.save_appearance();
        }))
        .child(toggle_row(s, "home_wall_backdrop_blur", "options.bravaisBackdropBlur", wall.backdrop_blur, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.appearance.wall.backdrop_blur = !st.settings.appearance.wall.backdrop_blur;
            st.settings.save_appearance();
        }))
        .child(settings_group_heading(s, "options.settingsHeadingHome"))
        .child(setting_row(s, "home_row_tabs_visibility", "options.homeTabsVisibility", home_entry_chips(s, false)))
        .child(setting_row(s, "home_row_online_tabs_visibility", "options.homeOnlineTabsVisibility", home_entry_chips(s, true)))
        .child(setting_row(s, "home_row_card_style", "options.grid3dCardStyle", grid_card_style_chips(s)))
        .child(toggle_row(s, "home_remember_position", "options.rememberHomeCardPosition", h.remember_home_card_position, |s, _| {
            let next = !s.settings.home.remember_home_card_position;
            s.set_remember_home_card_position(next);
        }))
        .child(settings_group_heading(s, "options.gridViewCardSettings"))
        .child(toggle_row(s, "home_full_bleed", "options.gridViewFullBleedCover", h.grid_view.full_bleed_cover, |s, _| {
            let next = !s.settings.home.grid_view.full_bleed_cover;
            s.set_grid_full_bleed(next);
        }));
    if h.grid_view.full_bleed_cover {
        page = page.child(toggle_row(s, "home_square_cards", "options.gridViewSquareCard", h.grid_view.square_cards, |s, _| {
            let next = !s.settings.home.grid_view.square_cards;
            s.set_grid_square_cards(next);
        }));
    }
    page = page
        .child(setting_row(s, "home_row_min_card_scale", "options.gridViewMinCardScale", percent_slider(
            "home_min_card_scale_slider", 0.2, 1.1, h.grid_view.min_card_scale,
            |s, v| s.set_grid_min_card_scale(v),
        )))
        .child(setting_row(s, "home_row_min_card_opacity", "options.gridViewMinCardOpacity", percent_slider(
            "home_min_card_opacity_slider", 0.0, 1.0, h.grid_view.min_card_opacity,
            |s, v| s.set_grid_min_card_opacity(v),
        )))
        .child(settings_group_heading(s, "options.scratchpadSettings"))
        .child(toggle_row(s, "home_scratchpad_handle", "options.scratchpadShowHandle", h.scratchpad.show_handle, |s, _| {
            let next = !s.settings.home.scratchpad.show_handle;
            s.set_scratchpad_handle(next);
        }));
    // Upstream Reveal: style and position only mean anything while the tab
    // is drawn.
    if h.scratchpad.show_handle {
        page = page
            .child(setting_row(s, "home_row_scratchpad_style", "options.scratchpadHandleStyle", scratchpad_style_chips(s)))
            .child(setting_row(s, "home_row_scratchpad_position", "options.scratchpadHandlePosition", percent_slider(
                "home_scratchpad_position_slider", 0.0, 1.0, h.scratchpad.handle_position,
                |s, v| s.set_scratchpad_handle_position(v),
            )));
    }
    page
}

fn platform_mark(key: String, source_id: &str, label: &str) -> El {
    let (letter, hex) = match source_id {
        "kugou" => ("K".to_owned(), 0x2563eb),
        "qq" => ("Q".to_owned(), 0x16a34a),
        "bodian" => ("波".to_owned(), 0x0d9488),
        "ytm" => ("Y".to_owned(), 0xe11d48),
        "spotify" => ("S".to_owned(), 0x22c55e),
        "apple" | "applemusic" => ("A".to_owned(), 0xfa243c),
        "fnmusic" | "fnos" => ("飞".to_owned(), 0x0891b2),
        "lxmusic" => ("洛".to_owned(), 0x2f9e6e),
        _ => (
            label.trim().chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned()),
            0x5d5d66,
        ),
    };
    el().key(key)
        .w(18.0)
        .h(18.0)
        .center()
        .radius(999.0)
        .fill(srgba(hex, 1.0))
        .child(text(letter).font(TextStyle::new(8.0, 700.0)).color(srgba(0xffffff, 0.95)))
}

fn source_state_control<F>(s: &AppState, key_prefix: String, value: &str, can_match_only: bool, f: F) -> El
where
    F: Fn(&mut AppState, &mut Tx, &'static str) + 'static,
{
    let set_state = std::rc::Rc::new(f);
    let state_key = match value {
        "matching" => "sourcesSettings.stateMatching",
        "disabled" => "sourcesSettings.stateDisabled",
        _ => "sourcesSettings.stateEnabled",
    };
    let label = s.i18n.t(state_key).to_string();
    let mut pill = row().h(28.0).items_center().radius(999.0).fill(st::fill()).padding(2.0);
    for next in ["enabled", "matching", "disabled"] {
        let chosen = value == next;
        let unavailable = next == "matching" && !can_match_only && !chosen;
        let accent = st::accent_dark();
        let mut dot = el()
            .w(if chosen { 12.0 } else { 6.0 })
            .h(if chosen { 12.0 } else { 6.0 })
            .radius(999.0);
        dot = if chosen {
            if next == "matching" {
                dot.fill(srgba(0xffffff, 0.0)).border(2.0, accent)
            } else if next == "disabled" {
                dot.fill(srgba(0xffffff, st::TEXT2_ALPHA))
            } else {
                dot.fill(accent)
            }
        } else {
            dot.fill(srgba(0xffffff, if unavailable { 0.16 } else { 0.34 }))
        };
        let mut button = el()
            .key(format!("{key_prefix}_{next}"))
            .w(24.0)
            .h(24.0)
            .center()
            .radius(999.0)
            .child(dot);
        if !unavailable {
            let set_state = std::rc::Rc::clone(&set_state);
            button = button.hover_fill(st::fill2()).on_press(move |st: &mut AppState, tx: &mut Tx| {
                (set_state)(st, tx, next);
            });
        }
        pill = pill.child(button);
    }
    row()
        .items_center()
        .gap(8.0)
        .child(el().w(76.0).child(text(label).font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, st::TEXT2_ALPHA))))
        .child(pill)
}

fn source_display_name(s: &AppState, source_id: &str, fallback: &str) -> String {
    // Folium source manifests localize the source entry separately from the mod's own
    // display name. English, Indonesian and Vietnamese all use these Latin labels upstream.
    if s.i18n.language().code().starts_with("zh") {
        return fallback.to_owned();
    }
    match source_id {
        "netease" => "NetEase Cloud Music".to_owned(),
        "kugou" => "KuGou Music".to_owned(),
        "qq" => "QQ Music".to_owned(),
        "bodian" => "Bodian Music".to_owned(),
        "ytm" => "YouTube Music".to_owned(),
        "spotify" => "Spotify".to_owned(),
        "apple" | "applemusic" | "appleMusic" => "Apple Music".to_owned(),
        "fnmusic" | "fnos" => "fnOS Music".to_owned(),
        "lxmusic" => "LX Music Source".to_owned(),
        _ => fallback.to_owned(),
    }
}

fn source_row(s: &AppState, key: String, source_id: &str, name: &str, hint: Option<String>, note: Option<String>, control: El) -> El {
    let name = source_display_name(s, source_id, name);
    let mut title = row()
        .items_center()
        .gap(8.0)
        .child(platform_mark(format!("{key}_mark"), source_id, &name))
        .child(text(name).font(TextStyle::new(st::ROW_LABEL_SIZE, st::ROW_LABEL_WEIGHT)).color(srgba(0xffffff, 0.92)));
    if note.is_some() {
        title = title.child(text("ⓘ").font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, st::TEXT3_ALPHA)));
    }
    let mut body = col().gap(3.0).child(title);
    if let Some(hint) = hint {
        body = body.child(text(hint).font(TextStyle::new(st::ROW_DESC_SIZE, 400.0)).color(srgba(0xffffff, st::TEXT2_ALPHA)).max_w(430.0));
    }
    row().key(key)
        .w_full()
        .pl(st::ROW_PAD_X)
        .pr(st::ROW_PAD_X)
        .pt(st::ROW_PAD_Y)
        .pb(st::ROW_PAD_Y)
        .items_center()
        .fill(st::card_dark())
        .child(body)
        .child(el().grow(1.0))
        .child(control)
}

/// The host's anonymous lyric fallback carries the remaining built-in platforms. Upstream registers
/// those entries with `metadataMatch`, so they may be switched to matching-only even before a source
/// mod takes the short id over.
pub(crate) fn host_source_can_match_only(source_id: &str) -> bool {
    matches!(source_id, "netease" | "qq" | "kugou")
}

/// Sources section — upstream SourcesSettingsPage's source-state list. Host-registered native
/// platforms come first, then the sources owned by installed Folium source mods.
fn sources_page(s: &AppState) -> El {
    let custom_only = s.settings.sources.custom_only;
    let mut page = col().key("settings_page_sources")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(settings_group_heading(s, "sourcesSettings.groupList"));

    let mut host_providers = Vec::new();
    if let Some(host) = s.online.as_ref() {
        for (id, name) in host.omni().providers() {
            if !host.omni().has_dynamic_provider(id) {
                host_providers.push((id.to_owned(), name.to_owned()));
            }
        }
    }
    let mod_rows = s
        .mods
        .as_ref()
        .map(|mods| {
            mods.snapshot()
                .rows
                .iter()
                .filter(|summary| !summary.sources.is_empty())
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if host_providers.is_empty() && mod_rows.is_empty() {
        page = page.child(mod_detail_line(s.i18n.t("sourcesSettings.empty").to_owned()));
    }

    let mut notices: Vec<El> = Vec::new();
    for summary in &mod_rows {
        if let Some((key, version, actionable)) = override_notice_parts(summary) {
            notices.push(mod_detail_line(s.i18n.format(&key, &[("version", &version), ("mod", &summary.name)])));
            if actionable {
                let mod_id = summary.id.clone();
                let label = s.i18n.t("sourcesSettings.actionConfirmOverride").to_owned();
                notices.push(url_action_button(format!("sources_override_confirm_{}", summary.id), &label, true, true, move |st, _tx| {
                    st.mod_confirm_override(&mod_id);
                }));
            }
        }
        if let Some(pending) = s.mods.as_ref().and_then(|mods| mods.snapshot().pending_override_confirm.clone())
            && pending.mod_id == summary.id
        {
            notices.push(override_confirmation_details(s, summary, &pending));
        }
        if summary.tier == folia_mods::ModTier::Override {
            notices.push(mod_detail_line(s.i18n.format(
                "sourcesSettings.notice_override-running",
                &[("mod", &summary.name), ("version", summary.version.as_deref().unwrap_or("?"))],
            )));
        }
        if let Some(other) = &summary.shadowed_by {
            notices.push(mod_detail_line(s.i18n.format("sourcesSettings.notice_shadowed", &[("mod", &summary.name), ("other", other)])));
        }
    }
    if !notices.is_empty() {
        page = page.child(mod_detail_heading(s.i18n.t("sourcesSettings.groupNotices").to_owned()));
        for notice in notices {
            page = page.child(notice);
        }
    }

    for (id, name) in host_providers {
        let state = s.source_states.get(&id).map(String::as_str).unwrap_or("enabled");
        let note = s.i18n.t("sourcesSettings.hostNote").to_owned();
        let source_id = id.clone();
        let control = source_state_control(
            s,
            format!("host_source_{id}"),
            state,
            host_source_can_match_only(&id),
            move |st: &mut AppState, _tx: &mut Tx, next| {
                st.set_host_source_state(&source_id, next);
            },
        );
        page = page.child(source_row(s, format!("source_row_{id}"), &id, &name, None, Some(note), control));
    }

    for summary in mod_rows {
        let tier_key = if summary.sources.iter().any(|source| source.takeover) {
            "sourcesSettings.tierTakeover"
        } else {
            "sourcesSettings.tierUser"
        };
        for source in summary.sources {
            let source_id = source.id.clone();
            let control = source_state_control(
                s,
                format!("settings_source_{}", source.id),
                &source.state,
                source.can_match_only,
                move |st: &mut AppState, _tx: &mut Tx, next| {
                    st.mod_set_source_state(&source_id, next);
                },
            );
            let tier_hint = if tier_key == "sourcesSettings.tierBuiltin" { None } else { Some(s.i18n.t(tier_key).to_owned()) };
            page = page.child(source_row(
                s,
                format!("source_row_{}", source.id),
                &source.id,
                &source.name,
                tier_hint,
                None,
                control,
            ));
        }
        for claim in &summary.unconfirmed_claims {
            page = page.child(mod_detail_line(s.i18n.format(
                "sourcesSettings.notice_claim-unconfirmed",
                &[("mod", &summary.name), ("source", claim)],
            )));
            let source_id = claim.clone();
            let mod_id = summary.id.clone();
            let assign_label = s.i18n.t("sourcesSettings.actionAssignClaim").to_owned();
            page = page.child(url_action_button(format!("assign_claim_{}_{}", summary.id, claim), &assign_label, false, true, move |st, _tx| {
                st.mod_assign_source_claim(&source_id, &mod_id);
            }));
        }
        if s.mods.as_ref().and_then(|mods| mods.snapshot().pending_enable.clone()).is_some_and(|pending| pending.id == summary.id)
            && let Some(pending) = s.mods.as_ref().and_then(|mods| mods.snapshot().pending_enable.clone())
        {
            page = page.child(mod_detail_heading(s.i18n.t("mods.confirm.title").to_owned()));
            page = page.child(mod_detail_line(s.i18n.format("mods.confirm.message", &[("name", &summary.name), ("id", &summary.id)])));
            page = page.child(mod_detail_line(s.i18n.t("mods.confirm.risk").to_owned()));
            page = page.child(mod_detail_line(s.i18n.format("mods.view.digest", &[("digest", &folia_mods::short_digest(&pending.digest))])));
            let confirm_id = summary.id.clone();
            let cancel_label = s.i18n.t("mods.confirm.cancel").to_owned();
            let confirm_label = s.i18n.t("mods.confirm.enableAnyway").to_owned();
            page = page.child(
                row()
                    .gap(8.0)
                    .child(url_action_button(format!("source_enable_cancel_{}", summary.id), &cancel_label, false, true, |st, _tx| st.mod_enable_cancel()))
                    .child(url_action_button(format!("source_enable_confirm_{}", summary.id), &confirm_label, true, true, move |st, _tx| {
                        st.mod_enable_confirm(&confirm_id);
                    })),
            );
        }
    }

    page = page.child(mod_detail_line(s.i18n.t("sourcesSettings.listFoot").to_owned()));

    let zip_label = s.i18n.t("sourcesSettings.installZipButton").to_owned();
    let install_label = s.i18n.t("sourcesSettings.installButton").to_owned();
    let navidrome_label = s.i18n.t("sourcesSettings.navidromeButton").to_owned();
    page = page
        .child(settings_group_heading(s, "sourcesSettings.groupInstall"))
        .child(setting_row(
            s,
            "sources_row_install_zip",
            "sourcesSettings.installZipLabel",
            url_action_button("sources_install_zip".into(), &zip_label, false, true, |st: &mut AppState, _tx: &mut Tx| {
                st.mod_install_zip_pick();
            }),
        ))
        .child(setting_row(
            s,
            "sources_row_install_mod",
            "sourcesSettings.installLabel",
            url_action_button("sources_open_mods".into(), &install_label, false, true, |st: &mut AppState, _tx: &mut Tx| {
                st.open_settings(SettingsSection::Mods);
            }),
        ))
        .child(settings_group_heading(s, "sourcesSettings.groupOther"))
        .child(setting_row(
            s,
            "sources_row_navidrome",
            "sourcesSettings.navidromeLabel",
            url_action_button("sources_connect_navidrome".into(), &navidrome_label, false, true, |st: &mut AppState, _tx: &mut Tx| {
                st.open_settings(SettingsSection::Integration);
            }),
        ));
    page.child(toggle_row(s, "sources_custom_only", "options.sourceCustomOnly", custom_only, |s, _| {
        let next = !s.settings.sources.custom_only;
        s.set_source_custom_only(next);
    }))
}

/// About section — version info plus the update-check toggle. Download /
/// release-notes rows are actions; private distribution is a build-mode
/// surface.
fn about_page(s: &AppState) -> El {
    let check = s.settings.general.auto_check_update;
    col().key("settings_page_about")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(
            row().key("about_row_version")
                .w_full()
                .h(44.0)
                .items_center()
                .child(text(s.i18n.t("update.currentVersion")).font(label_style()).color(srgba(0xffffff, 0.85)))
                .child(el().grow(1.0))
                .child(text(env!("CARGO_PKG_VERSION")).font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.9))),
        )
        .child(toggle_row(s, "about_auto_update", "update.checkForUpdates", check, |s, _| {
            let next = !s.settings.general.auto_check_update;
            s.set_auto_check_update(next);
        }))
        .child(
            row().key("about_help_buttons").w_full().gap(8.0).padding(4.0)
                .child(url_action_button("about_open_guide".into(), "User guide", true, true, |s: &mut AppState, _tx: &mut Tx| {
                    s.open_help_modal(crate::help_ui::HelpTab::Guide);
                }))
                .child(url_action_button("about_open_releases".into(), "Release notes", false, true, |s: &mut AppState, _tx: &mut Tx| {
                    s.open_help_modal(crate::help_ui::HelpTab::Releases);
                })),
        )
        .child(update_check_row(s))
        .children(update_outcome_rows(s))
}

/// The manual check row — upstream GeneralPage's check button with its
/// status badge reduced to a status line: the port's update surface ends at
/// the release page (update.installScope states why in-app).
fn update_check_row(s: &AppState) -> El {
    use crate::update_host::UpdateStatus;
    let checking = matches!(s.update.status, UpdateStatus::Checking);
    let label = if checking { s.i18n.t("update.checkingButton").to_owned() } else { s.i18n.t("update.checkForUpdates").to_owned() };
    let status_text = match &s.update.status {
        UpdateStatus::Unchecked => None,
        UpdateStatus::Checking => Some(s.i18n.t("update.checking").to_owned()),
        UpdateStatus::UpToDate => Some(s.i18n.format("update.upToDate", &[("version", env!("CARGO_PKG_VERSION"))])),
        UpdateStatus::Available { version, .. } => Some(s.i18n.format("update.availableHint", &[("version", version)])),
        UpdateStatus::Failed(error) => Some(s.i18n.format("update.failed", &[("error", error)])),
    };
    let mut block = col().gap(3.0).child(text(s.i18n.t("update.checkHint")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)));
    if let Some(status) = status_text {
        let error = matches!(s.update.status, UpdateStatus::Failed(_));
        block = block.child(text(status).font(TextStyle::new(11.5, 400.0)).color(if error { srgba(0xff6b6b, 0.9) } else { srgba(0xffffff, 0.6) }));
    }
    row().key("about_update_check_row")
        .w_full()
        .h(44.0)
        .items_center()
        .child(block)
        .child(el().grow(1.0))
        .child(url_action_button("about_check_now".into(), &label, false, !checking, |s, _| {
            crate::update_host::check_now(s);
        }))
}

/// What a found update offers: the download button opening its release
/// page — upstream FoundUpdateRow's GitHub source, the one source the port
/// carries. The private-distribution hint rides along since the repository
/// is private and a missing token is the expected failure.
fn update_outcome_rows(s: &AppState) -> Vec<El> {
    use crate::update_host::UpdateStatus;
    let mut rows = Vec::new();
    if let UpdateStatus::Available { page_url, .. } = &s.update.status {
        let url = page_url.clone();
        let label = s.i18n.t("update.download").to_owned();
        rows.push(
            row().key("about_update_available_row")
                .w_full()
                .h(44.0)
                .items_center()
                .child(text(s.i18n.t("update.downloadHint")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.45)).max_w(420.0))
                .child(el().grow(1.0))
                .child(url_action_button("about_open_release".into(), &label, true, true, move |_s, _tx| {
                    if crate::external_url::open_external_url(&url).is_err() {
                        tracing::warn!("[update] could not open the release page");
                    }
                })),
        );
    }
    if matches!(s.update.status, UpdateStatus::Failed(_)) {
        rows.push(
            row().key("about_update_private_hint")
                .w_full()
                .items_center()
                .child(text(s.i18n.t("update.privateDistributionHint")).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.4)).max_w(460.0)),
        );
    }
    rows
}


/// One row of an expandable command picker — title with a tint when it is
/// the current value.
fn pick_row(key: String, label: String, active: bool, f: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    el().key(key)
        .role("button")
        .w_full()
        .h(26.0)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(if active { srgba(0xf4f4f5, 0.35) } else { srgba(0xffffff, 0.0) })
        .on_press(f)
        .child(
            text(label).font(TextStyle::new(12.0, 400.0)).color(srgba(0xffffff, 0.85)),
        )
}

/// Shortcuts section — the six global media hotkeys with key-grab capture:
/// click a row, it focuses and captures the next key combination (Escape
/// cancels, conflicts stay in capture showing the error). The original's
/// capture records modifier-only presses live; rune reports the modifier
/// snapshot with the key itself, which covers the same outcomes.
fn shortcuts_page(s: &AppState) -> El {
    use crate::state::HotkeyAction;
    let mut page = col().key("settings_page_shortcuts")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0);

    // ── The palette group — upstream InteractionPage's first group: the
    // three pinned command slots, then the one custom shortcut (Alt +
    // letter) and the command it runs. The Selects are adapted as
    // expandable inline lists, the letter capture reuses the hotkey
    // capture machine.
    page = page.child(
        row().key("interaction_palette_heading")
            .w_full()
            .padding(4.0)
            .child(
                text(s.i18n.t("options.settingsHeadingCommandPalette"))
                    .font(TextStyle::new(12.0, 600.0))
                    .color(srgba(0xffffff, 0.45)),
            ),
    );

    // Pinned commands: one row with the three slot buttons.
    let mut slots = row().key("pinned_slots").gap(8.0);
    for slot in 0..3 {
        let current = s.settings.interaction.pinned_commands[slot].as_deref();
        let title = current
            .and_then(|id| crate::palette::COMMANDS.iter().find(|c| c.upstream_id == id))
            .map(|c| c.title.to_string())
            .unwrap_or_else(|| s.i18n.t("options.pinnedCommandNone").to_owned());
        let open = s.interaction_picker == Some(crate::state::InteractionPicker::PinnedSlot(slot));
        slots = slots.child(
            el().key(format!("pinned_slot_{slot}"))
                .min_w(0.0)
                .h(28.0)
                .px(10.0)
                .center()
                .radius(8.0)
                .fill(if open { srgba(0xf4f4f5, 0.5) } else { srgba(0xffffff, 0.08) })
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    s.toggle_interaction_picker(crate::state::InteractionPicker::PinnedSlot(slot));
                })
                .child(
                    text(title).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85)),
                ),
        );
    }
    page = page.child(
        row().key("pinned_row")
            .w_full()
            .h(44.0)
            .items_center()
            .child(text(s.i18n.t("options.pinnedCommands")).font(label_style()).color(srgba(0xffffff, 0.85)))
            .child(el().grow(1.0))
            .child(slots),
    );

    // The pinned-slot picker list: "none" first, then every command not
    // pinned in another slot — upstream's per-slot option filtering.
    if let Some(crate::state::InteractionPicker::PinnedSlot(open_slot)) = s.interaction_picker {
        let mut list = col().key("pinned_picker").h(220.0).gap(1.0)
            .fill(srgba(0x000000, 0.25))
            .radius(8.0)
            .padding(4.0)
            .scroll(rune::ScrollSpec::default());
        let none_label = s.i18n.t("options.pinnedCommandNone").to_owned();
        list = list.child(pick_row("pinned_pick_none".to_string(), none_label, false, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_pinned_command(open_slot, None);
        }));
        for command in crate::palette::COMMANDS.iter() {
            // A command pinned in one slot is not offered in the others.
            let pinned_elsewhere = s.settings.interaction.pinned_commands.iter().enumerate()
                .any(|(i, id)| i != open_slot && id.as_deref() == Some(command.upstream_id));
            if pinned_elsewhere {
                continue;
            }
            let active = s.settings.interaction.pinned_commands[open_slot].as_deref() == Some(command.upstream_id);
            let id = command.upstream_id.to_string();
            let title = command.title.to_string();
            list = list.child(pick_row(
                format!("pinned_pick_{}", command.upstream_id),
                title,
                active,
                move |s: &mut AppState, _tx: &mut Tx| s.set_pinned_command(open_slot, Some(id.clone())),
            ));
        }
        page = page.child(folia_ui_rune::scrollbar::with_scrollbar(list, "pinned_picker").w_full());
    }

    // The custom shortcut row: the letter capture chip, then the command
    // picker button.
    let letter = s.settings.interaction.custom_shortcut_letter.clone();
    let capturing = s.capturing_shortcut_letter;
    let error = if capturing { s.shortcut_letter_error.clone() } else { None };
    let letter_caption = if capturing {
        match error.as_deref() {
            Some("taken") => s.i18n.t("options.customShortcutTaken").to_owned(),
            Some("letters-only") => s.i18n.t("options.customShortcutLettersOnly").to_owned(),
            _ => "press a letter…".to_owned(),
        }
    } else if letter.is_empty() {
        "—".to_owned()
    } else {
        format!("Alt + {}", letter.to_uppercase())
    };
    let mut letter_cap = el().key("shortcut_letter_cap")
        .h(28.0)
        .px(12.0)
        .center()
        .radius(8.0)
        .fill(if capturing {
            if error.is_some() { srgba(0xff4455, 0.3) } else { srgba(0xf4f4f5, 0.5) }
        } else {
            srgba(0xffffff, 0.08)
        })
        .focusable(true)
        .on_press(|s: &mut AppState, _tx: &mut Tx| s.begin_shortcut_letter_capture())
        .on_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
            if s.capturing_shortcut_letter {
                s.capture_shortcut_letter_key(ev);
                true
            } else {
                false
            }
        })
        .child(
            text(letter_caption)
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, if capturing { 1.0 } else { 0.85 })),
        );
    if capturing {
        letter_cap = letter_cap.autofocus();
    }

    let command_title = {
        let id = s.settings.interaction.custom_shortcut_command.as_str();
        if id.is_empty() {
            s.i18n.t("options.customShortcutNoCommand").to_owned()
        } else {
            crate::palette::COMMANDS.iter().find(|c| c.upstream_id == id)
                .map(|c| c.title.to_string())
                .unwrap_or_else(|| s.i18n.t("options.customShortcutNoCommand").to_owned())
        }
    };
    let cmd_open = s.interaction_picker == Some(crate::state::InteractionPicker::ShortcutCommand);
    let cmd_button = el().key("shortcut_command_pick")
        .min_w(0.0)
        .h(28.0)
        .px(10.0)
        .center()
        .radius(8.0)
        .fill(if cmd_open { srgba(0xf4f4f5, 0.5) } else { srgba(0xffffff, 0.08) })
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            s.toggle_interaction_picker(crate::state::InteractionPicker::ShortcutCommand);
        })
        .child(
            text(command_title).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.85)),
        );

    page = page.child(
        row().key("shortcut_row")
            .w_full()
            .h(44.0)
            .items_center()
            .gap(8.0)
            .child(text(s.i18n.t("options.customShortcut")).font(label_style()).color(srgba(0xffffff, 0.85)))
            .child(el().grow(1.0))
            .child(letter_cap)
            .child(cmd_button),
    );

    // The shortcut-command picker list: upstream offers commands that work
    // anywhere (no scope) — every command in the rune registry is global,
    // so the list is the whole registry, "none" first.
    if s.interaction_picker == Some(crate::state::InteractionPicker::ShortcutCommand) {
        let mut list = col().key("shortcut_cmd_picker").h(220.0).gap(1.0)
            .fill(srgba(0x000000, 0.25))
            .radius(8.0)
            .padding(4.0)
            .scroll(rune::ScrollSpec::default());
        let none_label = s.i18n.t("options.customShortcutNoCommand").to_owned();
        list = list.child(pick_row("shortcut_pick_none".to_string(), none_label, false, move |s: &mut AppState, _tx: &mut Tx| {
            s.set_custom_shortcut_command(None);
        }));
        for command in crate::palette::COMMANDS.iter() {
            let active = s.settings.interaction.custom_shortcut_command == command.upstream_id;
            let id = command.upstream_id.to_string();
            let title = command.title.to_string();
            list = list.child(pick_row(
                format!("shortcut_pick_{}", command.upstream_id),
                title,
                active,
                move |s: &mut AppState, _tx: &mut Tx| s.set_custom_shortcut_command(Some(id.clone())),
            ));
        }
        page = page.child(folia_ui_rune::scrollbar::with_scrollbar(list, "shortcut_cmd_picker").w_full());
    }

    for action in HotkeyAction::ALL {
        let binding = action.binding(&s.settings.desktop.hotkeys).to_owned();
        let capturing = s.capturing_hotkey == Some(action);
        let conflict = capturing && s.hotkey_capture_error.is_some();
        let registration_error = if binding.is_empty() { None } else { crate::global_shortcuts::registration_failure(&binding) };
        let registration_failed = registration_error.is_some();

        let caption = if capturing {
            if conflict { "conflict — press another combination".to_owned() } else { "press keys…".to_owned() }
        } else if binding.is_empty() {
            "—".to_owned()
        } else if let Some(error) = registration_error {
            let reason = if matches!(error, rune::ShortcutError::Conflict) {
                s.i18n.t("options.hotkeyRegistrationConflict")
            } else {
                s.i18n.t("options.hotkeyRegistrationUnavailable")
            };
            format!("{binding} — {reason}")
        } else {
            binding
        };

        let mut cap = el().key(format!("hotkey_cap_{}", action.id()))
            .h(28.0)
            .px(12.0)
            .center()
            .radius(8.0)
            .fill(if capturing {
                if conflict { srgba(0xff4455, 0.3) } else { srgba(0x7c5cff, 0.5) }
            } else if registration_failed {
                srgba(0xff4455, 0.22)
            } else {
                srgba(0xffffff, 0.08)
            })
            .focusable(true)
            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.begin_hotkey_capture(action))
            .on_key(|s: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                if s.capturing_hotkey.is_some() {
                    s.capture_hotkey_key(ev);
                    true
                } else {
                    false
                }
            })
            .child(
                text(caption)
                    .font(TextStyle::new(12.0, 500.0))
                    .color(srgba(0xffffff, if capturing { 1.0 } else { 0.85 })),
            );
        if capturing {
            cap = cap.autofocus();
        }

        page = page.child(
            row().key(format!("hotkey_row_{}", action.id()))
                .w_full()
                .h(44.0)
                .items_center()
                .child(text(s.i18n.t(action.label_key())).font(label_style()).color(srgba(0xffffff, 0.85)))
                .child(el().grow(1.0))
                .child(cap),
        );
    }
    page
}


/// Graphics section — the original's PERFORMANCE and MOTION groups:
/// quality/power toggles, GPU preference, lyric render quality, frame
/// rate, and the reduce-motion surface table. `perfCheck` is an action
/// row (runs the benchmark), not a setting — the perf harness slice owns it.
fn graphics_page(s: &AppState) -> El {
    use folia_core::{LYRIC_RENDER_SCALES, LyricAntialias};
    use folia_store::{FrameRate, GpuPreference, MotionSurface};
    let g = &s.settings.graphics;

    let gpu = chips_row(
        "graphics_gpu_chips",
        GpuPreference::ALL
            .into_iter()
            .map(|p| {
                let key_suffix = format!("{p:?}");
                let id = key_suffix.to_lowercase();
                let label = s.i18n.t(&format!("options.gpuPreference{key_suffix}")).to_string();
                choice_chip(
                    format!("graphics_gpu_{id}"),
                    &label,
                    g.gpu_preference == p,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_gpu_preference(p),
                )
            })
            .collect(),
    );

    let scale = chips_row(
        "graphics_scale_chips",
        LYRIC_RENDER_SCALES
            .into_iter()
            .map(|v| {
                let id = format!("{v}");
                choice_chip(
                    format!("graphics_scale_{id}"),
                    &format!("{v}x"),
                    (g.lyric_render_quality.scale - v).abs() < 0.001,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_lyric_render_scale(v),
                )
            })
            .collect(),
    );

    let antialias = chips_row(
        "graphics_aa_chips",
        [LyricAntialias::Auto, LyricAntialias::On, LyricAntialias::Off]
            .into_iter()
            .map(|a| {
                let key_suffix = format!("{a:?}");
                let id = key_suffix.to_lowercase();
                let label = s.i18n.t(&format!("options.lyricAntialias{key_suffix}")).to_string();
                choice_chip(
                    format!("graphics_aa_{id}"),
                    &label,
                    g.lyric_render_quality.antialias == a,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_lyric_antialias(a),
                )
            })
            .collect(),
    );

    let rates: [(FrameRate, &str); 5] = [
        (FrameRate::Fps30, "30 FPS"),
        (FrameRate::Fps45, "45 FPS"),
        (FrameRate::Fps60, "60 FPS"),
        (FrameRate::Fps90, "90 FPS"),
        (FrameRate::Fps120, "120 FPS"),
    ];
    let frame_rate = chips_row(
        "graphics_fps_chips",
        rates
            .into_iter()
            .map(|(r, id)| {
                let chip_id = id.trim_end_matches(" FPS");
                choice_chip(
                    format!("graphics_fps_{chip_id}"),
                    id,
                    s.settings.appearance.frame_rate == r,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_frame_rate(r),
                )
            })
            .collect(),
    );

    let frame_rate_limited = s.settings.appearance.frame_rate != FrameRate::Display;
    let perf_check_label = s.i18n.t("options.perfCheckRun").to_string();
    let perf_check = url_action_button(
        "graphics_perf_check_run".into(),
        &perf_check_label,
        false,
        true,
        |_st: &mut AppState, _tx: &mut Tx| {},
    );

    let mut page = col().key("settings_page_graphics")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(settings_group_heading(s, "options.labPerformanceSection"))
        .child(setting_row(s, "graphics_row_perf_check", "options.perfCheck", perf_check))
        .child(toggle_row(s, "graphics_static_mode", "options.enableStaticMode", g.static_mode, |s, _| {
            let next = !s.settings.graphics.static_mode;
            s.set_static_mode(next);
        }))
        .child(toggle_row(s, "graphics_home_bg", "options.disableHomeDynamicBackground", g.disable_home_dynamic_background, |s, _| {
            let next = !s.settings.graphics.disable_home_dynamic_background;
            s.set_disable_home_dynamic_background(next);
        }))
        .child(toggle_row(s, "graphics_native_blur", "options.enablePlayerPageNativeBlur", g.enable_player_page_native_blur, |s, _| {
            let next = !s.settings.graphics.enable_player_page_native_blur;
            s.set_native_blur(next);
        }))
        .child(toggle_row(s, "graphics_frame_rate", "options.visualizerFrameRate", frame_rate_limited, |s, _| {
            let next = if s.settings.appearance.frame_rate == FrameRate::Display { FrameRate::Fps120 } else { FrameRate::Display };
            s.set_frame_rate(next);
        }));
    if frame_rate_limited {
        page = page.child(setting_row(s, "graphics_row_fps", "options.visualizerFrameRateValue", frame_rate));
    }
    page = page
        .child(setting_row(s, "graphics_row_scale", "options.lyricRenderScale", scale))
        .child(setting_row(s, "graphics_row_aa", "options.lyricAntialias", antialias))
        .child(toggle_row(s, "graphics_throttling", "options.backgroundThrottling", g.background_throttling, |s, _| {
            let next = !s.settings.graphics.background_throttling;
            s.set_background_throttling(next);
        }))
        .child(toggle_row(s, "graphics_glow_quantize", "options.glowBlurQuantize", g.glow_blur_quantize, |s, _| {
            let next = !s.settings.graphics.glow_blur_quantize;
            s.set_glow_blur_quantize(next);
        }))
        .child(setting_row(s, "graphics_row_gpu", "options.gpuPreference", gpu))
        .child(settings_group_heading(s, "options.reduceMotionSection"))
        .child(toggle_row(s, "graphics_motion_system", "options.reduceMotionFollowSystem", g.motion.follow_system, |s, _| {
            let next = !s.settings.graphics.motion.follow_system;
            s.set_motion_follow_system(next);
        }));

    let motion_rows: [(MotionSurface, &str, &str); 6] = [
        (MotionSurface::Lattice, "options.reduceMotionLattice", "lattice"),
        (MotionSurface::TransitionOverlay, "options.reduceMotionTransitionOverlay", "transition_overlay"),
        (MotionSurface::CollectionMorph, "options.reduceMotionCollectionMorph", "collection_morph"),
        (MotionSurface::MonetBackground, "options.reduceMotionMonetBackground", "monet_background"),
        (MotionSurface::UiMicroMotion, "options.reduceMotionUiMicroMotion", "ui_micro_motion"),
        (MotionSurface::SettingsScroll, "options.reduceMotionSettingsScroll", "settings_scroll"),
    ];
    for (surface, label, id) in motion_rows {
        let on = match surface {
            MotionSurface::Lattice => g.motion.lattice,
            MotionSurface::TransitionOverlay => g.motion.transition_overlay,
            MotionSurface::CollectionMorph => g.motion.collection_morph,
            MotionSurface::MonetBackground => g.motion.monet_background,
            MotionSurface::UiMicroMotion => g.motion.ui_micro_motion,
            MotionSurface::SettingsScroll => g.motion.settings_scroll,
        };
        let key: &'static str = match id {
            "lattice" => "graphics_motion_lattice",
            "transition_overlay" => "graphics_motion_transition",
            "collection_morph" => "graphics_motion_morph",
            "monet_background" => "graphics_motion_monet",
            "ui_micro_motion" => "graphics_motion_micro",
            _ => "graphics_motion_scroll",
        };
        page = page.child(toggle_row(s, key, label, on, move |s, _| {
            let current = match surface {
                MotionSurface::Lattice => s.settings.graphics.motion.lattice,
                MotionSurface::TransitionOverlay => s.settings.graphics.motion.transition_overlay,
                MotionSurface::CollectionMorph => s.settings.graphics.motion.collection_morph,
                MotionSurface::MonetBackground => s.settings.graphics.motion.monet_background,
                MotionSurface::UiMicroMotion => s.settings.graphics.motion.ui_micro_motion,
                MotionSurface::SettingsScroll => s.settings.graphics.motion.settings_scroll,
            };
            s.set_motion_surface(surface, !current);
        }));
    }
    page
}

/// Player section — the lattice/wall rows (WallAppearance inside
/// appearance.toml), hide-explicit, and the bottom-bar offset slider with
/// the original's drag-waiting persistence: continuous in-memory updates
/// during the drag, disk commit on release. Rows deferred because their
/// schema was never extracted from the iced app into folia-store:
/// playbackEntryView, latticeWallForm, stageTrackPillMode,
/// videoLayerEnabled, hidePlayerProgressBar — porting them means
/// inventing store schema, which is a schema-design decision.

/// Upstream PlayerPage.tsx's entry-view choice — where pressing play lands.
fn entry_view_chips(s: &AppState) -> El {
    use folia_store::PlaybackEntryView;
    let current = s.settings.playback.entry_view;
    let modes = [
        (PlaybackEntryView::Player, "options.playbackEntryViewPlayer"),
        (PlaybackEntryView::Lattice, "options.playbackEntryViewLattice"),
        (PlaybackEntryView::Stay, "options.playbackEntryViewStay"),
    ];
    chips_row(
        "player_entry_view_chips",
        modes
            .into_iter()
            .map(|(mode, key)| {
                let label = s.i18n.t(key).to_string();
                choice_chip(
                    format!("player_entry_view_{key}"),
                    &label,
                    current == mode,
                    move |s: &mut AppState, _tx: &mut Tx| {
                        s.settings.playback.entry_view = mode;
                        s.settings.save_playback();
                    },
                )
            })
            .collect(),
    )
}

/// Upstream `PlayerControlLayoutEditor.tsx` adapted to Rune: edits the shared
/// primary/secondary slots (used by both the player capsule and Lattice chrome)
/// and the capsule floating island using `place_player_control`.
fn player_control_layout_editor(s: &AppState) -> El {
    use folia_ui_rune::slots::{
        CAPSULE_ISLAND_MAX, ControlLayout, ControlPlacement, DEFAULT_CAPSULE_ISLAND,
        DEFAULT_SLOT_PRIMARY, DEFAULT_SLOT_SECONDARY, PLAYER_CONTROL_SLOT_OPTIONS, SlotAction,
        place_player_control,
    };

    let layout = s.control_layout();
    let short_name = |a: SlotAction| -> &'static str {
        match a {
            SlotAction::Loop => "Loop",
            SlotAction::Prev => "Prev",
            SlotAction::Next => "Next",
            SlotAction::Shuffle => "Shuffle",
            SlotAction::Like => "Like",
            SlotAction::LyricsTimeline => "Lyrics",
            SlotAction::Volume => "Vol",
            SlotAction::Queue => "Queue",
            SlotAction::SongWall => "Wall",
            SlotAction::SleepTimer => "Timer",
            SlotAction::Locate => "Locate",
            SlotAction::MarkMoment => "Mark",
            SlotAction::AddToPlaylist => "Playlist",
            SlotAction::Subtitles => "Sub",
            SlotAction::LyricStyle => "Style",
        }
    };

    // Floating island row: reorder left/right or remove back to pool.
    let mut island_row = row().key("pcle_island_row").gap(4.0).items_center();
    for (idx, &action) in layout.island.iter().enumerate() {
        let can_left = idx > 0;
        let can_right = idx + 1 < layout.island.len();
        let mut tile = row()
            .key(format!("pcle_island_{}", action.id()))
            .h(26.0)
            .px(6.0)
            .gap(4.0)
            .items_center()
            .radius(6.0)
            .fill(srgba(0xf4f4f5, 0.25));
        if can_left {
            let target_idx = idx - 1;
            tile = tile.child(
                el().key(format!("pcle_island_l_{}", action.id()))
                    .px(3.0)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let cur = s.control_layout();
                        if let Some(next) = place_player_control(&cur, action, ControlPlacement::Island(target_idx)) {
                            s.set_control_layout(next);
                        }
                    })
                    .child(text("‹").font(TextStyle::new(11.0, 600.0)).color(srgba(0xffffff, 0.8))),
            );
        }
        tile = tile.child(
            text(short_name(action))
                .font(TextStyle::new(11.0, 500.0))
                .color(srgba(0xffffff, 0.92)),
        );
        if can_right {
            let target_idx = idx + 1;
            tile = tile.child(
                el().key(format!("pcle_island_r_{}", action.id()))
                    .px(3.0)
                    .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                        let cur = s.control_layout();
                        if let Some(next) = place_player_control(&cur, action, ControlPlacement::Island(target_idx)) {
                            s.set_control_layout(next);
                        }
                    })
                    .child(text("›").font(TextStyle::new(11.0, 600.0)).color(srgba(0xffffff, 0.8))),
            );
        }
        tile = tile.child(
            el().key(format!("pcle_island_rm_{}", action.id()))
                .px(3.0)
                .on_press(move |s: &mut AppState, _tx: &mut Tx| {
                    let cur = s.control_layout();
                    if let Some(next) = place_player_control(&cur, action, ControlPlacement::Pool) {
                        s.set_control_layout(next);
                    }
                })
                .child(text("−").font(TextStyle::new(11.0, 700.0)).color(srgba(0xffffff, 0.7))),
        );
        island_row = island_row.child(tile);
    }

    // Primary & Secondary slot rows (shared by player capsule + Lattice chrome).
    let slot_picker = |key_prefix: &'static str, is_primary: bool, active: SlotAction| {
        let mut r = row().key(format!("pcle_slot_{key_prefix}")).gap(4.0).items_center();
        for &opt in PLAYER_CONTROL_SLOT_OPTIONS {
            r = r.child(choice_chip(
                format!("pcle_{key_prefix}_{}", opt.id()),
                short_name(opt),
                opt == active,
                move |s: &mut AppState, _tx: &mut Tx| {
                    let cur = s.control_layout();
                    if let Some(next) = place_player_control(&cur, opt, ControlPlacement::Slot(is_primary)) {
                        s.set_control_layout(next);
                    }
                },
            ));
        }
        r
    };

    // Pool of actions not currently in slots or island; click adds to island end.
    let island_full = layout.island.len() >= CAPSULE_ISLAND_MAX;
    let mut pool_row = row().key("pcle_pool_row").gap(4.0).items_center();
    for &opt in PLAYER_CONTROL_SLOT_OPTIONS {
        if opt == layout.primary || opt == layout.secondary || layout.island.contains(&opt) {
            continue;
        }
        pool_row = pool_row.child(choice_chip(
            format!("pcle_pool_{}", opt.id()),
            if island_full { short_name(opt) } else { short_name(opt) },
            false,
            move |s: &mut AppState, _tx: &mut Tx| {
                let cur = s.control_layout();
                let idx = cur.island.len();
                if let Some(next) = place_player_control(&cur, opt, ControlPlacement::Island(idx)) {
                    s.set_control_layout(next);
                }
            },
        ));
    }

    let reset_btn = choice_chip(
        "pcle_reset".to_string(),
        &s.i18n.t("options.playerControlLayoutReset"),
        false,
        |s: &mut AppState, _tx: &mut Tx| {
            let defaults = ControlLayout {
                primary: DEFAULT_SLOT_PRIMARY,
                secondary: DEFAULT_SLOT_SECONDARY,
                island: DEFAULT_CAPSULE_ISLAND.to_vec(),
            };
            s.set_control_layout(defaults);
        },
    );

    col().key("player_control_layout_editor")
        .w_full()
        .padding(10.0)
        .gap(8.0)
        .radius(8.0)
        .fill(srgba(0xffffff, 0.04))
        .child(
            row().w_full().items_center()
                .child(text(s.i18n.t("options.playerControlSlots")).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.9)))
                .child(el().grow(1.0))
                .child(reset_btn),
        )
        .child(text(format!("Island ({}/{})", layout.island.len(), CAPSULE_ISLAND_MAX)).font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.6)))
        .child(island_row)
        .child(text("Slot 1 (Primary)").font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.6)))
        .child(slot_picker("primary", true, layout.primary))
        .child(text("Slot 2 (Secondary)").font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.6)))
        .child(slot_picker("secondary", false, layout.secondary))
        .child(text("Available").font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.6)))
        .child(pool_row)
}

fn player_page(s: &AppState) -> El {
    let w = &s.settings.appearance.wall;

    let intensity = row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "player_tint_intensity_slider",
                0.0,
                1.0,
                None,
                w.intensity,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_wall_tint_intensity(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.set_wall_tint_intensity(v),
            )),
        )
        .child(
            text(format!("{:.2}", w.intensity))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        );

    // The BAR group (PlayerPage.tsx l265-280): auto-hide first, chorus marker
    // after the cursor rows. Cursor hiding itself needs a rune cursor-visibility
    // API — the rows are upstream truth but their behavior is pending (documented).
    let auto_hide = toggle_row(s, "chrome_auto_hide", "options.autoHidePlayerChrome", s.settings.player.auto_hide_chrome, |st: &mut AppState, _tx: &mut Tx| {
        let next = !st.settings.player.auto_hide_chrome;
        st.set_auto_hide_chrome(next);
    });
    let chorus_marker = toggle_row(s, "chrome_chorus_marker", "options.progressBarChorusMarker", s.settings.player.chorus_marker, |st: &mut AppState, _tx: &mut Tx| {
        let next = !st.settings.player.chorus_marker;
        st.set_chorus_marker(next);
    });

    let cursor_chrome = toggle_row(s, "cursor_chrome_hide", "options.autoHideCursorWithPlayerChrome", s.settings.player.auto_hide_cursor_with_chrome, |st: &mut AppState, _tx: &mut Tx| {
        st.settings.player.auto_hide_cursor_with_chrome = !st.settings.player.auto_hide_cursor_with_chrome;
        st.settings.save_player();
    });
    let cursor_idle = toggle_row(s, "cursor_idle_hide", "options.hideCursorWhenIdle", s.settings.player.hide_cursor_when_idle, |st: &mut AppState, _tx: &mut Tx| {
        let next = !st.settings.player.hide_cursor_when_idle;
        st.settings.player.hide_cursor_when_idle = next;
        st.settings.save_player();
        let now = st.capsule_now_ms();
        st.idle_cursor.borrow_mut().set_enabled(next, now);
    });
    let hide_progress = toggle_row(s, "chrome_hide_progress", "options.hidePlayerProgressBar", s.settings.player.hide_progress_bar, |st: &mut AppState, _tx: &mut Tx| {
        st.settings.player.hide_progress_bar = !st.settings.player.hide_progress_bar;
        st.settings.save_player();
    });
    let bar_offset = row()
        .gap(8.0)
        .items_center()
        .child(
            el().w(160.0).h(24.0).child(crate::widgets::slider(
                "player_bar_offset_slider",
                folia_store::BOTTOM_BAR_BASE,
                folia_ui_rune::playerbar::resolve_player_bottom_bar_max_offset(s.collection.viewport.1 as f64) as f32,
                Some(1.0),
                s.settings.player.bottom_bar_offset,
                crate::widgets::SliderStyle::default(),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.drag_bottom_bar_offset(v),
                |s: &mut AppState, v: f32, _tx: &mut Tx| s.commit_bottom_bar_offset(v),
            )),
        )
        .child(
            text(format!("{}px", s.settings.player.bottom_bar_offset.round()))
                .font(TextStyle::new(12.0, 500.0))
                .color(srgba(0xffffff, 0.9)),
        )
        .child(choice_chip(
            "player_bar_offset_reset".to_string(),
            "↺",
            false,
            |s: &mut AppState, _tx: &mut Tx| {
                s.drag_bottom_bar_offset(folia_store::BOTTOM_BAR_BASE);
                s.commit_bottom_bar_offset(folia_store::BOTTOM_BAR_BASE);
            },
        ));

    col().key("settings_page_player")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(text(s.i18n.t("options.settingsHeadingView")).font(TextStyle::new(st::GROUP_TITLE_SIZE, st::GROUP_TITLE_WEIGHT)).color(srgba(0xffffff, st::TEXT2_ALPHA)).pl(4.0).pb(6.0))
        .child(setting_row(s, "player_row_entry_view", "playbackEntryView", entry_view_chips(s)))
        .child(toggle_row(s, "player_auto_focus", "options.latticeAutoFocusOnSongChange", w.auto_focus, |s, _| {
            let next = !s.settings.appearance.wall.auto_focus;
            s.set_wall_auto_focus(next);
        }))
        .child(toggle_row(s, "player_vignette", "options.latticeVignette", w.vignette, |s, _| {
            let next = !s.settings.appearance.wall.vignette;
            s.set_wall_vignette(next);
        }))
        .child(toggle_row(s, "player_tint", "options.latticePosterTint", w.tint, |s, _| {
            let next = !s.settings.appearance.wall.tint;
            s.set_wall_tint(next);
        }))
        .child(toggle_row(s, "player_custom_tint", "options.latticePosterTintCustomColor", w.custom_tint, |s, _| {
            let next = !s.settings.appearance.wall.custom_tint;
            s.set_wall_custom_tint(next);
        }))
        .child(setting_row(s, "player_row_intensity", "latticePosterTintIntensity", intensity))
        .child(toggle_row(s, "player_badge_current", "options.latticeBadgeCurrentOnly", w.badge_current_only, |s, _| {
            let next = !s.settings.appearance.wall.badge_current_only;
            s.set_wall_badge_current_only(next);
        }))
        .child(toggle_row(s, "player_hide_upcoming", "options.latticeRadioHideUpcoming", w.hide_upcoming, |s, _| {
            let next = !s.settings.appearance.wall.hide_upcoming;
            s.set_wall_hide_upcoming(next);
        }))
        .child(toggle_row(s, "player_hide_explicit", "options.hideExplicit", s.settings.content.hide_explicit, |s, _| {
            let next = !s.settings.content.hide_explicit;
            s.set_hide_explicit(next);
        }))
        .child(toggle_row(s, "player_always_back", "options.alwaysShowPlayerBackButton", s.settings.player.always_show_back_button, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.player.always_show_back_button = !st.settings.player.always_show_back_button;
            st.settings.save_player();
        }))
        .child(toggle_row(s, "player_always_switch", "options.alwaysShowTrackSwitchButtons", s.settings.player.always_show_track_switch_buttons, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.player.always_show_track_switch_buttons = !st.settings.player.always_show_track_switch_buttons;
            st.settings.save_player();
        }))
        .child(toggle_row(s, "player_header_blur", "options.playerHeaderBlur", s.settings.player.header_blur, |st: &mut AppState, _tx: &mut Tx| {
            st.settings.player.header_blur = !st.settings.player.header_blur;
            st.settings.save_player();
        }))
        .child(text(s.i18n.t("options.settingsHeadingControlBar")).font(TextStyle::new(st::GROUP_TITLE_SIZE, st::GROUP_TITLE_WEIGHT)).color(srgba(0xffffff, st::TEXT2_ALPHA)).pl(4.0).pt(18.0).pb(6.0))
        .child(auto_hide)
        .child(cursor_chrome)
        .child(cursor_idle)
        .child(hide_progress)
        .child(chorus_marker)
        .child(setting_row(s, "player_row_bar_offset", "playerBottomBarOffset", bar_offset))
        // Upstream PlayerPage barReposition row: enters the positioning mode —
        // the settings modal closes and the player surface shows the drag
        // frame. Upstream disables the row off the player view; here the entry
        // navigates to the player surface instead, matching the mode's
        // player-only cancellation semantics.
        .child(setting_row(s, "player_row_bar_reposition", "playerBottomBarReposition", row().child(
            choice_chip("player_bar_reposition_button".into(), "Reposition", false, |s: &mut AppState, _tx: &mut Tx| {
                s.close_settings();
                s.nav = crate::state::NavSurface::Player;
                s.begin_bar_positioning();
            })
        )))
        .child(player_control_layout_editor(s))
}


/// Remote section — the mini-player remote window's chrome rows. Size
/// presets and position are windowing surfaces; lyric row source picks
/// are the remote-lyrics slice.
fn remote_page(s: &AppState) -> El {
    use folia_store::RemoteBackground;
    let r = &s.settings.remote;

    let background = chips_row(
        "remote_bg_chips",
        [RemoteBackground::Default, RemoteBackground::Cover, RemoteBackground::Transparent]
            .into_iter()
            .map(|b| {
                let id = format!("{b:?}").to_lowercase();
                choice_chip(
                    format!("remote_bg_{id}"),
                    &id,
                    r.appearance.background == b,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_remote_background(b),
                )
            })
            .collect(),
    );

    let port_input = rune::text_input(&s.remote_phone_port_edit, TextStyle::new(12.5, 400.0))
        .key("remote_phone_port_input")
        .single_line()
        .w(100.0)
        .padding(6.0)
        .radius(8.0)
        .fill(srgba(0x000000, 0.25))
        .color(srgba(0xffffff, 0.9))
        .on_edit(|st: &mut AppState| &mut st.remote_phone_port_edit)
        .on_input_key(|st: &mut AppState, ev: &rune::KeyEvent, _tx: &mut Tx| {
            if ev.key == rune::Key::Enter {
                st.apply_remote_phone_port();
                return true;
            }
            false
        });
    let phone_status = crate::remote_lan::phone_status_line(s);
    let mut phone_col = col().key("remote_phone_group").w_full().gap(4.0)
        .child(text(tr(s, "options.phoneRemoteGroup").to_owned()).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.48)))
        .child(toggle_row(s, "remote_phone_enabled", "options.phoneRemoteEnable", r.phone_enabled, |st, _| {
            let next = !st.settings.remote.phone_enabled;
            st.settings.remote.phone_enabled = next;
            if !next {
                st.settings.remote.listen_enabled = false;
            }
            st.settings.save_remote();
        }))
        .child(text(tr(s, "options.phoneRemoteEnableHint").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)))
        .child(toggle_row(s, "remote_phone_lan", "options.phoneRemoteLan", r.phone_lan_enabled, |st, _| {
            let next = !st.settings.remote.phone_lan_enabled;
            st.settings.remote.phone_lan_enabled = next;
            st.settings.save_remote();
        }))
        .child(text(tr(s, "options.phoneRemoteNoTls").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffd28b, 0.72)))
        .child(setting_row(
            s,
            "remote_phone_port",
            "options.phoneRemotePort",
            row().gap(6.0).items_center().child(port_input).child(url_action_button(
                "remote_phone_port_apply".into(),
                &tr(s, "options.phoneRemoteApply").to_string(),
                true,
                true,
                |st, _| st.apply_remote_phone_port(),
            )),
        ));
    if r.phone_enabled {
        phone_col = phone_col.child(
            row().key("remote_phone_status").w_full().padding(8.0).items_center().gap(8.0)
                .child(text(phone_status).font(TextStyle::new(11.5, 400.0)).color(srgba(0xc9b8ff, 0.95))),
        );
        if let Some(link) = s.remote_phone.link.clone() {
            phone_col = phone_col.child(
                row().key("remote_phone_link").w_full().padding(8.0).items_center().gap(8.0)
                    .child(text(tr(s, "options.phoneRemotePairing").to_owned()).font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.62)))
                    .child(copy_value_chip("remote_phone_link_copy", link)),
            );
        }
        phone_col = phone_col
            .child(text(tr(s, "options.phoneRemoteSameWifi").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)))
            .child(text(tr(s, "options.phoneRemoteSecurity").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42)));
    } else {
        phone_col = phone_col.child(
            text(tr(s, "options.phoneRemoteDisabledDetail").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)),
        );
    }

    let mut listen_col = col().key("remote_listen_group").w_full().gap(4.0)
        .child(text(tr(s, "options.listenTogetherGroup").to_owned()).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.48)))
        .child(toggle_row(s, "remote_listen_enabled", "options.listenTogetherEnable", r.listen_enabled, |st, _| {
            let next = !st.settings.remote.listen_enabled;
            st.settings.remote.listen_enabled = next;
            st.settings.save_remote();
        }))
        .child(text(tr(s, "options.listenTogetherEnableHint").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)));
    listen_col = listen_col.child(
        text(tr(s, "options.listenTogetherNoTls").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffd28b, 0.72)),
    );
    if !r.phone_enabled {
        listen_col = listen_col.child(
            text(tr(s, "options.listenTogetherNeedsRemote").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffd28b, 0.8)),
        );
    } else if r.listen_enabled {
        if let Some(link) = s.remote_phone.listen_link.clone() {
            listen_col = listen_col.child(
                row().key("remote_listen_link").w_full().padding(8.0).items_center().gap(8.0)
                    .child(text(tr(s, "options.listenTogetherPairing").to_owned()).font(TextStyle::new(11.0, 500.0)).color(srgba(0xffffff, 0.62)))
                    .child(copy_value_chip("remote_listen_link_copy", link)),
            );
        }
        listen_col = listen_col.child(
            text(tr(s, "options.listenTogetherSecurity").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42)),
        );
    }

    let relay_input = rune::text_input(&s.jam.relay_edit, TextStyle::new(12.0, 400.0))
        .key("remote_jam_relay_input")
        .single_line()
        .w(340.0)
        .padding(6.0)
        .radius(8.0)
        .fill(srgba(0x000000, 0.25))
        .color(srgba(0xffffff, 0.9))
        .on_edit(|st: &mut AppState| &mut st.jam.relay_edit);
    let code_input = rune::text_input(&s.jam.code_edit, TextStyle::new(12.0, 400.0))
        .key("remote_jam_code_input")
        .single_line()
        .w(120.0)
        .padding(6.0)
        .radius(8.0)
        .fill(srgba(0x000000, 0.25))
        .color(srgba(0xffffff, 0.9))
        .on_edit(|st: &mut AppState| &mut st.jam.code_edit);
    let mut jam_col = col().key("remote_jam_group").w_full().gap(4.0)
        .child(text(tr(s, "options.internetJamGroup").to_owned()).font(TextStyle::new(12.5, 600.0)).color(srgba(0xffffff, 0.48)))
        .child(toggle_row(s, "remote_jam_enabled", "options.internetJamEnable", r.jam_enabled, |st, _| {
            let next = !st.settings.remote.jam_enabled;
            st.settings.remote.jam_enabled = next;
            if !next {
                st.jam_leave();
            }
            st.settings.save_remote();
        }))
        .child(text(tr(s, "options.internetJamEnableHint").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)))
        .child(text(tr(s, "options.internetJamNoTls").to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffd28b, 0.72)))
        .child(setting_row(s, "remote_jam_relay", "options.internetJamRelay", relay_input))
        .child(text(tr(s, "options.internetJamRelayHint").to_owned()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.5)))
        .child(setting_row(s, "remote_jam_room", "options.internetJamRoom", code_input))
        .child(row().key("remote_jam_actions").w_full().gap(8.0).padding(6.0)
            .child(url_action_button("remote_jam_create".into(), &tr(s, "options.internetJamCreate").to_string(), true, s.settings.remote.jam_enabled && !s.jam.connected && !s.jam.connecting, |st, _| { st.jam_create_room(); }))
            .child(url_action_button("remote_jam_join".into(), &tr(s, "options.internetJamJoin").to_string(), false, s.settings.remote.jam_enabled && !s.jam.connected && !s.jam.connecting, |st, _| { st.jam_join_room(); }))
            .child(url_action_button("remote_jam_leave".into(), &tr(s, "options.internetJamLeave").to_string(), false, s.jam.connected, |st, _| st.jam_leave()))
            .child(url_action_button("remote_jam_end".into(), &tr(s, "options.internetJamEnd").to_string(), false, s.jam.connected && s.jam.is_host(), |st, _| st.jam_end())));
    if let Some(code) = s.jam.code.clone() {
        if s.jam.connected || s.jam.connecting {
            jam_col = jam_col.child(copy_value_chip("remote_jam_code_copy", code));
        }
    }
    if let Some(host) = s.jam.host.clone()
        && s.jam.connected
    {
        let role = if s.jam.is_host() { tr(s, "options.internetJamHost") } else { tr(s, "options.internetJamGuest") };
        jam_col = jam_col.child(
            text(format!("{} · {role} · {} people", s.jam.status, s.jam.members.len().max(1)))
                .font(TextStyle::new(11.5, 400.0)).color(srgba(0xc9b8ff, 0.95)),
        );
        let _ = host;
    } else if !s.jam.status.is_empty() || s.jam.connecting {
        jam_col = jam_col.child(
            text(s.jam.status.clone()).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.55)),
        );
    }
    if let Some(notice) = s.jam.notice.clone() {
        jam_col = jam_col.child(text(notice).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffd28b, 0.85)));
    }
    if s.jam.is_host() {
        jam_col = jam_col
            .child(toggle_row(s, "remote_jam_guest_control", "options.internetJamGuestControl", s.jam.control, |st, _| {
                let next = !st.jam.control;
                st.jam_set_control(next);
            }))
            .child(toggle_row(s, "remote_jam_guest_queue", "options.internetJamGuestQueue", s.jam.queue_permission, |st, _| {
                let next = !st.jam.queue_permission;
                st.jam_set_queue_permission(next);
            }));
    }

    col().key("settings_page_remote")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(toggle_row(s, "remote_window_show", "options.showRemoteControlWindow", s.remote_window_open, |s, _| {
            s.remote_window_open = !s.remote_window_open;
        }))
        .child(setting_row(s, "remote_row_bg", "remoteControlBackground", background))
        .child(toggle_row(s, "remote_taskbar_icon", "options.hideRemoteControlTaskbarIcon", r.hide_taskbar_icon, |s, _| {
            let next = !s.settings.remote.hide_taskbar_icon;
            s.set_remote_hide_taskbar_icon(next);
        }))
        .child(toggle_row(s, "remote_titlebar", "options.hideRemoteControlTitlebar", r.appearance.hide_titlebar, |s, _| {
            let next = !s.settings.remote.appearance.hide_titlebar;
            s.set_remote_hide_titlebar(next);
        }))
        .child(toggle_row(s, "remote_click_through", "options.remoteControlClickThrough", r.click_through, |s, _| {
            let next = !s.settings.remote.click_through;
            s.set_remote_click_through(next);
        }))
        .child(toggle_row(s, "remote_expand_cover", "options.remoteControlExpandCover", r.appearance.expand_cover, |s, _| {
            let next = !s.settings.remote.appearance.expand_cover;
            s.set_remote_expand_cover(next);
        }))
        .child(toggle_row(s, "remote_text_shade", "options.remoteControlTextShade", r.appearance.text_shade, |s, _| {
            let next = !s.settings.remote.appearance.text_shade;
            s.set_remote_text_shade(next);
        }))
        .child(toggle_row(s, "remote_main_border", "remote.border", r.main_border, |s, _| {
            let next = !s.settings.remote.main_border;
            s.set_remote_main_border(next);
        }))
        .child(toggle_row(s, "remote_main_pin", "remote.pin", s.settings.desktop.main_always_on_top || r.main_pin, |s, _| {
            let next = !(s.settings.desktop.main_always_on_top || s.settings.remote.main_pin);
            s.set_remote_main_pin(next);
        }))
        .child(setting_row(
            s,
            "remote_row_chrome",
            "remote.rowChrome",
            chips_row(
                "remote_main_chrome_chips",
                [
                    (folia_store::RemoteChrome::Visible, "remote.chromeAlwaysVisible"),
                    (folia_store::RemoteChrome::Auto, "remote.chromeAutoHide"),
                    (folia_store::RemoteChrome::Hidden, "remote.chromeAlwaysHidden"),
                ]
                .into_iter()
                .map(|(mode, key)| {
                    let label = tr(s, key).to_owned();
                    choice_chip(format!("remote_main_chrome_{key}"), &label, r.main_chrome == mode, move |s, _| {
                        s.set_remote_main_chrome(mode);
                    })
                })
                .collect(),
            ),
        ))
        .child(setting_row(
            s,
            "remote_row_size",
            "remote.rowSize",
            chips_row(
                "remote_size_chips",
                r.size_presets
                    .iter()
                    .enumerate()
                    .map(|(index, size)| {
                        let label = format!("{} × {}", size[0], size[1]);
                        choice_chip(
                            format!("remote_size_preset_{index}"),
                            &label,
                            r.selected_preset == index,
                            move |s, _| s.set_remote_size_preset(index),
                        )
                    })
                    .collect(),
            ),
        ))
        .child(setting_row(
            s,
            "remote_lyric_pairs",
            "options.remoteLyricPairs",
            chips_row(
                "remote_lyric_pair_chips",
                [1u8, 2u8]
                    .into_iter()
                    .map(|pairs| {
                        let label = tr(s, if pairs == 1 { "options.remoteLyricPairsOne" } else { "options.remoteLyricPairsTwo" }).to_owned();
                        choice_chip(
                            format!("remote_lyric_pairs_{pairs}"),
                            &label,
                            r.appearance.lyric_pairs == pairs,
                            move |s, _| {
                                s.settings.remote.appearance.lyric_pairs = pairs;
                                s.settings.save_remote();
                            },
                        )
                    })
                    .collect(),
            ),
        ))
        .child(phone_col)
        .child(listen_col)
        .child(jam_col)
}

/// Storage section — the media cache limit slider (0 = unlimited, as the
/// schema's `None`). The cache directory row is a file-dialog surface;
/// cache migration is an action flow.
fn storage_page(s: &AppState) -> El {
    // Upstream StoragePage.tsx: the limit is a SELECT over CACHE_LIMITS_GB
    // [1,2,5,10,20,50,0] — discrete choices, 0 meaning no limit — not a
    // continuous slider.
    let current_gb = s.settings.storage.media_cache_limit_bytes.map_or(0u64, |b| b / 1_000_000_000);
    let limits: [u64; 7] = [1, 2, 5, 10, 20, 50, 0];
    let limit = chips_row(
        "storage_cache_limit_chips",
        limits
            .into_iter()
            .map(|gb| {
                let label = if gb == 0 { s.i18n.t("options.mediaCacheLimitNone").to_string() } else { format!("{gb} GB") };
                choice_chip(
                    format!("storage_cache_limit_{gb}"),
                    &label,
                    current_gb == gb,
                    move |s: &mut AppState, _tx: &mut Tx| s.set_media_cache_limit_gb(gb),
                )
            })
            .collect(),
    )
    .flex_wrap()
    .shrink();

    col().key("settings_page_storage")
        .grow(1.0)
        .min_w(0.0)
        .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
        .gap(1.0)
        .child(setting_row(s, "storage_row_cache_limit", "mediaCacheLimit", limit))
}

fn json_translate(s: &AppState, key: &str, args: serde_json::Value) -> String {
    let mut text = s.i18n.lookup(key).unwrap_or(key).to_owned();
    if let Some(object) = args.as_object() {
        for (name, value) in object {
            let replacement = match value {
                serde_json::Value::String(value) => value.clone(),
                serde_json::Value::Number(value) => value.to_string(),
                serde_json::Value::Bool(value) => value.to_string(),
                _ => String::new(),
            };
            text = text.replace(&format!("{{{{{name}}}}}"), &replacement);
        }
    }
    text
}

fn hifi_status_color(status: &str) -> Color {
    match status {
        "passthrough" => srgba(0x68d391, 0.9),
        "converted" => srgba(0xffb35c, 0.9),
        "bypassed" => srgba(0xffffff, 0.48),
        _ => srgba(0xffffff, 0.34),
    }
}

/// Upstream `HifiSignalPathPanel`, using the exact signal verdict and the
/// fixture-verified hifiSignalText/hifiSystemText formatters. PipeWire probing
/// is Linux-only upstream evidence; Windows receives `None`, so the pure model
/// emits the same no-system-report path.
pub fn hifi_signal_overlay(s: &AppState) -> Option<El> {
    if !s.hifi_signal_panel_open {
        return None;
    }
    let host = s.hifi.as_ref()?;
    let signal = host.signal_path();
    let path = serde_json::to_value(&signal).ok()?;
    let tr = |key: &str, args: serde_json::Value| json_translate(s, key, args);
    let title = tr("hifi.signal.title", serde_json::json!({}));
    let verdict = path.get("verdict").and_then(serde_json::Value::as_str).unwrap_or("unknown");
    let platform = if cfg!(target_os = "linux") { Some("linux") } else if cfg!(target_os = "macos") { Some("macos") } else { Some("windows") };
    let lease_key = host.lease().map(|lease| lease.track_key.as_str()).unwrap_or("");
    let origin = if lease_key.starts_with("navidrome:") { Some("navidrome") } else if lease_key.starts_with("local:") { Some("local") } else { None };

    let mut stages = col().key("hifi_signal_stages").w_full().gap(8.0);
    if let Some(rows) = path.get("stages").and_then(serde_json::Value::as_array) {
        for stage in rows {
            let id = stage.get("id").and_then(serde_json::Value::as_str).unwrap_or("");
            let status = stage.get("status").and_then(serde_json::Value::as_str).unwrap_or("unknown");
            let mut body = col().key(format!("hifi_signal_stage_{id}")).w_full().gap(2.0).child(
                row().w_full().items_center()
                    .child(text(folia_omni::stage_label(id, &tr)).font(TextStyle::new(12.0, 560.0)).color(srgba(0xffffff, 0.84)))
                    .child(el().grow(1.0))
                    .child(text(folia_omni::stage_status_label(status, &tr)).font(TextStyle::new(10.5, 500.0)).color(hifi_status_color(status))),
            );
            if let Some(format) = folia_omni::format_stage_format(stage, &tr) {
                body = body.child(text(format).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.62)));
            }
            let description = folia_omni::describe_stage(stage, &path, origin, &tr, platform);
            if let Some(description) = description.as_str().filter(|text| !text.is_empty()) {
                body = body.child(text(description.to_owned()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.48)));
            }
            if id == "output" && !s.settings.hifi.audio_device_label.is_empty() {
                body = body.child(text(s.settings.hifi.audio_device_label.clone()).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.48)));
            }
            if let Some(detail) = stage.get("detail").and_then(serde_json::Value::as_str).filter(|detail| !detail.is_empty()) {
                body = body.child(text(detail.to_owned()).font(TextStyle::new(9.5, 400.0)).color(srgba(0xffffff, 0.34)));
            }
            if id != "system" {
                if let Some(conversions) = stage.get("conversions").and_then(serde_json::Value::as_array) {
                    for conversion in conversions.iter().filter_map(serde_json::Value::as_str) {
                        let text_color = if folia_omni::is_conversion_lossless(conversion) { srgba(0x68d391, 0.76) } else { srgba(0xffb35c, 0.78) };
                        body = body.child(
                            text(folia_omni::describe_conversion(conversion, &path, &tr, Some(id)))
                                .font(TextStyle::new(10.5, 400.0))
                                .color(text_color),
                        );
                    }
                }
            } else if let Some(checks) = path.pointer("/system/checks").and_then(serde_json::Value::as_array) {
                for check in checks {
                    let ok = check.get("ok").and_then(serde_json::Value::as_bool).unwrap_or(false);
                    body = body.child(
                        text(folia_omni::describe_system_check(check, &path, &tr))
                            .font(TextStyle::new(10.5, 400.0))
                            .color(if ok { srgba(0x68d391, 0.72) } else { srgba(0xffb35c, 0.78) }),
                    );
                }
            }
            stages = stages.child(body);
        }
    }

    let mut content = col().key("hifi_signal_content")
        .w_full()
        .gap(10.0)
        .child(
            col().key("hifi_signal_verdict").w_full().gap(3.0)
                .child(text(folia_omni::verdict_title(verdict, &tr)).font(TextStyle::new(17.0, 650.0)).color(srgba(0xffffff, 0.92)))
                .child(text(folia_omni::verdict_description(&path, &tr, platform)).font(TextStyle::new(11.5, 400.0)).color(srgba(0xffffff, 0.56))),
        )
        .child(stages)
        .child(text(tr("hifi.signal.bypassedNote", serde_json::json!({}))).font(TextStyle::new(10.5, 400.0)).color(srgba(0xffffff, 0.42)));
    if path.get("system").is_some() {
        content = content.child(text(tr("hifi.signal.system.pipewireNote", serde_json::json!({}))).font(TextStyle::new(10.0, 400.0)).color(srgba(0xffffff, 0.42)));
    }

    let panel = col().key("hifi_signal_panel")
        .w(480.0)
        .h(500.0)
        .radius(14.0)
        .fill(srgba(0x14141c, 0.98))
        .border(1.0, srgba(0xffffff, 0.08))
        .shadow(8.0, 32.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.5 })
        .padding(16.0)
        .gap(10.0)
        .on_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .child(
            row().w_full().items_center()
                .child(text(title).font(TextStyle::new(14.0, 620.0)).color(srgba(0xffffff, 0.9)))
                .child(el().grow(1.0))
                .child(url_action_button("hifi_signal_close".into(), "×", false, true, |s, _| s.hifi_signal_panel_open = false)),
        )
        .child(content.scroll(rune::ScrollSpec::default()));

    Some(
        el().key("hifi_signal_overlay")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(srgba(0x000000, 0.45))
            // Upstream modal scrims are backdrop-blur-xl.
            .backdrop_blur(24.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.hifi_signal_panel_open = false)
            .child(panel),
    )
}

/// The settings overlay layer, or `None` when closed. Painted after the
/// visualizer slot in the root so it stacks above it.
pub fn settings_overlay(s: &AppState, _cx: &mut Cx<AppState>) -> Option<El> {
    let active = s.settings_open?;

    // Upstream SettingsSideList: search field, grouped Interface/Music/App/Advanced
    // sections, and Help at the foot. About is the port's present help surface.
    let mut nav = col().key("settings_nav").h_full().pt(14.0).px(10.0).pb(10.0)
        .scroll(rune::ScrollSpec::default());
    nav = nav.child(
        row().key("settings_search_field")
            .w_full()
            .h(32.0)
            .items_center()
            .gap(8.0)
            .pl(10.0)
            .pr(8.0)
            .radius(8.0)
            .fill(st::fill())
            .child(text("⌕").font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.42)))
            .child(text(s.i18n.t("options.settingsSearchPlaceholder")).font(TextStyle::new(13.0, 400.0)).color(srgba(0xffffff, 0.38))),
    );
    let groups: [(&str, &str, &[SettingsSection]); 4] = [
        ("interface", "options.settingsGroupInterface", &[SettingsSection::Appearance, SettingsSection::Player, SettingsSection::Home, SettingsSection::Graphics]),
        ("music", "options.settingsGroupMusic", &[SettingsSection::Playback, SettingsSection::Lyrics, SettingsSection::LocalLibrary, SettingsSection::Sources]),
        ("app", "options.settingsGroupApp", &[SettingsSection::General, SettingsSection::Shortcuts, SettingsSection::Integration, SettingsSection::Ai, SettingsSection::Storage, SettingsSection::Desktop, SettingsSection::Remote]),
        ("advanced", "options.settingsGroupAdvanced", &[SettingsSection::Mods, SettingsSection::Developer]),
    ];
    for (group_id, label_key, sections) in groups {
        nav = nav.child(nav_group_header(group_id, s.i18n.t(label_key).to_owned()));
        for section in sections.iter().copied() {
            nav = nav.child(nav_row(section, section == active, s.i18n.t(section.label_key()).to_owned()));
        }
    }
    nav = nav.child(el().key("settings_nav_footer_gap").h(12.0));
    nav = nav.child(nav_row(SettingsSection::About, active == SettingsSection::About, s.i18n.t("help.title").to_owned()));

    let page = match active {
        SettingsSection::Appearance => appearance_page(s),
        SettingsSection::Lyrics => lyrics_page(s),
        SettingsSection::LocalLibrary => local_library_page(s),
        SettingsSection::Playback => playback_page(s),
        SettingsSection::Desktop => desktop_page(s),
        SettingsSection::General => general_page(s),
        SettingsSection::Ai => ai_page(s),
        SettingsSection::Developer => developer_page(s),
        SettingsSection::Integration => integration_page(s),
        SettingsSection::Mods => mods_page(s),
        SettingsSection::Home => home_page(s),
        SettingsSection::Sources => sources_page(s),
        SettingsSection::About => about_page(s),
        SettingsSection::Shortcuts => shortcuts_page(s),
        SettingsSection::Graphics => graphics_page(s),
        SettingsSection::Player => player_page(s),
        SettingsSection::Remote => remote_page(s),
        SettingsSection::Storage => storage_page(s),
        other => col()
            .key(format!("settings_page_{}", other.id()))
            .grow(1.0)
            .min_w(0.0)
            .pl(32.0).pr(32.0).pt(20.0).pb(64.0)
            .child(
                text(format!("{} — not yet ported", s.i18n.t(other.label_key())))
                    .font(label_style())
                    .color(srgba(0xffffff, 0.5)),
            ),
    };
    // Upstream scrolls the settings content column inside the fixed modal
    // (`SettingsModal.tsx` overflow-y-auto); appearance in particular is
    // taller than the panel once every visualizer style is listed.
    let page_key = format!("settings_page_{}", active.id());
    let page = page.scroll(rune::ScrollSpec::default());
    let main = col()
        .key("settings_main")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(st::window_dark())
        .child(settings_page_header(s, active))
        .child(folia_ui_rune::scrollbar::with_scrollbar(page, &page_key).grow(1.0).min_w(0.0));

    let width = WIDE_WIDTH.min((s.collection.viewport.0 as f32 - 64.0).max(320.0));
    let height = (s.collection.viewport.1 as f32 * 0.86).min(PANEL_HEIGHT);
    let panel = row()
        .key("settings_panel")
        .w(width)
        .h(height)
        .radius(14.0)
        .fill(st::side_dark())
        .border(1.0, st::line2())
        .shadow(36.0, 90.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.42 })
        // Claim presses inside the panel so they never reach the backdrop's
        // close handler — rune press resolution is innermost-claims, and
        // padding regions of the panel have no deeper claimant.
        .on_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .child(folia_ui_rune::scrollbar::with_scrollbar(nav, "settings_nav").w(SIDE_WIDTH).h_full())
        .child(main);

    Some(
        el().key("settings_overlay")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(srgba(0x000000, 0.5))
            // Upstream modal scrims are backdrop-blur-xl.
            .backdrop_blur(24.0)
            .on_press(|s: &mut AppState, _tx: &mut Tx| s.close_settings())
            .child(panel),
    )
}

/// The gear affordance opening the overlay. Placeholder placement — the
/// original opens settings from the home gear; until the home screen exists
/// this lives at the titlebar's trailing edge.
pub fn settings_gear() -> El {
    el().key("settings_gear")
        .w(46.0)
        .h(crate::view::TITLEBAR_HEIGHT)
        // Right side, left of the caption buttons (3 x 46): at (0,0) the gear
        // overdrew the titlebar title text.
        .pin(None, Some(0.0), Some(138.0), None)
        .center()
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if s.settings_open.is_some() {
                s.close_settings();
            } else {
                s.open_settings(SettingsSection::Appearance);
            }
        })
        .child(text("gear").font(TextStyle::new(11.0, 400.0)).color(srgba(0xffffff, 0.7)))
}
