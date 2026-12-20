//! Fixture tests for the native-protocol adapters (Anthropic Messages, Gemini generateContent),
//! replicating upstream `test/unit/ai/anthropicAdapter.test.ts` and `geminiAdapter.test.ts`
//! vectors verbatim: per-model request shapes, schema sanitization, move-down rejections,
//! retired hints. The desktop senders (`anthropicClient.cjs`, `sendGemini`) are not yet ported.

use folia_ai::anthropic::{
    AnthropicAttempt as A, anthropic_attempts, anthropic_always_thinks, anthropic_build_body,
    anthropic_models_next, anthropic_models_rows, anthropic_rejected_parameter, anthropic_retired_replacement,
    structured_output_schema,
};
use folia_ai::gemini::{
    DEFAULT_GEMINI_MODEL, GeminiAttempt as G, gemini_attempts, gemini_always_thinks, gemini_build_body,
    gemini_model_kept, gemini_models_next, gemini_models_rows, gemini_rejected_parameter,
    gemini_retired_replacement, generate_content_url,
};
use folia_ai::tasks::{AiTask, budget_for};
use serde_json::{Value, json};

// Upstream CAP table: answer only when thinking is off; answer + REASONING_ALLOWANCE otherwise.
fn cap(task: AiTask, reasoning_off: bool) -> u64 {
    let answer = match task {
        AiTask::Segmentation | AiTask::Theme => 8192,
        AiTask::Test => 512,
    };
    budget_for(task, Some(answer), reasoning_off).unwrap()
}

/* ---------- anthropic request shapes ---------- */

/// (thinking.type or null, effort or null, max_tokens) for every attempt of one model+task,
/// replicating the harness's `shapesOf`.
fn anthropic_shapes(task: AiTask, model: &str) -> Vec<(Value, Value, u64)> {
    anthropic_attempts(task, model)
        .iter()
        .map(|attempt| {
            let budget = cap(task, attempt.reasoning_off());
            let body = anthropic_build_body(task, model, *attempt, "system", "source", None, Some(budget)).unwrap();
            (
                body.get("thinking").and_then(|t| t.get("type")).cloned().unwrap_or(Value::Null),
                body.get("output_config").and_then(|c| c.get("effort")).cloned().unwrap_or(Value::Null),
                body.get("max_tokens").unwrap().as_u64().unwrap(),
            )
        })
        .collect()
}

fn shape(thinking: &str, effort: &str, cap: u64) -> (Value, Value, u64) {
    (json!(thinking), json!(effort), cap)
}

fn shape_no_thinking(effort: &str, cap: u64) -> (Value, Value, u64) {
    (Value::Null, json!(effort), cap)
}

fn shape_plain(cap: u64) -> (Value, Value, u64) {
    (Value::Null, Value::Null, cap)
}

