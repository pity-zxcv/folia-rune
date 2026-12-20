use serde_json::{Map, Value, json};

pub const ONLINE_FAILURE_CASE_IDS: [&str; 17] = [
    "unreachable",
    "local-service-stopped",
    "retry-later",
    "sign-in-needed",
    "account-refused",
    "subscription-required",
    "purchase-required",
    "entitlement-required",
    "preview-only",
    "region-restricted",
    "not-configured",
    "taken-down",
    "no-audio",
    "audio-unplayable",
    "not-public",
    "refused",
    "unknown",
];

fn case_row(case: &str) -> (bool, bool, bool) {
    match case {
        "unreachable" => (false, true, false),
        "local-service-stopped" => (false, true, false),
        "retry-later" => (false, false, false),
        "sign-in-needed" => (true, false, false),
        "account-refused" => (true, false, false),
        "subscription-required" => (true, false, true),
        "purchase-required" => (true, false, true),
        "entitlement-required" => (true, false, true),
        "preview-only" => (true, false, true),
        "region-restricted" => (true, false, true),
        "not-configured" => (true, false, false),
        "taken-down" => (false, false, false),
        "no-audio" => (false, false, false),
        "audio-unplayable" => (false, false, false),
        "not-public" => (false, false, false),
        "refused" => (false, true, false),
        _ => (false, true, false),
    }
}

pub fn stops_playback(case: &str, auto_skip_unplayable: bool) -> bool {
    let (stops, _, unplayable) = case_row(case);
    stops && !(auto_skip_unplayable && unplayable)
}

pub fn offers_retry(case: &str) -> bool {
    case_row(case).1
}

pub fn auto_retry_delays_ms(case: &str, timed_out: bool) -> &'static [u32] {
    if case != "unreachable" {
        &[]
    } else if timed_out {
        &[2000]
    } else {
        &[1000, 3000]
    }
}

fn refusal_case(code: &str) -> Option<&'static str> {
    match code {
        "auth-required" => Some("sign-in-needed"),
        "subscription-required" => Some("subscription-required"),
        "preview-only" => Some("preview-only"),
        "region-restricted" => Some("region-restricted"),
        "not-public" => Some("not-public"),
        _ => None,
    }
}

fn js_number_string(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 9.007_199_254_740_992e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

fn code_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => number.as_f64().filter(|number| number.is_finite()).map(js_number_string),
        _ => None,
    }
}

fn finite(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|number| number.is_finite())
}

fn case_id_of(facts: &Map<String, Value>) -> &'static str {
    if let Some(error_code) = facts.get("errorCode").and_then(Value::as_str).and_then(refusal_case) {
        return error_code;
    }
    if let Some(case) = facts.get("case").and_then(Value::as_str) {
        return match case {
            "unreachable" => "unreachable",
            "local-service-stopped" => "local-service-stopped",
            "retry-later" => "retry-later",
            "sign-in-needed" => "sign-in-needed",
            "account-refused" => "account-refused",
            "subscription-required" => "subscription-required",
            "purchase-required" => "purchase-required",
            "entitlement-required" => "entitlement-required",
            "preview-only" => "preview-only",
            "region-restricted" => "region-restricted",
            "not-configured" => "not-configured",
            "taken-down" => "taken-down",
            "no-audio" => "no-audio",
            "audio-unplayable" => "audio-unplayable",
            "not-public" => "not-public",
            "refused" => "refused",
            _ => "unknown",
        };
    }
    let status = facts.get("httpStatus").and_then(Value::as_f64);
    if facts.contains_key("retryAfterMs") || status == Some(429.0) {
        return "retry-later";
    }
    if status.is_some_and(|status| status >= 500.0) {
        return "unreachable";
    }
    if status.is_some_and(|status| status >= 400.0) {
        return "refused";
    }
    if facts.get("errorCode").and_then(Value::as_str) == Some("network") {
        return "unreachable";
    }
    if facts.get("errorCode").and_then(Value::as_str) == Some("not-playable") {
        return "no-audio";
    }
    if facts.contains_key("code") || facts.contains_key("message") {
        return "refused";
    }
    "unknown"
}

#[derive(Clone, Debug, Default)]
pub struct OnlineThrownError {
    pub provider_error: bool,
    pub provider_id: Option<String>,
    pub code: Option<Value>,
    pub http_status: Option<Value>,
    pub retry_after_ms: Option<Value>,
    pub timed_out: bool,
    pub noted_detail: Option<Value>,
}

