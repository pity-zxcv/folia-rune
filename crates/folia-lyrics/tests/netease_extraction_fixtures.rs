use folia_lyrics::{extract_netease_lyric_payload, parse_netease_chorus_ranges};
use serde_json::{Value, json};

#[test]
fn netease_extraction_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/neteaseextract-fixture.json")).unwrap();
    for row in fixture["sources"].as_array().unwrap() {
        let input = if row["input"].is_null() { None } else { Some(&row["input"]) };
        assert_eq!(extract_netease_lyric_payload(input), row["out"], "source {}", row["input"]);
    }
    for row in fixture["chorus"].as_array().unwrap() {
        assert_eq!(json!(parse_netease_chorus_ranges(&row["input"])), row["out"], "chorus {}", row["input"]);
    }
}