#[test]
fn anthropic_requests_per_model() {
    let seg = cap(AiTask::Segmentation, true);
    let seg_on = cap(AiTask::Segmentation, false);
    let tst = cap(AiTask::Test, true);
    let tst_on = cap(AiTask::Test, false);
    let theme = cap(AiTask::Theme, true);
    let theme_on = cap(AiTask::Theme, false);
    assert_eq!(seg, 8192);
    assert_eq!(seg_on, 8192 + 24576);
    assert_eq!(theme_on, 8192 + 16384);
    assert_eq!(tst_on, 4096);

    // Thinking off at low effort; the theme keeps thinking at low effort.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-haiku-5-5"), [shape("disabled", "low", seg)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-haiku-5-5"), [shape("disabled", "low", tst)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-haiku-5-5"), [shape_no_thinking("low", theme_on)]);
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-5"), [shape("disabled", "low", seg)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-sonnet-5"), [shape("disabled", "low", tst)]);
    // sonnet-5-5 rejects 'disabled': between_tools, budgeted as thinking.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-sonnet-5-5"), [shape("between_tools", "low", seg_on)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-sonnet-5-5"), [shape("between_tools", "low", tst_on)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-sonnet-5-5"), [shape_no_thinking("low", theme_on)]);
    // Thinking always on: effort only.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-5-5"), [shape_no_thinking("low", seg_on)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-fable-5"), [shape_no_thinking("low", tst_on)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-mythos-5-1"), [shape_no_thinking("low", theme_on)]);
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-mythos-5"), [shape_no_thinking("low", seg_on)]);
    // No thinking unless asked for: nothing sent, answer budget only.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-4-8"), [shape_plain(seg)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-opus-4-7"), [shape_plain(theme)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-sonnet-4-6"), [shape_plain(tst)]);
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-haiku-4-5-20251001"), [shape_plain(seg)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-sonnet-4-5"), [shape_plain(theme)]);
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-4-5@20251101"), [shape_plain(seg)]);
    // The retired 4.0/4.1 models take no effort either.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-4-1-20250805"), [shape_plain(seg)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-opus-4-0"), [shape_plain(tst)]);
    assert_eq!(anthropic_shapes(AiTask::Theme, "claude-sonnet-4-0"), [shape_plain(theme)]);
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "claude-opus-4-20250514"), [shape_plain(seg)]);
    assert_eq!(anthropic_shapes(AiTask::Test, "claude-sonnet-4-20250514"), [shape_plain(tst)]);
    // Anything else: off, then low effort, then nothing.
    assert_eq!(
        anthropic_shapes(AiTask::Segmentation, "claude-nova-6"),
        [shape("disabled", "low", seg), shape_no_thinking("low", seg_on), shape_plain(seg_on)]
    );
    assert_eq!(
        anthropic_shapes(AiTask::Theme, "claude-nova-6"),
        [shape_no_thinking("low", theme_on), shape_plain(theme_on)]
    );
    // Matched case-insensitively; a newer minor version is not mistaken for its family.
    assert_eq!(anthropic_shapes(AiTask::Segmentation, "Claude-Haiku-5-5"), [shape("disabled", "low", seg)]);
    assert_eq!(
        anthropic_shapes(AiTask::Theme, "claude-opus-5-6"),
        [shape_no_thinking("low", theme_on), shape_plain(theme_on)]
    );
}

#[test]
fn anthropic_first_bodies_match_upstream_verbatim() {
    let schema = json!({ "type": "object", "properties": { "lines": { "type": "array" } }, "additionalProperties": false });
    let body = anthropic_build_body(
        AiTask::Segmentation,
        "claude-haiku-5-5",
        A::DisabledLow,
        "segmentation system prompt",
        "la la la",
        Some(&schema),
        Some(8192),
    )
    .unwrap();
    assert_eq!(
        body,
        json!({
            "model": "claude-haiku-5-5",
            "max_tokens": 8192,
            "system": "segmentation system prompt",
            "messages": [{ "role": "user", "content": "la la la" }],
            "thinking": { "type": "disabled" },
            "output_config": { "effort": "low", "format": { "type": "json_schema", "schema": schema } },
        })
    );
    // The test sends neither system prompt nor format.
    let test_body =
        anthropic_build_body(AiTask::Test, "claude-opus-4-8", A::Quiet, "system", "hello", Some(&schema), Some(512))
            .unwrap();
    assert_eq!(
        test_body,
        json!({ "model": "claude-opus-4-8", "max_tokens": 512, "messages": [{ "role": "user", "content": "hello" }] })
    );
    let thinking_test =
        anthropic_build_body(AiTask::Test, "claude-opus-5-5", A::Low, "system", "hello", Some(&schema), Some(4096))
            .unwrap();
    assert_eq!(thinking_test.get("output_config"), Some(&json!({ "effort": "low" })));
    // Never a temperature, a forced tool or a stream.
    assert!(!body.to_string().contains("temperature"));
    assert!(body.get("tools").is_none() && body.get("tool_choice").is_none() && body.get("stream").is_none());
}

