use folia_core::{parse_ponder_seen, serialize_ponder_seen, with_ponder_seen};
use serde_json::Value;

#[test]
fn ponder_seen_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-seen-fixture.json")).unwrap();
    for row in fixture["parsed"].as_array().unwrap() {
        let raw = row[0].as_str();
        let expected: Vec<String> = row[1].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
        assert_eq!(parse_ponder_seen(raw), expected);
    }
    let seen = parse_ponder_seen(Some("b,a,c"));
    assert_eq!(serialize_ponder_seen(&seen), fixture["serialized"].as_str().unwrap());
    let large_raw = fixture["parsed"].as_array().unwrap()[5][0].as_str().unwrap();
    let large = parse_ponder_seen(Some(large_raw));
    assert_eq!(serialize_ponder_seen(&large), fixture["serializedLarge"].as_str().unwrap());
    let with_new: Vec<String> =
        fixture["withNew"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect();
    assert_eq!(with_ponder_seen(&seen, "d"), Some(with_new));
    assert_eq!(with_ponder_seen(&seen, "a").is_none(), fixture["withExisting"].as_bool().unwrap());
}
