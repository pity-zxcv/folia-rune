//! `shared/ai/gemini.mjs`: Google Gemini's native generateContent adapter — per-model-family
//! thinkingConfig ladders, request-body construction, rejection detection. Different protocol
//! from the OpenAI-compatible matrix in `adapters.rs`; Gemini is chosen by the AI_PROVIDER
//! setting, never inferred from OPENAI_API_URL, so it claims no host. The desktop sender
//! (`sendGemini` in `electron/aiTextClient.cjs`) is not yet ported — recorded in the migration
//! report.

use serde_json::{Map, Value, json};

use crate::tasks::AiTask;

pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3-flash-preview";

pub const API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

/// The generateContent address for `model` (already validated by the caller).
pub fn generate_content_url(model: &str) -> String {
    format!("{API_BASE}/models/{model}:generateContent")
}

/// The content of one attempt's thinkingConfig; empty means nothing is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiAttempt {
    /// A zero budget switches thinking off on the models that allow it (measured 9.0s down to
    /// 1.6s for identical output on gemini-3-flash-preview).
    BudgetOff,
    /// gemini-2.5-pro cannot stop thinking; 128 is the smallest budget it takes.
    BudgetFloor,
    /// "Close to no thinking", but the model may still think — budgeted with reasoning room.
    LevelMinimal,
    LevelLow,
    /// Nothing sent: the model thinks as much as it does by default.
    ModelDefault,
}

impl GeminiAttempt {
    pub fn label(self) -> &'static str {
        match self {
            Self::BudgetOff => "thinkingBudget=0",
            Self::BudgetFloor => "thinkingBudget=128",
            Self::LevelMinimal => "thinkingLevel=minimal",
            Self::LevelLow => "thinkingLevel=low",
            Self::ModelDefault => "thinking=default",
        }
    }

    pub fn reasoning_off(self) -> bool {
        matches!(self, Self::BudgetOff)
    }

    /// `thinkingConfig` when anything is sent; `[]` when the attempt sends none.
    pub fn knobs(self) -> &'static [&'static str] {
        match self {
            Self::ModelDefault => &[],
            _ => &["thinkingConfig"],
        }
    }

    fn config(self) -> Option<Value> {
        match self {
            Self::BudgetOff => Some(json!({ "thinkingBudget": 0 })),
            Self::BudgetFloor => Some(json!({ "thinkingBudget": 128 })),
            Self::LevelMinimal => Some(json!({ "thinkingLevel": "minimal" })),
            Self::LevelLow => Some(json!({ "thinkingLevel": "low" })),
            Self::ModelDefault => None,
        }
    }
}

use GeminiAttempt as G;

struct GeminiFamily {
    quiet: &'static [GeminiAttempt],
    theme: &'static [GeminiAttempt],
}

/// Upstream `FAMILIES`, matched in order on the lower-cased model name; the first match wins.
/// Aliases keep one more step to fall back on, should they come to point elsewhere.
fn gemini_family(model: &str) -> Option<GeminiFamily> {
    let name = model.trim().to_lowercase();
    let is = |pattern: &str| regex::Regex::new(pattern).unwrap().is_match(&name);
    if is(r"^gemini-3\.5-flash$") {
        // Today 3.5-flash takes minimal and 3.7-flash only low; each keeps a fallback step.
        Some(GeminiFamily {
            quiet: &[G::LevelMinimal, G::LevelLow],
            theme: &[G::LevelLow, G::ModelDefault],
        })
    } else if is(r"^gemini-3\.7-flash$") {
        Some(GeminiFamily {
            quiet: &[G::LevelLow, G::ModelDefault],
            theme: &[G::LevelLow, G::ModelDefault],
        })
    } else if is(r"^gemini-3-flash-preview") {
        // The default model. Theme: thinkingLevel low (Gemini 3 speaks levels).
        Some(GeminiFamily { quiet: &[G::BudgetOff], theme: &[G::LevelLow] })
    } else if is(r"^gemini-(?:3\.6-flash|3\.5-flash|3\.1-flash-lite)") {
        Some(GeminiFamily { quiet: &[G::LevelMinimal], theme: &[G::LevelLow] })
    } else if is(r"^gemini-(?:3\.8-flash|3\.7-flash|3\.1-pro|4-)") {
        // 'minimal' is an error on these; 'low' is their floor.
        Some(GeminiFamily { quiet: &[G::LevelLow], theme: &[G::LevelLow] })
    } else if is(r"^gemini-2\.5-flash") {
        // Gemini 2.5 speaks budgets only. The theme keeps their default thinking.
        Some(GeminiFamily { quiet: &[G::BudgetOff], theme: &[G::ModelDefault] })
    } else if is(r"^gemini-2\.5-pro") {
        Some(GeminiFamily { quiet: &[G::BudgetFloor], theme: &[G::ModelDefault] })
    } else {
        None
    }
}