#[test]
fn anthropic_schema_sanitizer_keeps_only_supported_keywords() {
    let schema = json!({
        "type": "object",
        "properties": {
            "minimum": { "type": "integer", "minimum": 0, "maximum": 9, "multipleOf": 3 },
            "name": { "type": "string", "minLength": 1, "maxLength": 10, "pattern": "^[a-z]+$", "format": "email", "title": "Name", "default": "a" },
            "tags": { "type": "array", "minItems": 1, "maxItems": 4, "uniqueItems": true, "items": { "type": "object", "properties": { "word": { "type": "string" } } } },
            "either": { "anyOf": [{ "type": "object", "properties": {}, "additionalProperties": false }, { "type": "null" }] },
            "kind": { "enum": ["a", "b", null], "description": "plain values" },
        },
        "required": ["minimum"],
        "$defs": { "color": { "type": "object", "minProperties": 1, "properties": { "hex": { "type": "string" } } } },
    });
    let before = schema.to_string();
    assert_eq!(
        structured_output_schema(&schema).unwrap(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "minimum": { "type": "integer" },
                "name": { "type": "string", "pattern": "^[a-z]+$", "format": "email", "title": "Name", "default": "a" },
                "tags": { "type": "array", "minItems": 1, "items": { "type": "object", "additionalProperties": false, "properties": { "word": { "type": "string" } } } },
                "either": { "anyOf": [{ "type": "object", "properties": {}, "additionalProperties": false }, { "type": "null" }] },
                "kind": { "enum": ["a", "b", null], "description": "plain values" },
            },
            "required": ["minimum"],
            "$defs": { "color": { "type": "object", "additionalProperties": false, "properties": { "hex": { "type": "string" } } } },
        })
    );
    assert_eq!(schema.to_string(), before, "the input is never mutated");
}

#[test]
fn anthropic_schema_sanitizer_drops_and_rewrites() {
    let string = json!({ "type": "string" });
    let out = structured_output_schema(&json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "tuple": { "type": "array", "prefixItems": [string.clone()], "items": string.clone(), "minItems": 2, "contains": string.clone() },
            "notX": { "type": "string", "not": { "const": "x" } },
            "conditional": { "type": "string", "if": { "minLength": 1 }, "then": { "minLength": 2 }, "else": {} },
            "lookahead": { "type": "string", "format": "regex", "pattern": "^(?=a)b" },
            "boundary": { "type": "string", "pattern": "\\bword\\b" },
            "choice": { "oneOf": [string.clone(), { "type": "null" }] },
            "complexEnum": { "enum": ["a", { "b": 1 }] },
            "positional": { "type": "array", "items": [string.clone(), string.clone()] },
        },
        "patternProperties": { "^x": string.clone() },
        "propertyNames": { "pattern": "^x" },
        "dependentRequired": { "tuple": ["notX"] },
        "unevaluatedProperties": false,
    }))
    .unwrap();
    assert_eq!(
        out,
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "tuple": { "type": "array", "items": string.clone() },
                "notX": string.clone(),
                "conditional": string.clone(),
                "lookahead": string.clone(),
                "boundary": string.clone(),
                "choice": { "anyOf": [string.clone(), { "type": "null" }] },
                "complexEnum": {},
                "positional": { "type": "array" },
            },
        })
    );
}

#[test]
fn anthropic_schema_sanitizer_follows_local_refs() {
    let schema = json!({
        "type": "object",
        "properties": { "a": { "$ref": "#/$defs/leaf" }, "b": { "$ref": "#/definitions/other" }, "c": { "$ref": "#/$defs/leaf" } },
        "$defs": { "leaf": { "type": "object", "properties": { "x": { "type": "string", "maxLength": 3 } } } },
        "definitions": { "other": { "type": "string" } },
    });
    assert_eq!(
        structured_output_schema(&schema).unwrap(),
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": { "a": { "$ref": "#/$defs/leaf" }, "b": { "$ref": "#/definitions/other" }, "c": { "$ref": "#/$defs/leaf" } },
            "$defs": { "leaf": { "type": "object", "additionalProperties": false, "properties": { "x": { "type": "string" } } } },
            "definitions": { "other": { "type": "string" } },
        })
    );
}

