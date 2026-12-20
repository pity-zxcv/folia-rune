//! `shared/ai/attemptRunner.mjs` + the rejection detection of `shared/openAICompatibleRequest.mjs`:
//! walks an adapter's attempts (request shapes) in order and remembers which one worked. It only
//! orchestrates: building and sending each request is the caller's `send`, so the desktop and any
//! other caller share the same rules. The walk is synchronous here — the transport behind `send`
//! owns its own asynchrony (upstream's runner is async only because fetch is).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// One request shape: the knobs it turns and whether reasoning is expected off.
#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub label: String,
    pub reasoning_off: bool,
    /// Top-level request fields this shape sets; a rejection must name one of them to move down.
    pub knobs: Vec<String>,
}

/// What `send` resolves to, upstream's AiSendResult: `error_body` is the provider's raw error body
/// (for the rejected-parameter check), `error_text` the displayable line. `exhausted` is true when
/// the model answered nothing because reasoning used up the budget.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SendResult {
    pub ok: bool,
    pub status: Option<u16>,
    pub error_text: Option<String>,
    pub error_body: Option<String>,
    pub content: Option<String>,
    pub exhausted: bool,
}

/// The memory key: one URL can serve models with completely different capabilities.
pub fn attempt_cache_key(adapter_id: &str, task: &str, url: &str, model: &str) -> String {
    format!("{adapter_id}|{task}|{url}|{model}")
}

/// Learned attempt per adapter, task, URL and model. Only valid in this process, as upstream's.
fn learned_attempts() -> &'static Mutex<HashMap<String, usize>> {
    static CACHE: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Forgets every learned attempt (tests).
pub fn reset_learned_attempts() {
    learned_attempts().lock().unwrap().clear();
}

// Only a malformed request can mean "this endpoint does not speak that parameter". 401, 403, 404,
// 429 and 5xx never move down, so a wrong key or model name fails on the first request instead of
// being retried once per attempt.
fn may_reject_parameter(status: Option<u16>) -> bool {
    matches!(status, Some(400) | Some(422))
}

pub struct WalkOutcome {
    pub result: SendResult,
    pub index: usize,
}

/// Sends `attempts` in order, starting from the learned one, and returns the outcome of the last
/// request sent. Moves to the next attempt only when this one's knobs were rejected by name, or
/// when the model answered nothing because reasoning used up the budget; any other outcome, and
/// anything from the last attempt, comes back as it came.
///
/// `rejected` is the adapter's own check when it has one (GLM's 1210 names nothing), defaulting to
/// the shared detector. `cache: None` neither reads nor writes the memory.
pub fn walk_attempts(
    adapter_id: &str,
    task: &str,
    url: &str,
    model: &str,
    attempts: &[Attempt],
    mut send: impl FnMut(&Attempt, usize) -> SendResult,
    cache: Option<&Mutex<HashMap<String, usize>>>,
    rejected: impl Fn(u16, &str, &str) -> bool,
    mut log: impl FnMut(&str),
) -> Result<WalkOutcome, String> {
    if attempts.is_empty() {
        return Err(format!("No request shape for {adapter_id} {task}"));
    }
    let key = attempt_cache_key(adapter_id, task, url, model);
    let learned = cache.and_then(|cache| cache.lock().unwrap().get(&key).copied());

    let mut index = learned.filter(|learned| *learned < attempts.len()).unwrap_or(0);
    loop {
        let attempt = &attempts[index];
        let is_last = index == attempts.len() - 1;
        let result = send(attempt, index);

        if !result.ok {
            // A rejected parameter is information, not a failure: this endpoint does not speak that
            // dialect, so move down. Everything else is the user's problem to see.
            let evidence = result.error_body.as_deref().or(result.error_text.as_deref()).unwrap_or("");
            if !is_last
                && may_reject_parameter(result.status)
                && attempt.knobs.iter().any(|knob| rejected(result.status.unwrap_or(0), evidence, knob))
            {
                log(&format!("[ai] {} rejected by the endpoint, trying the next option", attempt.label));
                index += 1;
                continue;
            }
            return Ok(WalkOutcome { result, index });
        }

        if result.content.as_deref().is_some_and(|content| !content.is_empty()) {
            if let Some(cache) = cache {
                cache.lock().unwrap().insert(key, index);
            }
            return Ok(WalkOutcome { result, index });
        }
        if !is_last && result.exhausted {
            log(&format!("[ai] {} did not stop the model reasoning, trying the next option", attempt.label));
            index += 1;
            continue;
        }
        return Ok(WalkOutcome { result, index });
    }
}

/// The process-wide learned cache, for real callers; fixtures pass their own or None.
pub fn process_cache() -> &'static Mutex<HashMap<String, usize>> {
    learned_attempts()
}

