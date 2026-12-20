use folia_omni::{OnlineMusicProviderRegistry, resolve_playback_song_artist, resolve_playback_song_cover_url};
use serde_json::{Value, json};

fn cases() -> Vec<(&'static str, Value)> {
    vec![
        ("missing", Value::Null),
        ("plain", json!({"name":"s","artists":[{"name":"A"},{"name":"B"}],"album":{"coverUrl":"cover"}})),
        ("empty-artist-names", json!({"artists":[{"name":""},{}],"album":{"coverUrl":"c"}})),
        ("no-artists", json!({"artists":[],"album":{"coverUrl":"c"}})),
        (
            "navidrome-nested-carrier",
            json!({"navidromeData":{"isNavidrome":true,"artists":[{"name":"N1"},{"name":""},{"name":"N2"}]},"artists":[],"album":{}}),
        ),
        (
            "navidrome-self-carrier",
            json!({"isNavidrome":true,"navidromeData":{"id":"x"},"artists":[{"name":"S1"},{"name":"S2"}],"album":{}}),
        ),
        (
            "navidrome-fallback-shape",
            json!({"isNavidrome":true,"navidromeData":{"artists":[{"name":"N1"}]},"artists":[],"album":{}}),
        ),
        (
            "navidrome-primary-wins",
            json!({"isNavidrome":true,"navidromeData":{"artists":[{"name":"N"}]},"artists":[{"name":"P"}],"album":{}}),
        ),
        ("no-cover", json!({"artists":[{"name":"A"}],"album":{}})),
    ]
}

#[test]
fn playback_song_meta_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/playback-meta-fixture.json")).unwrap();
    let registry = OnlineMusicProviderRegistry::default();
    let cases = cases();
    for row in fixture.as_array().unwrap() {
        let name = row[0].as_str().unwrap();
        let (_, song) = cases.iter().find(|(case, _)| *case == name).unwrap();
        let song = (!song.is_null()).then_some(song);
        assert_eq!(
            resolve_playback_song_artist(&registry, song),
            row[1]["artist"].as_str().map(str::to_owned),
            "artist {name}"
        );
        assert_eq!(
            resolve_playback_song_cover_url(&registry, song),
            row[1]["cover"].as_str().map(str::to_owned),
            "cover {name}"
        );
    }
}
