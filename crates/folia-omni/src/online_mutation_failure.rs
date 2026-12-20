use serde_json::{Map, Value, json};

use crate::OnlineThrownError;

fn translation_values(entries: &[(&str, &str)]) -> Map<String, Value> {
    entries.iter().map(|(key, value)| ((*key).to_owned(), json!(value))).collect()
}

pub fn online_mutation_failure_text_with<F, P>(
    error: &OnlineThrownError,
    action: &str,
    translate: F,
    provider_label: P,
) -> String
where
    F: Fn(&str, Option<&Map<String, Value>>) -> String,
    P: Fn(&str) -> String,
{
    if !error.provider_error {
        return action.to_owned();
    }
    let Some(provider_id) = error.provider_id.as_deref() else { return action.to_owned() };
    let provider = provider_label(provider_id);
    let code = error.code.as_ref().and_then(Value::as_str);
    let status = error.http_status.as_ref().and_then(Value::as_f64);
    let reason = if code == Some("auth-required") || status == Some(401.0) {
        Some(translate("failure.signInNeeded", Some(&translation_values(&[("provider", &provider)]))))
    } else if code == Some("unsupported") {
        Some(translate("failure.mutationUnsupported", Some(&translation_values(&[("provider", &provider)]))))
    } else if error.retry_after_ms.is_some() || status == Some(429.0) {
        Some(translate("failure.retryLater", Some(&translation_values(&[("provider", &provider)]))))
    } else if code == Some("network") || status.is_some_and(|status| status >= 500.0) {
        Some(translate("failure.unreachable", Some(&translation_values(&[("provider", &provider)]))))
    } else if status.is_some_and(|status| status >= 400.0) {
        let refused = translate("failure.refused", Some(&translation_values(&[("provider", &provider)])));
        Some(format!("{refused} (HTTP {})", format_number(status.unwrap_or_default())))
    } else if code == Some("unavailable") {
        Some(translate("failure.refused", Some(&translation_values(&[("provider", &provider)]))))
    } else {
        None
    };
    let Some(reason) = reason else { return action.to_owned() };
    translate("failure.withReason", Some(&translation_values(&[("action", action), ("reason", &reason)])))
}

pub fn online_mutation_failure_text<F>(error: &OnlineThrownError, action: &str, translate: F) -> String
where
    F: Fn(&str, Option<&Map<String, Value>>) -> String,
{
    online_mutation_failure_text_with(error, action, translate, |provider_id| provider_id.to_owned())
}

fn format_number(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 9.007_199_254_740_992e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}
