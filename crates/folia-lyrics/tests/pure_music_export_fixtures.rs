use folia_lyrics::{
    has_exportable_lyrics_json, has_netease_pure_music_flag_json, is_pure_music_lyric_lines_json,
    is_pure_music_lyric_text, judge_lyrics_for_export_json, saved_before_chorus_origin_json,
};
use serde_json::Value;

#[test]
fn pure_music_and_export_helpers_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/puremusic-fixture.json")).unwrap();
    for row in fixture["flags"].as_array().unwrap() {
        assert_eq!(has_netease_pure_music_flag_json(Some(&row["input"])), row["out"].as_bool().unwrap(), "flag");
    }
    for row in fixture["texts"].as_array().unwrap() {
        let text = row["input"].as_str().unwrap_or("");
        assert_eq!(is_pure_music_lyric_text(text), row["out"].as_bool().unwrap(), "text {:?}", row["input"]);
    }
    for row in fixture["lines"].as_array().unwrap() {
        assert_eq!(
            is_pure_music_lyric_lines_json(row["input"].as_array().map(Vec::as_slice)),
            row["out"].as_bool().unwrap(),
            "lines"
        );
    }
    for row in fixture["exportable"].as_array().unwrap() {
        assert_eq!(has_exportable_lyrics_json(row.get("input")), row["out"].as_bool().unwrap(), "exportable");
    }
    for row in fixture["beforeOrigin"].as_array().unwrap() {
        assert_eq!(saved_before_chorus_origin_json(&row["input"]), row["out"].as_bool().unwrap(), "beforeOrigin");
    }
    for row in fixture["judge"].as_array().unwrap() {
        assert_eq!(
            judge_lyrics_for_export_json(row.get("input"), |text| is_pure_music_lyric_text(text)),
            row["out"].as_str().unwrap(),
            "judge"
        );
    }
}
