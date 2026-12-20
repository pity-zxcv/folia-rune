use folia_lyrics::{
    has_enhanced_navidrome_structured_lyrics, is_navidrome_structured_lyric_collection,
    parse_navidrome_structured_lyrics, parse_navidrome_structured_lyrics_collection,
    select_preferred_navidrome_structured_lyric,
};
use serde_json::Value;

fn include_interludes(row: &Value) -> bool {
    row["options"].get("includeInterludes").and_then(Value::as_bool).unwrap_or(true)
}

#[test]
fn navidrome_structured_lyrics_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/navidrome-fixture.json")).unwrap();
    for row in fixture["enhanced"].as_array().unwrap() {
        let input = row.get("input").filter(|value| !value.is_null());
        assert_eq!(
            has_enhanced_navidrome_structured_lyrics(input),
            row["out"].as_bool().unwrap(),
            "enhanced {:?}",
            row
        );
    }
    for row in fixture["collection"].as_array().unwrap() {
        assert_eq!(
            is_navidrome_structured_lyric_collection(&row["input"]),
            row["out"].as_bool().unwrap(),
            "collection {:?}",
            row
        );
    }
    for row in fixture["select"].as_array().unwrap() {
        let got = select_preferred_navidrome_structured_lyric(row.get("items"), row["kind"].as_str().unwrap());
        assert_eq!(got, row["out"], "select {}", row["kind"].as_str().unwrap());
    }
    for row in fixture["parse"].as_array().unwrap() {
        let got = parse_navidrome_structured_lyrics(&row["input"], include_interludes(row));
        assert_eq!(got, row["out"], "parse {}", row["name"]);
    }
    for row in fixture["parseCollection"].as_array().unwrap() {
        let got = parse_navidrome_structured_lyrics_collection(&row["input"], include_interludes(row));
        assert_eq!(got, row["out"], "collection parse {}", row["name"]);
    }
}