const UNKNOWN_QUIET: &[GeminiAttempt] = &[G::LevelMinimal, G::LevelLow, G::ModelDefault];
const UNKNOWN_THEME: &[GeminiAttempt] = &[G::LevelLow, G::ModelDefault];

/// Upstream `attempts(task, model)`: unknown models walk from the lowest level to nothing.
pub fn gemini_attempts(task: AiTask, model: &str) -> &'static [GeminiAttempt] {
    match (task, gemini_family(model)) {
        (AiTask::Theme, Some(f)) => f.theme,
        (AiTask::Theme, None) => UNKNOWN_THEME,
        (_, Some(f)) => f.quiet,
        (_, None) => UNKNOWN_QUIET,
    }
}

/// A listed model whose segmentation request cannot switch thinking off.
pub fn gemini_always_thinks(model: &str) -> bool {
    gemini_family(model).is_some_and(|f| !f.quiet[0].reasoning_off())
}

/// Shut down or being shut down: the replacement hint, or None.
pub fn gemini_retired_replacement(model: &str) -> Option<&'static str> {
    let lower = model.trim().to_lowercase();
    let retired = regex::Regex::new(r"^gemini-3-pro-preview").unwrap().is_match(&lower)
        || regex::Regex::new(r"^gemini-3\.1-flash-lite-preview").unwrap().is_match(&lower)
        || regex::Regex::new(r"^gemini-2\.0-flash").unwrap().is_match(&lower);
    retired.then_some(DEFAULT_GEMINI_MODEL)
}

/// generateContent body for one attempt, upstream `buildBody` verbatim: `thinkingConfig` sent
/// only when the attempt carries one; `geminiSchema` is in Gemini's own uppercase dialect. The
/// cap counts thinking tokens too.
pub fn gemini_build_body(
    task: AiTask,
    attempt: GeminiAttempt,
    system_prompt: &str,
    source_prompt: &str,
    gemini_schema: Option<&Value>,
    budget: Option<u64>,
) -> Value {
    let contents = json!([{ "parts": [{ "text": source_prompt }] }]);
    let mut generation = Map::new();
    if task != AiTask::Test {
        generation.insert("responseMimeType".to_owned(), json!("application/json"));
        if let Some(schema) = gemini_schema {
            generation.insert("responseSchema".to_owned(), schema.clone());
        }
    }
    if let Some(limit) = budget {
        generation.insert("maxOutputTokens".to_owned(), json!(limit));
    }
    if let Some(config) = attempt.config() {
        generation.insert("thinkingConfig".to_owned(), config);
    }
    let mut body = Map::new();
    if task != AiTask::Test {
        body.insert("systemInstruction".to_owned(), json!({ "parts": [{ "text": system_prompt }] }));
    }
    body.insert("contents".to_owned(), contents);
    body.insert("generationConfig".to_owned(), Value::Object(generation));
    Value::Object(body)
}

/// The message of a Gemini error body (`{ error: { message } }`), or the raw text.
pub fn gemini_error_message(error_body: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<Value>(error_body) {
        if let Some(message) = parsed
            .get("error")
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
        {
            return message.to_owned();
        }
    }
    error_body.to_owned()
}

/// Gemini names no parameter in its errors; a 400 whose message talks about thinking is about the
/// thinkingConfig this attempt sent.
pub fn gemini_rejected_parameter(status: u16, error_body: &str, knob: &str) -> bool {
    status == 400 && knob == "thinkingConfig" && gemini_error_message(error_body).to_lowercase().contains("thinking")
}

/* ---- the models catalogue ---- */

/// `keep` verbatim: answers generateContent, an id of word characters, a Gemini model (Gemma
/// takes neither system instructions nor JSON mode), and not a speech/image/live/embedding/aqa id.
pub fn gemini_model_kept(row: &Value) -> bool {
    let id = row.get("name").and_then(Value::as_str).unwrap_or("");
    let methods = row.get("supportedGenerationMethods").and_then(Value::as_array);
    methods.is_some_and(|list| list.iter().any(|m| m == &json!("generateContent")))
        && regex::Regex::new(r"^[\w.-]+$").unwrap().is_match(id)
        && regex::Regex::new(r"(?i)^gemini-").unwrap().is_match(id)
        && !regex::Regex::new(r"(?i)tts|image|live|embedding|aqa|native-audio").unwrap().is_match(id)
}

/// Models-list rows (`json.models`).
pub fn gemini_models_rows(json: &Value) -> Vec<Value> {
    json.get("models").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// nextPageToken continues the list with pageToken.
pub fn gemini_models_next(json: &Value) -> Option<(String, String)> {
    json.get("nextPageToken")
        .and_then(Value::as_str)
        .map(|token| ("pageToken".to_owned(), token.to_owned()))
}
