//! Fixture tests for the sender response-reading semantics, replicating the desktop-sender
//! cases of upstream `test/unit/ai/anthropicAdapter.test.ts` / `geminiAdapter.test.ts` verbatim.

use folia_ai::senders::*;
use serde_json::json;

#[test]
fn anthropic_url_normalization() {
    assert_eq!(normalize_anthropic_messages_url(""), "https://api.anthropic.com/v1/messages");
    assert_eq!(normalize_anthropic_messages_url("https://api.anthropic.com/v1"), "https://api.anthropic.com/v1/messages");
    assert_eq!(normalize_anthropic_messages_url("https://api.anthropic.com/v1/"), "https://api.anthropic.com/v1/messages");
    assert_eq!(
        normalize_anthropic_messages_url("https://api.anthropic.com/v1/messages"),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(
        normalize_anthropic_messages_url("https://proxy.test/claude/chat/completions"),
        "https://proxy.test/claude/messages"
    );
    assert_eq!(normalize_anthropic_messages_url("https://proxy.test/"), "https://proxy.test/v1/messages");
}

#[test]
fn anthropic_model_validation() {
    assert!(anthropic_model_valid("claude-haiku-5-5"));
    assert!(!anthropic_model_valid(""));
    assert!(!anthropic_model_valid("claude haiku"));
    assert!(!anthropic_model_valid("claude\0haiku"));
    assert!(!anthropic_model_valid(&"x".repeat(257)));
    assert!(anthropic_model_valid(&"x".repeat(256)));
}

#[test]
fn anthropic_reads_skip_thinking_blocks_and_classify_stop_reasons() {
    // Thinking blocks are skipped; the text is returned.
    let read = read_anthropic_response(
        &json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "thinking", "thinking": "", "signature": "sig" }, { "type": "text", "text": "{\"lines\":[]}" }],
        }),
        "claude-opus-5-5",
    );
    assert_eq!(read.content.as_deref(), Some("{\"lines\":[]}"));
    assert!(!read.exhausted && !read.truncated && read.refusal.is_none());

    // A refusal carries no usable answer.
    let refused = read_anthropic_response(
        &json!({
            "stop_reason": "refusal",
            "stop_details": { "type": "refusal", "category": "cyber", "explanation": "Declined by a safety classifier." },
            "content": [{ "type": "text", "text": "{\"li" }],
        }),
        "claude-nova-6",
    );
    assert_eq!(refused.content, None);
    assert_eq!(
        describe_empty_anthropic_answer(&refused, "claude-nova-6"),
        "Model refused request (cyber): Declined by a safety classifier."
    );

    // A cut-off while thinking names the budget; a plain cut names the limit; empty names the stop reason.
    let thinking_cut = read_anthropic_response(
        &json!({ "stop_reason": "max_tokens", "content": [{ "type": "thinking", "thinking": "" }, { "type": "text", "text": "{\"lines\":[[\"la" }] }),
        "claude-opus-5-5",
    );
    assert!(thinking_cut.exhausted);
    assert_eq!(
        describe_empty_anthropic_answer(&thinking_cut, "claude-opus-5-5"),
        "Model \"claude-opus-5-5\" used its entire output budget on thinking and did not finish its answer. Choose a model that can switch thinking off, or one with a lower default effort."
    );
    let plain_cut = read_anthropic_response(
        &json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "{\"lines\":[[\"la" }] }),
        "claude-opus-4-8",
    );
    assert!(plain_cut.truncated && !plain_cut.exhausted);
    assert_eq!(
        describe_empty_anthropic_answer(&plain_cut, "claude-opus-4-8"),
        "Model \"claude-opus-4-8\" hit the output token limit before finishing its answer."
    );
    let empty = read_anthropic_response(&json!({ "stop_reason": "end_turn", "content": [] }), "claude-opus-4-8");
    assert_eq!(
        describe_empty_anthropic_answer(&empty, "claude-opus-4-8"),
        "Model \"claude-opus-4-8\" returned an empty response (stop_reason: end_turn)."
    );
}

#[test]
fn anthropic_error_lines_and_redaction() {
    let key = "sk-ant-test-secret";
    let body = json!({ "type": "error", "error": { "type": "invalid_request_error", "message": format!("max_tokens: too large (x-api-key: {key})") } }).to_string();
    let redacted = redact_secrets(&body, key);
    assert!(!redacted.contains(key));
    assert_eq!(
        describe_anthropic_error(400, &redacted),
        "Anthropic API error (400): invalid_request_error: max_tokens: too large (x-api-key: ***"
    );
    // bearer and query-key shapes are redacted too.
    assert_eq!(redact_secrets("Authorization: Bearer abc123", ""), "Authorization: Bearer ***");
    assert!(redact_secrets("https://x.test/v1?key=secret99&y=1", "").contains("key=***"));
    // redact_url drops query and credentials.
    assert_eq!(redact_url("https://user:pw@api.test:8443/v1/messages?key=abc"), "https://api.test:8443/v1/messages");
    assert_eq!(redact_url("not a url"), "[invalid url]");
    // The test timeout wording (5ms rounds to 0s, as upstream).
    assert_eq!(
        timeout_error_text("Request to https://api.anthropic.com/v1/messages", 5),
        "Request to https://api.anthropic.com/v1/messages timed out after 0s"
    );
}

