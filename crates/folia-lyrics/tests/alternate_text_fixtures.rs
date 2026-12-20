use folia_lyrics::{
    cycle_subtitle_content_mode, resolve_lyric_alternate_text, resolve_lyric_subtitle_tracks,
    resolve_lyric_text_direction, resolve_single_track_subtitle_mode, resolve_subtitle_content_mode,
};
use serde_json::{json, Value};

fn mode(row: &Value) -> &str {
    row.get("mode").and_then(Value::as_str).or_else(|| row.get("input").and_then(Value::as_str)).unwrap_or("")
}
fn source(row: &Value) -> Option<&Value> { row.get("source").filter(|value| !value.is_null()) }

#[test]
fn alternate_text_and_direction_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/altdir-fixture.json")).unwrap();
    for row in fixture["single"].as_array().unwrap() {
        assert_eq!(resolve_single_track_subtitle_mode(mode(row)), row["out"].as_str().unwrap_or(""), "single {:?}", row);
    }
    for row in fixture["resolved"].as_array().unwrap() {
        let got = resolve_lyric_alternate_text(source(row), mode(row));
        assert_eq!(json!(got), row["out"], "resolved {:?}", row);
    }
    for row in fixture["tracks"].as_array().unwrap() {
        let no_slashes = row["readable"].as_str().unwrap() == "noSlashes";
        let got = resolve_lyric_subtitle_tracks(source(row), mode(row), |text| !(no_slashes && text == "//"));
        assert_eq!(json!(got), row["out"], "tracks {:?}", row);
    }
    for row in fixture["contentMode"].as_array().unwrap() {
        assert_eq!(
            resolve_subtitle_content_mode(row.get("input").and_then(Value::as_str), row["legacy"].as_bool().unwrap()),
            row["out"].as_str().unwrap(),
        );
    }
    for row in fixture["cycle"].as_array().unwrap() {
        assert_eq!(cycle_subtitle_content_mode(mode(row)), row["out"].as_str().unwrap());
    }
    for row in fixture["direction"].as_array().unwrap() {
        assert_eq!(resolve_lyric_text_direction(row["input"].as_str().unwrap()), row["out"].as_str().unwrap(), "direction {:?}", row["input"]);
    }
}
