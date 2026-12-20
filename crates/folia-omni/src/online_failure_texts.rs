use serde_json::{Map, Value, json};

fn text_keys(case: &str) -> (Option<&'static str>, Option<&'static str>, Option<&'static str>, Option<&'static str>) {
    match case {
        "unreachable" => (Some("failure.unreachable"), None, Some("failure.noteCheckNetwork"), None),
        "local-service-stopped" => (Some("failure.localServiceStopped"), None, Some("failure.noteRestartApp"), None),
        "retry-later" => (Some("failure.retryLater"), None, None, Some("failure.noteRetryLater")),
        "sign-in-needed" => {
            (Some("failure.signInNeeded"), Some("status.loginExpired"), Some("failure.noteSignIn"), None)
        }
        "account-refused" => (Some("failure.accountRefused"), None, Some("failure.noteAccountRefused"), None),
        "subscription-required" => (Some("status.songSubscriptionRequired"), Some("status.loginExpired"), None, None),
        "purchase-required" => (Some("status.songPurchaseRequired"), None, None, None),
        "entitlement-required" => (Some("status.songEntitlementRequired"), None, None, None),
        "preview-only" => (Some("status.songPreviewOnly"), None, None, None),
        "region-restricted" => (Some("status.songRegionRestricted"), None, None, None),
        "not-configured" => (Some("status.songServiceNotConfigured"), None, None, None),
        "taken-down" => (Some("status.songUnavailable"), None, None, None),
        "no-audio" => (Some("failure.noAudio"), None, None, None),
        "audio-unplayable" => (Some("failure.audioUnplayable"), None, None, None),
        "not-public" => (Some("playlist.loadNotPublic"), None, None, None),
        "refused" => (Some("failure.refused"), None, Some("failure.noteRetryLater"), None),
        _ => (None, None, Some("failure.noteUnknown"), None),
    }
}

fn names_provider(case: &str) -> bool {
    matches!(
        case,
        "unreachable"
            | "local-service-stopped"
            | "retry-later"
            | "sign-in-needed"
            | "account-refused"
            | "subscription-required"
            | "no-audio"
            | "refused"
    )
}

fn likely_note(cause: &str) -> Option<&'static str> {
    match cause {
        "sign-in" => Some("failure.noteMaybeSignIn"),
        "subscription" => Some("failure.noteMaybeSubscription"),
        "region" => Some("failure.noteMaybeRegion"),
        _ => None,
    }
}

fn media_error_name(code: &str) -> Option<&'static str> {
    match code {
        "1" => Some("MEDIA_ERR_ABORTED"),
        "2" => Some("MEDIA_ERR_NETWORK"),
        "3" => Some("MEDIA_ERR_DECODE"),
        "4" => Some("MEDIA_ERR_SRC_NOT_SUPPORTED"),
        _ => None,
    }
}

pub fn online_failure_quote(shown: &Value) -> Option<Value> {
    let facts = shown.get("facts")?;
    let message = facts.get("message").and_then(Value::as_str);
    let code = facts.get("code").and_then(Value::as_str);
    let http_status = facts.get("httpStatus").and_then(Value::as_f64);
    if shown.get("operation").and_then(Value::as_str) == Some("media") {
        return code.map(|code| json!({"text":media_error_name(code).unwrap_or(code),"code":code}));
    }
    if let Some(message) = message {
        return Some(if let Some(code) = code { json!({"text":message,"code":code}) } else { json!({"text":message}) });
    }
    if let Some(code) = code {
        return Some(json!({"text":code}));
    }
    http_status.map(|status| json!({"text":format!("HTTP {}", format_number(status))}))
}

fn format_number(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 9.007_199_254_740_992e15 {
        format!("{number:.0}")
    } else {
        number.to_string()
    }
}

pub fn online_failure_message_with<F, P>(shown: &Value, translate: F, provider_label: P) -> Value
where
    F: Fn(&str, Option<&Map<String, Value>>) -> String,
    P: Fn(&str) -> String,
{
    let facts = shown.get("facts").cloned().unwrap_or_default();
    let case = shown.get("case").and_then(Value::as_str).unwrap_or("unknown");
    let signed_out = facts.get("signedOut").and_then(Value::as_bool) == Some(true);
    let retry_after_ms = facts.get("retryAfterMs").and_then(Value::as_f64);
    let sign_in_first = case == "sign-in-needed" && signed_out;
    let seconds = (case == "retry-later" && retry_after_ms.is_some_and(|wait| wait > 0.0))
        .then(|| retry_after_ms.map(|wait| (wait / 1000.0).ceil().max(1.0)).unwrap_or(1.0));

    let (title_key, bare_key) = if sign_in_first {
        (Some("failure.signInRequired"), Some("status.songLoginRequired"))
    } else if seconds.is_some() {
        (Some("failure.retryLaterIn"), Some("status.songRateLimited"))
    } else {
        let keys = text_keys(case);
        (keys.0, keys.1)
    };

    let failed = if shown.get("operation").and_then(Value::as_str) == Some("collection") {
        "playlist.loadFailedPlain"
    } else {
        "status.playbackFailed"
    };
    let provider = shown.get("providerId").and_then(Value::as_str).map(|id| provider_label(id));
    let mut values = Map::new();
    if let Some(seconds) = seconds {
        values.insert("seconds".to_owned(), json!(seconds));
    }
    if let Some(provider) = &provider {
        values.insert("provider".to_owned(), json!(provider));
    }

    let title = match title_key {
        None => translate(failed, None),
        Some(title_key) if !names_provider(case) => translate(title_key, None),
        Some(title_key) => {
            if provider.is_some() {
                translate(title_key, Some(&values))
            } else if let Some(bare_key) = bare_key {
                translate(bare_key, seconds.map(|_| &values))
            } else {
                translate(failed, None)
            }
        }
    };

    let quote = online_failure_quote(shown);
    let own = text_keys(case);
    let likely = facts.get("likelyCause").and_then(Value::as_str).and_then(likely_note);
    let note = likely.or(if sign_in_first || seconds.is_some() {
        None
    } else {
        own.2.or(if provider.is_some() { None } else { own.3 })
    });

    let mut result = Map::new();
    result.insert("title".to_owned(), json!(title));
    if let Some(note) = note {
        result.insert("note".to_owned(), json!(translate(note, None)));
    }
    if let Some(quote) = quote {
        result.insert("quote".to_owned(), quote);
    }
    Value::Object(result)
}

pub fn online_failure_message<F>(shown: &Value, translate: F) -> Value
where
    F: Fn(&str, Option<&Map<String, Value>>) -> String,
{
    online_failure_message_with(shown, translate, |provider_id| provider_id.to_owned())
}
