//! Fixtures for the lyric match window's decision port.
#![allow(clippy::unwrap_used)]

use folia_ui_rune::lyric_match_window::{
    LyricSourceLabel, PreviewNames, SearchKick, StatusTone, answer_is_live, lyric_match_result_key,
    resolve_dot_switches, resolve_lyrics_source_label, resolve_match_source_choice, resolve_preview_names,
    resolve_status_tone, save_enabled, search_clears_results,
};

#[test]
fn result_key_carries_source_platform_and_id() {
    assert_eq!(lyric_match_result_key("netease", None, "42"), "netease-base-42");
    assert_eq!(lyric_match_result_key("amll", Some("ncm"), "7"), "amll-ncm-7");
}

#[test]
fn source_choice_falls_back_exactly_as_upstream() {
    let sources = vec!["amll".to_owned(), "netease".to_owned(), "qq".to_owned()];
    let is_platform = |id: &str| id != "amll";
    // Chosen and still offered: the choice stands.
    assert_eq!(resolve_match_source_choice(Some("qq"), &sources, is_platform), "qq");
    // Chosen but no longer offered (signed out under the window): the first platform.
    assert_eq!(resolve_match_source_choice(Some("kugou"), &sources, is_platform), "netease");
    // Never chosen: the first platform.
    assert_eq!(resolve_match_source_choice(None, &sources, is_platform), "netease");
    // No platform on offer: the first source.
    let amll_only = vec!["amll".to_owned()];
    assert_eq!(resolve_match_source_choice(None, &amll_only, is_platform), "amll");
    // Nothing on offer at all: AMLL DB.
    let empty: Vec<String> = vec![];
    assert_eq!(resolve_match_source_choice(None, &empty, is_platform), "amll");
}

#[test]
fn search_clearing_follows_anew() {
    let text_not_anew = SearchKick { has_text: true, anew: false, by_hand: true };
    assert!(search_clears_results(text_not_anew));
    let empty_anew = SearchKick { has_text: false, anew: true, by_hand: false };
    assert!(search_clears_results(empty_anew));
    let empty_not_anew = SearchKick { has_text: false, anew: false, by_hand: false };
    assert!(!search_clears_results(empty_not_anew));
}

#[test]
fn overtaken_answers_drop() {
    assert!(answer_is_live(3, 3));
    assert!(!answer_is_live(2, 3));
}

#[test]
fn dot_switches_resolve_touched_then_shown_then_origin() {
    // Untouched cover: the song's stored flag. Untouched metadata: the shown assignment.
    let resolved = resolve_dot_switches(None, None, true, Some(false), true);
    assert!(resolved.use_online_cover);
    assert!(!resolved.use_online_metadata);
    // Touched metadata wins over the shown assignment.
    let touched = resolve_dot_switches(None, Some(true), false, Some(false), true);
    assert!(touched.use_online_metadata);
    // No shown read: the title's origin — not import means online.
    let origin = resolve_dot_switches(None, None, false, None, false);
    assert!(origin.use_online_metadata);
    let imported = resolve_dot_switches(None, None, false, None, true);
    assert!(!imported.use_online_metadata);
}

#[test]
fn preview_names_need_switch_result_and_selection_together() {
    assert_eq!(resolve_preview_names(Some(true), true, true), PreviewNames::Result);
    // Switch on but the source provides no metadata: the names shown now stand.
    assert_eq!(resolve_preview_names(Some(true), false, true), PreviewNames::Shown);
    assert_eq!(resolve_preview_names(Some(true), true, false), PreviewNames::Shown);
    assert_eq!(resolve_preview_names(Some(false), true, true), PreviewNames::File);
    assert_eq!(resolve_preview_names(None, true, true), PreviewNames::Shown);
}

#[test]
fn lyrics_source_label_and_tone() {
    assert_eq!(resolve_lyrics_source_label(Some("online"), true, false, false, false), LyricSourceLabel::Online);
    assert_eq!(resolve_lyrics_source_label(Some("online"), false, true, false, false), LyricSourceLabel::PureMusic);
    assert_eq!(resolve_lyrics_source_label(Some("embedded"), false, false, true, true), LyricSourceLabel::Embedded);
    assert_eq!(resolve_lyrics_source_label(None, false, false, true, true), LyricSourceLabel::HasLocal);
    assert_eq!(resolve_lyrics_source_label(None, false, false, false, true), LyricSourceLabel::HasEmbedded);
    assert_eq!(resolve_lyrics_source_label(None, false, false, false, false), LyricSourceLabel::None);
    assert_eq!(resolve_status_tone(Some("online"), false), StatusTone::Blue);
    assert_eq!(resolve_status_tone(Some("local"), true), StatusTone::Green);
    assert_eq!(resolve_status_tone(None, false), StatusTone::Muted);
}

#[test]
fn save_needs_a_selection_and_no_save_in_flight() {
    assert!(save_enabled(true, false));
    assert!(!save_enabled(false, false));
    assert!(!save_enabled(true, true));
}
