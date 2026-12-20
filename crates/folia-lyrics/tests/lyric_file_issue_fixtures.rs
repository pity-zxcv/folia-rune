use folia_lyrics::detect_lyric_file_issues;
use serde_json::{Value, json};

#[test]
fn lyric_file_issues_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricissues-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let content = row.get("content").and_then(Value::as_str);
        let format = row.get("format").and_then(Value::as_str);
        assert_eq!(json!(detect_lyric_file_issues(content, format)), row["out"], "{}", row["name"]);
    }
}