/* ---- openAICompatibleRequest.mjs: the shared rejected-parameter detector ---- */

/// `thinking.type` and `thinking[0]` name the `thinking` field as well.
fn names_parameter(named: &str, parameter: &str) -> bool {
    named == parameter || named.starts_with(&format!("{parameter}.")) || named.starts_with(&format!("{parameter}["))
}

fn rejection_pattern(parameter: &str) -> regex::Regex {
    let escaped = regex::escape(parameter);
    // A field may be named with its sub-path (GLM writes `thinking.type` for a rejected `thinking`).
    // JS writes the class as [.[] ; Rust regex needs the bracket escaped.
    let named = format!(r#"["'`]{escaped}(?:[.\[][^"'`\s]*)?["'`]"#);
    let source = format!(
        concat!(
            r#"(?:unsupported|invalid|unknown|unrecognized|not allowed)\s+(?:(?:parameter|argument|field)\s*)?[:=]?\s*["'`]?{e}\b"#,
            r#"|\b{e}\b\s+(?:is\s+)?(?:unsupported|not supported|not allowed|unrecognized)"#,
            r#"|\bparameter\s*{n}\s+(?:is\s+)?(?:invalid|unsupported|not supported|not allowed|unrecognized)"#,
            r#"|\bunsupported value:\s*{n}"#,
            r#"|\bunrecognized request arguments? supplied:\s*["'`]?{e}\b"#,
            r#"|extra_forbidden[^\r\n]*\bloc(?:ation)?\s*[:=]\s*["'`]?{e}\b"#,
            r#"|\bloc(?:ation)?\s*[:=]\s*["'`]?{e}\b[^\r\n]*extra_forbidden"#
        ),
        e = escaped,
        n = named,
    );
    regex::Regex::new(&format!("(?i){source}")).expect("rejection pattern compiles")
}

fn strip_error_prefix(text: &str) -> &str {
    // A formatted "OpenAI compatible API error (400): …" string is still accepted.
    match text.strip_prefix("OpenAI compatible API error (") {
        Some(_) => text.splitn(2, "): ").nth(1).unwrap_or(text),
        None => text,
    }
}

/// True only when a 400/422 explicitly identifies the rejected request field. `text` should be the
/// provider's raw error body: a formatted message keeps only `error.message` and loses
/// `error.param` and `error.code`, which are often the only place the field is named.
pub fn rejects_openai_compatible_parameter(status: u16, text: &str, parameter: &str) -> bool {
    if (status != 400 && status != 422) || regex::Regex::new(r"(?i)rate.?limit|concurrency|quota").unwrap().is_match(text) {
        return false;
    }

    let payload: Option<serde_json::Value> = serde_json::from_str(strip_error_prefix(text)).ok();
    if let Some(payload) = payload.filter(|value| value.is_object()) {
        let error = payload.get("error").filter(|error| error.is_object());
        let exact = error
            .and_then(|error| error.get("param"))
            .or_else(|| payload.get("param"))
            .and_then(serde_json::Value::as_str);
        if let Some(exact) = exact.filter(|exact| names_parameter(exact, parameter)) {
            let detail = format!(
                "{} {}",
                error.and_then(|error| error.get("code")).or_else(|| payload.get("code")).map(|v| v.to_string()).unwrap_or_default(),
                error
                    .and_then(|error| error.get("message"))
                    .or_else(|| payload.get("message"))
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
            );
            // `code` may be numeric in JSON (GLM's 1214); upstream interpolates it the same way.
            let detail = detail.trim_start_matches('"').replace('"', "");
            return regex::Regex::new(r"(?i)unsupported|invalid|unknown|unrecognized|not allowed|extra_forbidden").unwrap().is_match(&detail);
        }

        if let Some(issues) = payload.get("detail").and_then(serde_json::Value::as_array) {
            return issues.iter().any(|issue| {
                let loc_names = issue
                    .get("loc")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|loc| loc.iter().any(|part| part.as_str() == Some(parameter)));
                let forbidden = issue.get("type").and_then(serde_json::Value::as_str) == Some("extra_forbidden")
                    || issue
                        .get("msg")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|msg| regex::Regex::new(r"(?i)extra inputs are not permitted").unwrap().is_match(msg));
                loc_names && forbidden
            });
        }

        let message = error
            .and_then(|error| error.get("message"))
            .or_else(|| payload.get("message"))
            .and_then(serde_json::Value::as_str);
        return message.is_some_and(|message| rejection_pattern(parameter).is_match(message));
    }

    rejection_pattern(parameter).is_match(text)
}

/// The default rejected-parameter check of `compatibleBody.mjs`.
pub fn rejects_compatible_parameter(status: u16, error_body: &str, knob: &str) -> bool {
    rejects_openai_compatible_parameter(status, error_body, knob)
}
