use serde_json::Value;

pub fn lyric_fallback_gate_limits()->Value{serde_json::json!({"concurrency":2,"spacingMs":250,"perWindow":30,"windowMs":60000,"searchTimeoutMs":3500,"timeoutMs":5000,"pauseMs":300000,"networkFailuresToPause":3,"sourceFailuresToPause":2,"sourcePauseMs":600000})}

/// Error objects cross the Rust boundary as JSON facts. `_typeError` is the host's TypeError tag;
/// `_gateError` marks LyricFallbackGateError, `_providerError` OnlineProviderError.
pub fn lyric_fallback_failure_of(error:&Value)->&'static str{
    if error.get("_gateError").and_then(Value::as_bool).unwrap_or(false){return "other"}
    if let Some(kind)=error.get("kind").and_then(Value::as_str){
        if kind=="rate-limited"{return "rate-limited"}
        if kind=="network"||kind=="timeout"{return "network"}
        return "other"
    }
    let status=error.get("httpStatus").or_else(||error.get("status")).and_then(Value::as_i64);
    if status==Some(429)||status==Some(403){return "rate-limited"}
    let name=error.get("name").and_then(Value::as_str);
    if error.get("_typeError").and_then(Value::as_bool).unwrap_or(false)||name==Some("TimeoutError")||name==Some("AbortError"){"network"}else{"other"}
}

pub fn counts_as_source_failure(error:&Value)->bool{
    if !error.get("_providerError").and_then(Value::as_bool).unwrap_or(false){return false}
    error.get("code").and_then(Value::as_str).is_some_and(|code|code=="network"||code=="invalid-response")
        ||error.get("httpStatus").and_then(Value::as_i64)==Some(429)
        ||error.get("retryAfterMs").is_some_and(|value|!value.is_null())
}

