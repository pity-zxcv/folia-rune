//! `shared/ai/anthropic.mjs`: Anthropic's native Messages API adapter — per-model-family thinking
//! ladders, request-body construction, the structured-output schema sanitizer, and rejection
//! detection. Different protocol from the OpenAI-compatible matrix in `adapters.rs`; the desktop
//! sender (`electron/ai/anthropicClient.cjs`) is not yet ported — recorded in the migration report.

use serde_json::{Map, Value, json};

use crate::tasks::AiTask;

/// Used only when a caller gives no answer budget at all: Messages requires max_tokens.
pub const FALLBACK_MAX_TOKENS: u64 = 8192;

pub const RECOMMENDED_MODEL: &str = "claude-haiku-5-5";

/// One request shape. `thinking`/`effort` are the two knobs the ladder plays with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicAttempt {
    /// thinking disabled + effort low; accepted by haiku-5-5/opus-5/sonnet-5.
    DisabledLow,
    /// sonnet-5-5 rejects 'disabled'; between_tools thinks only between tool calls (these asks
    /// have none), budgeted as thinking anyway.
    BetweenToolsLow,
    /// Thinking left on (or always on), as little of it as the model does: effort low only.
    Low,
    /// Models that do not think unless asked to: nothing to switch off.
    Quiet,
    /// Nothing sent: the model's own default, which may think.
    ModelDefault,
}

impl AnthropicAttempt {
    pub fn label(self) -> &'static str {
        match self {
            Self::DisabledLow => "thinking=disabled+effort=low",
            Self::BetweenToolsLow => "thinking=between_tools+effort=low",
            Self::Low => "effort=low",
            Self::Quiet => "plain",
            Self::ModelDefault => "thinking=default",
        }
    }

    /// Upstream `reasoningOff`: whether this attempt is budgeted without reasoning room.
    pub fn reasoning_off(self) -> bool {
        matches!(self, Self::DisabledLow | Self::Quiet)
    }

    /// The knobs this attempt sends, for move-down rejection matching.
    pub fn knobs(self) -> &'static [&'static str] {
        match self {
            Self::DisabledLow | Self::BetweenToolsLow => &["thinking", "output_config"],
            Self::Low => &["output_config"],
            Self::Quiet | Self::ModelDefault => &[],
        }
    }

    fn thinking_type(self) -> Option<&'static str> {
        match self {
            Self::DisabledLow => Some("disabled"),
            Self::BetweenToolsLow => Some("between_tools"),
            _ => None,
        }
    }

    fn effort(self) -> Option<&'static str> {
        match self {
            Self::DisabledLow | Self::BetweenToolsLow | Self::Low => Some("low"),
            _ => None,
        }
    }
}

struct Family {
    quiet: &'static [AnthropicAttempt],
    theme: &'static [AnthropicAttempt],
    always_thinks: bool,
}

use AnthropicAttempt as A;

const DISABLED_LOW_QUIET: &[AnthropicAttempt] = &[A::DisabledLow];
const BETWEEN_LOW_QUIET: &[AnthropicAttempt] = &[A::BetweenToolsLow];
const LOW_ONLY: &[AnthropicAttempt] = &[A::Low];
const QUIET_ONLY: &[AnthropicAttempt] = &[A::Quiet];
const UNKNOWN_QUIET: &[AnthropicAttempt] = &[A::DisabledLow, A::Low, A::ModelDefault];
const UNKNOWN_THEME: &[AnthropicAttempt] = &[A::Low, A::ModelDefault];

/// Upstream `FAMILIES` verbatim, keyed by `<family>-<major>[-<minor>]`.
fn family_of_name(name: &str) -> Option<Family> {
    match name {
        "haiku-5-5" | "opus-5" | "sonnet-5" => {
            Some(Family { quiet: DISABLED_LOW_QUIET, theme: LOW_ONLY, always_thinks: false })
        }
        "sonnet-5-5" => {
            Some(Family { quiet: BETWEEN_LOW_QUIET, theme: LOW_ONLY, always_thinks: false })
        }
        "opus-5-5" | "fable-5-1" | "fable-5" | "mythos-5-1" | "mythos-5" => {
            Some(Family { quiet: LOW_ONLY, theme: LOW_ONLY, always_thinks: true })
        }
        "opus-4-8" | "opus-4-7" | "opus-4-6" | "sonnet-4-6" | "opus-4-5" | "sonnet-4-5"
        | "haiku-4-5" | "opus-4-1" | "opus-4-0" | "sonnet-4-0" | "opus-4" | "sonnet-4" => {
            Some(Family { quiet: QUIET_ONLY, theme: QUIET_ONLY, always_thinks: false })
        }
        _ => None,
    }
}

