use folia_omni::{
    ONLINE_FAILURE_CASE_IDS, OnlineThrownError, auto_retry_delays_ms, media_failure_of, offers_retry,
    online_failure_of, stops_playback,
};
use serde_json::{Map, Value, json};

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(values) => Value::Array(values.iter().map(canonical_numbers).collect()),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        value => value.clone(),
    }
}

fn provider_error(code: &str) -> OnlineThrownError {
    OnlineThrownError { provider_error: true, code: Some(json!(code)), ..Default::default() }
}

fn failure(detail: Option<&Value>, error: Option<&OnlineThrownError>, signed_out: bool) -> Value {
    online_failure_of("playback-url", Some("netease"), signed_out, detail, error)
}

#[test]
fn online_failure_cases_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-failure-fixture.json")).unwrap();
    assert_eq!(json!(ONLINE_FAILURE_CASE_IDS), fixture["caseIds"]);

    let provider_thrown = OnlineThrownError {
        provider_error: true,
        code: Some(json!("network")),
        http_status: Some(json!(503)),
        retry_after_ms: Some(json!(1200)),
        ..Default::default()
    };
    let timeout =
        OnlineThrownError { provider_error: true, code: Some(json!("network")), timed_out: true, ..Default::default() };
    let noted = OnlineThrownError {
        noted_detail: Some(json!({"case":"taken-down","message":"gone","httpStatus":410})),
        ..Default::default()
    };

    let details: Map<String, Value> = json!({
        "namedCase": {"case":"taken-down"},
        "invalidNamedCase": {"case":"bogus"},
        "retryAfter": {"retryAfterMs":2500},
        "status429": {"httpStatus":429},
        "status500": {"httpStatus":500},
        "status400": {"httpStatus":400},
        "status399": {"httpStatus":399},
        "platformCode": {"code":123.5},
        "platformMessage": {"message":"platform said no"},
        "detailOverridesThrown": {"httpStatus":404,"retryAfterMs":100},
        "signedOutDetail": {"signedOut":true},
        "normalization": {
            "case":"no-audio","code":"","message":"","httpStatus":500.5,"upstreamCode":42,
            "retryAfterMs":-1,"likelyCause":"bogus"
        },
        "validNormalization": {
            "case":"region-restricted","code":"E_REGION","message":"region","httpStatus":403,
            "upstreamCode":"U1","retryAfterMs":0,"likelyCause":"region","signedOut":false
        },
    })
    .as_object()
    .unwrap()
    .clone();

    let cases = json!({
        "refusalAuth": failure(None, Some(&provider_error("auth-required")), false),
        "refusalSubscription": failure(None, Some(&provider_error("subscription-required")), false),
        "refusalPreview": failure(None, Some(&provider_error("preview-only")), false),
        "refusalRegion": failure(None, Some(&provider_error("region-restricted")), false),
        "refusalNotPublic": failure(None, Some(&provider_error("not-public")), false),
        "namedCase": failure(details.get("namedCase"), None, false),
        "invalidNamedCase": failure(details.get("invalidNamedCase"), None, false),
        "retryAfter": failure(details.get("retryAfter"), None, false),
        "status429": failure(details.get("status429"), None, false),
        "status500": failure(details.get("status500"), None, false),
        "status400": failure(details.get("status400"), None, false),
        "status399": failure(details.get("status399"), None, false),
        "networkError": failure(None, Some(&provider_error("network")), false),
        "notPlayableError": failure(None, Some(&provider_error("not-playable")), false),
        "platformCode": failure(details.get("platformCode"), None, false),
        "platformMessage": failure(details.get("platformMessage"), None, false),
        "unknown": failure(None, None, false),
        "providerThrownFacts": failure(None, Some(&provider_thrown), false),
        "detailOverridesThrown": failure(details.get("detailOverridesThrown"), Some(&provider_thrown), false),
        "notedError": failure(None, Some(&noted), false),
        "timeoutError": failure(None, Some(&timeout), false),
        "signedOutAt": failure(None, None, true),
        "signedOutDetail": failure(details.get("signedOutDetail"), None, false),
        "normalization": failure(details.get("normalization"), None, false),
        "validNormalization": failure(details.get("validNormalization"), None, false),
    });
    assert_eq!(canonical_numbers(&cases), canonical_numbers(&fixture["cases"]));
}

#[test]
fn online_failure_behavior_and_media_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-failure-fixture.json")).unwrap();
    let behavior = Map::from_iter(ONLINE_FAILURE_CASE_IDS.iter().map(|case| {
        (
            (*case).to_owned(),
            json!({
                "stopsDefault": stops_playback(case, false),
                "stopsAutoSkip": stops_playback(case, true),
                "retry": offers_retry(case),
                "autoRetry": auto_retry_delays_ms(case, false),
            }),
        )
    }));
    assert_eq!(json!(behavior), fixture["behavior"]);
    assert_eq!(
        json!({
            "unreachable": auto_retry_delays_ms("unreachable", false),
            "unreachableTimedOut": auto_retry_delays_ms("unreachable", true),
        }),
        fixture["retryDelays"]
    );

    let media = json!({
        "nullMedia": media_failure_of(None, Some("netease")),
        "code1": media_failure_of(Some(&json!({"code":1,"message":"aborted"})), Some("netease")),
        "code2": media_failure_of(Some(&json!({"code":2,"message":"network"})), Some("netease")),
        "code3": media_failure_of(Some(&json!({"code":3,"message":"decode"})), Some("netease")),
        "code4NoProvider": media_failure_of(Some(&json!({"code":4,"message":""})), None),
        "fractional": media_failure_of(Some(&json!({"code":2.5,"message":"odd"})), Some("netease")),
    });
    assert_eq!(canonical_numbers(&media), canonical_numbers(&fixture["media"]));
}
