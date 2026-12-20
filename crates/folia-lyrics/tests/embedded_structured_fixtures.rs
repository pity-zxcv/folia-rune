use folia_lyrics::normalize_embedded_structured_lyrics;
use serde_json::{Value, json};

#[test]
fn embedded_structured_lyrics_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/embeddedstruct-fixture.json")).unwrap();
    for (index, row) in fixture.as_array().unwrap().iter().enumerate() {
        let got = normalize_embedded_structured_lyrics(row.get("input"));
        assert_eq!(json!({"mainText":got.main,"translationText":got.translation}), row["out"], "case {index}");
    }
}
