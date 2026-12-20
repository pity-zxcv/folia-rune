//! Provider adapter matrix fixtures replicating upstream `test/unit/ai/*Adapter.test.ts` vectors:
//! per-model reasoning ladders, host inference, Qwen's own rejection wordings, capability negotiation.
#![allow(clippy::unwrap_used)]

use folia_ai::adapters::*;
use folia_ai::adapters::{glm_rejected_parameter, tencentcloud_rejected_parameter, tencentcloud_sends_temperature, tencentcloud_temperature_range};
use folia_ai::attempts::rejects_compatible_parameter;

fn labels(attempts: &[folia_ai::attempts::Attempt]) -> Vec<&str> {
    attempts.iter().map(|a| a.label.as_str()).collect()
}

#[test]
fn host_inference_claims_exact_hosts_and_suffixes() {
    assert_eq!(adapter_for_host("api.deepseek.com").unwrap().id, "deepseek");
    assert_eq!(adapter_for_host("token.deepseek.com").unwrap().id, "deepseek", "suffixes claim subdomains");
    assert_eq!(adapter_for_host("api.moonshot.cn").unwrap().id, "kimi");
    assert_eq!(adapter_for_host("api.moonshot.ai").unwrap().id, "kimi");
    assert_eq!(adapter_for_host("dashscope.aliyuncs.com").unwrap().id, "qwen");
    assert_eq!(adapter_for_host("api.xiaomimimo.com").unwrap().id, "mimo");
    assert!(adapter_for_host("localhost").is_none(), "custom claims no host — inference falls back to it");
    assert!(adapter_for_host("deepseek.com").is_none(), "the bare domain is not claimed");
}

#[test]
fn deepseek_ladder_is_both_switches_then_one_then_nothing() {
    let ladder = attempts_for(&DEEPSEEK, true, "deepseek-flash");
    assert_eq!(labels(&ladder), ["thinking=disabled+reasoning_effort=none", "thinking=disabled", "plain"]);
    assert!(ladder[0].reasoning_off);
    assert!(!ladder[2].reasoning_off, "the last rung budgets for reasoning");
}

#[test]
fn kimi_ladders_follow_the_model_families() {
    assert_eq!(labels(&kimi_attempts_for_test("kimi-k2.6")), ["thinking=disabled"]);
    assert_eq!(labels(&kimi_attempts_for_test("kimi-k2.6-0905")), ["thinking=disabled"], "snapshots switch off too");
    assert_eq!(labels(&kimi_attempts_for_test("kimi-k3")), ["reasoning_effort=low"]);
    assert_eq!(labels(&kimi_attempts_for_test("kimi-k2.7-code")), ["plain"]);
    // Unknown models walk the full three-rung ladder.
    assert_eq!(labels(&kimi_attempts_for_test("kimi-k9-future")), ["thinking=disabled", "reasoning_effort=low", "plain"]);
    assert!(kimi_always_thinks_test("kimi-k3"));
    assert!(kimi_always_thinks_test("kimi-k2.7-code-a3"));
    assert!(!kimi_always_thinks_test("kimi-k2.6"));
    // Kimi never sends temperature.
    assert!(KIMI.temperature.is_none());
}

fn kimi_attempts_for_test(model: &str) -> Vec<folia_ai::attempts::Attempt> { attempts_for(&KIMI, true, model) }
fn kimi_always_thinks_test(model: &str) -> bool { folia_ai::adapters::kimi_always_thinks(model) }

#[test]
fn mimo_ladder_depends_on_v26() {
    assert_eq!(labels(&attempts_for(&MIMO, true, "mimo-v2.6-flash")), ["thinking=disabled"]);
    assert_eq!(labels(&attempts_for(&MIMO, true, "mimo-v2.5-pro")), ["thinking=disabled", "plain"]);
    assert_eq!(MIMO.token_field, "max_completion_tokens");
    assert_eq!(MIMO.truncation_reasons, ["repetition_truncation"]);
}

#[test]
fn qwen_ladders_follow_thinking_capability() {
    assert_eq!(labels(&attempts_for(&QWEN, true, "qwen3.8-2.4t-a95b")), ["effort=low"], "thinking-only with effort levels");
    assert_eq!(labels(&attempts_for(&QWEN, true, "qwen3.7-max-preview")), ["thinking_budget=2048"]);
    assert_eq!(labels(&attempts_for(&QWEN, true, "qwen-max")), ["plain"]);
    assert!(attempts_for(&QWEN, true, "qwen-max")[0].reasoning_off, "qwen-max never thinks, so no reasoning budget");
    // Hybrids: the switch first, then nothing — the error-code page documents refusals.
    assert_eq!(labels(&attempts_for(&QWEN, true, "qwen3.5-plus")), ["enable_thinking=false", "plain"]);
}

