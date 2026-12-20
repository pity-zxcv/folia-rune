//! First-start sources page of the playback-entry prompt.
//!
//! Upstream keeps the tick set inside the dialog and hands the entire answer over once when it
//! closes, no matter how it closes. This surface owns only presentation; the state transition is
//! `AppState::close_sources_onboarding`.

use rune::{Color, Cx, El, TextStyle, Tx, col, el, row, text};

use crate::settings_ui::SettingsSection;
use crate::state::AppState;

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

pub(crate) struct OnboardingRow {
    id: String,
    name: String,
    keep_for_matching: bool,
    enable_notice: Option<String>,
}

/// Built-in/override mod rows first, then bundled host rows a mod does not carry. Rust's host
/// rows are native Omni providers; dynamic mod providers are never bundled host rows.
pub(crate) fn onboarding_rows(s: &AppState) -> Vec<OnboardingRow> {
    let mut rows = Vec::new();
    let mut carried = std::collections::BTreeSet::new();
    if let Some(mods) = s.mods.as_ref() {
        for summary in &mods.snapshot().rows {
            if !matches!(summary.tier, folia_mods::ModTier::Builtin | folia_mods::ModTier::Override) {
                continue;
            }
            for source in &summary.sources {
                if source.takeover {
                    continue;
                }
                carried.insert(source.id.clone());
                rows.push(OnboardingRow {
                    id: source.id.clone(),
                    name: source.name.clone(),
                    keep_for_matching: source.keep_for_matching,
                    enable_notice: source.enable_notice.clone(),
                });
            }
        }
    }
    if let Some(host) = s.online.as_ref() {
        for (id, name) in host.omni().providers() {
            if host.omni().has_dynamic_provider(id) || carried.contains(id) {
                continue;
            }
            rows.push(OnboardingRow {
                id: id.to_owned(),
                name: name.to_owned(),
                keep_for_matching: crate::settings_ui::host_source_can_match_only(id),
                enable_notice: None,
            });
        }
    }
    rows
}

fn choices_for(rows: &[OnboardingRow], ticked: &std::collections::BTreeSet<String>) -> Vec<(String, String)> {
    rows.iter()
        .map(|row| {
            let state = if ticked.contains(&row.id) {
                "enabled"
            } else if row.keep_for_matching {
                "matching"
            } else {
                "disabled"
            };
            (row.id.clone(), state.to_owned())
        })
        .collect()
}

fn small_action(label: String, key: &'static str, action: impl Fn(&mut AppState, &mut Tx) + 'static) -> El {
    el().key(key)
        .min_h(30.0)
        .padding(10.0)
        .center()
        .radius(8.0)
        .fill(srgba(0xffffff, 0.07))
        .on_press(action)
        .child(text(label).font(TextStyle::new(12.0, 500.0)).color(srgba(0xffffff, 0.88)))
}

