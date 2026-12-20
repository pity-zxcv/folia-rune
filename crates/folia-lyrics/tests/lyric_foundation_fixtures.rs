use folia_lyrics::{has_renderable_lyrics, metadata_identity_of, normalize_lyric_match_duration_ms};
use serde_json::Value;

#[test]
fn lyric_foundations_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricfoundation-fixture.json")).unwrap();
    for row in fixture["durations"].as_array().unwrap() {
        let input = if row["input"].is_number() { row["input"].as_f64().unwrap() } else { 0.0 };
        assert_eq!(normalize_lyric_match_duration_ms(input), row["out"].as_f64().unwrap(), "duration {}", row["input"]);
    }
    for row in fixture["identities"].as_array().unwrap() {
        assert_eq!(metadata_identity_of(row["source"].as_str().unwrap(), &row["song"]), row["out"], "identity {} {}", row["source"], row["song"]["id"]);
    }
    for row in fixture["renderable"].as_array().unwrap() {
        assert_eq!(has_renderable_lyrics(&row["lyrics"]), row["out"].as_bool().unwrap(), "renderable {}", row["lyrics"]);
    }
}
