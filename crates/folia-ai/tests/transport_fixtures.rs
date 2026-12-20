//! Fixture tests for the transport orchestration, replicating the semantics of
//! `shared/openAICompatibleRequest.mjs` and `electron/aiTextClient.cjs` with mock responses:
//! capability learning, retry only on explicit field rejections, the openai exemption, URL
//! normalization, temperature resolution, and the SSE stream accumulator's stitching.

use folia_ai::transport::*;
use serde_json::{Value, json};

fn body() -> Value {
    json!({
        "model": "some-model",
        "messages": [],
        "response_format": { "type": "json_object" },
        "max_tokens": 512,
    })
}

static CAPABILITY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn capability_test_guard() -> std::sync::MutexGuard<'static, ()> {
    CAPABILITY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn shared_check(status: u16, text: &str, field: &str) -> bool {
    folia_ai::rejects_openai_compatible_parameter(status, text, field)
}

#[test]
fn a_clean_success_returns_done_and_learns_the_token_field() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let (mut send, first) = SendLoop::begin("https://host/v1/chat/completions", "deepseek", body());
    assert_eq!(first.get("max_tokens"), Some(&json!(512)));
    assert_eq!(send.observe(true, 200, "", shared_check), SendStep::Done);
    // The success teaches the cache which token field the endpoint accepted.
    assert_eq!(capabilities_for("https://host/v1/chat/completions", "some-model").token_field, Some(TokenField::MaxTokens));
}

#[test]
fn a_rejected_response_format_is_dropped_and_retried() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let (mut send, _) = SendLoop::begin("https://host/v1/chat/completions", "deepseek", body());
    let error = json!({"error": {"message": "Unsupported parameter: response_format", "param": "response_format", "code": "unsupported_parameter"}}).to_string();
    match send.observe(false, 400, &error, shared_check) {
        SendStep::Send(next) => {
            assert!(next.get("response_format").is_none(), "format dropped");
            assert!(next.get("max_tokens").is_some(), "everything else kept");
        }
        other => panic!("expected a retry, got {other:?}"),
    }
    // The retry succeeds: only now is the format remembered as unsupported.
    assert_eq!(capabilities_for("https://host/v1/chat/completions", "some-model").response_format, None);
    assert_eq!(send.observe(true, 200, "", shared_check), SendStep::Done);
    assert_eq!(capabilities_for("https://host/v1/chat/completions", "some-model").response_format, Some(false));
}

#[test]
fn a_learned_format_rejection_is_applied_before_sending() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let key_url = "https://host/v1/chat/completions";
    // Teach the cache through one full negotiation.
    let (mut first_loop, _) = SendLoop::begin(key_url, "deepseek", body());
    let error = json!({"error": {"message": "Unrecognized request argument supplied: response_format"}}).to_string();
    assert!(matches!(first_loop.observe(false, 400, &error, shared_check), SendStep::Send(_)));
    first_loop.observe(true, 200, "", shared_check);
    // The next request to the same endpoint+model never sends the format at all.
    let (_, prewritten) = SendLoop::begin(key_url, "deepseek", body());
    assert!(prewritten.get("response_format").is_none());
    // A different model at the same endpoint still probes.
    let mut other_body = body();
    other_body.as_object_mut().unwrap().insert("model".to_owned(), json!("another-model"));
    let (_, other) = SendLoop::begin(key_url, "deepseek", other_body);
    assert!(other.get("response_format").is_some());
}

#[test]
fn a_rejected_max_tokens_is_renamed_and_retried() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let mut no_format = body();
    no_format.as_object_mut().unwrap().remove("response_format");
    let (mut send, _) = SendLoop::begin("https://host/v1/chat/completions", "qwen", no_format);
    let error = json!({"error": {"message": "Unsupported value: 'max_tokens' does not support this model", "param": "max_tokens"}}).to_string();
    match send.observe(false, 400, &error, shared_check) {
        SendStep::Send(next) => {
            assert!(next.get("max_tokens").is_none());
            assert_eq!(next.get("max_completion_tokens"), Some(&json!(512)));
        }
        other => panic!("expected a retry, got {other:?}"),
    }
    send.observe(true, 200, "", shared_check);
    assert_eq!(capabilities_for("https://host/v1/chat/completions", "some-model").token_field, Some(TokenField::MaxCompletionTokens));
    // Learned: the next request renames before sending.
    let mut again = body();
    again.as_object_mut().unwrap().remove("response_format");
    let (_, prewritten) = SendLoop::begin("https://host/v1/chat/completions", "qwen", again);
    assert!(prewritten.get("max_tokens").is_none());
    assert_eq!(prewritten.get("max_completion_tokens"), Some(&json!(512)));
}

