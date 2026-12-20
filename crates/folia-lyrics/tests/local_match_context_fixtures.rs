use folia_lyrics::{
    LocalSongMatchHost, build_local_song_lyric_match_context, should_refresh_local_song_lyrics_from_metadata,
    should_run_local_song_automatic_match,
};
use serde_json::Value;

#[test]
fn local_song_match_context_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/localmatchcontext-fixture.json")).unwrap();
    for row in fixture.as_array().unwrap() {
        let input = &row["input"];
        let ready: Vec<String> = input["ready"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_string()).collect();
        let paused: Vec<String> = input["paused"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_string()).collect();
        let host = LocalSongMatchHost {
            ready_sources: &ready,
            paused_sources: &paused,
            sources_settled: input["settled"].as_bool().unwrap(),
            platform_sources: &input["platform_sources"],
        };
        let resolved = input.get("resolved").filter(|value| !value.is_null());
        assert_eq!(build_local_song_lyric_match_context(&input["song"], resolved, &host), row["context"], "context {}", input["name"]);
        assert_eq!(should_run_local_song_automatic_match(&input["song"], &host), row["shouldRun"].as_bool().unwrap(), "run {}", input["name"]);
        assert_eq!(should_refresh_local_song_lyrics_from_metadata(&input["song"], &host), row["shouldRefresh"].as_bool().unwrap(), "refresh {}", input["name"]);
    }
}
