use serde_json::Value;

pub const FOLIUM_SOURCE_ERROR_CODES: [&str; 10] = [
    "auth-required",
    "unsupported",
    "not-public",
    "unavailable",
    "not-playable",
    "preview-only",
    "subscription-required",
    "region-restricted",
    "network",
    "invalid-response",
];

#[derive(Clone, Debug, PartialEq)]
pub struct FoliumSourceError {
    pub code: String,
    pub message: String,
    pub provider_id: Option<String>,
    pub cause: Option<Value>,
    pub http_status: Option<i64>,
    pub retry_after_ms: Option<f64>,
}

pub fn folium_source_error_codes_json() -> Value {
    serde_json::json!(FOLIUM_SOURCE_ERROR_CODES)
}

/// `folium.sources.error`; invalid codes are a TypeError at the JS boundary, represented as Err here.
pub fn create_folium_source_error(
    code: &str,
    message: &Value,
    details: Option<&Value>,
) -> Result<FoliumSourceError, String> {
    if !FOLIUM_SOURCE_ERROR_CODES.contains(&code) {
        return Err(format!("sources.error: code must be one of {}", FOLIUM_SOURCE_ERROR_CODES.join(", ")));
    }
    let extra = details.and_then(Value::as_object);
    let http_status = extra
        .and_then(|extra| extra.get("httpStatus"))
        .and_then(Value::as_i64)
        .filter(|status| extra.and_then(|extra| extra.get("httpStatus")).is_some_and(Value::is_number));
    let retry_after_ms = extra
        .and_then(|extra| extra.get("retryAfterMs"))
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0);
    Ok(FoliumSourceError {
        code: code.to_owned(),
        message: message.as_str().unwrap_or("source error").to_owned(),
        provider_id: None,
        cause: extra.and_then(|extra| extra.get("cause")).cloned(),
        http_status,
        retry_after_ms,
    })
}

/// Identity is host-owned in Rust: errors constructed by `create_folium_source_error` are source errors.
pub fn is_folium_source_error(_value: &FoliumSourceError) -> bool {
    true
}
