use folia_lyrics::{
    build_now_playing_lyric_source, detect_non_ttml_timed_lyric_format, detect_timed_lyric_format,
    resolve_explicit_file_timed_lyric_format,
};
use serde_json::Value;

#[test]
fn lyric_format_and_now_playing_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricformat-fixture.json")).unwrap();
    for row in fixture["formats"].as_array().unwrap() {
        let input = row.get("input").and_then(Value::as_str);
        assert_eq!(detect_timed_lyric_format(input), row["timed"].as_str().unwrap(), "timed {:?}", input);
        assert_eq!(detect_non_ttml_timed_lyric_format(input), row["nonTtml"].as_str().unwrap(), "non-ttml {:?}", input);
    }
    for row in fixture["files"].as_array().unwrap() {
        let input = row.get("input").and_then(Value::as_str);
        let got = resolve_explicit_file_timed_lyric_format(input);
        if row["out"].is_null() { assert!(got.is_none(), "file {:?}", input); } else { assert_eq!(got, Some(row["out"].as_str().unwrap()), "file {:?}", input); }
    }
    for row in fixture["nowPlaying"].as_array().unwrap() {
        assert_eq!(build_now_playing_lyric_source(&row["input"]), row["out"], "payload {}", row["input"]);
    }
}