/// `(?:^|[./])claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:$|[-@:])`, lower-cased input.
fn anthropic_family_key(model: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?:^|[./])claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:$|[-@:])").unwrap();
    let lower = model.trim().to_lowercase();
    let caps = re.captures(&lower)?;
    let family = caps.get(1)?.as_str();
    let major = caps.get(2)?.as_str();
    Some(match caps.get(3) {
        Some(minor) => format!("{family}-{major}-{}", minor.as_str()),
        None => format!("{family}-{major}"),
    })
}

/// Upstream `attempts(task, model)`: unknown models walk disabled → low effort → nothing.
pub fn anthropic_attempts(task: AiTask, model: &str) -> &'static [AnthropicAttempt] {
    let family = anthropic_family_key(model).and_then(|key| family_of_name(&key));
    match (task, family) {
        (AiTask::Theme, Some(f)) => f.theme,
        (AiTask::Theme, None) => UNKNOWN_THEME,
        (_, Some(f)) => f.quiet,
        (_, None) => UNKNOWN_QUIET,
    }
}

pub fn anthropic_always_thinks(model: &str) -> bool {
    anthropic_family_key(model)
        .and_then(|key| family_of_name(&key))
        .is_some_and(|f| f.always_thinks)
}

/// Retired, or retiring on 2026-11-30 (sonnet-4-5): the replacement hint, or None.
pub fn anthropic_retired_replacement(model: &str) -> Option<&'static str> {
    let lower = model.trim().to_lowercase();
    let retired = regex::Regex::new(r"^claude-3").unwrap().is_match(&lower)
        || regex::Regex::new(r"^claude-(?:opus|sonnet)-4-(?:0|1)(?:$|-)").unwrap().is_match(&lower)
        || regex::Regex::new(r"^claude-(?:opus|sonnet)-4-\d{8}").unwrap().is_match(&lower)
        || regex::Regex::new(r"^claude-sonnet-4-5").unwrap().is_match(&lower);
    retired.then_some(RECOMMENDED_MODEL)
}

/* ---- the schema sanitizer: keeps only what Anthropic structured outputs support ---- */

fn is_map(value: &Value) -> bool {
    value.is_object()
}

fn is_plain_value(value: &Value) -> bool {
    value.is_null() || value.is_string() || value.is_number() || value.is_boolean()
}

fn schema_error(path: &str, problem: String) -> String {
    format!("Schema at {path} uses {problem}, which Anthropic structured outputs do not support")
}

struct Sanitizer<'a> {
    root: &'a Value,
    followed: std::collections::HashSet<String>,
}

impl<'a> Sanitizer<'a> {
    /// Checks what a $ref points at (walking it once), so a cycle through the definitions is caught.
    fn follow(&mut self, reference: &str, path: &str, visiting: &[String]) -> Result<(), String> {
        let re = regex::Regex::new(r"^#/(\$defs|definitions)/([^/]+)$").unwrap();
        let caps = match re.captures(reference) {
            Some(caps) => caps,
            None => {
                return Err(schema_error(
                    path,
                    if reference == "#" {
                        "a recursive $ref".to_owned()
                    } else {
                        format!("the $ref {reference:?}, which is not into #/$defs or #/definitions")
                    },
                ));
            }
        };
        let id = format!("{}/{}", &caps[1], &caps[2]);
        if visiting.contains(&id) {
            return Err(schema_error(path, format!("a recursive $ref to #/{id}")));
        }
        if self.followed.contains(&id) {
            return Ok(());
        }
        let target = self
            .root
            .get(&caps[1])
            .and_then(|defs| defs.get(&caps[2]))
            .cloned()
            .unwrap_or(Value::Null);
        if !is_map(&target) {
            return Err(schema_error(path, format!("the unresolved $ref {reference:?}")));
        }
        let mut deeper = visiting.to_vec();
        deeper.push(id.clone());
        self.copy(&target, &format!("#/{id}"), &deeper)?;
        self.followed.insert(id);
        Ok(())
    }