#[test]
fn failures_that_name_nothing_or_are_not_400_or_422_are_final() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let (mut send, _) = SendLoop::begin("https://host/v1/chat/completions", "deepseek", body());
    // A 401 never renegotiates.
    assert_eq!(send.observe(false, 401, "invalid key", shared_check), SendStep::Done);
    // A 400 about something else never renegotiates.
    let (mut send2, _) = SendLoop::begin("https://host/v1/chat/completions", "deepseek", body());
    assert_eq!(send2.observe(false, 400, "{\"error\": {\"message\": \"model not found\"}}", shared_check), SendStep::Done);
    // Rate-limit-shaped text never counts as a rejection even at 400.
    let (mut send3, _) = SendLoop::begin("https://host/v1/chat/completions", "deepseek", body());
    assert_eq!(send3.observe(false, 400, "rate limit exceeded for response_format", shared_check), SendStep::Done);
}

#[test]
fn openai_itself_never_renegotiates_and_learns_nothing() {
    let _capability_guard = capability_test_guard();
    reset_openai_compatible_capabilities();
    let (mut send, first) = SendLoop::begin("https://api.openai.com/v1/chat/completions", "openai", body());
    let error = json!({"error": {"message": "Unsupported parameter: response_format", "param": "response_format"}}).to_string();
    assert_eq!(send.observe(false, 400, &error, shared_check), SendStep::Done);
    assert!(first.get("response_format").is_some());
    send.observe(true, 200, "", shared_check);
    assert_eq!(capabilities_for("https://api.openai.com/v1/chat/completions", "some-model"), EndpointCapabilityMemory::default());
}

#[test]
fn url_normalization_is_upstream_verbatim() {
    assert_eq!(normalize_openai_chat_completions_url(""), DEFAULT_OPENAI_CHAT_COMPLETIONS_URL);
    assert_eq!(normalize_openai_chat_completions_url("   "), DEFAULT_OPENAI_CHAT_COMPLETIONS_URL);
    // A bare host gains the whole path.
    assert_eq!(normalize_openai_chat_completions_url("https://host.example"), "https://host.example/v1/chat/completions");
    assert_eq!(normalize_openai_chat_completions_url("https://host.example/"), "https://host.example/v1/chat/completions");
    // A versioned root gains the suffix.
    assert_eq!(normalize_openai_chat_completions_url("https://host.example/v1"), "https://host.example/v1/chat/completions");
    assert_eq!(normalize_openai_chat_completions_url("https://host.example/api/v3/"), "https://host.example/api/v3/chat/completions");
    // A full path is kept with trailing slashes dropped.
    assert_eq!(normalize_openai_chat_completions_url("https://host.example/v1/chat/completions"), "https://host.example/v1/chat/completions");
    assert_eq!(normalize_openai_chat_completions_url("https://host.example/other/path//"), "https://host.example/other/path");
    // An unparseable url falls back to the trimmed text.
    assert_eq!(normalize_openai_chat_completions_url("not a url/"), "not a url");
}

#[test]
fn temperature_resolution_clamps_to_zero_two() {
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!(1.5))), 1.5);
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!(0.0))), 0.0);
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!("0.9"))), 0.9);
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!(2.5))), DEFAULT_OPENAI_TEMPERATURE);
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!(-0.5))), DEFAULT_OPENAI_TEMPERATURE);
    assert_eq!(resolve_openai_compatible_temperature(None), DEFAULT_OPENAI_TEMPERATURE);
    assert_eq!(resolve_openai_compatible_temperature(Some(&json!("junk"))), DEFAULT_OPENAI_TEMPERATURE);
}

/* ---------------- SSE stream accumulator ---------------- */