#[test]
fn anthropic_schema_sanitizer_refuses_what_it_cannot_loosen() {
    let cases: Vec<(Value, &str)> = vec![
        (
            json!({ "type": "object", "properties": { "map": { "type": "object", "additionalProperties": { "type": "string" } } } }),
            "#/properties/map",
        ),
        (
            json!({ "type": "object", "properties": { "open": { "type": "object", "properties": { "a": { "type": "string" } }, "additionalProperties": true } } }),
            "#/properties/open",
        ),
        (
            json!({ "type": "object", "properties": { "any": { "type": "object" } } }),
            "#/properties/any",
        ),
        (json!({ "type": "object", "properties": { "self": { "$ref": "#" } } }), "recursive"),
        (
            json!({
                "type": "object", "properties": { "tree": { "$ref": "#/$defs/node" } },
                "$defs": { "node": { "type": "object", "properties": { "child": { "$ref": "#/$defs/node" } } } },
            }),
            "recursive",
        ),
        (
            json!({
                "type": "object", "properties": { "a": { "$ref": "#/$defs/a" } },
                "$defs": {
                    "a": { "type": "object", "properties": { "b": { "$ref": "#/$defs/b" } } },
                    "b": { "type": "object", "properties": { "a": { "$ref": "#/$defs/a" } } },
                },
            }),
            "recursive",
        ),
        (
            json!({ "type": "object", "properties": { "x": { "$ref": "https://example.test/schema.json" } } }),
            "https://example.test/schema.json",
        ),
        (json!({ "type": "object", "properties": { "x": { "$ref": "#/$defs/missing" } } }), "unresolved"),
        (
            json!({ "type": "object", "properties": { "x": { "allOf": [{ "$ref": "#/$defs/s" }] } }, "$defs": { "s": { "type": "string" } } }),
            "allOf",
        ),
    ];
    for (schema, mentions) in cases {
        let error = structured_output_schema(&schema).expect_err("must refuse");
        assert!(error.contains(mentions), "{error} must mention {mentions}");
    }
}

#[test]
fn anthropic_segmentation_schema_passes_through_unchanged() {
    let schema = folia_ai::segmentation_json_schema();
    assert_eq!(structured_output_schema(&schema).unwrap(), schema);
}

#[test]
fn anthropic_move_down_detection() {
    let invalid = |message: &str| {
        json!({ "type": "error", "error": { "type": "invalid_request_error", "message": message } }).to_string()
    };
    // Thinking, then effort, rejected by name.
    assert!(anthropic_rejected_parameter(
        400,
        &invalid("\"thinking.type.disabled\" is not supported for this model."),
        "thinking"
    ));
    assert!(anthropic_rejected_parameter(400, &invalid("This model does not support the effort parameter."), "output_config"));
    assert!(anthropic_rejected_parameter(400, &invalid("output_config: Extra inputs are not permitted"), "output_config"));
    // Stops at anything else.
    assert!(!anthropic_rejected_parameter(
        400,
        &invalid("output_config.format.schema: For 'object' type, 'additionalProperties' must be explicitly set to false"),
        "output_config"
    ));
    assert!(!anthropic_rejected_parameter(400, &invalid("messages: text content blocks must be non-empty"), "thinking"));
    assert!(!anthropic_rejected_parameter(
        401,
        &json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } }).to_string(),
        "thinking"
    ));
    assert!(!anthropic_rejected_parameter(
        404,
        &json!({ "type": "error", "error": { "type": "not_found_error", "message": "model: claude-nova-6" } }).to_string(),
        "thinking"
    ));
    assert!(!anthropic_rejected_parameter(
        429,
        &json!({ "type": "error", "error": { "type": "rate_limit_error", "message": "thinking tokens rate limit" } }).to_string(),
        "thinking"
    ));
}

