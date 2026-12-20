//! Embedded lyric normalization regression fixtures, verified against
//! upstream embeddedLrcNormalization.ts running under node/jiti. The inputs
//! are mirrored verbatim from the fixture generator; embedded_expected.json
//! is the exact upstream output.

use folia_lyrics::{UsltTag, normalize_embedded_lrc_text, normalize_embedded_uslt_tags};

fn expected() -> serde_json::Value {
    let content = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/embedded_expected.json")).unwrap();
    serde_json::from_str(&content).unwrap()
}

fn check_lrc(name: &str, text: &str, translation: &str) {
    let result = normalize_embedded_lrc_text(text, translation);
    let case = &expected()["lrc"][name];
    assert_eq!(result.main, case["mainText"].as_str().unwrap(), "{name} main");
    assert_eq!(result.translation, case["translationText"].as_str().unwrap(), "{name} translation");
    assert_eq!(result.romanization, case["romanizationText"].as_str().unwrap_or(""), "{name} romanization");
}

fn check_uslt(name: &str, tags: &[UsltTag]) {
    let result = normalize_embedded_uslt_tags(tags);
    let case = &expected()["uslt"][name];
    assert_eq!(result.main, case["mainText"].as_str().unwrap(), "{name} main");
    assert_eq!(result.translation, case["translationText"].as_str().unwrap(), "{name} translation");
}

#[test]
fn combined_body_without_tag_matches_upstream() {
    check_lrc(
        "combined_no_tag",
        "[00:01.00]原文\n[00:01.00]translation line\n[00:05.00]next\n[00:05.00]next trans",
        "",
    );
}

#[test]
fn timestamped_tag_wins_over_split() {
    check_lrc(
        "timed_tag",
        "[00:01.00]main\n[00:01.00]split trans\n[00:05.00]two",
        "[00:01.00]tag translation\n[00:05.00]tag two",
    );
}

#[test]
fn plain_tag_drops_when_split_has_translation() {
    check_lrc(
        "plain_tag_with_split",
        "[00:01.00]main\n[00:01.00]split trans\n[00:05.00]two",
        "plain untimed translation",
    );
}

#[test]
fn plain_tag_used_without_split_translation() {
    check_lrc("plain_tag_no_split", "[00:01.00]solo main\n[00:05.00]two", "plain untimed translation");
}

#[test]
fn single_uslt_tag_matches_upstream() {
    check_uslt("single", &[UsltTag { language: None, descriptor: None, text: "[00:01.00]only tag\n[00:01.00]its translation\n[00:05.00]x" }]);
}

#[test]
fn chi_language_translation_tag_matches_upstream() {
    check_uslt(
        "chi_translation",
        &[
            UsltTag { language: Some("jpn"), descriptor: None, text: "[00:01.00]japanese main\n[00:05.00]x" },
            UsltTag { language: Some("chi"), descriptor: None, text: "[00:01.00]chinese translation\n[00:05.00]y" },
        ],
    );
}

#[test]
fn descriptor_translation_tag_matches_upstream() {
    check_uslt(
        "descriptor_trans",
        &[
            UsltTag { language: None, descriptor: Some(" lyrics "), text: "[00:01.00]first\n[00:05.00]x" },
            UsltTag { language: None, descriptor: Some("translation"), text: "[00:01.00]translated\n[00:05.00]y" },
        ],
    );
}

#[test]
fn unmarked_second_tag_is_translation() {
    check_uslt(
        "no_marker_second_is_translation",
        &[
            UsltTag { language: None, descriptor: None, text: "[00:01.00]first tag\n[00:05.00]x" },
            UsltTag { language: None, descriptor: None, text: "[00:01.00]second tag\n[00:05.00]y" },
        ],
    );
}