#[test]
fn streamed_deltas_stitch_into_one_answer() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push("data: {\"model\": \"m1\", \"choices\": [{\"delta\": {\"content\": \"{\\n  \\\"light\\\"\"}}]}\n\n").unwrap();
    acc.push("data: {\"choices\": [{\"delta\": {\"content\": \" etc\"}}]}\ndata: {\"choices\": [{\"delta\": {}, \"finish_reason\": \"stop\"}], \"usage\": {\"completion_tokens\": 9}}\n").unwrap();
    acc.push("data: [DONE]\n").unwrap();
    let outcome = acc.finish().unwrap();
    assert_eq!(outcome.content.as_deref(), Some("{\n  \"light\" etc"));
    assert_eq!(outcome.finish_reason.as_deref(), Some("stop"));
    assert_eq!(outcome.model.as_deref(), Some("m1"));
    assert_eq!(outcome.usage.unwrap()["completion_tokens"], 9);
    assert!(outcome.done);
}

#[test]
fn lines_split_across_chunks_and_all_line_endings_work() {
    for ending in ["\n", "\r\n", "\r"] {
        let mut acc = OpenAiStreamAccumulator::new();
        let frame = format!("data: {{\"choices\": [{{\"delta\": {{\"content\": \"ab\"}}}}]}}{ending}");
        // Split mid-line: nothing is handled until the line completes.
        acc.push(&frame[..10]).unwrap();
        acc.push(&frame[10..]).unwrap();
        acc.push(&format!("data: [DONE]{ending}")).unwrap();
        let outcome = acc.finish().unwrap();
        assert_eq!(outcome.content.as_deref(), Some("ab"), "ending {ending:?}");
    }
}

#[test]
fn nothing_after_done_belongs_to_the_answer() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push("data: {\"choices\": [{\"delta\": {\"content\": \"real\"}}]}\ndata: [DONE]\ndata: {\"choices\": [{\"delta\": {\"content\": \" junk\"}}]}\n").unwrap();
    let outcome = acc.finish().unwrap();
    assert_eq!(outcome.content.as_deref(), Some("real"));
}

#[test]
fn a_mid_stream_error_event_throws() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push("data: {\"choices\": [{\"delta\": {\"content\": \"part\"}}]}\n").unwrap();
    let error = acc.push("data: {\"error\": {\"message\": \"model overloaded\"}}\n");
    assert_eq!(error.unwrap_err(), "OpenAI compatible API error (stream): model overloaded");
}

#[test]
fn reasoning_is_remembered_not_appended() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push("data: {\"choices\": [{\"delta\": {\"reasoning_content\": \"thinking…\", \"content\": \"answer\"}}]}\ndata: [DONE]\n").unwrap();
    let outcome = acc.finish().unwrap();
    assert_eq!(outcome.content.as_deref(), Some("answer"));
    assert_eq!(outcome.reasoning_content.as_deref(), Some("thinking…"));
}

#[test]
fn a_plain_json_body_despite_stream_true_is_still_understood() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push("{\"model\": \"m2\", \"choices\": [{\"finish_reason\": \"stop\", \"message\": {\"content\": \"whole\"}}], \"usage\": {\"completion_tokens\": 3}}").unwrap();
    let outcome = acc.finish().unwrap();
    assert_eq!(outcome.content.as_deref(), Some("whole"));
    assert_eq!(outcome.model.as_deref(), Some("m2"));
    assert!(outcome.done);
    // And a plain error body is still diagnosed.
    let mut failing = OpenAiStreamAccumulator::new();
    failing.push("{\"error\": {\"message\": \"bad key\"}}").unwrap();
    assert_eq!(failing.finish().unwrap_err(), "OpenAI compatible API error (stream): bad key");
}

#[test]
fn comments_and_event_lines_are_ignored() {
    let mut acc = OpenAiStreamAccumulator::new();
    acc.push(": keep-alive\nevent: message\nid: 7\nretry: 1000\ndata: {\"choices\": [{\"delta\": {\"content\": \"x\"}}]}\ndata: [DONE]\n").unwrap();
    let outcome = acc.finish().unwrap();
    assert_eq!(outcome.content.as_deref(), Some("x"));
}

#[test]
fn error_text_formatting_prefers_the_provider_message() {
    // JSON bodies surface the error message; non-JSON stays as-is; empty falls back to statusText.
    let json_body = json!({"error": {"message": "nope"}}).to_string();
    assert_eq!(format_openai_compatible_error_text(400, "Bad Request", &json_body), "OpenAI compatible API error (400): nope");
    assert_eq!(format_openai_compatible_error_text(500, "Server Error", "  raw html  "), "OpenAI compatible API error (500): raw html");
    assert_eq!(format_openai_compatible_error_text(404, "Not Found", "  "), "OpenAI compatible API error (404): Not Found");
}
