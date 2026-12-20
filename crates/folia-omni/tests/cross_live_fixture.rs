use folia_lyrics::{LyricSourceFallbackPolicy, LyricSourceRegistry};
use folia_omni::{
    OnlineMusicProviderRegistry, OnlineProviderAccountState, OnlineProviderAccountStore, ProviderRegistration,
    SourceDeclarations, SourceReadiness, SourceStates, is_participant_ready_live, live_participants,
    participant_route_live, participant_skip_reason_live,
};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

type Ctx<'a> = (
    &'a mut LyricSourceRegistry,
    &'a SourceDeclarations,
    &'a OnlineMusicProviderRegistry,
    &'a OnlineProviderAccountStore,
    &'a SourceStates,
    &'a SourceReadiness,
);

fn snap(ctx: &mut Ctx<'_>) -> Value {
    let (lyrics, declarations, providers, accounts, states, readiness) = ctx;
    let one = json!({
        "ready":is_participant_ready_live("lyrics","qq",lyrics,declarations,providers,accounts,states,readiness),
        "skip":participant_skip_reason_live("lyrics","qq",lyrics,declarations,providers,accounts,states,readiness),
        "route":participant_route_live("lyrics","qq",lyrics,declarations,providers,accounts,states,readiness),
    });
    json!({
        "lyrics":live_participants("lyrics",lyrics,declarations,providers,accounts,states,readiness),
        "meta":live_participants("metadata",lyrics,declarations,providers,accounts,states,readiness),
        "search":live_participants("search",lyrics,declarations,providers,accounts,states,readiness),
        "one":one,
    })
}

fn assert_case(ctx: &mut Ctx<'_>, expected: &Value, name: &str) {
    assert_eq!(snap(ctx), *expected, "{name}");
}

#[test]
fn live_cross_source_participants_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/cross-live-fixture.json")).expect("fixture");
    let mut lyrics = LyricSourceRegistry::new();
    lyrics.register_source(&json!({"id":"netease","labelKey":"n","platform":true}));
    lyrics.register_source(&json!({"id":"qq","labelKey":"q","platform":true,"needsAccount":true}));
    lyrics.register_source(&json!({"id":"amllx","labelKey":"x","platform":false}));
    lyrics.register_fallback(&json!({"id":"netease","labelKey":"nf","platform":true}));
    lyrics.register_fallback(&json!({"id":"qq","labelKey":"qf","platform":true}));
    lyrics.register_fallback(&json!({"id":"kugou","labelKey":"kf","platform":true}));

    let net_unavailable = Arc::new(AtomicBool::new(false));
    let mut providers = OnlineMusicProviderRegistry::default();
    let mut netease = ProviderRegistration::new("netease");
    let flag = net_unavailable.clone();
    netease.get_availability = Some(Arc::new(move |_| {
        if flag.load(Ordering::SeqCst) { json!({"configured":false,"reason":"runtime-unavailable"}) } else { json!({"configured":true}) }
    }));
    providers.register(netease);
    let mut qq = ProviderRegistration::new("qq");
    qq.capabilities = json!({"auth":true});
    providers.register(qq);
    providers.register(ProviderRegistration::new("match"));

    let mut states = SourceStates::default();
    let set_states = |states: &mut SourceStates, netease: &str, qq: &str| {
        states.set(
            &[
                ("netease".into(), json!(netease)),
                ("qq".into(), json!(qq)),
                ("match".into(), json!("matching")),
                ("off".into(), json!("disabled")),
            ],
            None,
        );
    };
    set_states(&mut states, "enabled", "enabled");

    let availability = Rc::new(RefCell::new(HashMap::from([
        ("netease".to_owned(), "on".to_owned()),
        ("qq".to_owned(), "on".to_owned()),
        ("kugou".to_owned(), "on".to_owned()),
    ])));
    let paused = Rc::new(RefCell::new(HashMap::<String, bool>::new()));
    let policy = LyricSourceFallbackPolicy::new(
        1,
        {
            let availability = availability.clone();
            move |id: &str| availability.borrow().get(id).cloned().unwrap_or_else(|| "off".to_owned())
        },
        Some({
            let paused = paused.clone();
            move |id: &str| paused.borrow().get(id).copied().unwrap_or(false)
        }),
    );
    lyrics.set_policy(policy);
    let declarations = SourceDeclarations::default();
    let readiness = SourceReadiness::default();
    let mut accounts = OnlineProviderAccountStore::default();

    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["baseline"], "baseline");
    }

    let mut account = OnlineProviderAccountState::default();
    account.status = "anonymous".into();
    account.user = json!({"id":1});
    accounts.accounts.insert("qq".into(), account);
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["qqUser"], "qqUser");
    }

    let mut account = OnlineProviderAccountState::default();
    account.status = "authenticated".into();
    account.user = Value::Null;
    accounts.accounts.insert("qq".into(), account);
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["qqAuthenticatedNoUser"], "qqAuthenticatedNoUser");
    }
    accounts.accounts.clear();

    paused.borrow_mut().insert("netease".into(), true);
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["netPaused"], "netPaused");
    }
    availability.borrow_mut().insert("netease".into(), "paused".into());
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["netFallbackPaused"], "netFallbackPaused");
    }
    paused.borrow_mut().insert("netease".into(), false);
    availability.borrow_mut().insert("netease".into(), "on".into());
    availability.borrow_mut().insert("kugou".into(), "off".into());
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["kugouOff"], "kugouOff");
    }

    net_unavailable.store(true, Ordering::SeqCst);
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["netUnavailable"], "netUnavailable");
    }
    net_unavailable.store(false, Ordering::SeqCst);
    set_states(&mut states, "disabled", "enabled");
    {
        let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
        assert_case(&mut ctx, &fixture["netDisabled"], "netDisabled");
    }
    set_states(&mut states, "enabled", "matching");
    let mut ctx = (&mut lyrics, &declarations, &providers, &accounts, &states, &readiness);
    assert_case(&mut ctx, &fixture["qqMatching"], "qqMatching");
}