#[test]
fn qwen_rejection_wordings() {
    assert!(qwen_rejected_parameter("The value of the enable_thinking parameter is restricted to True.", "enable_thinking"));
    assert!(qwen_rejected_parameter("The model qwen3.7-plus does not support enable_thinking.", "enable_thinking"));
    assert!(qwen_rejected_parameter("The thinking_budget parameter must be a positive integer", "thinking_budget"));
    assert!(!qwen_rejected_parameter("some unrelated error", "enable_thinking"));
}

#[test]
fn custom_walks_the_generic_ladder_only_for_segmentation() {
    let seg = attempts_for(&CUSTOM, true, "anything");
    assert_eq!(labels(&seg), ["reasoning_effort", "chat_template_kwargs", "plain"]);
    let other = attempts_for(&CUSTOM, false, "anything");
    assert_eq!(labels(&other), ["plain"]);
    assert!(other[0].reasoning_off, "non-segmentation asks send no reasoning parameter");
}

#[test]
fn capability_negotiation_retries_only_named_rejections() {
    // response_format rejected by name: retry without it.
    assert_eq!(
        negotiation_after_failure(400, "Unrecognized request argument supplied: response_format", true, false, rejects_compatible_parameter),
        Negotiation::DropResponseFormat
    );
    // max_tokens rejected: retry with max_completion_tokens.
    assert_eq!(
        negotiation_after_failure(400, "Unrecognized request argument supplied: max_tokens", false, true, rejects_compatible_parameter),
        Negotiation::RenameMaxTokensToCompletion
    );
    // A 500 or an unrelated 400 gives up — the error is the user's to see.
    assert_eq!(negotiation_after_failure(500, "anything", true, true, rejects_compatible_parameter), Negotiation::GiveUp);
    assert_eq!(negotiation_after_failure(400, "Your request was malformed.", true, true, rejects_compatible_parameter), Negotiation::GiveUp);
}

#[test]
fn glm_ladders_and_rejection_codes() {
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-5.3")), ["reasoning_effort=low", "plain"], "5.3 always thinks, levels only");
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-5.2")), ["reasoning_effort=none", "thinking=disabled", "plain"]);
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-5.1")), ["thinking=disabled"]);
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-4.7-flash")), ["thinking=disabled"]);
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-4")), ["plain"]);
    assert!(attempts_for(&GLM, true, "glm-4")[0].reasoning_off);
    assert_eq!(labels(&attempts_for(&GLM, true, "glm-9-future")), ["thinking=disabled", "reasoning_effort=low", "plain"]);
    // 1214 naming the knob in backticks; 1210 names nothing and still moves down.
    let body1214 = serde_json::json!({"error": {"code": "1214", "message": "Parameter `thinking` is invalid"}}).to_string();
    assert!(glm_rejected_parameter(400, &body1214, "thinking"));
    let body1210 = serde_json::json!({"error": {"code": "1210", "message": "Invalid API parameter"}}).to_string();
    assert!(glm_rejected_parameter(400, &body1210, "thinking"));
    assert!(!glm_rejected_parameter(422, &body1210, "thinking"), "GLM codes are 400-only");
    assert!(!glm_rejected_parameter(400, &serde_json::json!({"error": {"code": "1301", "message": "x"}}).to_string(), "thinking"));
    assert!(glm_rejected_parameter(400, &serde_json::json!({"error": {"code": "1214", "message": "Parameter `thinking.type` is invalid"}}).to_string(), "thinking"), "sub-path names the knob");
}

#[test]
fn tencentcloud_ladders_follow_hosted_model_families() {
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "hy3")), ["thinking=disabled"]);
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "deepseek-v4-flash")), ["thinking=disabled"]);
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "glm-5.3")), ["effort=low"]);
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "kimi-k2.7-code")), ["plain"]);
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "minimax-m2.7")), ["plain"]);
    assert_eq!(labels(&attempts_for(&TENCENTCLOUD, true, "some-future-model")), ["thinking=disabled", "plain"]);
    // Temperature is per-model: glm clamps to 0..1, non-hy/deepseek/qwen/glm families send none.
    assert!(tencentcloud_sends_temperature("hy3"));
    assert!(tencentcloud_sends_temperature("glm-5.2"));
    assert!(!tencentcloud_sends_temperature("kimi-k3"));
    assert_eq!(tencentcloud_temperature_range("glm-5.2"), Some((0.0, 1.0)));
    assert_eq!(tencentcloud_temperature_range("hy3"), None);
    assert!(tencentcloud_rejected_parameter(400, "request parameter thinking is invalid", "thinking"));
    assert!(tencentcloud_rejected_parameter(422, "request parameter `thinking.type` is invalid", "thinking"));
    assert!(!tencentcloud_rejected_parameter(500, "request parameter thinking is invalid", "thinking"));
}
