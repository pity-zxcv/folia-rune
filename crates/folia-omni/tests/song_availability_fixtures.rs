use folia_omni::{
    OnlineMusicProviderRegistry, ProviderRegistration, SourceState, ask_played_song, get_song_availability,
    get_song_replacement, get_song_tag, get_song_unavailable_label, is_song_shown_unplayable, is_song_source_missing,
    is_song_unavailable,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn song(provider_id: &str, extra: Value) -> Value {
    let mut song = json!({"id":"song","providerId":provider_id});
    for (key, value) in extra.as_object().unwrap() {
        song[key] = value.clone();
    }
    song
}

fn case(registry: &OnlineMusicProviderRegistry, one: &Value, state: SourceState) -> Value {
    json!({
        "availability": get_song_availability(registry, one),
        "unavailable": is_song_unavailable(registry, Some(one)),
        "unavailableLabel": get_song_unavailable_label(registry, Some(one), "fallback"),
        "sourceMissing": is_song_source_missing(registry, Some(one), state),
        "shownUnplayable": is_song_shown_unplayable(registry, Some(one), state),
        "tag": get_song_tag(registry, one, state, "unavailable-label", "video-label", "Source not enabled"),
    })
}

#[tokio::test]
async fn song_availability_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/song-availability-fixture.json")).unwrap();
    let mut registry = OnlineMusicProviderRegistry::default();
    registry.register(ProviderRegistration::new("plain"));
    let mut gone = ProviderRegistration::new("gone");
    gone.get_availability = Some(Arc::new(|_| json!({"state":"unavailable","label":"taken down"})));
    registry.register(gone);
    let mut unknowning = ProviderRegistration::new("unknowning");
    unknowning.get_availability = Some(Arc::new(|_| json!(null)));
    registry.register(unknowning);
    let mut replacement = ProviderRegistration::new("replacement");
    replacement.get_replacement = Some(Arc::new(|_| Box::pin(async { Ok(json!({"reason":"x","song":{"id":"new"}})) })));
    replacement.get_played_song =
        Some(Arc::new(|_| Box::pin(async { Ok(json!({"id":"played","providerId":"replacement"})) })));
    registry.register(replacement);
    let mut failing = ProviderRegistration::new("failing");
    failing.get_replacement = Some(Arc::new(|_| Box::pin(async { Err(json!("replacement failed")) })));
    failing.get_played_song = Some(Arc::new(|_| Box::pin(async { Err(json!("played failed")) })));
    registry.register(failing);

    let local = json!({"id":"x","isLocal":true,"localRef":{"songId":"x"}});
    let cases = json!({
        "local": case(&registry, &local, SourceState::Enabled),
        "missing": case(&registry, &song("missing", json!({})), SourceState::Enabled),
        "plain": case(&registry, &song("plain", json!({})), SourceState::Enabled),
        "gone": case(&registry, &song("gone", json!({})), SourceState::Enabled),
        "unknowning": case(&registry, &song("unknowning", json!({})), SourceState::Enabled),
        "video": case(&registry, &song("plain", json!({"isVideo":true})), SourceState::Enabled),
    });
    assert_eq!(cases, fixture["cases"]);
    let states = json!({
        "plain": {
            "sourceMissing": is_song_source_missing(&registry, Some(&song("plain", json!({}))), SourceState::Matching),
            "shownUnplayable": is_song_shown_unplayable(&registry, Some(&song("plain", json!({}))), SourceState::Matching),
            "tag": get_song_tag(&registry, &song("plain", json!({})), SourceState::Matching, "unavailable-label", "video-label", "Source not enabled"),
        },
        "gone": {
            "sourceMissing": is_song_source_missing(&registry, Some(&song("gone", json!({}))), SourceState::Disabled),
            "shownUnplayable": is_song_shown_unplayable(&registry, Some(&song("gone", json!({}))), SourceState::Disabled),
            "tag": get_song_tag(&registry, &song("gone", json!({})), SourceState::Disabled, "unavailable-label", "video-label", "Source not enabled"),
        },
    });
    assert_eq!(states, fixture["states"]);

    assert_eq!(get_song_replacement(&registry, &local).await.unwrap(), fixture["asyncResults"]["localReplacement"]);
    assert_eq!(
        get_song_replacement(&registry, &song("missing", json!({}))).await.unwrap(),
        fixture["asyncResults"]["missingReplacement"]
    );
    assert_eq!(
        get_song_replacement(&registry, &song("plain", json!({}))).await.unwrap(),
        fixture["asyncResults"]["plainReplacement"]
    );
    assert_eq!(
        get_song_replacement(&registry, &song("replacement", json!({}))).await.unwrap(),
        fixture["asyncResults"]["replacement"]
    );
    assert_eq!(
        get_song_replacement(&registry, &song("failing", json!({}))).await.unwrap_err(),
        json!("replacement failed")
    );
    assert_eq!(ask_played_song(&registry, &local).await, None);
    assert_eq!(ask_played_song(&registry, &song("plain", json!({}))).await, None);
    assert_eq!(
        ask_played_song(&registry, &song("replacement", json!({}))).await,
        Some(fixture["asyncResults"]["played"].clone())
    );
    assert_eq!(ask_played_song(&registry, &song("failing", json!({}))).await, Some(Value::Null));
}