    fn copy(&mut self, node: &Value, path: &str, visiting: &[String]) -> Result<Value, String> {
        if !is_map(node) {
            return Ok(node.clone());
        }
        let object = node.as_object().unwrap();
        let mut out = Map::new();
        for (key, value) in object {
            let at = format!("{path}/{key}");
            if matches!(key.as_str(), "type" | "required" | "const" | "default" | "title" | "description") {
                out.insert(key.clone(), value.clone());
            } else if matches!(key.as_str(), "properties" | "$defs" | "definitions") && is_map(value) {
                // A definition is walked as itself, so a $ref back to it is seen as recursive.
                let defines = key != "properties" && path == "#";
                let mut children = Map::new();
                for (name, child) in value.as_object().unwrap() {
                    let mut deeper = visiting.to_vec();
                    if defines {
                        deeper.push(format!("{key}/{name}"));
                    }
                    children.insert(name.clone(), self.copy(child, &format!("{at}/{name}"), &deeper)?);
                }
                out.insert(key.clone(), Value::Object(children));
            } else if matches!(key.as_str(), "anyOf" | "allOf") && value.is_array() {
                if key == "allOf"
                    && value.as_array().unwrap().iter().any(|child| is_map(child) && child.get("$ref").is_some())
                {
                    return Err(schema_error(&at, "allOf with a $ref".to_owned()));
                }
                let mut children = Vec::new();
                for (index, child) in value.as_array().unwrap().iter().enumerate() {
                    children.push(self.copy(child, &format!("{at}/{index}"), visiting)?);
                }
                out.insert(key.clone(), Value::Array(children));
            } else if key == "oneOf" && value.is_array() && !object.contains_key("anyOf") {
                // Not supported; "any of the alternatives" is the closest supported reading.
                let mut children = Vec::new();
                for (index, child) in value.as_array().unwrap().iter().enumerate() {
                    children.push(self.copy(child, &format!("{at}/{index}"), visiting)?);
                }
                out.insert("anyOf".to_owned(), Value::Array(children));
            } else if key == "items" && is_map(value) {
                // A tuple (an array of schemas) is not supported, and is dropped.
                let copied = self.copy(value, &at, visiting)?;
                out.insert("items".to_owned(), copied);
            } else if key == "$ref" && value.is_string() {
                self.follow(value.as_str().unwrap(), path, visiting)?;
                out.insert("$ref".to_owned(), value.clone());
            } else if key == "enum"
                && value.is_array()
                && value.as_array().unwrap().iter().all(is_plain_value)
            {
                out.insert("enum".to_owned(), value.clone());
            } else if key == "format" && value.is_string() {
                const FORMATS: &[&str] =
                    &["date-time", "time", "date", "duration", "email", "hostname", "uri", "ipv4", "ipv6", "uuid"];
                if FORMATS.contains(&value.as_str().unwrap()) {
                    out.insert("format".to_owned(), value.clone());
                }
            } else if key == "pattern" && value.is_string() {
                // Lookarounds, backreferences and word boundaries are not supported in patterns.
                let unsupported = regex::Regex::new(r"\(\?<?[=!]|\\[1-9bB]").unwrap();
                if !unsupported.is_match(value.as_str().unwrap()) {
                    out.insert("pattern".to_owned(), value.clone());
                }
            } else if key == "minItems" && (value == &json!(0) || value == &json!(1)) {
                out.insert("minItems".to_owned(), value.clone());
            }
            // Anything else is dropped; additionalProperties is decided below.
        }
        let is_object = object.get("type") == Some(&json!("object"))
            || object
                .get("type")
                .and_then(Value::as_array)
                .is_some_and(|types| types.iter().any(|t| t == &json!("object")))
            || object.contains_key("properties");
        let additional = object.get("additionalProperties");
        if additional == Some(&json!(false))
            || (is_object && additional.is_none() && object.get("properties").is_some_and(is_map))
        {
            out.insert("additionalProperties".to_owned(), json!(false));
        } else if is_object || additional.is_some() {
            return Err(schema_error(
                path,
                "an object that is not closed (every object needs its properties listed and additionalProperties: false)"
                    .to_owned(),
            ));
        }
        Ok(Value::Object(out))
    }
}

