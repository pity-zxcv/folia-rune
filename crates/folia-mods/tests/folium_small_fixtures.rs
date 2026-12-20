use std::cell::RefCell;

use folia_mods::{
    create_folium_source_error, folium_experimental, folium_host_version, folium_i18n_key, folium_i18n_text,
    folium_market_origin, folium_one_version, folium_shared_limits, folium_source_error_codes_json,
    translate_mod_error,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/folium-small-fixture.json")).expect("fixture")
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

fn mod_error_case(error: Option<&str>, fallback: &str, extra: Option<Value>) -> Value {
    let calls = RefCell::new(Vec::new());
    let result = translate_mod_error(
        |key, options| {
            calls.borrow_mut().push(json!([key, options]));
            format!(
                "{}|{}|{}",
                key,
                options.get("value").and_then(Value::as_str).unwrap_or(""),
                options.get("defaultValue").and_then(Value::as_str).unwrap_or("")
            )
        },
        error,
        fallback,
        extra.as_ref(),
    );
    json!({"result":result,"calls":calls.into_inner()})
}

fn source_error_case(code: &str, message: Value, details: Option<Value>) -> Value {
    match create_folium_source_error(code, &message, details.as_ref()) {
        Ok(error) => json!({"value":{
            "name":"OnlineProviderError",
            "code":error.code,
            "message":error.message,
            "providerId":error.provider_id,
            "cause":error.cause,
            "httpStatus":error.http_status,
            "retryAfterMs":error.retry_after_ms,
        },"own":true}),
        Err(message) => json!({"thrown":{"name":"TypeError","message":message}}),
    }
}

fn i18n_text_case(key: Value, params: Option<Value>) -> Value {
    let calls = RefCell::new(Vec::new());
    match folium_i18n_text(
        |key, params| {
            calls.borrow_mut().push(json!([key, params.cloned().unwrap_or(Value::Null)]));
            format!("T:{key}")
        },
        &key,
        params.as_ref(),
    ) {
        Ok(value) => json!({"value":value,"calls":calls.into_inner()}),
        Err(message) => json!({"thrown":{"name":"TypeError","message":message},"calls":calls.into_inner()}),
    }
}

fn i18n_key_case(key: Value, params: Option<Value>) -> Value {
    match folium_i18n_key(&key, params.as_ref()) {
        Ok(value) => json!({"value":value,"calls":[]}),
        Err(message) => json!({"thrown":{"name":"TypeError","message":message},"calls":[]}),
    }
}

#[test]
fn folium_small_modules_match_upstream_fixture() {
    let fixture = fixture();
    let actual_errors = vec![
        mod_error_case(None, "fallback-code", None),
        mod_error_case(None, "fallback-code", None),
        mod_error_case(Some(""), "fallback-code", None),
        mod_error_case(Some("install-invalid-manifest: missing name"), "fallback-code", None),
        mod_error_case(Some("market-signature-invalid:bad sig"), "x", Some(json!({"extra":"yes"}))),
        mod_error_case(Some("bad code: detail"), "fallback-code", None),
        mod_error_case(Some("raw JavaScript failure"), "fallback-code", None),
        mod_error_case(
            Some("unknown-code"),
            "fallback-code",
            Some(json!({"value":"override","defaultValue":"overrideDefault"})),
        ),
    ];
    assert_eq!(normalize_numbers(&json!(actual_errors)), normalize_numbers(&fixture["modErrors"]));

    assert_eq!(folium_source_error_codes_json(), fixture["sourceErrorCodes"]);
    let actual_source = vec![
        source_error_case("network", json!("offline"), None),
        source_error_case(
            "auth-required",
            json!("login"),
            Some(json!({"httpStatus":401,"retryAfterMs":30,"cause":"cause"})),
        ),
        source_error_case("network", json!("bad details"), Some(json!({"httpStatus":1.5,"retryAfterMs":-1}))),
        source_error_case("network", json!(123), None),
        source_error_case("nope", json!("bad"), None),
    ];
    assert_eq!(normalize_numbers(&json!(actual_source)), normalize_numbers(&fixture["sourceErrors"]));

    let actual_i18n = vec![
        i18n_text_case(json!("hello"), None),
        i18n_text_case(json!("hello.world-1"), Some(json!({"a":"x","n":2,"bad":true,"nil":null}))),
        i18n_text_case(json!(""), None),
        i18n_text_case(json!("bad key"), None),
        i18n_text_case(json!("hello"), Some(json!([]))),
        i18n_key_case(json!("hello"), None),
        i18n_key_case(json!("hello.world-1"), Some(json!({"a":"x","n":2,"bad":true}))),
        i18n_key_case(json!(12), None),
        i18n_key_case(json!("hello"), Some(Value::Null)),
    ];
    assert_eq!(normalize_numbers(&json!(actual_i18n)), normalize_numbers(&fixture["i18n"]));

    assert_eq!(folium_host_version(), Some(&fixture["shared"]["FOLIUM_HOST_VERSION"]));
    assert_eq!(folium_one_version(), Some(&fixture["shared"]["FOLIUM_ONE_VERSION"]));
    assert_eq!(folium_shared_limits(), Some(&fixture["shared"]["FOLIUM_SHARED_LIMITS"]));
    assert_eq!(folium_market_origin(), fixture["shared"]["FOLIUM_MARKET_ORIGIN"].as_str());
    assert_eq!(folium_experimental(), Some(&fixture["shared"]["FOLIUM_EXPERIMENTAL"]));
}
