//! `shared/openAICompatibleRequest.mjs` + the transport half of `electron/aiTextClient.cjs`
//! verbatim: bounded request-shape negotiation (capability cache, retry only explicit field
//! rejections), endpoint URL normalization, temperature resolution, timeout constants, and the
//! incremental SSE stream accumulator.
//!
//! The send loop is written as a pure state machine (`SendLoop`): the host drives it with real or
//! mock fetch responses, and every decision the upstream loop makes is observable and testable
//! without I/O.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use crate::attempts::rejects_openai_compatible_parameter;

/// `electron/aiTextClient.cjs`: nothing on this path had a deadline before; a base URL pointing
/// at something unreachable left the renderer spinning forever.
pub const DEFAULT_AI_TIMEOUT_MS: u64 = 120_000;
/// `electron/ai/requestText.cjs`: the raw error body kept for deciding whether a parameter was
/// rejected. Bounded, because a misconfigured URL can answer with a whole HTML page.
pub const MAX_ERROR_BODY_CHARS: usize = 16 * 1024;

pub const DEFAULT_OPENAI_CHAT_COMPLETIONS_URL: &str = "https://api.openai.com/v1/chat/completions";
pub const DEFAULT_OPENAI_TEMPERATURE: f64 = 0.7;

/// `electron/aiTextClient.cjs` verbatim: blank uses the default; a bare host gets
/// `/v1/chat/completions`; a versioned root gets `/chat/completions` appended; anything else keeps
/// its path with trailing slashes dropped.
pub fn normalize_openai_chat_completions_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return DEFAULT_OPENAI_CHAT_COMPLETIONS_URL.to_owned();
    }
    let Ok(mut parsed) = url::Url::parse(trimmed) else {
        return trimmed.trim_end_matches('/').to_owned();
    };
    let normalized_path = parsed.path().trim_end_matches('/').to_owned();
    if normalized_path.is_empty() {
        parsed.set_path("/v1/chat/completions");
    } else if regex::Regex::new(r"/v\d+$").unwrap().is_match(&normalized_path) {
        parsed.set_path(&format!("{normalized_path}/chat/completions"));
    } else {
        parsed.set_path(&normalized_path);
    }
    parsed.to_string()
}

/// Verbatim: a finite number inside 0..=2, else the default.
pub fn resolve_openai_compatible_temperature(value: Option<&Value>) -> f64 {
    let temperature = match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    match temperature {
        Some(t) if t.is_finite() && (0.0..=2.0).contains(&t) => t,
        _ => DEFAULT_OPENAI_TEMPERATURE,
    }
}

/* ---------------- capability cache ---------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EndpointCapabilityMemory {
    /// `None` never probed; `Some(false)` learned unsupported.
    pub response_format: Option<bool>,
    /// Which token field the endpoint accepted.
    pub token_field: Option<TokenField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenField {
    MaxTokens,
    MaxCompletionTokens,
}

fn capability_cache() -> &'static Mutex<HashMap<String, EndpointCapabilityMemory>> {
    static CACHE: OnceLock<Mutex<HashMap<String, EndpointCapabilityMemory>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `shared/openAICompatibleRequest.mjs`: keyed by `JSON.stringify([apiUrl, model])`.
pub fn capabilities_for(api_url: &str, model: &str) -> EndpointCapabilityMemory {
    let key = serde_json::to_string(&[api_url, model]).unwrap_or_default();
    *capability_cache().lock().unwrap().get(&key).unwrap_or(&EndpointCapabilityMemory::default())
}

fn learn_capabilities(api_url: &str, model: &str, learn: impl FnOnce(&mut EndpointCapabilityMemory)) {
    let key = serde_json::to_string(&[api_url, model]).unwrap_or_default();
    learn(capability_cache().lock().unwrap().entry(key).or_default());
}

pub fn reset_openai_compatible_capabilities() {
    capability_cache().lock().unwrap().clear();
}

/* ---------------- the send-loop state machine ---------------- */

/// What the loop decided after seeing a response — the host performs the effect.
#[derive(Debug, Clone, PartialEq)]
pub enum SendStep {
    /// Send this body (after the pre-send capability rewrite). The first step comes from `begin`.
    Send(Value),
    /// The response is final: hand it back whether it succeeded or failed.
    Done,
}

/// Drives `sendOpenAICompatibleRequest`: retries only explicit request-field rejections.
/// Feature policy stays in `body`: this layer never adds reasoning or thinking controls itself.
/// `provider == "openai"` never renegotiates. `rejects_format` is the adapter's own check when
/// its provider can reject the format without naming it (GLM's 1210); since such an error may as
/// well be about another field, the format is only remembered as unsupported once a request
/// without it succeeds.
pub struct SendLoop {
    api_url: String,
    model: String,
    provider_openai: bool,
    body: Value,
    dropped_format: bool,
}

