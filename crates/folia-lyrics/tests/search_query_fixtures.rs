use folia_lyrics::{build_kugou_lyric_search_query, build_lyric_search_query, normalize_song_title_for_lyric_search};
use serde_json::Value;

#[test]
fn search_query_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/searchquery-fixture.json")).unwrap();
    for row in fixture["rows"].as_array().unwrap() {
        let title = row["title"].as_str().unwrap();
        let artist = row["artist"].as_str().unwrap();
        let album = row["album"].as_str();
        assert_eq!(build_lyric_search_query(Some(title), Some(artist), album), row["query"].as_str().unwrap(), "query {title}");
        assert_eq!(normalize_song_title_for_lyric_search(Some(title), Some(artist)), row["titleOnly"].as_str().unwrap(), "title {title}");
    }
    for row in fixture["kugou"].as_array().unwrap() {
        assert_eq!(build_kugou_lyric_search_query(row["text"].as_str().unwrap()), row["out"].as_str().unwrap(), "kugou {}", row["text"]);
    }
}
