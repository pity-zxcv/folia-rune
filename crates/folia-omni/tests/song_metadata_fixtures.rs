use folia_omni::{
    OnlineMusicProviderRegistry, ProviderRegistration, get_provider_song_metadata, get_provider_song_page_url,
    get_song_album_label, get_song_artist_label, get_song_cover_url, get_song_duration_ms,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or_else(|| value.clone(), |number| json!(number)),
        Value::Array(items) => items.iter().map(canonical_numbers).collect(),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        _ => value.clone(),
    }
}

fn song(provider_id: &str, extra: Value) -> Value {
    let mut song = json!({"id":"song","providerId":provider_id});
    for (key, value) in extra.as_object().unwrap() {
        song[key] = value.clone();
    }
    song
}

fn bundle(registry: &OnlineMusicProviderRegistry, song: Option<&Value>) -> Value {
    json!({
        "metadata": get_provider_song_metadata(registry, song, None),
        "artist": get_song_artist_label(registry, song, None),
        "album": get_song_album_label(registry, song, None),
        "duration": get_song_duration_ms(registry, song, None),
        "cover": get_song_cover_url(registry, song, None),
        "page": get_provider_song_page_url(registry, song, None),
    })
}

#[test]
fn song_metadata_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/song-metadata-fixture.json")).unwrap();
    let mut registry = OnlineMusicProviderRegistry::default();
    registry.register(ProviderRegistration::new("plain"));
    let mut custom = ProviderRegistration::new("custom");
    custom.get_song_metadata = Some(Arc::new(|_| {
        json!({
            "artists": [{"name":"Custom A"},{"name":""},{"name":"Custom B"}],
            "album": {"id":9,"name":"Custom Album"},
            "durationMs": 1234,
            "aliases": ["a"],
            "translatedNames": ["t"],
            "coverUrl": "cover",
        })
    }));
    custom.get_song_page_url = Some(Arc::new(|_| json!("https://example.test/song")));
    registry.register(custom);
    let mut page_fallback = ProviderRegistration::new("pageFallback");
    page_fallback.get_song_page_url = Some(Arc::new(|_| json!(0)));
    registry.register(page_fallback);
    let shaped = song(
        "plain",
        json!({
            "artists": [{"name":"A"},{"name":""},{"name":"B"}],
            "album": {"name":"Album","coverUrl":"album-cover"},
            "duration": 2.5,
            "alias": ["x"],
            "tns": ["y"],
            "picUrl": "legacy-cover",
        }),
    );
    let null_bundle = bundle(&registry, None);
    assert_eq!(canonical_numbers(&null_bundle["metadata"]), canonical_numbers(&fixture["nullSong"]["metadata"]));
    assert_eq!(null_bundle["artist"], fixture["nullSong"]["artist"]);
    assert_eq!(null_bundle["album"], fixture["nullSong"]["album"]);
    assert_eq!(canonical_numbers(&null_bundle["duration"]), canonical_numbers(&fixture["nullSong"]["duration"]));
    assert_eq!(null_bundle["page"], fixture["nullSong"]["page"]);

    assert_eq!(
        canonical_numbers(&bundle(&registry, Some(&song("custom", json!({}))))),
        canonical_numbers(&fixture["custom"])
    );
    assert_eq!(canonical_numbers(&bundle(&registry, Some(&shaped))), canonical_numbers(&fixture["fallback"]));
    let missing = json!({
        "metadata": get_provider_song_metadata(&registry, Some(&song("missingProvider", json!({}))), None),
        "page": get_provider_song_page_url(&registry, Some(&song("missingProvider", json!({}))), None),
    });
    assert_eq!(canonical_numbers(&missing), canonical_numbers(&fixture["missingProvider"]));
    assert_eq!(
        get_provider_song_page_url(&registry, Some(&song("pageFallback", json!({}))), None),
        fixture["falsyPage"]
    );
    let local = json!({"id":"x","isLocal":true,"localRef":{"songId":"x"},"artists":[{"name":"L"}]});
    let local_out = json!({
        "metadata": get_provider_song_metadata(&registry, Some(&local), None),
        "page": get_provider_song_page_url(&registry, Some(&local), None),
    });
    assert_eq!(canonical_numbers(&local_out), canonical_numbers(&fixture["local"]));
}