/// `structuredOutputSchema`: the copy structured outputs receive, or an error naming what cannot
/// be loosened. The input is never mutated.
pub fn structured_output_schema(schema: &Value) -> Result<Value, String> {
    if !is_map(schema) {
        return Ok(schema.clone());
    }
    let mut sanitizer = Sanitizer { root: schema, followed: std::collections::HashSet::new() };
    sanitizer.copy(schema, "#", &[])
}

/* ---- request bodies and rejection detection ---- */

/// Messages body for one attempt, upstream `buildBody` verbatim: schema as output_config.format
/// merged with the attempt's effort; the test sends neither system prompt nor schema.
pub fn anthropic_build_body(
    task: AiTask,
    model: &str,
    attempt: AnthropicAttempt,
    system_prompt: &str,
    source_prompt: &str,
    schema: Option<&Value>,
    budget: Option<u64>,
) -> Result<Value, String> {
    let mut body = Map::new();
    body.insert("model".to_owned(), json!(model));
    body.insert("max_tokens".to_owned(), json!(budget.unwrap_or(FALLBACK_MAX_TOKENS)));
    if !system_prompt.is_empty() && task != AiTask::Test {
        body.insert("system".to_owned(), json!(system_prompt));
    }
    body.insert("messages".to_owned(), json!([{ "role": "user", "content": source_prompt }]));
    if let Some(kind) = attempt.thinking_type() {
        body.insert("thinking".to_owned(), json!({ "type": kind }));
    }
    let mut output_config = Map::new();
    if let Some(effort) = attempt.effort() {
        output_config.insert("effort".to_owned(), json!(effort));
    }
    if let Some(schema) = schema.filter(|_| task != AiTask::Test) {
        output_config.insert(
            "format".to_owned(),
            json!({ "type": "json_schema", "schema": structured_output_schema(schema)? }),
        );
    }
    if !output_config.is_empty() {
        body.insert("output_config".to_owned(), Value::Object(output_config));
    }
    Ok(Value::Object(body))
}

/// `{ type, message }` from an Anthropic error body, or the raw text as the message.
pub fn anthropic_error_of(error_body: &str) -> (String, String) {
    if let Ok(parsed) = serde_json::from_str::<Value>(error_body) {
        if let Some(error) = parsed.get("error") {
            if let Some(message) = error.get("message").and_then(Value::as_str) {
                let kind = error.get("type").and_then(Value::as_str).unwrap_or("").to_owned();
                return (kind, message.to_owned());
            }
        }
    }
    (String::new(), error_body.to_owned())
}

/// A 400 invalid_request_error that names this attempt's field: `thinking`, or the effort inside
/// output_config. A complaint about output_config's format is not a reason to move on.
pub fn anthropic_rejected_parameter(status: u16, error_body: &str, knob: &str) -> bool {
    let (kind, message) = anthropic_error_of(error_body);
    if status != 400 || (!kind.is_empty() && kind != "invalid_request_error") {
        return false;
    }
    let lower = message.to_lowercase();
    match knob {
        "thinking" => lower.contains("thinking"),
        "output_config" => {
            lower.contains("effort")
                || (lower.contains("output_config") && !lower.contains("format") && !lower.contains("schema"))
        }
        _ => false,
    }
}

/* ---- the models catalogue ---- */

/// Models-list rows (`json.data`).
pub fn anthropic_models_rows(json: &Value) -> Vec<Value> {
    json.get("data").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// `has_more` continues with after_id = last_id ?? rows.at(-1)?.id.
pub fn anthropic_models_next(json: &Value, rows: &[Value]) -> Option<(String, String)> {
    if json.get("has_more") != Some(&json!(true)) {
        return None;
    }
    let value = json
        .get("last_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| rows.last()?.get("id")?.as_str().map(str::to_owned))?;
    Some(("after_id".to_owned(), value))
}
