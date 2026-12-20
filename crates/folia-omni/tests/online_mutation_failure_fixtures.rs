use folia_omni::{OnlineThrownError, online_mutation_failure_text};
use serde_json::{Map, Value, json};

fn translate(key: &str, values: Option<&Map<String, Value>>) -> String {
    let mut result = match key {
        "failure.signInNeeded" => "{{provider}} sign-in expired".to_owned(),
        "failure.mutationUnsupported" => "{{provider}} does not support this for this song".to_owned(),
        "failure.retryLater" => "{{provider}}: try again later".to_owned(),
        "failure.unreachable" => "Cannot connect to {{provider}}".to_owned(),
        "failure.refused" => "Request refused by {{provider}}".to_owned(),
        "failure.withReason" => "{{action}}: {{reason}}".to_owned(),
        missing => return missing.to_owned(),
    };
    if let Some(values) = values {
        for (key, value) in values {
            if let Some(text) = value.as_str() {
                result = result.replace(&format!("{{{{{key}}}}}"), text);
            }
        }
    }
    result
}

fn error(code: &str, provider_id: Option<&str>, status: Option<f64>, retry_after: Option<f64>) -> OnlineThrownError {
    OnlineThrownError {
        provider_error: true,
        provider_id: provider_id.map(str::to_owned),
        code: Some(json!(code)),
        http_status: status.map(|value| json!(value)),
        retry_after_ms: retry_after.map(|value| json!(value)),
        ..Default::default()
    }
}

fn text(error: &OnlineThrownError) -> String {
    online_mutation_failure_text(error, "Couldn't add", translate)
}

#[test]
fn online_mutation_failure_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/online-mutation-failure-fixture.json")).unwrap();
    let plain = OnlineThrownError::default();
    let actual = json!({
        "plainError": text(&plain),
        "stringError": text(&plain),
        "noProvider": text(&error("auth-required", None, None, None)),
        "unknownProvider": text(&error("auth-required", Some("missing"), None, None)),
        "authRequired": text(&error("auth-required", Some("netease"), None, None)),
        "status401": text(&error("unavailable", Some("netease"), Some(401.0), None)),
        "unsupported": text(&error("unsupported", Some("netease"), None, None)),
        "retryAfter": text(&error("unavailable", Some("netease"), None, Some(1500.0))),
        "status429": text(&error("unavailable", Some("netease"), Some(429.0), None)),
        "network": text(&error("network", Some("netease"), None, None)),
        "status500": text(&error("unavailable", Some("netease"), Some(500.0), None)),
        "status403": text(&error("unavailable", Some("netease"), Some(403.0), None)),
        "unavailable": text(&error("unavailable", Some("netease"), None, None)),
        "otherCode": text(&error("not-playable", Some("netease"), None, None)),
        "precedence": text(&error("auth-required", Some("netease"), Some(500.0), Some(1500.0))),
    });
    assert_eq!(actual, fixture);
}
