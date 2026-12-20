use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/local-song-metadata-fixture.json")).unwrap()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn local_song_metadata_matches_upstream_fixture() {
    let fixture = fixture();
    for row in fixture["versions"].as_array().unwrap() {
        let song = match row["version"].as_u64() {
            Some(version) => serde_json::json!({"embeddedMetadataVersion": version}),
            None => serde_json::json!({}),
        };
        assert_eq!(folia_core::has_read_embedded_metadata(&song), row["read"].as_bool().unwrap());
    }
    for row in fixture["stripped"].as_array().unwrap() {
        assert_eq!(folia_core::strip_local_audio_extension(row["input"].as_str().unwrap()), row["output"].as_str().unwrap());
    }
    for row in fixture["snapshots"].as_array().unwrap() {
        assert_eq!(folia_core::build_imported_metadata_snapshot(&row["input"]), row["output"], "snapshot {}", row["input"]);
    }

    let song = serde_json::json!({
        "importedMetadata":{"artistNames":["A","B"],"albumName":"Album"},
        "onlineMetadata":{"coverUrl":"https://cover","artists":[{"name":" A　 "},{"name":""},{"name":"B"}]}
    });
    assert_eq!(folia_core::get_local_song_imported_artist_names(&song), strings(&fixture["song"]["importedArtists"]));
    assert_eq!(folia_core::get_local_song_imported_album_name(&song).as_deref(), fixture["song"]["importedAlbum"].as_str());
    assert_eq!(folia_core::get_local_song_online_cover_url(&song).as_deref(), fixture["song"]["cover"].as_str());
    assert_eq!(folia_core::get_local_song_online_artist_names(song.get("onlineMetadata")), strings(&fixture["song"]["onlineArtists"]));
    assert!(folia_core::get_local_song_online_artist_names(None).is_empty());
}
