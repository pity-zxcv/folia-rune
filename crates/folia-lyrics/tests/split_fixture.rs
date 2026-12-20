//! Combined-timeline splitting regression fixtures, verified exactly against
//! upstream timelineSplitter.ts running under node/jiti in folia-major. The
//! fixture inputs are the exact case texts; split_expected.json is the exact
//! upstream output.

use folia_lyrics::{has_cjk_script, is_romanization_candidate, split_combined_timeline};

fn expected() -> serde_json::Value {
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/split_expected.json")).unwrap();
    serde_json::from_str(&content).unwrap()
}

fn check_case(name: &str) {
    let path = format!("{}/tests/fixtures/split_{}.lrc", env!("CARGO_MANIFEST_DIR"), name);
    let input = std::fs::read_to_string(path).unwrap();
    let split = split_combined_timeline(&input);
    let expected = expected();
    let case = &expected["cases"][name];
    assert_eq!(split.main, case["main"].as_str().unwrap(), "{name} main");
    assert_eq!(split.trans, case["trans"].as_str().unwrap(), "{name} trans");
    assert_eq!(split.romanization, case["romanization"].as_str().unwrap(), "{name} romanization");
}

#[test]
fn combined_jp_matches_upstream() {
    check_case("combined_jp");
}

#[test]
fn single_track_unchanged_matches_upstream() {
    check_case("single");
}

#[test]
fn blank_slot_behavior_matches_upstream() {
    check_case("blank_slot");
}

#[test]
fn western_combined_matches_upstream() {
    check_case("western_combined");
}

#[test]
fn enhanced_grouping_matches_upstream() {
    check_case("enhanced");
}

#[test]
fn metadata_passthrough_matches_upstream() {
    check_case("meta");
}

#[test]
fn timestamp_variants_match_upstream() {
    check_case("variants");
}

#[test]
fn mixed_alternates_match_upstream() {
    check_case("mixed_alt");
}

#[test]
fn helper_predicates_match_upstream() {
    let expected = expected();
    let cjk_inputs = ["桜", "hello", "슬퍼", "", "日本語abc"];
    for (input, expected) in cjk_inputs.iter().zip(expected["helpers"]["cjk"].as_array().unwrap()) {
        assert_eq!(has_cjk_script(input), expected.as_bool().unwrap(), "cjk {input}");
    }
    let roman_inputs = ["sakura no hana", "Japanese text", "abc", "a bc!", "bonjour café", "桜 no hana"];
    for (input, expected) in roman_inputs.iter().zip(expected["helpers"]["roman"].as_array().unwrap()) {
        assert_eq!(is_romanization_candidate(input), expected.as_bool().unwrap(), "roman {input}");
    }
}
