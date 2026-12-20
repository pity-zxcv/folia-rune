use folia_omni::{
    SONG_COUNTERPARTS_CALL_TIMEOUT_MS, SONG_COUNTERPARTS_PER_CALL, SONG_COUNTERPARTS_TOTAL_TIMEOUT_MS,
    SongCounterpartsDeps, SongCounterpartsProvider, get_song_counterpart_sources, list_song_counterpart_targets,
    resolve_song_counterparts, to_foreign_song_query,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;

fn online_song(extra: Value) -> Value {
    let mut song = json!({
        "id":"media-id",
        "name":"Title",
        "providerId":"origin",
        "artists":[{"name":"Artist"}],
        "album":{"name":"Album","coverUrl":"cover"},
        "durationMs":1234,
    });
    for (key, value) in extra.as_object().unwrap() {
        song[key] = value.clone();
    }
    song
}

fn provider(
    sources: Vec<String>,
    get_counterparts: Option<
        Arc<
            dyn Fn(Vec<Value>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>>
                + Send
                + Sync,
        >,
    >,
    configured: Option<bool>,
) -> Arc<SongCounterpartsProvider> {
    let mut provider = SongCounterpartsProvider::new(sources);
    provider.get_counterparts = get_counterparts;
    provider.get_availability = configured
        .map(|configured| Arc::new(move || json!({"configured":configured})) as Arc<dyn Fn() -> Value + Send + Sync>);
    Arc::new(provider)
}

fn callback<F, Fut>(
    f: F,
) -> Arc<
    dyn Fn(Vec<Value>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>>
        + Send
        + Sync,
>
where
    F: Fn(Vec<Value>) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, Value>> + Send + 'static,
{
    Arc::new(move |queries| Box::pin(f(queries)))
}

fn lookup(
    provider: Option<Arc<SongCounterpartsProvider>>,
) -> Arc<dyn Fn(&str) -> Option<Arc<SongCounterpartsProvider>> + Send + Sync> {
    Arc::new(move |_| provider.clone())
}

fn switched(value: bool) -> Arc<dyn Fn(&str) -> bool + Send + Sync> {
    Arc::new(move |_| value)
}

fn deps(
    provider: Option<Arc<SongCounterpartsProvider>>,
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
) -> SongCounterpartsDeps {
    let mut deps = SongCounterpartsDeps::new(lookup(provider), switched(true), now);
    deps.per_call = 2;
    deps.call_timeout_ms = 100;
    deps.total_timeout_ms = 1000;
    deps
}

#[tokio::test]
async fn song_counterparts_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/song-counterparts-fixture.json")).unwrap();
    assert_eq!(
        json!({"perCall":SONG_COUNTERPARTS_PER_CALL,"callTimeoutMs":SONG_COUNTERPARTS_CALL_TIMEOUT_MS,"totalTimeoutMs":SONG_COUNTERPARTS_TOTAL_TIMEOUT_MS}),
        fixture["constants"]
    );
    let sparse = json!({
        "id":"same","name":42,"providerId":"origin",
        "artists":[null,{"name":4},{"name":""},{"name":"Yes"}],
        "album":null,"durationMs":-1,
    });
    let queries = json!({
        "legacy": to_foreign_song_query(&online_song(json!({}))),
        "explicit": to_foreign_song_query(&online_song(json!({"sourceRef":{"kind":"online","providerId":"origin","mediaId":"other-id"},"id":"public-id"}))),
        "emptyPublicId": to_foreign_song_query(&online_song(json!({"id":""}))),
        "cloud": to_foreign_song_query(&online_song(json!({"sourceRef":{"kind":"online","providerId":"origin","mediaId":"x","variant":"cloud"}}))),
        "itemKind": to_foreign_song_query(&online_song(json!({"itemKind":"collection"}))),
        "local": to_foreign_song_query(&json!({"id":"l","isLocal":true,"localRef":{"songId":"l"}})),
        "sparse": to_foreign_song_query(&sparse),
    });
    assert_eq!(queries, fixture["queries"]);

    let states = json!({
        "missing": get_song_counterpart_sources("target", &*lookup(None), &*switched(true)),
        "off": get_song_counterpart_sources("target", &*lookup(Some(provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!([])) })), None))), &*switched(false)),
        "noCallback": get_song_counterpart_sources("target", &*lookup(Some(provider(vec!["origin".into()], None, None))), &*switched(true)),
        "notConfigured": get_song_counterpart_sources("target", &*lookup(Some(provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!([])) })), Some(false)))), &*switched(true)),
        "emptySources": get_song_counterpart_sources("target", &*lookup(Some(provider(vec!["target".into()], Some(callback(|_| async { Ok(json!([])) })), None))), &*switched(true)),
        "ready": get_song_counterpart_sources("target", &*lookup(Some(provider(vec!["target".into(), "origin".into(), "other".into()], Some(callback(|_| async { Ok(json!([])) })), Some(true)))), &*switched(true)),
    });
    assert_eq!(states, fixture["sourceStates"]);

    let yes = provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!([])) })), None);
    let not_configured = provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!([])) })), Some(false));
    let unsupported = provider(vec![], Some(callback(|_| async { Ok(json!([])) })), None);
    let wrong_list = provider(vec!["other".into()], Some(callback(|_| async { Ok(json!([])) })), None);
    let target_lookup: Arc<dyn Fn(&str) -> Option<Arc<SongCounterpartsProvider>> + Send + Sync> =
        Arc::new(move |id| match id {
            "yes" => Some(yes.clone()),
            "notConfigured" => Some(not_configured.clone()),
            "unsupported" => Some(unsupported.clone()),
            "wrongList" => Some(wrong_list.clone()),
            _ => None,
        });
    let off_lookup = Arc::new(|id: &str| id != "yes");
    let ids = Arc::new(|| {
        vec!["origin".into(), "yes".into(), "notConfigured".into(), "unsupported".into(), "wrongList".into()]
    });
    assert_eq!(
        json!(list_song_counterpart_targets("origin", &*target_lookup, &*off_lookup, &*ids)),
        fixture["targets"]
    );
    assert_eq!(
        json!(list_song_counterpart_targets("origin", &*target_lookup, &*switched(true), &*ids)),
        fixture["targetsOn"]
    );

    let accepted = online_song(
        json!({"id":"accepted","sourceRef":{"kind":"online","providerId":"target","mediaId":"accepted-media"}}),
    );
    let wrong =
        online_song(json!({"id":"wrong","sourceRef":{"kind":"online","providerId":"other","mediaId":"wrong-media"}}));
    let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let calls_clone = calls.clone();
    let accepted_clone = accepted.clone();
    let wrong_clone = wrong.clone();
    let resolving_callback = callback(move |queries| {
        let calls = calls_clone.clone();
        let accepted = accepted_clone.clone();
        let wrong = wrong_clone.clone();
        async move {
            calls.lock().push(json!(queries));
            Ok(json!(
                queries
                    .iter()
                    .enumerate()
                    .map(|(index, _)| if index == 0 { accepted.clone() } else { wrong.clone() })
                    .collect::<Vec<Value>>()
            ))
        }
    });
    let resolving = provider(vec!["origin".into()], Some(resolving_callback), None);
    let resolve_deps = deps(Some(resolving), Arc::new(|| 1000.0));
    let mixed = vec![
        online_song(json!({"id":"one"})),
        online_song(json!({"id":"two"})),
        online_song(json!({"id":"three"})),
        online_song(json!({"id":"self","sourceRef":{"kind":"online","providerId":"target","mediaId":"self"}})),
        json!({"id":"local","isLocal":true,"localRef":{"songId":"local"}}),
        online_song(json!({"id":"other","providerId":"other"})),
    ];
    let result = resolve_song_counterparts("target", &mixed, &resolve_deps).await;
    assert_eq!(json!({"result":result,"calls":json!(calls.lock().clone())}), fixture["resolveBasic"]);

    let throwing = provider(vec!["origin".into()], Some(callback(|_| async { Err(json!("nope")) })), None);
    let throwing_deps = deps(Some(throwing), Arc::new(|| 1000.0));
    let three =
        vec![online_song(json!({"id":"one"})), online_song(json!({"id":"two"})), online_song(json!({"id":"three"}))];
    assert_eq!(resolve_song_counterparts("target", &three, &throwing_deps).await, fixture["resolveThrow"]);

    let hanging =
        provider(vec!["origin".into()], Some(callback(|_| std::future::pending::<Result<Value, Value>>())), None);
    let mut hanging_deps = deps(Some(hanging), Arc::new(|| 1000.0));
    hanging_deps.call_timeout_ms = 5;
    assert_eq!(resolve_song_counterparts("target", &three, &hanging_deps).await, fixture["resolveTimeout"]);

    let malformed = provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!({"nope":true})) })), None);
    let malformed_deps = deps(Some(malformed), Arc::new(|| 1000.0));
    assert_eq!(resolve_song_counterparts("target", &three[..1], &malformed_deps).await, fixture["resolveMalformed"]);
    let missing_deps = deps(None, Arc::new(|| 1000.0));
    assert_eq!(resolve_song_counterparts("target", &three[..1], &missing_deps).await, fixture["resolveUnavailable"]);

    let now_value = Arc::new(Mutex::new(0.0));
    let now = {
        let now_value = now_value.clone();
        Arc::new(move || {
            let mut now = now_value.lock();
            *now += 60.0;
            *now
        }) as Arc<dyn Fn() -> f64 + Send + Sync>
    };
    let counting = provider(vec!["origin".into()], Some(callback(|_| async { Ok(json!([])) })), None);
    let mut deadline_deps = deps(Some(counting), now);
    deadline_deps.per_call = 1;
    deadline_deps.total_timeout_ms = 100;
    assert_eq!(resolve_song_counterparts("target", &three, &deadline_deps).await, fixture["resolveTotalDeadline"]);
}
