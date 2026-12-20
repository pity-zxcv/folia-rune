use folia_lyrics::has_han_or_kana;
use serde_json::Value;

#[test]
fn han_or_kana_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hankana-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        assert_eq!(has_han_or_kana(row["input"].as_str().unwrap()), row["out"].as_bool().unwrap(), "{}", row["input"]);
    }
}
