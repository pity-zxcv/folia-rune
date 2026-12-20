//! AI core fixtures replicating upstream `test/unit/ai/attemptRunner.test.ts` and
//! `test/unit/lyrics/lyricSegmentationPrompt.test.ts` vectors: the attempt ladder's move-on rules,
//! the rejected-parameter detector's wordings, token budgets, and the segmentation parser's
//! realignment semantics. No network — `send` is scripted.
#![allow(clippy::unwrap_used)]

use folia_ai::attempts::{self, Attempt, SendResult};
use folia_ai::segmentation as seg;
use folia_ai::tasks::{self, AiTask};
use serde_json::json;

/* ---- aiTasks.mjs ---- */

#[test]
fn budget_adds_reasoning_room_unless_off() {
    assert_eq!(tasks::budget_for(AiTask::Segmentation, Some(8192), true), Some(8192));
    assert_eq!(tasks::budget_for(AiTask::Segmentation, Some(8192), false), Some(8192 + 24576));
    assert_eq!(tasks::budget_for(AiTask::Theme, Some(8192), false), Some(8192 + 16384));
    assert_eq!(tasks::budget_for(AiTask::Test, Some(512), false), Some(512 + 3584));
    // Falsy answer tokens send no cap at all.
    assert_eq!(tasks::budget_for(AiTask::Theme, None, false), None);
    assert_eq!(tasks::budget_for(AiTask::Theme, Some(0), false), None);
}

/* ---- attemptRunner.mjs ---- */

fn attempts_ladder() -> Vec<Attempt> {
    vec![
        Attempt { label: "effort=none".into(), reasoning_off: true, knobs: vec!["reasoning_effort".into()] },
        Attempt { label: "thinking=disabled".into(), reasoning_off: true, knobs: vec!["thinking".into()] },
        Attempt { label: "plain".into(), reasoning_off: false, knobs: vec![] },
    ]
}

struct ScriptedWalk {
    sent: Vec<String>,
    logged: Vec<String>,
    outcome: attempts::WalkOutcome,
}

fn walk(replies: &[SendResult]) -> ScriptedWalk {
    let mut sent = Vec::new();
    let mut logged = Vec::new();
    let outcome = attempts::walk_attempts(
        "fake",
        "segmentation",
        "https://endpoint.test/v1",
        "m",
        &attempts_ladder(),
        |attempt, _| {
            sent.push(attempt.label.clone());
            replies[usize::min(sent.len() - 1, replies.len() - 1)].clone()
        },
        None,
        attempts::rejects_compatible_parameter,
        |line| logged.push(line.to_owned()),
    )
    .unwrap();
    ScriptedWalk { sent, logged, outcome }
}

fn ok(content: &str) -> SendResult {
    SendResult { ok: true, status: Some(200), content: Some(content.to_owned()), ..Default::default() }
}

fn fail(status: u16, body: &serde_json::Value) -> SendResult {
    SendResult {
        ok: false,
        status: Some(status),
        error_body: Some(body.to_string()),
        error_text: Some(format!("OpenAI compatible API error ({status}): …")),
        ..Default::default()
    }
}

fn fail_text(status: u16, text: &str) -> SendResult {
    SendResult {
        ok: false,
        status: Some(status),
        error_body: Some(text.to_owned()),
        error_text: Some(format!("OpenAI compatible API error ({status}): …")),
        ..Default::default()
    }
}

#[test]
fn moves_on_when_the_rejection_names_the_knob() {
    // The upstream vector set: error.param in the raw body.
    for rejection in [
        fail(400, &json!({ "error": { "message": "Bad request", "param": "reasoning_effort", "code": "invalid_value" } })),
        fail(400, &json!({ "error": { "message": "Unsupported value: 'reasoning_effort' does not support 'none' with this model.", "param": null } })),
        fail_text(400, "Unrecognized request argument supplied: reasoning_effort"),
        fail(400, &json!({ "error": { "code": "1214", "message": "Parameter `reasoning_effort` is invalid" } })),
        fail(422, &json!({ "detail": [{ "type": "extra_forbidden", "loc": ["body", "reasoning_effort"], "msg": "Extra inputs are not permitted" }] })),
    ] {
        let run = walk(&[rejection, ok("{}")]);
        assert_eq!(run.sent, ["effort=none", "thinking=disabled"], "rejection should move down");
        assert_eq!(run.logged, ["[ai] effort=none rejected by the endpoint, trying the next option"]);
        assert_eq!(run.outcome.index, 1);
    }
}

#[test]
fn moves_on_when_reasoning_ate_the_budget() {
    let run = walk(&[SendResult { ok: true, status: Some(200), content: Some(String::new()), exhausted: true, ..Default::default() }, ok("{}")]);
    assert_eq!(run.sent, ["effort=none", "thinking=disabled"]);
    assert_eq!(run.logged, ["[ai] effort=none did not stop the model reasoning, trying the next option"]);
}