#[test]
fn anthropic_test_empty_reasons() {
    let thinking_cut = read_anthropic_response(
        &json!({ "stop_reason": "max_tokens", "content": [{ "type": "thinking", "thinking": "" }] }),
        "claude-opus-5-5",
    );
    assert_eq!(anthropic_test_empty_reason(&thinking_cut), Some("reasoning"));
    let empty = read_anthropic_response(&json!({ "stop_reason": "end_turn", "content": [] }), "claude-opus-4-8");
    assert_eq!(anthropic_test_empty_reason(&empty), Some("empty"));
    let answered = read_anthropic_response(
        &json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Hello!" }] }),
        "claude-haiku-5-5",
    );
    assert_eq!(anthropic_test_empty_reason(&answered), None);
}

#[test]
fn gemini_answer_reading() {
    // Thought summaries are never part of the answer.
    let parts = json!([{ "thought": true, "text": "hmm" }, { "text": "{\"lines\":[]}" }]);
    assert_eq!(gemini_answer_text(Some(&parts)).as_deref(), Some("{\"lines\":[]}"));
    assert_eq!(gemini_answer_text(Some(&json!([]))), None);
    assert_eq!(gemini_answer_text(None), None);

    // MAX_TOKENS with thoughts reported means thinking ate the budget.
    let candidate = json!({ "finishReason": "MAX_TOKENS" });
    let data = json!({ "usageMetadata": { "thoughtsTokenCount": 512 } });
    assert!(gemini_thinking_exhausted(Some(&candidate), &data));
    assert!(!gemini_thinking_exhausted(Some(&candidate), &json!({ "usageMetadata": { "thoughtsTokenCount": 0 } })));
    assert!(!gemini_thinking_exhausted(Some(&json!({ "finishReason": "STOP" })), &data));

    assert_eq!(
        describe_empty_gemini_answer(Some(&candidate), &data, true, "gemini-3-flash-preview", "no answer"),
        "Model \"gemini-3-flash-preview\" used its entire output budget on thinking (512 thinking tokens) and returned no answer."
    );
    assert_eq!(
        describe_empty_gemini_answer(Some(&candidate), &json!({}), false, "m", "no answer"),
        "Model \"m\" hit the output token limit before finishing its answer."
    );
    let safety = json!({ "finishReason": "SAFETY" });
    assert_eq!(
        describe_empty_gemini_answer(Some(&safety), &json!({}), false, "m", "no answer"),
        "no answer (finishReason: SAFETY)"
    );
    let blocked = json!({ "promptFeedback": { "blockReason": "PROHIBITED_CONTENT" } });
    assert_eq!(
        describe_empty_gemini_answer(None, &blocked, false, "m", "no answer"),
        "no answer (blockReason: PROHIBITED_CONTENT)"
    );
    assert_eq!(describe_empty_gemini_answer(None, &json!({}), false, "m", "no answer"), "no answer");
    assert_eq!(
        describe_gemini_error(400, "Bad Request", "bad key"),
        "Gemini API error: 400 Bad Request - bad key"
    );
}

#[test]
fn openai_compatible_answer_extraction() {
    // A refusal throws upstream.
    let refusal = json!({ "refusal": "cannot help" });
    assert_eq!(extract_response_content_text(Some(&refusal)), Err("Model refused request: cannot help".to_owned()));
    // String content passes through; array content is filtered to text parts.
    let stringy = json!({ "content": "{\"lines\":[]}" });
    assert_eq!(extract_response_content_text(Some(&stringy)).unwrap().as_deref(), Some("{\"lines\":[]}"));
    let parts = json!({ "content": [{ "type": "text", "text": "a" }, { "type": "image" }, { "type": "text", "text": "b" }] });
    assert_eq!(extract_response_content_text(Some(&parts)).unwrap().as_deref(), Some("ab"));
    assert_eq!(extract_response_content_text(None).unwrap(), None);
}

#[test]
fn openai_compatible_empty_descriptions() {
    let usage = json!({ "completion_tokens_details": { "reasoning_tokens": 24000 } });
    let length_with_reasoning = json!({ "finish_reason": "length", "message": { "reasoning_content": "hmm" } });
    let text = describe_empty_completion(Some(&length_with_reasoning), Some(&usage), "deepseek-v4-flash", None);
    assert!(
        text.starts_with(
            "Model \"deepseek-v4-flash\" used its entire output budget on reasoning (24000 reasoning tokens) and returned no answer."
        ),
        "{text}"
    );
    assert!(text.contains("reasoning model doing a mechanical task"));
    // A non-length finish while reasoning is named.
    let stopped = json!({ "finish_reason": "content_filter", "message": { "reasoning_content": "x" } });
    let text = describe_empty_completion(Some(&stopped), Some(&usage), "m", Some(true));
    assert!(text.contains("stopped while still reasoning"));
    assert!(text.contains("(finish_reason: content_filter)"));
    // A plain length cut, no reasoning: the cap.
    let plain_length = json!({ "finish_reason": "length", "message": {} });
    assert_eq!(
        describe_empty_completion(Some(&plain_length), None, "m", None),
        "Model \"m\" hit the output token limit before finishing its answer."
    );
    // Empty with a finish reason.
    let stop = json!({ "finish_reason": "stop", "message": {} });
    assert_eq!(
        describe_empty_completion(Some(&stop), None, "m", None),
        "Model \"m\" returned an empty response (finish_reason: stop)."
    );
}
