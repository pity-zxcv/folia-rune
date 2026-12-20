use folia_omni::{
    OnlineMusicProviderRegistry, ProviderRegistration, can_play_online_music_song, can_play_song_externally,
    plays_song_on_surface,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn provider(id: &str) -> ProviderRegistration {
    ProviderRegistration::new(id)
}

fn song(provider_id: &str) -> Value {
    json!({"id":"song","providerId":provider_id})
}

#[test]
fn provider_registry_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/provider-registry-fixture.json")).unwrap();
    let mut registry = OnlineMusicProviderRegistry::default();
    let events = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener_events = events.clone();
    let listener = registry.subscribe(Box::new(move || {
        let mut events = listener_events.lock().unwrap();
        let len = events.len();
        events.push(format!("heard{len}"));
    }));
    let mut trace = Vec::new();
    macro_rules! snap {
        ($label:literal) => {{
            trace.push(json!({
                "label": $label,
                "ids": registry.list_ids(),
                "version": registry.version(),
                "events": events.lock().unwrap().clone(),
            }));
        }};
    }
    snap!("initial");
    registry.register(provider("zeta"));
    snap!("zeta");
    registry.register(provider("netease"));
    snap!("netease");
    registry.register(provider("alpha"));
    snap!("alpha");
    registry.register(provider("qq"));
    snap!("qq");
    registry.register(provider("zeta"));
    snap!("zetaReplaced");
    registry.unregister("missing");
    snap!("missingUnregister");
    registry.unregister("alpha");
    snap!("alphaUnregister");
    registry.unsubscribe(listener);
    registry.register(provider("beta"));
    snap!("afterUnsubscribe");
    assert_eq!(json!(trace), fixture["trace"]);
    let sorting = json!({
        "input": ["beta", "zz", "qq", "netease", "aa", "zeta"],
        "sorted": registry.sort_ids(&["beta", "zz", "qq", "netease", "aa", "zeta"]),
    });
    assert_eq!(sorting, fixture["sorting"]);

    for (id, configure) in [
        (
            "extNoRoute",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
            }) as Box<dyn Fn(&mut ProviderRegistration)>,
        ),
        (
            "extAudio",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.route_of = Some(Arc::new(|_| Some("audio".into())));
            }),
        ),
        (
            "extSurface",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.external_mount_present = true;
                p.route_of = Some(Arc::new(|_| Some("surface".into())));
            }),
        ),
        (
            "extSurfaceNoMount",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.route_of = Some(Arc::new(|_| Some("surface".into())));
            }),
        ),
        (
            "extMountNotFunction",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.route_of = Some(Arc::new(|_| Some("surface".into())));
            }),
        ),
        (
            "noCapability",
            Box::new(|p: &mut ProviderRegistration| {
                p.external_playback_present = true;
                p.route_of = Some(Arc::new(|_| Some("surface".into())));
            }),
        ),
        (
            "playback",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"playback":true});
                p.playback_present = true;
            }),
        ),
        (
            "playbackNoObject",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"playback":true});
            }),
        ),
        (
            "externalCanPlayFalse",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.external_can_play = Some(Arc::new(|_| json!(false)));
            }),
        ),
        (
            "externalCanPlayTrue",
            Box::new(|p: &mut ProviderRegistration| {
                p.capabilities = json!({"externalPlayback":true});
                p.external_playback_present = true;
                p.external_can_play = Some(Arc::new(|_| json!(true)));
            }),
        ),
    ] {
        let mut registration = provider(id);
        configure(&mut registration);
        registry.register(registration);
    }
    let ids = [
        "extNoRoute",
        "extAudio",
        "extSurface",
        "extSurfaceNoMount",
        "extMountNotFunction",
        "noCapability",
        "playback",
        "playbackNoObject",
        "externalCanPlayFalse",
        "externalCanPlayTrue",
        "missingProvider",
    ];
    let mut playback = serde_json::Map::new();
    for id in ids {
        playback.insert(
            id.into(),
            json!({
                "external": can_play_song_externally(&registry, &song(id)),
                "surface": plays_song_on_surface(&registry, &song(id)),
                "online": can_play_online_music_song(&registry, &song(id)),
            }),
        );
    }
    let local = json!({"id":"x","isLocal":true,"localRef":{"songId":"x"}});
    playback.insert(
        "local".into(),
        json!({
            "external": can_play_song_externally(&registry, &local),
            "online": can_play_online_music_song(&registry, &local),
        }),
    );
    assert_eq!(Value::Object(playback), fixture["playback"]);
    let error = match registry.require("missingProvider") {
        Ok(_) => panic!("missing provider unexpectedly registered"),
        Err(error) => error,
    };
    assert_eq!(error.to_json(), fixture["requiredError"]);
}