#[test]
fn empty_content_is_not_a_success_even_without_exhaustion() {
    // An empty answer that reasoning does not explain ends the walk right there.
    let run = walk(&[SendResult { ok: true, status: Some(200), content: Some(String::new()), exhausted: false, ..Default::default() }]);
    assert_eq!(run.sent, ["effort=none"]);
}

#[test]
fn never_moves_on_for_other_statuses_even_when_the_body_names_the_knob() {
    for status in [401u16, 403, 404, 429, 500, 503] {
        let reply = fail(status, &json!({ "error": { "message": "Unsupported parameter", "param": "reasoning_effort" } }));
        let run = walk(&[reply]);
        assert_eq!(run.sent, ["effort=none"], "HTTP {status} must not move down");
        assert_eq!(run.outcome.index, 0);
    }
}

#[test]
fn a_400_naming_no_parameter_or_another_one_stays() {
    let run = walk(&[fail(400, &json!({ "error": { "message": "Your request was malformed." } }))]);
    assert_eq!(run.sent, ["effort=none"]);
    let run = walk(&[fail(400, &json!({ "error": { "message": "Bad", "param": "temperature", "code": "invalid_value" } }))]);
    assert_eq!(run.sent, ["effort=none"]);
}

#[test]
fn past_the_last_attempt_the_failure_comes_back_as_it_came() {
    let rejection = fail(400, &json!({ "error": { "message": "Bad request", "param": "reasoning_effort", "code": "invalid_value" } }));
    let thinking_rejection = fail(400, &json!({ "error": { "message": "Bad request", "param": "thinking", "code": "invalid_value" } }));
    let last = fail(400, &json!({ "error": { "message": "still bad" } }));
    let run = walk(&[rejection, thinking_rejection, last.clone()]);
    assert_eq!(run.sent, ["effort=none", "thinking=disabled", "plain"]);
    assert_eq!(run.outcome.index, 2);
    assert_eq!(run.outcome.result, last);
}

#[test]
fn the_learned_attempt_is_the_first_one_tried_next_time() {
    attempts::reset_learned_attempts();
    let cache = attempts::process_cache();
    cache.lock().unwrap().clear();
    let key = attempts::attempt_cache_key("fake", "segmentation", "https://endpoint.test/v1", "m");
    {
        let mut sent = Vec::new();
        attempts::walk_attempts(
            "fake",
            "segmentation",
            "https://endpoint.test/v1",
            "m",
            &attempts_ladder(),
            |attempt, _| {
                sent.push(attempt.label.clone());
                if sent.len() == 1 {
                    fail(400, &json!({ "error": { "message": "Bad", "param": "reasoning_effort", "code": "invalid_value" } }))
                } else {
                    ok("{}")
                }
            },
            Some(cache),
            attempts::rejects_compatible_parameter,
            |_| {},
        )
        .unwrap();
        assert_eq!(cache.lock().unwrap().get(&key).copied(), Some(1), "the working attempt is remembered");
    }
    // Next time it starts there — no probing again.
    let mut sent = Vec::new();
    attempts::walk_attempts(
        "fake",
        "segmentation",
        "https://endpoint.test/v1",
        "m",
        &attempts_ladder(),
        |attempt, _| {
            sent.push(attempt.label.clone());
            ok("{}")
        },
        Some(cache),
        attempts::rejects_compatible_parameter,
        |_| {},
    )
    .unwrap();
    assert_eq!(sent, ["thinking=disabled"]);
    cache.lock().unwrap().clear();
}

/* ---- segmentation: prompts, schemas, parser ---- */

#[test]
fn source_prompt_numbers_every_line() {
    let lines = vec!["我想要说的话".to_owned(), "Hello, world".to_owned(), "世界。".to_owned()];
    let prompt = seg::build_segmentation_source_prompt(&lines);
    assert!(prompt.contains("Segment these 3 lyric lines."));
    assert!(prompt.contains("1. 我想要说的话"));
    assert!(prompt.contains("3. 世界。"));
}

#[test]
fn schemas_and_constants_are_upstream_verbatim() {
    assert_eq!(seg::SEGMENTATION_DELIMITER, "/");
    assert_eq!(seg::SEGMENTATION_SCHEMA_NAME, "lyric_word_segmentation");
    assert_eq!(seg::SEGMENTATION_MAX_OUTPUT_TOKENS, 8192);
    assert_eq!(seg::segmentation_json_schema()["additionalProperties"], json!(false));
    assert_eq!(seg::segmentation_json_schema()["required"], json!(["lines"]));
    // Gemini's dialect: uppercase, no additionalProperties, thinking off.
    let gemini = seg::segmentation_gemini_schema();
    assert_eq!(gemini["type"], "OBJECT");
    assert!(gemini.get("additionalProperties").is_none());
    assert_eq!(seg::segmentation_gemini_generation_config()["thinkingConfig"]["thinkingBudget"], json!(0));
    // The suppression ladder ends with the bare request, so it always terminates.
    let ladder = seg::reasoning_suppression_attempts();
    assert_eq!(ladder.len(), 3);
    assert_eq!(ladder[0]["params"]["reasoning_effort"], "none");
    assert_eq!(ladder[2]["params"], json!({}));
    // The system prompt carries the load-bearing Japanese rule and rule 8.
    let prompt = seg::segmentation_system_prompt();
    assert!(prompt.contains("5. Japanese specifically"));
    assert!(prompt.contains("見えない"));
    assert!(prompt.contains("8. The \"N. \" prefix"));
}

