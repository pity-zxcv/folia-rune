use folia_omni::{CooldownScope, MAX_ONLINE_COOLDOWN_MS, OnlineRequestCooldowns, PREFETCH_BACKOFF_MS};
use serde_json::{Value, json};

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(values) => Value::Array(values.iter().map(canonical_numbers).collect()),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        value => value.clone(),
    }
}

fn failure(provider_id: Option<&str>, case: &str, facts: Value) -> Value {
    let mut result = json!({"case":case,"operation":"playback-url","facts":facts});
    if let Some(provider_id) = provider_id {
        result["providerId"] = json!(provider_id);
    }
    result
}

fn snap(cooldowns: &mut OnlineRequestCooldowns, provider_id: &str, now: f64) -> Value {
    let convert = |value: Option<f64>| value.map_or(Value::Null, |remaining| json!({"remainingMs":remaining}));
    json!({
        "play": convert(cooldowns.cooldown(provider_id, CooldownScope::Play, now)),
        "prefetch": convert(cooldowns.cooldown(provider_id, CooldownScope::Prefetch, now)),
    })
}

#[test]
fn online_request_cooldown_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-cooldown-fixture.json")).unwrap();
    assert_eq!(MAX_ONLINE_COOLDOWN_MS, fixture["constants"]["MAX_ONLINE_COOLDOWN_MS"].as_f64().unwrap());
    assert_eq!(PREFETCH_BACKOFF_MS, fixture["constants"]["PREFETCH_BACKOFF_MS"].as_f64().unwrap());

    let mut cooldowns = OnlineRequestCooldowns::default();
    let mut trace = Vec::new();
    macro_rules! at {
        ($label:literal, $provider:literal, $now:expr) => {{
            let mut row = snap(&mut cooldowns, $provider, $now);
            row["label"] = json!($label);
            row["now"] = json!($now);
            trace.push(row);
        }};
    }

    cooldowns.note_failure(&failure(Some("netease"), "retry-later", json!({"retryAfterMs":5000})), false, 1000.0);
    at!("afterRetryLater", "netease", 1000.0);
    at!("duringRetryLater", "netease", 3000.0);
    at!("atEndRetryLater", "netease", 6000.0);
    at!("afterEndRetryLater", "netease", 6001.0);

    cooldowns.note_failure(&failure(Some("netease"), "unreachable", json!({"httpStatus":503})), false, 1000.0);
    at!("serviceFailureDoesNotExtendExpired", "netease", 2000.0);

    cooldowns.reset();
    cooldowns.note_failure(&failure(Some("qq"), "unreachable", json!({"httpStatus":500})), false, 1000.0);
    at!("serviceFailure", "qq", 1000.0);
    at!("serviceFailureAtEnd", "qq", 31000.0);

    cooldowns.reset();
    cooldowns.note_failure(&failure(Some("qq"), "retry-later", json!({})), false, 1000.0);
    at!("retryLaterWithoutWait", "qq", 1000.0);
    cooldowns.note_failure(
        &failure(Some("qq"), "retry-later", json!({"retryAfterMs":MAX_ONLINE_COOLDOWN_MS + 999_000.0})),
        false,
        2000.0,
    );
    at!("retryLaterCapped", "qq", 2000.0);

    cooldowns.reset();
    cooldowns.note_failure(&failure(Some("kugou"), "retry-later", json!({"retryAfterMs":10_000})), false, 1000.0);
    cooldowns.note_failure(&failure(Some("kugou"), "unreachable", json!({"httpStatus":500})), false, 2000.0);
    at!("playCooldownAlsoBlocksPrefetch", "kugou", 5000.0);

    cooldowns.note_failure(&failure(Some("ignored"), "refused", json!({})), false, 1000.0);
    cooldowns.note_failure(&failure(Some("ignored"), "unreachable", json!({"httpStatus":499})), false, 1000.0);
    cooldowns.note_failure(&failure(None, "retry-later", json!({"retryAfterMs":5000})), false, 1000.0);
    cooldowns.note_failure(&failure(Some("fromcooldown"), "retry-later", json!({"retryAfterMs":5000})), true, 1000.0);
    trace.push(json!({
        "label":"ignored",
        "entries":[
            cooldowns.cooldown("ignored", CooldownScope::Play, 1000.0).map_or(Value::Null, |remaining| json!({"remainingMs":remaining})),
            cooldowns.cooldown("fromcooldown", CooldownScope::Play, 1000.0).map_or(Value::Null, |remaining| json!({"remainingMs":remaining})),
        ],
    }));

    assert_eq!(canonical_numbers(&json!(trace)), canonical_numbers(&fixture["trace"]));
}
