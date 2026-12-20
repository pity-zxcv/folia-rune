//! Fixtures for the lyricMatchSources decision port. Upstream ships no vitest for this file;
//! the scenarios replicate the contract comments: the AMLL probe's first-answer stop and
//! failure-abort (#515), the max-results cap after score sorting, the near-alias filter shape,
//! and the ncm-only chorus decoration rule.
#![allow(clippy::unwrap_used)]

use folia_lyrics::{
    AMLL_DB_MAX_RESULTS, AmllProbe, AmllProbeAnswer, AmllProbeStep, amll_chorus_ranges_needed, amll_db_platform_source,
    near_alias_candidates, sort_by_match_score,
};
use folia_lyrics::MatchTarget;
use serde_json::json;

fn target() -> MatchTarget {
    MatchTarget { title: "Song".into(), artist: "Artist".into(), duration_ms: 200_000.0, album: None }
}

fn song(name: &str, artist: &str, duration_ms: i64) -> serde_json::Value {
    json!({"id": name, "name": name, "artists": [{"name": artist}], "durationMs": duration_ms})
}

#[test]
fn probe_stops_at_the_first_non_empty_answer_score_sorted_and_capped() {
    let mut probe = AmllProbe::new(3, target());
    assert_eq!(probe.begin(), AmllProbeStep::Ask(0));
    // Empty first query: the probe asks the next.
    assert_eq!(probe.answer(AmllProbeAnswer::Empty), AmllProbeStep::Ask(1));
    // A hit on the second: done, sorted, and the third query is never asked.
    let exact = song("Song", "Artist", 200_000);
    let off = song("Other", "Someone", 100_000);
    let step = probe.answer(AmllProbeAnswer::Found(vec![off.clone(), exact.clone()]));
    let AmllProbeStep::Done(ranked) = step else { panic!("expected Done") };
    assert_eq!(ranked.first().unwrap()["name"], json!("Song"));
}

#[test]
fn a_failed_search_aborts_instead_of_falling_through() {
    let mut probe = AmllProbe::new(3, target());
    assert_eq!(probe.begin(), AmllProbeStep::Ask(0));
    // upstream #515: 请求失败时直接停止，不再发兜底请求
    assert_eq!(probe.answer(AmllProbeAnswer::Failed), AmllProbeStep::Aborted);
}

#[test]
fn exhaustion_after_every_query_empty() {
    let mut probe = AmllProbe::new(2, target());
    assert_eq!(probe.begin(), AmllProbeStep::Ask(0));
    assert_eq!(probe.answer(AmllProbeAnswer::Empty), AmllProbeStep::Ask(1));
    assert_eq!(probe.answer(AmllProbeAnswer::Empty), AmllProbeStep::Exhausted);
}

#[test]
fn the_cap_is_twenty_after_sorting_not_before() {
    let target = target();
    let exact = song("Song", "Artist", 200_000);
    // 25 poor candidates plus the exact one buried at the end: the cap applies after the
    // sort, so the exact match survives.
    let mut songs: Vec<_> = (0..25).map(|i| song(&format!("x{i}"), "zz", 10_000)).collect();
    songs.push(exact.clone());
    let ranked = sort_by_match_score(songs, &target, None, true);
    assert_eq!(ranked.len(), AMLL_DB_MAX_RESULTS);
    assert_eq!(ranked.first().unwrap()["name"], json!("Song"));
}

#[test]
fn near_alias_candidates_need_title_and_duration_but_not_artist() {
    let target = target();
    let exact = song("Song", "Artist", 200_000);
    let near = song("Song", "Other Name", 200_000);
    let wrong_title = song("Different", "Other Name", 200_000);
    let wrong_length = song("Song", "Other Name", 90_000);
    let found = near_alias_candidates(&[exact, near.clone(), wrong_title, wrong_length], &target);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["artists"][0]["name"], json!("Other Name"));
    // No artist in the target: the alias pass never runs.
    let bare = MatchTarget { artist: "  ".into(), ..target };
    assert!(near_alias_candidates(&[near], &bare).is_empty());
}

#[test]
fn chorus_ranges_only_for_ncm_without_markers() {
    assert!(amll_chorus_ranges_needed("ncm", false));
    assert!(!amll_chorus_ranges_needed("ncm", true));
    assert!(!amll_chorus_ranges_needed("qq", false));
}

#[test]
fn amll_platform_sources_map_by_amlls_own_names() {
    assert_eq!(amll_db_platform_source("ncm"), Some("netease"));
    assert_eq!(amll_db_platform_source("qq"), Some("qq"));
    assert_eq!(amll_db_platform_source("kugou"), None);
}