fn parse_lines() -> Vec<String> {
    vec!["我想要说的话".to_owned(), "Hello, world".to_owned(), "世界。".to_owned()]
}

fn parse(raw: &str, lines: &[String]) -> Result<seg::ParsedSegmentation, String> {
    seg::parse_segmentation_response(raw, lines)
}

#[test]
fn parses_the_documented_object_shape() {
    let raw = json!({ "lines": [["我", "想要", "说", "的话"], ["Hello, ", "world"], ["世界。"]] }).to_string();
    let parsed = parse(&raw, &parse_lines()).unwrap();
    assert_eq!(parsed.boundaries[0].as_ref().unwrap(), &["我", "想要", "说", "的话"]);
    assert_eq!(parsed.boundaries[1].as_ref().unwrap(), &["Hello, ", "world"]);
    assert_eq!(parsed.boundaries[2].as_ref().unwrap(), &["世界。"]);
}

#[test]
fn accepts_a_bare_array_and_strips_a_code_fence() {
    let lines = parse_lines();
    assert_eq!(parse("[[\"我想要说的话\"],[\"Hello, world\"],[\"世界。\"]]", &lines).unwrap().boundaries.len(), 3);
    let fenced = "```json\n{\"lines\":[[\"我想要说的话\"],[\"Hello, world\"],[\"世界。\"]]}\n```";
    assert_eq!(parse(fenced, &lines).unwrap().boundaries.len(), 3);
}

#[test]
fn rejects_a_response_that_drops_a_line() {
    let error = parse("{\"lines\":[[\"我想要说的话\"]]}", &parse_lines()).unwrap_err();
    assert_eq!(error, "Segmentation response had 1 lines, expected 3");
}

#[test]
fn realigns_whitespace_the_model_normalised() {
    // Every one of these is a real thing models do to a line on the way back.
    let cases: [(&str, [&str; 2]); 4] = [
        ("Hello, world ", ["Hello,", "world"]),   // trailing space dropped
        ("Hello,  world", ["Hello,", "world"]),   // double space collapsed
        ("我　想要", ["我", "想要"]),                // full-width space folded away
        (" Hello world", ["Hello", "world"]),     // leading space dropped
    ];
    for (line, boundaries) in cases {
        let raw = json!({ "lines": [boundaries] }).to_string();
        let parsed = parse(&raw, &[line.to_owned()]).unwrap();
        let result = parsed.boundaries[0].as_ref().unwrap();
        assert_eq!(result.concat(), line, "{line:?} must be reproduced exactly");
        assert_eq!(result.len(), boundaries.len());
    }
}

#[test]
fn refuses_lines_whose_non_whitespace_content_changed() {
    let refuse = |line: &str, boundaries: Vec<&str>| {
        let raw = json!({ "lines": [boundaries, ["ok"]] }).to_string();
        let parsed = parse(&raw, &[line.to_owned(), "ok".to_owned()]).unwrap();
        assert!(parsed.boundaries[0].is_none(), "{boundaries:?} must be refused");
        assert_eq!(parsed.boundaries[1].as_ref().unwrap(), &["ok"]);
        assert_eq!(parsed.rejections.len(), 1);
    };
    refuse("我想要说", vec!["我", "想说"]);          // rewritten
    refuse("我想要说", vec!["我", "想要"]);          // dropped
    refuse("我想要说", vec!["我", "想要说", "了"]);   // added
    refuse("世界。", vec!["世界", "."]);            // punctuation substituted
}

#[test]
fn keeps_good_lines_when_one_is_mangled() {
    let raw = json!({ "lines": [["我", "想要", "说", "的话"], ["WRONG"], ["世界。"]] }).to_string();
    let parsed = parse(&raw, &parse_lines()).unwrap();
    assert_eq!(parsed.boundaries[0].as_ref().unwrap(), &["我", "想要", "说", "的话"]);
    assert!(parsed.boundaries[1].is_none());
    assert_eq!(parsed.boundaries[2].as_ref().unwrap(), &["世界。"]);
    assert_eq!(parsed.rejections.len(), 1);
}

#[test]
fn throws_when_nothing_is_usable() {
    let raw = json!({ "lines": [["WRONG"], ["ALSO WRONG"], ["世界"]]}).to_string();
    let error = parse(&raw, &parse_lines()).unwrap_err();
    assert!(error.starts_with("Segmentation reproduced none of the lines. First problem:"), "{error}");
}

#[test]
fn structural_failures_throw() {
    assert_eq!(parse("", &parse_lines()).unwrap_err(), "Empty segmentation response");
    assert!(parse("not json", &parse_lines()).unwrap_err().starts_with("Segmentation response was not valid JSON:"));
    assert_eq!(parse("{\"nope\":1}", &parse_lines()).unwrap_err(), "Segmentation response had no \"lines\" array");
}