impl SendLoop {
    /// Applies the learned capabilities to the body and returns the first body to send.
    pub fn begin(api_url: &str, provider: &str, body: Value) -> (Self, Value) {
        let model = body.get("model").and_then(Value::as_str).unwrap_or("").to_owned();
        let mut request_body = body;
        let capabilities = capabilities_for(api_url, &model);
        let provider_openai = provider == "openai";
        if !provider_openai && capabilities.response_format == Some(false) {
            request_body.as_object_mut().map(|object| object.remove("response_format"));
        }
        if capabilities.token_field == Some(TokenField::MaxCompletionTokens) && request_body.get("max_tokens").is_some() {
            let max_tokens = request_body.as_object_mut().unwrap().remove("max_tokens");
            request_body.as_object_mut().unwrap().insert("max_completion_tokens".to_owned(), max_tokens.unwrap());
        }
        let loop_ = Self {
            api_url: api_url.to_owned(),
            model,
            provider_openai,
            body: request_body.clone(),
            dropped_format: false,
        };
        (loop_, request_body)
    }

    /// Feed the response's status and raw text. `rejects_format(status, text, field)` is the
    /// adapter's check (or the shared default). Returns `Done` when the response is final, or the
    /// rewritten body to resend.
    pub fn observe(
        &mut self,
        response_ok: bool,
        status: u16,
        text: &str,
        rejects_format: impl Fn(u16, &str, &str) -> bool,
    ) -> SendStep {
        if response_ok {
            if !self.provider_openai {
                let dropped = self.dropped_format;
                let token_field = if self.body.get("max_completion_tokens").is_some() {
                    Some(TokenField::MaxCompletionTokens)
                } else if self.body.get("max_tokens").is_some() {
                    Some(TokenField::MaxTokens)
                } else {
                    None
                };
                learn_capabilities(&self.api_url, &self.model, |capabilities| {
                    if dropped {
                        capabilities.response_format = Some(false);
                    }
                    if let Some(field) = token_field {
                        capabilities.token_field = Some(field);
                    }
                });
            }
            return SendStep::Done;
        }
        if self.provider_openai || (status != 400 && status != 422) {
            return SendStep::Done;
        }
        if self.body.get("response_format").is_some()
            && (rejects_format(status, text, "response_format") || rejects_format(status, text, "json_schema"))
        {
            self.body.as_object_mut().map(|object| object.remove("response_format"));
            self.dropped_format = true;
            return SendStep::Send(self.body.clone());
        }
        if self.body.get("max_tokens").is_some()
            && rejects_openai_compatible_parameter(status, text, "max_tokens")
        {
            let max_tokens = self.body.as_object_mut().unwrap().remove("max_tokens");
            self.body.as_object_mut().unwrap().insert("max_completion_tokens".to_owned(), max_tokens.unwrap());
            return SendStep::Send(self.body.clone());
        }
        SendStep::Done
    }
}

/* ---------------- the SSE stream accumulator ---------------- */

/// `electron/aiTextClient.cjs` `createOpenAIStreamAccumulator` verbatim: an incremental reader
/// for an OpenAI-style SSE chat-completions stream. Nothing is surfaced until the stream ends:
/// this only stitches `choices[0].delta.content` back into the shape a non-streamed response
/// produces. `push` takes decoded text chunks of any size (lines may be split across chunks, line
/// endings may be \n, \r\n or \r); `finish` flushes the tail. A mid-stream `{"error":...}` event
/// throws. `reasoning_content` is deliberately not appended to the answer, only remembered.
#[derive(Debug, Default)]
pub struct OpenAiStreamAccumulator {
    buffer: String,
    content: String,
    refusal: String,
    reasoning: String,
    finish_reason: Option<String>,
    usage: Option<Value>,
    model: Option<String>,
    saw_data: bool,
    done: bool,
    foreign: String,
}

/// What `finish` returns: the assembled choice plus stream metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamOutcome {
    pub content: Option<String>,
    pub refusal: Option<String>,
    pub reasoning_content: Option<String>,
    pub finish_reason: Option<String>,
    pub usage: Option<Value>,
    pub model: Option<String>,
    /// Whether a `[DONE]` frame arrived.
    pub done: bool,
}

fn extract_provider_error_message(payload: &Value) -> Option<String> {
    let error = payload.get("error");
    if let Some(text) = error.and_then(Value::as_str) {
        return Some(text.to_owned());
    }
    if let Some(message) = error.and_then(|e| e.get("message")).and_then(Value::as_str) {
        return Some(message.to_owned());
    }
    payload.get("message").and_then(Value::as_str).map(str::to_owned)
}

fn stream_error(payload: &Value) -> String {
    format!(
        "OpenAI compatible API error (stream): {}",
        extract_provider_error_message(payload)
            .or_else(|| payload.get("error").map(|e| e.to_string()))
            .unwrap_or_default()
    )
}