fn detail_or_nullish<'a>(detail: Option<&'a Value>, key: &str, thrown: Option<&'a Value>) -> Option<&'a Value> {
    detail.and_then(|detail| detail.get(key)).filter(|value| !value.is_null()).or(thrown)
}

pub fn online_failure_of(
    operation: &str,
    provider_id: Option<&str>,
    signed_out_at: bool,
    detail: Option<&Value>,
    error: Option<&OnlineThrownError>,
) -> Value {
    let detail = detail.or_else(|| error.and_then(|error| error.noted_detail.as_ref()));
    let thrown_status = error.filter(|error| error.provider_error).and_then(|error| error.http_status.as_ref());
    let thrown_wait = error.filter(|error| error.provider_error).and_then(|error| error.retry_after_ms.as_ref());
    let status = detail_or_nullish(detail, "httpStatus", thrown_status);
    let wait = detail_or_nullish(detail, "retryAfterMs", thrown_wait);

    let mut facts = Map::new();
    if let Some(case_value) = detail.and_then(|detail| detail.get("case")) {
        let case = case_value.as_str().filter(|case| ONLINE_FAILURE_CASE_IDS.contains(case)).unwrap_or("unknown");
        facts.insert("case".to_owned(), json!(case));
    }
    if let Some(code) = code_text(detail.and_then(|detail| detail.get("code"))) {
        facts.insert("code".to_owned(), json!(code));
    }
    if let Some(message) =
        detail.and_then(|detail| detail.get("message")).and_then(Value::as_str).filter(|message| !message.is_empty())
    {
        facts.insert("message".to_owned(), json!(message));
    }
    if finite(status).is_some_and(|status| status.fract() == 0.0) {
        facts.insert("httpStatus".to_owned(), json!(finite(status).unwrap()));
    }
    if let Some(upstream_code) = code_text(detail.and_then(|detail| detail.get("upstreamCode"))) {
        facts.insert("upstreamCode".to_owned(), json!(upstream_code));
    }
    if let Some(wait) = finite(wait).filter(|wait| *wait >= 0.0) {
        facts.insert("retryAfterMs".to_owned(), json!(wait));
    }
    if let Some(likely_cause) = detail
        .and_then(|detail| detail.get("likelyCause"))
        .and_then(Value::as_str)
        .filter(|cause| matches!(*cause, "sign-in" | "subscription" | "region"))
    {
        facts.insert("likelyCause".to_owned(), json!(likely_cause));
    }
    if signed_out_at || detail.and_then(|detail| detail.get("signedOut")).and_then(Value::as_bool) == Some(true) {
        facts.insert("signedOut".to_owned(), json!(true));
    }
    if let Some(error) = error.filter(|error| error.provider_error) {
        if let Some(error_code) = code_text(error.code.as_ref()) {
            facts.insert("errorCode".to_owned(), json!(error_code));
        }
    }
    if error.is_some_and(|error| error.timed_out) {
        facts.insert("timedOut".to_owned(), json!(true));
    }

    let mut result = Map::new();
    result.insert("case".to_owned(), json!(case_id_of(&facts)));
    result.insert("operation".to_owned(), json!(operation));
    if let Some(provider_id) = provider_id {
        result.insert("providerId".to_owned(), json!(provider_id));
    }
    result.insert("facts".to_owned(), Value::Object(facts));
    Value::Object(result)
}

pub fn media_failure_of(media: Option<&Value>, provider_id: Option<&str>) -> Value {
    let raw_code = media.and_then(|media| media.get("code")).and_then(Value::as_f64);
    let code = raw_code.filter(|code| code.fract() == 0.0).map(js_number_string);
    let mut facts = Map::new();
    if let Some(code_text) = &code {
        facts.insert("code".to_owned(), json!(code_text));
    }
    if let Some(message) =
        media.and_then(|media| media.get("message")).and_then(Value::as_str).filter(|message| !message.is_empty())
    {
        facts.insert("message".to_owned(), json!(message));
    }
    let mut result = Map::new();
    result.insert(
        "case".to_owned(),
        json!(if code.as_deref() == Some("2") { "unreachable" } else { "audio-unplayable" }),
    );
    result.insert("operation".to_owned(), json!("media"));
    if let Some(provider_id) = provider_id {
        result.insert("providerId".to_owned(), json!(provider_id));
    }
    result.insert("facts".to_owned(), Value::Object(facts));
    Value::Object(result)
}
