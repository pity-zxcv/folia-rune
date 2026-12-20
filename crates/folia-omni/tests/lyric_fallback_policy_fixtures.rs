use folia_omni::{FallbackFuture, LyricFallbackAccess, LyricFallbackGate, LyricFallbackPolicy, LyricFallbackSwitch};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn ok_value(value: Value) -> FallbackFuture {
    Box::pin(async move { Ok(value) })
}

struct FakeGate {
    calls: Arc<Mutex<Vec<Value>>>,
    outcomes: Arc<Mutex<Vec<Value>>>,
}

impl LyricFallbackGate for FakeGate {
    fn paused(&self, platform_id: &str) -> bool {
        platform_id == "paused-platform"
    }

    fn source_paused(&self, platform_id: &str) -> bool {
        platform_id == "source-paused"
    }

    fn reach(&self, _platform_id: &str, access: LyricFallbackAccess, priority: &str) -> LyricFallbackAccess {
        self.calls.lock().unwrap().push(json!(["reach-wrap", priority]));
        access
    }

    fn note_source_outcome(&self, platform_id: &str, outcome: &str) {
        self.outcomes.lock().unwrap().push(json!([platform_id, outcome]));
    }
}

#[tokio::test]
async fn lyric_fallback_policy_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyric-fallback-policy-fixture.json")).unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    let access = {
        let make = |name: &'static str, result: Value| {
            let calls = calls.clone();
            move |args: Vec<Value>| {
                let calls = calls.clone();
                let mut event = vec![json!(name)];
                event.extend(args);
                let result = result.clone();
                Box::pin(async move {
                    calls.lock().unwrap().push(json!(event));
                    Ok(result)
                }) as FallbackFuture
            }
        };
        LyricFallbackAccess::new(
            make("search", json!(["ok"])),
            make("fetch", Value::Null),
            make("chorus", json!([])),
            make("detail", Value::Null),
        )
    };
    let gate = FakeGate { calls: calls.clone(), outcomes: outcomes.clone() };
    let switch_on = Arc::new(Mutex::new(true));
    let owed = Arc::new(Mutex::new(false));
    let disabled = Arc::new(Mutex::new(false));
    let policy = LyricFallbackPolicy {
        gate: &gate,
        build_platforms: Arc::new(vec!["netease".into(), "paused-platform".into()]),
        switch_on: {
            let value = switch_on.clone();
            Arc::new(move || *value.lock().unwrap())
        },
        onboarding_owed: {
            let value = owed.clone();
            Arc::new(move || *value.lock().unwrap())
        },
        source_disabled: {
            let value = disabled.clone();
            Arc::new(move |_id| *value.lock().unwrap())
        },
    };
    let availability = ["netease", "paused-platform", "missing"].map(|id| policy.availability(id));
    assert_eq!(json!(availability), fixture["availability"]);
    let source_paused = ["netease", "source-paused"].map(|id| policy.source_paused(id));
    assert_eq!(json!(source_paused), fixture["sourcePaused"]);

    let reach = policy.reach("netease", access.clone(), "foreground");
    (reach.search)(vec![json!("q"), json!(3)]).await.unwrap();
    (reach.fetch)(vec![json!({"id":1}), json!(false)]).await.unwrap();
    (reach.get_chorus_ranges)(vec![json!("s")]).await.unwrap();
    (reach.get_song_detail)(vec![json!("s")]).await.unwrap();

    let mut failures = Vec::new();
    for (label, platform, priority) in [
        ("switch-off", "netease", "foreground"),
        ("owed", "netease", "foreground"),
        ("disabled", "netease", "foreground"),
        ("unknown-platform", "missing", "background"),
    ] {
        match label {
            "switch-off" => *switch_on.lock().unwrap() = false,
            "owed" => {
                *switch_on.lock().unwrap() = true;
                *owed.lock().unwrap() = true;
            }
            "disabled" => {
                *owed.lock().unwrap() = false;
                *disabled.lock().unwrap() = true;
            }
            _ => *disabled.lock().unwrap() = false,
        }
        let error =
            (policy.reach(platform, access.clone(), priority).search)(vec![json!("q"), json!(1)]).await.unwrap_err();
        failures.push(json!([label, "LyricFallbackGateError", error.reason, error.message]));
    }
    policy.note_source_outcome("netease", "network");
    assert_eq!(json!(calls.lock().unwrap().clone()), fixture["calls"]);
    assert_eq!(json!(failures), fixture["failures"]);
    assert_eq!(json!(outcomes.lock().unwrap().clone()), fixture["outcomes"]);
}

#[test]
fn lyric_fallback_switch_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyric-fallback-policy-fixture.json")).unwrap();
    let switch = LyricFallbackSwitch::new(None);
    let mut rows = vec![json!(["initial", switch.is_on()])];
    let writes = Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let write = |key: &str, value: &str| { writes.lock().unwrap().insert(key.to_owned(), value.to_owned()); };
    let listener_calls = Arc::new(Mutex::new(0usize));
    let unsubscribe = switch.subscribe(Box::new({
        let listener_calls = listener_calls.clone();
        move || *listener_calls.lock().unwrap() += 1
    }));
    switch.set(false, &write);
    switch.set(false, &write);
    rows.push(json!(["after-off", switch.is_on(), writes.lock().unwrap().get("lyric_fallback_enabled")]));
    switch.set(true, &write);
    rows.push(json!(["after-on", switch.is_on(), writes.lock().unwrap().get("lyric_fallback_enabled")]));
    unsubscribe();
    switch.set(false, &write);
    rows.push(json!([
        "after-unsubscribe",
        *listener_calls.lock().unwrap(),
        writes.lock().unwrap().get("lyric_fallback_enabled")
    ]));
    assert_eq!(json!(rows), fixture["switchRows"]);
}