#[test]
fn anthropic_settings_hints() {
    for model in [
        "claude-3-5-sonnet-20241022",
        "claude-3-7-sonnet-latest",
        "claude-opus-4-1-20250805",
        "claude-opus-4-0",
        "claude-sonnet-4-20250514",
        "claude-sonnet-4-5-20250929",
    ] {
        assert_eq!(anthropic_retired_replacement(model), Some("claude-haiku-5-5"), "{model}");
    }
    for model in ["claude-haiku-5-5", "claude-opus-4-5", "claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"] {
        assert_eq!(anthropic_retired_replacement(model), None, "{model}");
    }
    assert!(anthropic_always_thinks("claude-opus-5-5"));
    assert!(anthropic_always_thinks("claude-fable-5-1"));
    assert!(anthropic_always_thinks("claude-mythos-5"));
    assert!(!anthropic_always_thinks("claude-haiku-5-5"));
    assert!(!anthropic_always_thinks("claude-sonnet-5-5"));
    assert!(!anthropic_always_thinks("claude-opus-4-8"));
    assert!(!anthropic_always_thinks("claude-nova-6"));
}

#[test]
fn anthropic_models_pagination() {
    let page = json!({ "data": [{ "id": "claude-haiku-5-5" }], "has_more": true, "last_id": "claude-haiku-5-5" });
    let rows = anthropic_models_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(anthropic_models_next(&page, &rows), Some(("after_id".to_owned(), "claude-haiku-5-5".to_owned())));
    // Without last_id the cursor falls back to the final row id.
    let no_last = json!({ "data": [{ "id": "a" }, { "id": "b" }], "has_more": true });
    let rows = anthropic_models_rows(&no_last);
    assert_eq!(anthropic_models_next(&no_last, &rows), Some(("after_id".to_owned(), "b".to_owned())));
    let done = json!({ "data": [], "has_more": false });
    assert_eq!(anthropic_models_next(&done, &[]), None);
}

/* ---------- gemini request shapes ---------- */