pub fn sources_onboarding_overlay(s: &AppState, _cx: &mut Cx<AppState>) -> Option<El> {
    let owed = s.mods.as_ref().is_some_and(|mods| mods.snapshot().sources_onboarding_owed);
    if !owed || s.sources_onboarding_dismissed_this_run {
        return None;
    }
    let rows = onboarding_rows(s);
    if rows.is_empty() {
        return None;
    }
    let choices = choices_for(&rows, &s.sources_onboarding_ticked);

    let mut list = col().key("sources_onboarding_rows").w_full().gap(4.0).scroll(rune::ScrollSpec::default());
    for row_data in &rows {
        let id = row_data.id.clone();
        let ticked = s.sources_onboarding_ticked.contains(&row_data.id);
        let mut row_el = row()
            .key(format!("sources_onboarding_row_{id}"))
            .w_full()
            .min_h(38.0)
            .padding(9.0)
            .gap(9.0)
            .radius(9.0)
            .fill(if ticked { srgba(0xffffff, 0.08) } else { srgba(0xffffff, 0.025) })
            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.toggle_sources_onboarding(&id))
            .child(
                el().key(format!("sources_onboarding_tick_{}", row_data.id))
                    .w(17.0)
                    .h(17.0)
                    .center()
                    .radius(4.0)
                    .fill(if ticked { srgba(0x8ab4ff, 0.85) } else { srgba(0xffffff, 0.08) })
                    .child(
                        text(if ticked { "✓" } else { "" })
                            .font(TextStyle::new(11.0, 700.0))
                            .color(srgba(0xffffff, 0.95)),
                    ),
            )
            .child(text(row_data.name.clone()).font(TextStyle::new(13.0, 500.0)).color(srgba(0xffffff, 0.88)));
        if let Some(notice) = &row_data.enable_notice {
            row_el = row_el.child(text(notice.clone()).font(TextStyle::new(11.0, 400.0)).color(srgba(0xffc978, 0.78)).wrap().shrink().min_w(0.0));
        }
        list = list.child(row_el);
    }

    let matching_names =
        rows.iter().filter(|row| row.keep_for_matching).map(|row| row.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut body = col()
        .key("sources_onboarding_body")
        .w_full()
        .h_full()
        .padding(24.0)
        .gap(11.0)
        .child(
            text(s.i18n.t("sourcesOnboarding.title").to_owned())
                .font(TextStyle::new(20.0, 650.0))
                .color(srgba(0xffffff, 0.95))
                .wrap()
                .w_full(),
        )
        .child(
            text(s.i18n.t("sourcesOnboarding.description").to_owned())
                .font(TextStyle::new(12.5, 400.0))
                .color(srgba(0xffffff, 0.62))
                .wrap()
                .w_full(),
        )
        .child(el().key("sources_onboarding_list_frame").w_full().grow(1.0).min_h(0.0).child(list));
    if !matching_names.is_empty() {
        body = body.child(
            text(s.i18n.format("sourcesOnboarding.matchingNote", &[("names", &matching_names)]))
                .font(TextStyle::new(11.5, 400.0))
                .color(srgba(0xffffff, 0.48))
                .wrap()
                .w_full(),
        );
    }
    body = body.child(
        text(s.i18n.t("sourcesOnboarding.settingsHint").to_owned())
            .font(TextStyle::new(11.5, 400.0))
            .color(srgba(0xffffff, 0.45))
            .wrap()
            .w_full(),
    );

    let close_choices = choices.clone();
    let navidrome_choices = choices.clone();
    let mods_choices = choices.clone();
    let close = small_action(
        s.i18n.t("sourcesOnboarding.done").to_owned(),
        "sources_onboarding_done",
        move |s: &mut AppState, _tx: &mut Tx| {
            s.close_sources_onboarding(&close_choices);
        },
    );
    let navidrome = small_action(
        s.i18n.t("sourcesOnboarding.navidromeButton").to_owned(),
        "sources_onboarding_navidrome",
        move |s: &mut AppState, _tx: &mut Tx| {
            s.close_sources_onboarding(&navidrome_choices);
            s.open_settings(SettingsSection::Sources);
        },
    );
    let browse_mods = small_action(
        s.i18n.t("sourcesOnboarding.moreSources").to_owned(),
        "sources_onboarding_more_sources",
        move |s: &mut AppState, _tx: &mut Tx| {
            s.close_sources_onboarding(&mods_choices);
            s.open_settings(SettingsSection::Mods);
        },
    );
    body = body
        .child(
            row()
                .key("sources_onboarding_navidrome_note")
                .w_full()
                .gap(8.0)
                .child(
                    text(s.i18n.t("sourcesOnboarding.navidromeNote").to_owned())
                        .font(TextStyle::new(11.0, 400.0))
                        .color(srgba(0xffffff, 0.48))
                        .wrap()
                        .shrink()
                        .min_w(0.0),
                )
                .child(navidrome),
        )
        .child(
            row()
                .key("sources_onboarding_actions")
                .w_full()
                .gap(8.0)
                .child(browse_mods)
                .child(el().grow(1.0))
                .child(close),
        );

    let backdrop_choices = choices;
    let panel = el()
        .key("sources_onboarding_panel")
        .w(520.0)
        .h(460.0)
        .radius(16.0)
        .fill(srgba(0x15151d, 0.985))
        .border(1.0, srgba(0xffffff, 0.08))
        .shadow(8.0, 34.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.52 })
        .on_press(|_s: &mut AppState, _tx: &mut Tx| {})
        .child(body);

    Some(
        el().key("sources_onboarding_overlay")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(srgba(0x000000, 0.48))
            // Upstream modal scrims are backdrop-blur-xl.
            .backdrop_blur(24.0)
            .on_press(move |s: &mut AppState, _tx: &mut Tx| s.close_sources_onboarding(&backdrop_choices))
            .child(panel),
    )
}
