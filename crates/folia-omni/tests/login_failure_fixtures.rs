use folia_omni::{LOGIN_CASE_IDS, LoginThrownError, login_case_of, login_failure_facts};
use serde_json::{Value, json};

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number.as_f64().map_or_else(|| value.clone(), |number| json!(number)),
        Value::Array(items) => items.iter().map(canonical_numbers).collect(),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        _ => value.clone(),
    }
}

#[test]
fn login_failure_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/login-failure-fixture.json")).unwrap();
    let timeout = LoginThrownError { login_request_timeout: true, ..Default::default() };
    let provider_network =
        LoginThrownError { provider_error: true, provider_error_code: Some(json!("network")), ..Default::default() };
    let at = ("check", false, false);
    let fact_cases = json!({
        "plain": login_failure_facts(at.0, at.1, at.2, None, None),
        "timeout": login_failure_facts(at.0, at.1, at.2, None, Some(&timeout)),
        "explicitValid": login_failure_facts(at.0, at.1, at.2, Some(&json!({"case":"device-limit"})), None),
        "explicitUnknownName": login_failure_facts(at.0, at.1, at.2, Some(&json!({"case":"not-real"})), None),
        "detailNormalization": login_failure_facts(at.0, at.1, at.2, Some(&json!({
            "code": 123, "message": " platform says ", "httpStatus": 429, "upstreamCode": "E1", "retryAfterMs": 2500, "mainCode": 7,
        })), None),
        "invalidDetailFields": login_failure_facts(at.0, at.1, at.2, Some(&json!({
            "code": {}, "message": "", "httpStatus": 400.5, "upstreamCode": null, "retryAfterMs": -1, "mainCode": null,
        })), None),
        "providerError": login_failure_facts(at.0, at.1, at.2, None, Some(&provider_network)),
        "open": login_failure_facts("open", true, false, None, Some(&provider_network)),
        "account": login_failure_facts("account", false, true, None, Some(&provider_network)),
        "waitBrowser": login_failure_facts("wait", true, false, None, None),
        "waitScanned": login_failure_facts("wait", false, true, None, None),
        "waitUnscanned": login_failure_facts("wait", false, false, None, None),
    });
    assert_eq!(canonical_numbers(&fact_cases), canonical_numbers(&fixture["factCases"]));

    let facts = |extra: Value| {
        let mut object = serde_json::Map::new();
        object.insert("step".into(), json!("check"));
        object.insert("inBrowser".into(), json!(false));
        object.insert("scanned".into(), json!(false));
        for (key, value) in extra.as_object().unwrap() {
            object.insert(key.clone(), value.clone());
        }
        Value::Object(object)
    };
    let mut case_matrix = serde_json::Map::new();
    for (name, value) in [
        ("explicit", facts(json!({"case":"wrong-scan-app"}))),
        ("retryAfter", facts(json!({"retryAfterMs":100}))),
        ("status429", facts(json!({"httpStatus":429}))),
        ("status500", facts(json!({"httpStatus":500}))),
        ("status400", facts(json!({"httpStatus":400}))),
        ("network", facts(json!({"errorCode":"network"}))),
        ("codeOnly", facts(json!({"code":"X"}))),
        ("messageOnly", facts(json!({"message":"X"}))),
        ("unknown", facts(json!({}))),
    ] {
        case_matrix.insert(name.into(), login_case_of(&value));
    }
    let mut browser_wait = facts(json!({"retryAfterMs":100}));
    browser_wait["inBrowser"] = json!(true);
    case_matrix.insert("waitRetryBrowser".into(), login_case_of(&browser_wait));
    case_matrix
        .insert("waitActionUnchanged".into(), login_case_of(&facts(json!({"retryAfterMs":100,"case":"device-limit"}))));
    case_matrix.insert(
        "allIds".into(),
        json!(
            LOGIN_CASE_IDS.iter().map(|id| json!([id, login_case_of(&facts(json!({"case":id})))])).collect::<Vec<_>>()
        ),
    );
    assert_eq!(canonical_numbers(&json!(case_matrix)), canonical_numbers(&fixture["caseMatrix"]));
}