fn gemini_shapes(task: AiTask, model: &str) -> Vec<(Value, u64)> {
    gemini_attempts(task, model)
        .iter()
        .map(|attempt| {
            let budget = cap(task, attempt.reasoning_off());
            let body = gemini_build_body(task, *attempt, "system", "source", None, Some(budget));
            (
                body.pointer("/generationConfig/thinkingConfig").cloned().unwrap_or(Value::Null),
                body.pointer("/generationConfig/maxOutputTokens").unwrap().as_u64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn gemini_requests_per_model_family() {
    let minimal = json!({ "thinkingLevel": "minimal" });
    let low = json!({ "thinkingLevel": "low" });
    let off = json!({ "thinkingBudget": 0 });
    let seg = cap(AiTask::Segmentation, true);
    let seg_on = cap(AiTask::Segmentation, false);
    let tst = cap(AiTask::Test, true);
    let tst_on = cap(AiTask::Test, false);
    let theme_on = cap(AiTask::Theme, false);

    // The default model: a zero budget for segmentation and the test, low for the theme.
    assert_eq!(gemini_shapes(AiTask::Segmentation, DEFAULT_GEMINI_MODEL), [(off.clone(), seg)]);
    assert_eq!(gemini_shapes(AiTask::Test, DEFAULT_GEMINI_MODEL), [(off.clone(), tst)]);
    assert_eq!(gemini_shapes(AiTask::Theme, DEFAULT_GEMINI_MODEL), [(low.clone(), theme_on)]);
    // Models that only go down to 'minimal'.
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.6-flash"), [(minimal.clone(), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Test, "gemini-3.6-flash"), [(minimal.clone(), tst_on)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-3.6-flash"), [(low.clone(), theme_on)]);
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.5-flash-001"), [(minimal.clone(), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Test, "gemini-3.5-flash-lite"), [(minimal.clone(), tst_on)]);
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.1-flash-lite"), [(minimal.clone(), seg_on)]);
    // Models for which 'minimal' is an error: low for every ask.
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.8-flash"), [(low.clone(), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Test, "gemini-3.8-flash-001"), [(low.clone(), tst_on)]);
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.1-pro-preview"), [(low.clone(), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-4-flash"), [(low.clone(), theme_on)]);
    // Gemini 2.5 speaks budgets; the theme keeps its default thinking.
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-2.5-flash"), [(off.clone(), seg)]);
    assert_eq!(gemini_shapes(AiTask::Test, "gemini-2.5-flash-lite"), [(off.clone(), tst)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-2.5-flash"), [(Value::Null, theme_on)]);
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-2.5-pro"), [(json!({ "thinkingBudget": 128 }), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-2.5-pro"), [(Value::Null, theme_on)]);
    // The aliases keep a step to fall back on.
    assert_eq!(gemini_shapes(AiTask::Segmentation, "gemini-3.5-flash"), [(minimal.clone(), seg_on), (low.clone(), seg_on)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-3.5-flash"), [(low.clone(), theme_on), (Value::Null, theme_on)]);
    assert_eq!(gemini_shapes(AiTask::Test, "gemini-3.7-flash"), [(low.clone(), tst_on), (Value::Null, tst_on)]);
    assert_eq!(gemini_shapes(AiTask::Theme, "gemini-3.7-flash"), [(low.clone(), theme_on), (Value::Null, theme_on)]);
    // Anything else walks down from the lowest level to nothing.
    assert_eq!(
        gemini_shapes(AiTask::Segmentation, "gemini-flash-latest"),
        [(minimal.clone(), seg_on), (low.clone(), seg_on), (Value::Null, seg_on)]
    );
    assert_eq!(
        gemini_shapes(AiTask::Theme, "gemini-flash-latest"),
        [(low.clone(), theme_on), (Value::Null, theme_on)]
    );
    // Matched case-insensitively.
    assert_eq!(gemini_shapes(AiTask::Segmentation, "Gemini-3.6-Flash"), [(minimal.clone(), seg_on)]);
}

#[test]
fn gemini_never_a_level_and_a_budget_together_never_a_temperature() {
    for model in ["gemini-3.6-flash", "gemini-2.5-pro", DEFAULT_GEMINI_MODEL, "gemini-flash-latest"] {
        for task in [AiTask::Segmentation, AiTask::Theme, AiTask::Test] {
            for attempt in gemini_attempts(task, model) {
                let body = gemini_build_body(task, *attempt, "system", "source", None, Some(100));
                let thinking = body.pointer("/generationConfig/thinkingConfig").cloned().unwrap_or(json!({}));
                assert!(
                    !(thinking.get("thinkingLevel").is_some() && thinking.get("thinkingBudget").is_some()),
                    "{model} {task:?}"
                );
                assert!(!body.to_string().contains("temperature"));
            }
        }
    }
}

#[test]
fn gemini_bodies_match_upstream_shape() {
    let schema = json!({ "type": "OBJECT", "properties": {} });
    let body = gemini_build_body(AiTask::Segmentation, G::BudgetOff, "system", "la la la", Some(&schema), Some(8192));
    assert_eq!(
        body,
        json!({
            "systemInstruction": { "parts": [{ "text": "system" }] },
            "contents": [{ "parts": [{ "text": "la la la" }] }],
            "generationConfig": {
                "responseMimeType": "application/json",
                "responseSchema": schema,
                "maxOutputTokens": 8192,
                "thinkingConfig": { "thinkingBudget": 0 },
            },
        })
    );
    // The test sends neither system instruction nor schema nor JSON mode.
    let test = gemini_build_body(AiTask::Test, G::LevelLow, "system", "hello", Some(&schema), Some(512));
    assert_eq!(
        test,
        json!({
            "contents": [{ "parts": [{ "text": "hello" }] }],
            "generationConfig": { "maxOutputTokens": 512, "thinkingConfig": { "thinkingLevel": "low" } },
        })
    );
    // ModelDefault sends no thinkingConfig at all.
    let quiet = gemini_build_body(AiTask::Test, G::ModelDefault, "system", "hello", None, Some(512));
    assert_eq!(quiet.pointer("/generationConfig/thinkingConfig"), None);
    assert_eq!(generate_content_url("gemini-3-flash-preview"),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-3-flash-preview:generateContent");
}

#[test]
fn gemini_move_down_detection() {
    let thinking_rejected = json!({
        "error": { "code": 400, "message": "Thinking level MINIMAL is not supported by this model.", "status": "INVALID_ARGUMENT" }
    })
    .to_string();
    assert!(gemini_rejected_parameter(400, &thinking_rejected, "thinkingConfig"));
    // A plain-text error body is read as well.
    assert!(gemini_rejected_parameter(400, "Budget 0 is invalid. This model only works in thinking mode.", "thinkingConfig"));
    // Stops at a 400 about something else, a 429 that mentions thinking, and 5xx.
    let key_error = json!({ "error": { "code": 400, "message": "API key not valid. Please pass a valid API key." } }).to_string();
    assert!(!gemini_rejected_parameter(400, &key_error, "thinkingConfig"));
    let quota = json!({ "error": { "code": 429, "message": "Quota exceeded for thinking models" } }).to_string();
    assert!(!gemini_rejected_parameter(429, &quota, "thinkingConfig"));
    assert!(!gemini_rejected_parameter(500, "internal", "thinkingConfig"));
    // Only the thinkingConfig knob moves down.
    assert!(!gemini_rejected_parameter(400, &thinking_rejected, "maxOutputTokens"));
}

#[test]
fn gemini_settings_hints() {
    assert_eq!(gemini_retired_replacement("gemini-3-pro-preview"), Some(DEFAULT_GEMINI_MODEL));
    assert_eq!(gemini_retired_replacement("gemini-3.1-flash-lite-preview"), Some(DEFAULT_GEMINI_MODEL));
    assert_eq!(gemini_retired_replacement("gemini-2.0-flash"), Some(DEFAULT_GEMINI_MODEL));
    assert_eq!(gemini_retired_replacement(DEFAULT_GEMINI_MODEL), None);
    assert!(!gemini_always_thinks(DEFAULT_GEMINI_MODEL));
    assert!(gemini_always_thinks("gemini-2.5-pro"), "a floor of 128 still thinks");
    assert!(gemini_always_thinks("gemini-3.6-flash"), "minimal is not off");
    assert!(!gemini_always_thinks("gemini-flash-latest"), "unlisted models are not claimed");
    // gemini-2.5-pro's theme keeps default thinking; its quiet starts at the floor.
    assert_eq!(gemini_attempts(AiTask::Segmentation, "gemini-2.5-pro")[0], G::BudgetFloor);
}

#[test]
fn gemini_models_catalogue_filters() {
    let kept = json!({ "name": "gemini-3.6-flash", "supportedGenerationMethods": ["generateContent"] });
    assert!(gemini_model_kept(&kept));
    for bad in [
        json!({ "name": "gemini-2.5-flash-tts", "supportedGenerationMethods": ["generateContent"] }),
        json!({ "name": "gemini-image-preview", "supportedGenerationMethods": ["generateContent"] }),
        json!({ "name": "gemini-embedding-001", "supportedGenerationMethods": ["generateContent"] }),
        json!({ "name": "gemma-3-27b", "supportedGenerationMethods": ["generateContent"] }),
        json!({ "name": "gemini-3.6-flash", "supportedGenerationMethods": ["countTokens"] }),
    ] {
        assert!(!gemini_model_kept(&bad), "{bad}");
    }
    let page = json!({ "models": [kept], "nextPageToken": "tok123" });
    assert_eq!(gemini_models_rows(&page).len(), 1);
    assert_eq!(gemini_models_next(&page), Some(("pageToken".to_owned(), "tok123".to_owned())));
    assert_eq!(gemini_models_next(&json!({ "models": [] })), None);
}
