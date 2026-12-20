use serde_json::{Map, Value, json};

pub const LOGIN_CASE_IDS: [&str; 20] = [
    "code-expired",
    "expired-after-scan",
    "browser-unfinished",
    "not-authorized",
    "unreachable",
    "no-answer",
    "refused",
    "retry-later",
    "device-limit",
    "wrong-scan-app",
    "local-service-stopped",
    "local-service-unavailable",
    "cannot-listen",
    "no-browser",
    "browser-still-open",
    "browser-closed-early",
    "browser-unread",
    "browser-not-opened",
    "account-not-read",
    "unknown",
];

fn case_row(id: &str) -> (&'static str, &'static str, bool) {
    match id {
        "code-expired" => ("A", "refresh-code", false),
        "expired-after-scan" => ("A", "refresh-code", true),
        "browser-unfinished" => ("A", "sign-in-again", false),
        "not-authorized" => ("A", "sign-in-again", true),
        "unreachable" | "no-answer" => ("B", "retry", true),
        "refused" | "retry-later" | "device-limit" | "wrong-scan-app" => {
            ("C", if id == "retry-later" { "wait-then-retry" } else { "retry" }, true)
        }
        "local-service-stopped" => ("D", "restart-service", true),
        "local-service-unavailable" | "cannot-listen" => ("D", "retry", true),
        "no-browser" | "browser-still-open" | "browser-closed-early" | "browser-unread" => ("E", "retry", true),
        "browser-not-opened" => ("E", "reopen-browser", true),
        "account-not-read" => ("F", "retry", true),
        _ => ("G", "retry", true),
    }
}

fn case_id_of(facts: &Value) -> String {
    if let Some(case) = facts.get("case").and_then(Value::as_str) {
        return case.to_owned();
    }
    match facts.get("step").and_then(Value::as_str) {
        Some("open") => return "browser-not-opened".to_owned(),
        Some("account") => return "account-not-read".to_owned(),
        Some("wait") => {
            return if facts.get("inBrowser").and_then(Value::as_bool) == Some(true) {
                "browser-unfinished".to_owned()
            } else if facts.get("scanned").and_then(Value::as_bool) == Some(true) {
                "expired-after-scan".to_owned()
            } else {
                "code-expired".to_owned()
            };
        }
        _ => {}
    }
    let status = facts.get("httpStatus").and_then(Value::as_f64);
    if facts.get("retryAfterMs").is_some() || status == Some(429.0) {
        return "retry-later".to_owned();
    }
    if status.is_some_and(|status| status >= 500.0) {
        return "unreachable".to_owned();
    }
    if status.is_some_and(|status| status >= 400.0) {
        return "refused".to_owned();
    }
    if facts.get("errorCode").and_then(Value::as_str) == Some("network") && status.is_none() {
        return "unreachable".to_owned();
    }
    if facts.get("code").is_some() || facts.get("message").is_some() {
        return "refused".to_owned();
    }
    "unknown".to_owned()
}

pub fn login_case_of(facts: &Value) -> Value {
    let id = case_id_of(facts);
    let (kind, action, details) = case_row(&id);
    let again = if action == "retry" {
        if facts.get("inBrowser").and_then(Value::as_bool) == Some(true) { "sign-in-again" } else { "refresh-code" }
    } else {
        action
    };
    let waits = facts.get("retryAfterMs").is_some() && (again == "refresh-code" || again == "sign-in-again");
    json!({
        "id": id,
        "kind": kind,
        "action": if waits { "wait-then-retry" } else { again },
        "details": details,
    })
}

#[derive(Clone, Debug, Default)]
pub struct LoginThrownError {
    pub login_request_timeout: bool,
    pub provider_error: bool,
    pub provider_error_code: Option<Value>,
    /// Rust adaptation of the upstream WeakMap note attached to the exact error object.
    pub noted_detail: Option<Value>,
}

fn code_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => {
            let number = number.as_f64()?;
            if !number.is_finite() {
                return None;
            }
            if number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_992.0 {
                Some(format!("{number:.0}"))
            } else {
                Some(number.to_string())
            }
        }
        _ => None,
    }
}

fn insert_text(facts: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        facts.insert(key.to_owned(), json!(value));
    }
}

pub fn login_failure_facts(
    step: &str,
    in_browser: bool,
    scanned: bool,
    detail: Option<&Value>,
    error: Option<&LoginThrownError>,
) -> Value {
    let empty = json!({});
    let detail = detail.or(error.and_then(|error| error.noted_detail.as_ref())).unwrap_or(&empty);
    let named = match detail.get("case") {
        None => error.filter(|error| error.login_request_timeout).map(|_| "no-answer"),
        Some(case) => Some(if case.as_str().is_some_and(|case| LOGIN_CASE_IDS.contains(&case)) {
            case.as_str().unwrap()
        } else {
            "unknown"
        }),
    };
    let mut facts = Map::new();
    facts.insert("step".to_owned(), json!(step));
    facts.insert("inBrowser".to_owned(), json!(in_browser));
    facts.insert("scanned".to_owned(), json!(scanned));
    if let Some(named) = named {
        facts.insert("case".to_owned(), json!(named));
    }
    insert_text(&mut facts, "code", code_text(detail.get("code")));
    if detail.get("message").and_then(Value::as_str).is_some_and(|message| !message.is_empty()) {
        facts.insert("message".to_owned(), detail["message"].clone());
    }
    if detail.get("httpStatus").and_then(Value::as_f64).is_some_and(|status| status.fract() == 0.0) {
        facts.insert("httpStatus".to_owned(), detail["httpStatus"].clone());
    }
    insert_text(&mut facts, "upstreamCode", code_text(detail.get("upstreamCode")));
    if detail.get("retryAfterMs").and_then(Value::as_f64).is_some_and(|wait| wait.is_finite() && wait >= 0.0) {
        facts.insert("retryAfterMs".to_owned(), detail["retryAfterMs"].clone());
    }
    insert_text(&mut facts, "mainCode", code_text(detail.get("mainCode")));
    if error.is_some_and(|error| error.provider_error) {
        insert_text(&mut facts, "errorCode", code_text(error.and_then(|error| error.provider_error_code.as_ref())));
    }
    Value::Object(facts)
}