impl OpenAiStreamAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    fn handle_data(&mut self, payload_text: &str) -> Result<(), String> {
        self.saw_data = true;
        // Nothing after [DONE] belongs to the answer (some relays append usage or junk frames).
        if self.done {
            return Ok(());
        }
        if payload_text == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let Ok(payload) = serde_json::from_str::<Value>(payload_text) else {
            return Ok(());
        };
        if !payload.is_object() {
            return Ok(());
        }
        if payload.get("error").is_some() {
            return Err(stream_error(&payload));
        }
        if let Some(usage) = payload.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(usage.clone());
        }
        if let Some(model) = payload.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()) {
            self.model = Some(model.to_owned());
        }
        let choice = payload.get("choices").and_then(Value::as_array).and_then(|c| c.first());
        let Some(choice) = choice else {
            return Ok(());
        };
        if let Some(delta) = choice.get("delta").filter(|d| d.is_object()) {
            if let Some(content) = delta.get("content").and_then(Value::as_str) {
                self.content.push_str(content);
            }
            if let Some(refusal) = delta.get("refusal").and_then(Value::as_str) {
                self.refusal.push_str(refusal);
            }
            if let Some(reasoning) = delta.get("reasoning_content").and_then(Value::as_str) {
                self.reasoning.push_str(reasoning);
            }
        }
        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str).filter(|f| !f.is_empty()) {
            self.finish_reason = Some(finish.to_owned());
        }
        Ok(())
    }

    fn handle_line(&mut self, line: &str) -> Result<(), String> {
        if line.is_empty() || line.starts_with(':') {
            return Ok(());
        }
        if let Some(data) = line.strip_prefix("data:") {
            return self.handle_data(data.strip_prefix(' ').unwrap_or(data).trim());
        }
        if line.starts_with("event:") || line == "event" || line.starts_with("id:") || line == "id"
            || line.starts_with("retry:") || line == "retry"
        {
            return Ok(());
        }
        if !self.saw_data {
            self.foreign.push_str(line);
            self.foreign.push('\n');
        }
        Ok(())
    }

    fn drain(&mut self, final_: bool) -> Result<(), String> {
        // Split on \r\n, \n or \r like the upstream regex; the tail stays buffered unless final.
        let mut lines: Vec<String> = Vec::new();
        let mut current = String::new();
        let mut chars = self.buffer.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\n' {
                lines.push(std::mem::take(&mut current));
            } else if c == '\r' {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            } else {
                current.push(c);
            }
        }
        if final_ {
            if !current.is_empty() {
                lines.push(current);
            }
            self.buffer.clear();
        } else {
            self.buffer = current;
        }
        for line in lines {
            self.handle_line(&line)?;
        }
        Ok(())
    }

    pub fn push(&mut self, text: &str) -> Result<(), String> {
        self.buffer.push_str(text);
        self.drain(false)
    }

    /// Flushes the tail and returns the assembled outcome. A proxy answering one plain JSON body
    /// despite `stream: true` is still understood.
    pub fn finish(&mut self) -> Result<StreamOutcome, String> {
        self.drain(true)?;

        if !self.saw_data && self.foreign.trim_start().starts_with('{') {
            if let Ok(parsed) = serde_json::from_str::<Value>(self.foreign.trim()) {
                if parsed.get("error").is_some() {
                    return Err(stream_error(&parsed));
                }
                let choice = parsed.get("choices").and_then(Value::as_array).and_then(|c| c.first()).cloned();
                if let Some(choice) = choice {
                    let message = choice.get("message").cloned().unwrap_or(Value::Null);
                    return Ok(StreamOutcome {
                        content: message.get("content").and_then(Value::as_str).map(str::to_owned),
                        refusal: message.get("refusal").and_then(Value::as_str).map(str::to_owned),
                        reasoning_content: message.get("reasoning_content").and_then(Value::as_str).map(str::to_owned),
                        finish_reason: choice.get("finish_reason").and_then(Value::as_str).map(str::to_owned),
                        usage: parsed.get("usage").cloned(),
                        model: parsed.get("model").and_then(Value::as_str).map(str::to_owned),
                        done: true,
                    });
                }
            }
        }

        Ok(StreamOutcome {
            content: if self.content.is_empty() { None } else { Some(self.content.clone()) },
            refusal: if self.refusal.is_empty() { None } else { Some(self.refusal.clone()) },
            reasoning_content: if self.reasoning.is_empty() { None } else { Some(self.reasoning.clone()) },
            finish_reason: self.finish_reason.clone(),
            usage: self.usage.clone(),
            model: self.model.clone(),
            done: self.done,
        })
    }
}

/// `formatOpenAICompatibleErrorText` verbatim: the displayable error line for a failed response.
pub fn format_openai_compatible_error_text(status: u16, status_text: &str, raw_text: &str) -> String {
    let mut detail = raw_text.trim().to_owned();
    if let Ok(parsed) = serde_json::from_str::<Value>(raw_text) {
        if let Some(message) = extract_provider_error_message(&parsed) {
            detail = message;
        }
    }
    if detail.is_empty() {
        format!("OpenAI compatible API error ({status}): {status_text}")
    } else {
        format!("OpenAI compatible API error ({status}): {detail}")
    }
}
