//! The pure response-reading semantics of upstream's desktop senders: `electron/ai/requestText.cjs`
//! (redaction), `electron/ai/anthropicClient.cjs` (Messages reading, refusal/empty classification),
//! the Gemini half of `electron/aiTextClient.cjs` (candidate reading), and the OpenAI-compatible
//! answer extraction. Transport itself is a host concern; everything here is pure.

use serde_json::Value;

/* ---------- requestText.cjs ---------- */

/// Bounded because a misconfigured URL can answer with a whole HTML page.
pub const MAX_ERROR_BODY_CHARS: usize = 16 * 1024;

/// Address with credentials and query dropped, safe for messages even if the user pasted a key into it.
pub fn redact_url(raw_url: &str) -> String {
    match url::Url::parse(raw_url) {
        Ok(parsed) => format!("{}://{}{}", parsed.scheme(), host_port(&parsed), parsed.path()),
        Err(_) => "[invalid url]".to_owned(),
    }
}

fn host_port(parsed: &url::Url) -> String {
    let host = parsed.host_str().unwrap_or("");
    match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    }
}

/// `text` with the key and anything that looks like an echoed credential replaced by `***`:
/// the Authorization header, Anthropic's and Gemini's key headers, a key in the query.
pub fn redact_secrets(text: &str, api_key: &str) -> String {
    let mut redacted = text.to_owned();
    if !api_key.is_empty() {
        redacted = redacted.split(api_key).collect::<Vec<_>>().join("***");
    }
    for (pattern, replacement) in [
        (r#"(?i)(bearer\s+)[^\s"',;]+"#, "$1***"),
        (r#"(?i)((?:x-api-key|x-goog-api-key)["']?\s*[:=]\s*["']?)[^\s"',;]+"#, "$1***"),
        (r#"(?i)([?&](?:key|api[_-]?key|token|access_token)=)[^&\s"']+"#, "$1***"),
    ] {
        redacted = regex::Regex::new(pattern).unwrap().replace_all(&redacted, replacement).into_owned();
    }
    redacted
}

/// The timeout-line shape `describeFetchFailure` produces (`<label> timed out after Ns`).
pub fn timeout_error_text(label: &str, timeout_ms: u64) -> String {
    format!("{label} timed out after {}s", ((timeout_ms as f64) / 1000.0).round() as u64)
}

/* ---------- OpenAI-compatible answer extraction (`extractResponseContentText`) ---------- */

/// Text of one chat-completion message: a refusal throws (upstream), a string passes through, an
/// array is filtered to its text parts. None when there is no usable text.
pub fn extract_response_content_text(message: Option<&Value>) -> Result<Option<String>, String> {
    let Some(message) = message else {
        return Ok(None);
    };
    if let Some(refusal) = message.get("refusal").and_then(Value::as_str).filter(|r| !r.trim().is_empty()) {
        return Err(format!("Model refused request: {refusal}"));
    }
    if let Some(content) = message.get("content") {
        if let Some(text) = content.as_str() {
            return Ok(Some(text.to_owned()));
        }
        if let Some(parts) = content.as_array() {
            let text: String = parts
                .iter()
                .filter(|part| part.is_object())
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect();
            return Ok(if text.is_empty() { None } else { Some(text) });
        }
    }
    Ok(None)
}

/// `describeEmptyCompletion` verbatim: reasoning-exhaustion advice, the cap, or a bare empty.
pub fn describe_empty_completion(choice: Option<&Value>, usage: Option<&Value>, model: &str, exhausted: Option<bool>) -> String {
    let reasoning_tokens = usage
        .and_then(|u| u.get("completion_tokens_details"))
        .and_then(|details| details.get("reasoning_tokens"))
        .and_then(Value::as_u64);
    let finish_reason = choice.and_then(|c| c.get("finish_reason")).and_then(Value::as_str);
    let has_reasoning = reasoning_tokens.is_some()
        || choice
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("reasoning_content"))
            .is_some();

    if exhausted.unwrap_or(has_reasoning && finish_reason == Some("length")) {
        let tokens = reasoning_tokens.map(|t| format!(" ({t} reasoning tokens)")).unwrap_or_default();
        let advice = " This is a reasoning model doing a mechanical task. Point the app at a non-reasoning model, or raise the token limit if the provider ignores reasoning_effort.";
        if let Some(reason) = finish_reason.filter(|reason| *reason != "length") {
            return format!(
                "Model \"{model}\" stopped while still reasoning{tokens} (finish_reason: {reason}) and returned no answer.{advice}"
            );
        }
        return format!("Model \"{model}\" used its entire output budget on reasoning{tokens} and returned no answer.{advice}");
    }
    if finish_reason == Some("length") {
        return format!("Model \"{model}\" hit the output token limit before finishing its answer.");
    }
    format!(
        "Model \"{model}\" returned an empty response{}.",
        finish_reason.map(|reason| format!(" (finish_reason: {reason})")).unwrap_or_default()
    )
}

/* ---------- anthropicClient.cjs ---------- */

/// `normalizeAnthropicMessagesUrl`: strip trailing slashes and a trailing messages/completions/models
/// segment, default the path to /v1, then append /messages.
pub fn normalize_anthropic_messages_url(raw_url: &str) -> String {
    let base = if raw_url.is_empty() { "https://api.anthropic.com/v1" } else { raw_url };
    let mut parsed = match url::Url::parse(base) {
        Ok(parsed) => parsed,
        Err(_) => url::Url::parse("https://api.anthropic.com/v1").unwrap(),
    };
    let mut path = parsed.path().trim_end_matches('/').to_owned();
    for suffix in ["/messages", "/chat/completions", "/models"] {
        if let Some(stripped) = path.strip_suffix(suffix) {
            path = stripped.to_owned();
            break;
        }
    }
    if path.is_empty() {
        path = "/v1".to_owned();
    }
    parsed.set_path(&format!("{path}/messages"));
    parsed.to_string()
}

/// The request model validation upstream applies before sending.
pub fn anthropic_model_valid(model: &str) -> bool {
    !model.is_empty() && model.len() <= 256 && !model.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\u{7f}')
}

/// The displayable line for a failed response: `error.type: error.message`, or the raw text.
pub fn describe_anthropic_error(status: u16, raw_text: &str) -> String {
    let mut detail = raw_text.trim().to_owned();
    if let Ok(parsed) = serde_json::from_str::<Value>(raw_text) {
        if let Some(error) = parsed.get("error") {
            if let Some(message) = error.get("message").and_then(Value::as_str) {
                detail = match error.get("type").and_then(Value::as_str) {
                    Some(kind) => format!("{kind}: {message}"),
                    None => message.to_owned(),
                };
            }
        }
    }
    format!("Anthropic API error ({status}){}", if detail.is_empty() { String::new() } else { format!(": {detail}") })
}

/// What one Messages response means, read by its stop_reason first.
#[derive(Debug, Clone, PartialEq)]
pub struct AnthropicRead {
    pub model: String,
    pub stop_reason: Option<String>,
    /// Whatever text blocks there were, thinking blocks skipped — for the connection test.
    pub text: String,
    /// None when the answer was cut off or refused: it is not handed on as content.
    pub content: Option<String>,
    /// The cap was hit while the model was still thinking.
    pub exhausted: bool,
    /// max_tokens was hit.
    pub truncated: bool,
    /// stop_details when stop_reason is refusal.
    pub refusal: Option<Value>,
}

pub fn read_anthropic_response(data: &Value, request_model: &str) -> AnthropicRead {
    let blocks = data.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    let text: String = blocks
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    let thought = blocks.iter().any(|block| {
        matches!(block.get("type").and_then(Value::as_str), Some("thinking") | Some("redacted_thinking"))
    });
    let stop_reason = data.get("stop_reason").and_then(Value::as_str).map(str::to_owned);
    let cut = stop_reason.as_deref() == Some("max_tokens");
    let refused = stop_reason.as_deref() == Some("refusal");
    AnthropicRead {
        model: data.get("model").and_then(Value::as_str).unwrap_or(request_model).to_owned(),
        stop_reason,
        text: text.clone(),
        content: if cut || refused { None } else if text.is_empty() { None } else { Some(text) },
        exhausted: cut && thought,
        truncated: cut,
        refusal: if refused {
            Some(data.get("stop_details").filter(|d| d.is_object()).cloned().unwrap_or_else(|| serde_json::json!({})))
        } else {
            None
        },
    }
}

/// "Model refused request", with the category and explanation stop_details gave, if any.
pub fn describe_refusal(refusal: &Value) -> String {
    let category = match refusal.get("category").and_then(Value::as_str).filter(|c| !c.is_empty()) {
        Some(category) => format!(" ({category})"),
        None => String::new(),
    };
    let explanation = match refusal.get("explanation").and_then(Value::as_str).filter(|e| !e.is_empty()) {
        Some(explanation) => format!(": {explanation}"),
        None => String::new(),
    };
    format!("Model refused request{category}{explanation}")
}

/// Why an answer came back with nothing usable: refused, thinking ate the budget, cut off, or empty.
pub fn describe_empty_anthropic_answer(read: &AnthropicRead, model: &str) -> String {
    if let Some(refusal) = &read.refusal {
        return describe_refusal(refusal);
    }
    if read.exhausted {
        return format!(
            "Model \"{model}\" used its entire output budget on thinking and did not finish its answer. Choose a model that can switch thinking off, or one with a lower default effort."
        );
    }
    if read.truncated {
        return format!("Model \"{model}\" hit the output token limit before finishing its answer.");
    }
    format!(
        "Model \"{model}\" returned an empty response{}.",
        read.stop_reason.as_deref().map(|reason| format!(" (stop_reason: {reason})")).unwrap_or_default()
    )
}

/// The connection test's outcome for a successful-but-empty reply.
pub fn anthropic_test_empty_reason(read: &AnthropicRead) -> Option<&'static str> {
    if read.text.trim().is_empty() {
        Some(if read.truncated { "reasoning" } else { "empty" })
    } else {
        None
    }
}

/* ---------- the Gemini half of aiTextClient.cjs ---------- */

/// The answer text of a Gemini candidate: every text part except thought summaries.
pub fn gemini_answer_text(parts: Option<&Value>) -> Option<String> {
    let parts = parts?.as_array()?;
    let text: String = parts
        .iter()
        .filter(|part| part.get("thought") != Some(&Value::Bool(true)))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect();
    if text.is_empty() { None } else { Some(text) }
}

pub fn gemini_thoughts_tokens(data: &Value) -> u64 {
    data.pointer("/usageMetadata/thoughtsTokenCount").and_then(Value::as_u64).unwrap_or(0)
}

/// True when the cap was reached while the model was still thinking: a MAX_TOKENS finish with
/// thoughts reported.
pub fn gemini_thinking_exhausted(candidate: Option<&Value>, data: &Value) -> bool {
    candidate.and_then(|c| c.get("finishReason")).and_then(Value::as_str) == Some("MAX_TOKENS")
        && gemini_thoughts_tokens(data) > 0
}

/// `describeEmptyGeminiAnswer` verbatim: exhausted with the token count, the cap, another finish
/// reason, a blocked prompt, or the caller's fallback.
pub fn describe_empty_gemini_answer(
    candidate: Option<&Value>,
    data: &Value,
    exhausted: bool,
    model: &str,
    fallback: &str,
) -> String {
    let finish_reason = candidate.and_then(|c| c.get("finishReason")).and_then(Value::as_str);
    if exhausted {
        return format!(
            "Model \"{model}\" used its entire output budget on thinking ({} thinking tokens) and returned no answer.",
            gemini_thoughts_tokens(data)
        );
    }
    if finish_reason == Some("MAX_TOKENS") {
        return format!("Model \"{model}\" hit the output token limit before finishing its answer.");
    }
    if let Some(reason) = finish_reason.filter(|reason| *reason != "STOP") {
        return format!("{fallback} (finishReason: {reason})");
    }
    let block_reason = data.pointer("/promptFeedback/blockReason").and_then(Value::as_str);
    match block_reason {
        Some(reason) => format!("{fallback} (blockReason: {reason})"),
        None => fallback.to_owned(),
    }
}

/// The Gemini HTTP-error line: `Gemini API error: <status> <statusText> - <body>`.
pub fn describe_gemini_error(status: u16, status_text: &str, error_body: &str) -> String {
    format!(
        "Gemini API error: {status} {status_text}{}",
        if error_body.is_empty() { String::new() } else { format!(" - {error_body}") }
    )
}
