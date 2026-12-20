use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/local-library-utils-fixture.json")).unwrap()
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect()
}

#[test]
fn local_library_names_match_upstream_fixture() {
    let fixture = fixture();
    for row in fixture["names"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        assert_eq!(folia_core::normalize_local_library_name(input), row["normalized"].as_str().unwrap(), "normalize {input}");
        assert_eq!(folia_core::clean_local_library_name(Some(input)), row["cleaned"].as_str().map(str::to_owned), "clean {input}");
    }
    assert_eq!(folia_core::split_local_library_artist_names(Some(" A; B／A ;C/D；E ")), strings(&fixture["split"]));
    assert!(folia_core::split_local_library_artist_names(Some(" ;/ ")).is_empty());

    let song = json!({
        "id":"song1",
        "filePath":"root\\Music\\Album A\\01 x.flac",
        "folderName":"Music",
        "importedMetadata":{"artistNames":["A; B／A","","C/D；"],"albumName":"  Album　X  "},
        "onlineMetadata":{"artists":[{"name":"A;B"},{"name":"C"}]}
    });
    assert_eq!(folia_core::get_imported_artist_names(&song), strings(&fixture["song"]["importedArtists"]));
    assert_eq!(folia_core::get_imported_album_name(&song).as_deref(), fixture["song"]["importedAlbum"].as_str());
    assert_eq!(folia_core::get_matched_artist_names(&song), strings(&fixture["song"]["matchedArtists"]));
    assert_eq!(folia_core::get_relative_parent_folder(&song), fixture["song"]["relativeParent"].as_str().unwrap());
    assert_eq!(folia_core::get_album_import_context_key(&song, " Album　X "), fixture["song"]["contextKey"].as_str().unwrap());
    assert_eq!(folia_core::get_local_song_album_context_key(&song).as_deref(), fixture["song"]["songContextKey"].as_str());
}

#[test]
fn local_library_watch_records_match_upstream_fixture() {
    let fixture = fixture();
    let mut records = Vec::new();
    for row in fixture["changes"].as_array().unwrap() {
        let record = row["input"].clone();
        assert_eq!(folia_core::is_observer_error_record(&record), row["error"].as_bool().unwrap());
        assert_eq!(folia_core::is_relevant_local_library_change(&record), row["relevant"].as_bool().unwrap(), "record {record}");
        records.push(record);
    }
    assert_eq!(serde_json::to_value(folia_core::summarize_local_library_changes(&records)).unwrap(), fixture["summary"]);
}

#[test]
fn local_song_record_equality_matches_upstream_fixture() {
    let fixture = &fixture()["equality"];
    let left = json!({"id":"one","title":"A","nested":{"x":[1,2]},"fileHandle":{"memory":true},"same":1});
    let right = json!({"id":"one","title":"A","nested":{"x":[1,2]},"fileHandle":{"other":true},"same":1});
    let changed = json!({"id":"one","title":"A","nested":{"x":[1,3]},"fileHandle":{"other":true},"same":1});
    assert_eq!(folia_core::is_same_local_song_record(&left, &right), fixture["same"].as_bool().unwrap());
    assert_eq!(folia_core::is_same_local_song_record(&left, &changed), fixture["changed"].as_bool().unwrap());
    assert_eq!(folia_core::is_same_local_song_record(&json!({"a":1}), &json!({"a":1})), fixture["missingKey"].as_bool().unwrap());
    assert_eq!(folia_core::is_same_local_song_record(&json!({"a":[1,2]}), &json!({"a":[1,2]})), fixture["array"].as_bool().unwrap());
    assert_eq!(folia_core::is_same_local_song_record(&json!({"a":[1,2]}), &json!({"a":[2,1]})), fixture["arrayChanged"].as_bool().unwrap());
}
