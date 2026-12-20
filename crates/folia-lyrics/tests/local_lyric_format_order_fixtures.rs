use folia_lyrics::{get_local_lyric_file_priority, is_same_local_lyric_format_order, normalize_local_lyric_format_order};
use serde_json::Value;

fn strings(value: &Value) -> Vec<&str> { value.as_array().unwrap().iter().map(|value| value.as_str().unwrap()).collect() }

#[test]
fn local_lyric_format_order_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/localformatorder-fixture.json")).unwrap();
    for row in fixture["orders"].as_array().unwrap() {
        assert_eq!(normalize_local_lyric_format_order(row.get("input")), strings(&row["out"]), "order {:?}", row["input"]);
    }
    for row in fixture["same"].as_array().unwrap() {
        assert_eq!(is_same_local_lyric_format_order(&strings(&row["l"]), &strings(&row["r"])), row["out"].as_bool().unwrap());
    }
    for row in fixture["priorities"].as_array().unwrap() {
        assert_eq!(get_local_lyric_file_priority(row["file"].as_str().unwrap(), &strings(&row["order"])), row["out"].as_f64().unwrap(), "{}", row["file"]);
    }
}
