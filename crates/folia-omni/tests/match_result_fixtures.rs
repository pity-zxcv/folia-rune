use folia_lyrics::LyricSourceRegistry;
use folia_omni::{
    OnlineMusicProviderRegistry, get_lyric_match_source_label, get_match_result_album_id, get_match_result_album_name,
    get_match_result_artist_entities, get_match_result_artists, get_match_result_cover_url,
    source_provides_song_metadata, source_supports_cover,
};
use serde_json::Value;

fn input(row: &Value) -> Option<&Value> {
    row.get("input").filter(|value| !value.is_null())
}
fn translate(key: &str) -> String {
    match key {
        "lyricProvider.amll" => "AMLLDB".to_owned(),
        _ => String::new(),
    }
}

#[test]
fn lyric_match_result_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/matchresult-fixture.json")).unwrap();
    let providers = OnlineMusicProviderRegistry::default();
    let lyric_sources = LyricSourceRegistry::new();
    for row in fixture["labels"].as_array().unwrap() {
        let source = row["source"].as_str().unwrap();
        let platform = row.get("platform").filter(|value| !value.is_null()).and_then(Value::as_str);
        assert_eq!(
            get_lyric_match_source_label(&lyric_sources, source, platform, &translate),
            row["out"].as_str().unwrap(),
            "label {source}"
        );
    }
    for (index, row) in fixture["songs"].as_array().unwrap().iter().enumerate() {
        let song = input(row);
        assert_eq!(get_match_result_artists(&providers, song), row["artists"].as_str().unwrap(), "artists {index}");
        assert_eq!(
            get_match_result_artist_entities(&providers, song),
            row["artistEntities"].as_array().unwrap().clone(),
            "entities {index}"
        );
        assert_eq!(get_match_result_album_name(&providers, song), row["albumName"].as_str().unwrap(), "album {index}");
        let expected_id = row.get("albumId").filter(|value| !value.is_null()).cloned();
        assert_eq!(get_match_result_album_id(&providers, song), expected_id, "album id {index}");
        for cover in row["covers"].as_array().unwrap() {
            let source = cover["source"].as_str().unwrap();
            let expected_cover =
                cover.get("cover").filter(|value| !value.is_null()).and_then(Value::as_str).map(str::to_owned);
            assert_eq!(
                get_match_result_cover_url(&providers, &lyric_sources, song, source),
                expected_cover,
                "cover {index} {source}"
            );
            assert_eq!(
                source_supports_cover(&providers, &lyric_sources, source, song),
                cover["supports"].as_bool().unwrap(),
                "supports {index} {source}"
            );
        }
    }
    for row in fixture["metadataSources"].as_array().unwrap() {
        assert_eq!(source_provides_song_metadata(row["source"].as_str().unwrap()), row["out"].as_bool().unwrap());
    }
}
