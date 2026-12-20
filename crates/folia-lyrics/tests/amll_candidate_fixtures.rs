use folia_lyrics::{build_amll_db_search_queries, resolve_lyric_seek_media_time, to_amll_db_song_result, to_amll_db_song_results};
use serde_json::{Value, json};

#[test]
fn amll_candidates_and_seek_time_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyricpure-fixture.json")).unwrap();
    for row in fixture["queries"].as_array().unwrap() {
        assert_eq!(json!(build_amll_db_search_queries(row["input"].as_str().unwrap())), row["out"], "query {}", row["input"]);
    }
    for row in fixture["items"].as_array().unwrap() {
        assert_eq!(to_amll_db_song_result(&row["input"]), row["out"], "item {}", row["input"]);
    }
    assert_eq!(
        json!(to_amll_db_song_results(fixture["dedupeInput"].as_array().unwrap())),
        fixture["dedupe"],
    );
    for row in fixture["seek"].as_array().unwrap() {
        let clock = &row["clock"];
        let number = |key: &str| clock[key].as_f64().unwrap_or(f64::NAN);
        let got = resolve_lyric_seek_media_time(row["lyric"].as_f64().unwrap(), number("mediaTimeSec"), number("lyricTimeSec"), number("durationSec"));
        if row["out"].is_null() { assert!(got.is_none(), "seek row {}", row["lyric"]); } else { assert_eq!(got, row["out"].as_f64(), "seek row {}", row["lyric"]); }
    }
}
