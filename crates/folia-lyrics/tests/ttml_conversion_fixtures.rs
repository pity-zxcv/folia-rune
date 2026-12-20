use folia_lyrics::build_lyric_data_from_ttml_result;
use serde_json::Value;

#[test]
fn ttml_conversion_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ttmlconv-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        assert_eq!(build_lyric_data_from_ttml_result(&row["input"]), row["out"], "{}", row["name"]);
    }
}
