use folia_core::{
    SongResourceKind, get_legacy_song_resource_cache_keys, get_online_provider_id_for_song, get_playback_song_key,
    get_playback_song_source, get_playback_source_ref, get_song_resource_cache_key, has_mixed_playback_sources,
    is_local_playback_song, is_navidrome_playback_song, is_online_playback_song, is_same_playback_song,
    is_stage_playback_song, normalize_playback_song_source, replace_playback_song_in_queue,
    replace_playback_song_where_queued, same_playback_key_sequence,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/resource-keys-fixture.json")).unwrap()
}

fn songs() -> Vec<(&'static str, Value)> {
    vec![
        ("explicit", json!({"id":1,"sourceRef":{"kind":"online","providerId":"qq","mediaId":"explicit"}})),
        ("explicitEmpty", json!({"id":1,"sourceRef":{}})),
        ("stage", json!({"id":7,"isStage":true})),
        ("local", json!({"id":8,"isLocal":true,"localRef":{"songId":"local-1"}})),
        ("localRefOnly", json!({"id":9,"localRef":{"songId":"local-2"}})),
        ("navidrome", json!({"id":"outer-n","isNavidrome":true,"navidromeData":{"id":"n-1"}})),
        ("nestedNavidrome", json!({"id":"outer","navidromeData":{"isNavidrome":true,"id":"nested"}})),
        ("online", json!({"id":123})),
        ("emptyProvider", json!({"id":124,"providerId":""})),
        ("cloud", json!({"id":125,"providerId":"netease","sourceType":"cloud"})),
        ("typedCloud", json!({"id":126,"providerId":"netease","t":1})),
        ("nullSourceRef", json!({"id":127,"sourceRef":null})),
    ]
}

fn song<'a>(songs: &'a [(&'static str, Value)], name: &str) -> &'a Value {
    &songs.iter().find(|(candidate, _)| *candidate == name).unwrap().1
}

#[test]
fn playback_source_refs_and_predicates_match_upstream_fixture() {
    let fixture = fixture();
    let songs = songs();
    for (name, input) in &songs {
        assert_eq!(&get_playback_source_ref(input), &fixture["refs"][name], "ref {name}");
        assert_eq!(get_playback_song_key(input), fixture["keys"][name].as_str().unwrap(), "key {name}");
        let expected = &fixture["predicates"][name];
        let mut actual_object = serde_json::Map::new();
        actual_object.insert("local".to_owned(), json!(is_local_playback_song(input)));
        actual_object.insert("navidrome".to_owned(), json!(is_navidrome_playback_song(input)));
        actual_object.insert("stage".to_owned(), json!(is_stage_playback_song(input)));
        actual_object.insert("online".to_owned(), json!(is_online_playback_song(input)));
        actual_object.insert("provider".to_owned(), json!(get_online_provider_id_for_song(input)));
        if let Some(source) = get_playback_song_source(input) {
            actual_object.insert("source".to_owned(), json!(source));
        }
        let actual = Value::Object(actual_object);
        assert_eq!(&actual, expected, "predicates {name}");
    }
}

#[test]
fn playback_resource_keys_match_upstream_fixture() {
    let fixture = fixture();
    let songs = songs();
    let online = song(&songs, "online");
    let local = song(&songs, "local");
    let kinds = [
        ("audio", SongResourceKind::Audio),
        ("lyric", SongResourceKind::Lyric),
        ("cover", SongResourceKind::Cover),
        ("replayGain", SongResourceKind::ReplayGain),
    ];
    for (kind_name, kind) in kinds {
        assert_eq!(
            get_song_resource_cache_key(kind, online),
            fixture["resources"]["online"][kind_name].as_str().unwrap()
        );
        assert_eq!(
            get_song_resource_cache_key(kind, &json!({"id":55,"providerId":"kugou"})),
            fixture["resources"]["kugou"][kind_name].as_str().unwrap()
        );
        assert_eq!(
            get_song_resource_cache_key(kind, local),
            fixture["resources"]["local"][kind_name].as_str().unwrap()
        );
    }
    assert_eq!(
        get_legacy_song_resource_cache_keys(SongResourceKind::Audio, online),
        fixture["resources"]["legacyNetease"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        get_legacy_song_resource_cache_keys(SongResourceKind::Cover, song(&songs, "cloud")),
        fixture["resources"]["legacyCloud"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    );
    assert!(
        get_legacy_song_resource_cache_keys(SongResourceKind::Audio, &json!({"id":55,"providerId":"kugou"})).is_empty()
    );
}

#[test]
fn playback_queue_and_normalization_match_upstream_fixture() {
    let fixture = fixture();
    let songs = songs();
    let online = song(&songs, "online");
    let local = song(&songs, "local");
    let cloud = song(&songs, "cloud");
    let explicit = song(&songs, "explicit");
    assert_eq!(normalize_playback_song_source(online), fixture["normalization"]["online"]);
    assert_eq!(normalize_playback_song_source(explicit), fixture["normalization"]["explicit"]);

    let equality = json!({
        "sameCopy": is_same_playback_song(Some(online), Some(&json!({"id":123}))),
        "sameIdOtherProvider": is_same_playback_song(Some(online), Some(&json!({"id":123,"providerId":"qq"}))),
        "nullLeft": is_same_playback_song(None, Some(online)),
        "sequenceSame": same_playback_key_sequence(&[online.clone(), local.clone()], &[json!({"id":123}), json!({"id":8,"isLocal":true,"localRef":{"songId":"local-1"}})]),
        "sequenceOrder": same_playback_key_sequence(&[online.clone(), local.clone()], &[local.clone(), online.clone()]),
        "sequenceSameArray": same_playback_key_sequence(&[online.clone(), local.clone(), cloud.clone()], &[online.clone(), local.clone(), cloud.clone()]),
        "mixed": has_mixed_playback_sources(&[online.clone(), local.clone()]),
        "mixedSame": has_mixed_playback_sources(&[online.clone(), online.clone()]),
    });
    assert_eq!(equality, fixture["equality"]);

    let queue = vec![online.clone(), local.clone(), cloud.clone()];
    let replacement_online = json!({"id":123,"title":"replacement"});
    let missing_replacement = json!({"id":999});
    assert_eq!(json!(replace_playback_song_in_queue(&queue, &replacement_online)), fixture["queue"]["replace"]);
    assert_eq!(json!(replace_playback_song_in_queue(&queue, &missing_replacement)), fixture["queue"]["replaceMissing"]);
    assert_eq!(
        json!(replace_playback_song_where_queued(&queue, &replacement_online).unwrap()),
        fixture["queue"]["replaceWhere"]
    );
    assert!(replace_playback_song_where_queued(&queue, &missing_replacement).is_none());
}
