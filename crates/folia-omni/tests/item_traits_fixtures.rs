use folia_omni::{OnlineMusicProviderRegistry, ProviderRegistration, SourceState, item_traits, sounds_in_host};
use serde_json::{Value, json};
use std::sync::Arc;

fn song(provider_id: &str, item_kind: Option<Value>) -> Value {
    let mut song = json!({"id":"song","providerId":provider_id});
    if let Some(kind) = item_kind {
        song["itemKind"] = kind;
    }
    song
}

fn capture(registry: &OnlineMusicProviderRegistry, song: &Value, state: SourceState) -> Value {
    json!({"traits": item_traits(registry, song, state), "host": sounds_in_host(registry, song, state)})
}

#[test]
fn item_traits_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/item-traits-fixture.json")).unwrap();
    let mut registry = OnlineMusicProviderRegistry::default();
    registry.register(ProviderRegistration::new("plain"));
    let mut external = ProviderRegistration::new("external");
    external.capabilities = json!({"externalPlayback":true});
    external.external_playback_present = true;
    external.route_of = Some(Arc::new(|_| Some("external".into())));
    registry.register(external);
    let mut surface = ProviderRegistration::new("surface");
    surface.capabilities = json!({"externalPlayback":true});
    surface.external_playback_present = true;
    surface.external_mount_present = true;
    surface.route_of = Some(Arc::new(|_| Some("surface".into())));
    registry.register(surface);
    let mut audio = ProviderRegistration::new("audioRoute");
    audio.capabilities = json!({"externalPlayback":true});
    audio.external_playback_present = true;
    audio.external_mount_present = true;
    audio.route_of = Some(Arc::new(|_| Some("audio".into())));
    registry.register(audio);
    let mut kinds = ProviderRegistration::new("kinds");
    kinds.item_kinds = Some(json!({
        "episode": {},
        "silent": {"lyrics":"none","likable":false,"reported":false},
        "ownLyrics": {"lyrics":"own"},
        "nullish": {"lyrics":null,"likable":null},
    }));
    registry.register(kinds);

    let cases = json!({
        "local": capture(&registry, &json!({"id":"x","isLocal":true,"localRef":{"songId":"x"}}), SourceState::Enabled),
        "missingProvider": capture(&registry, &song("missingProvider", None), SourceState::Enabled),
        "plainNoKind": capture(&registry, &song("plain", None), SourceState::Enabled),
        "plainEmptyKind": capture(&registry, &song("plain", Some(json!(""))), SourceState::Enabled),
        "plainMissingKind": capture(&registry, &song("plain", Some(json!("episode"))), SourceState::Enabled),
        "external": capture(&registry, &song("external", None), SourceState::Enabled),
        "surface": capture(&registry, &song("surface", None), SourceState::Enabled),
        "audioRoute": capture(&registry, &song("audioRoute", None), SourceState::Enabled),
        "kindsDefaulted": capture(&registry, &song("kinds", Some(json!("episode"))), SourceState::Enabled),
        "kindsOverridden": capture(&registry, &song("kinds", Some(json!("silent"))), SourceState::Enabled),
        "kindsOwnLyrics": capture(&registry, &song("kinds", Some(json!("ownLyrics"))), SourceState::Enabled),
        "kindsNullish": capture(&registry, &song("kinds", Some(json!("nullish"))), SourceState::Enabled),
    });
    assert_eq!(cases, fixture["cases"]);
    let states = json!({
        "externalMatching": capture(&registry, &song("external", None), SourceState::Matching),
        "surfaceDisabled": capture(&registry, &song("surface", None), SourceState::Disabled),
        "kindsMatching": capture(&registry, &song("kinds", Some(json!("silent"))), SourceState::Matching),
    });
    assert_eq!(states, fixture["states"]);
}
