//! The OpenAI-compatible provider adapter matrix, ported from upstream `shared/ai/` (deepseek,
//! qwen, kimi, mimo, custom; glm/tencentcloud/anthropic/gemini remain — recorded in the migration
//! report). An adapter is declarative: hosts it claims, endpoints, models, temperature range, token
//! field, response format, and the reasoning-attempt ladder per model. The attempt runner
//! (`crate::attempts`) walks the ladder; this module only decides the shapes.

use crate::attempts::Attempt;

#[derive(Debug, Clone, PartialEq)]
pub struct Adapter {
    pub id: &'static str,
    /// Exact hosts this provider claims.
    pub hosts: &'static [&'static str],
    /// Host suffixes (`.deepseek.com` claims `api.deepseek.com` subdomains).
    pub host_suffixes: &'static [&'static str],
    pub endpoints: &'static [(&'static str, &'static str)],
    pub default_model: &'static str,
    /// None: never sent — the models sample at fixed values (Kimi).
    pub temperature: Option<(f64, f64)>,
    pub token_field: &'static str,
    /// Finish reasons besides `length` that mean the answer stopped short (MiMo).
    pub truncation_reasons: &'static [&'static str],
}

fn attempt(label: &str, reasoning_off: bool, knobs: &[&str]) -> Attempt {
    Attempt { label: label.to_owned(), reasoning_off, knobs: knobs.iter().map(|k| (*k).to_owned()).collect() }
}

pub const DEEPSEEK: Adapter = Adapter {
    id: "deepseek",
    hosts: &["api.deepseek.com"],
    host_suffixes: &[".deepseek.com"],
    endpoints: &[("default", "https://api.deepseek.com")],
    default_model: "deepseek-flash",
    temperature: Some((0.0, 2.0)),
    token_field: "max_tokens",
    truncation_reasons: &[],
};

pub const QWEN: Adapter = Adapter {
    id: "qwen",
    hosts: &[
        "dashscope.aliyuncs.com",
        "dashscope-intl.aliyuncs.com",
        "dashscope-us.aliyuncs.com",
        "cn-hongkong.dashscope.aliyuncs.com",
    ],
    host_suffixes: &[".maas.aliyuncs.com"],
    endpoints: &[
        ("cn", "https://dashscope.aliyuncs.com/compatible-mode/v1"),
        ("intl", "https://dashscope-intl.aliyuncs.com/compatible-mode/v1"),
        ("us", "https://dashscope-us.aliyuncs.com/compatible-mode/v1"),
    ],
    default_model: "qwen3.8-max",
    temperature: Some((0.0, 2.0)),
    token_field: "max_tokens",
    truncation_reasons: &[],
};

pub const KIMI: Adapter = Adapter {
    id: "kimi",
    hosts: &["api.moonshot.cn", "api.moonshot.ai"],
    host_suffixes: &[],
    endpoints: &[("cn", "https://api.moonshot.cn/v1"), ("global", "https://api.moonshot.ai/v1")],
    default_model: "kimi-k2.6",
    // Never sent: the models on sale sample at fixed values, and any other value errors.
    temperature: None,
    token_field: "max_completion_tokens",
    truncation_reasons: &[],
};

pub const MIMO: Adapter = Adapter {
    id: "mimo",
    hosts: &[],
    host_suffixes: &[".xiaomimimo.com"],
    endpoints: &[("default", "https://api.xiaomimimo.com/v1")],
    default_model: "mimo-v2.6-flash",
    temperature: Some((0.0, 1.5)),
    token_field: "max_completion_tokens",
    truncation_reasons: &["repetition_truncation"],
};

pub const CUSTOM: Adapter = Adapter {
    id: "custom",
    hosts: &[],
    host_suffixes: &[],
    endpoints: &[("default", "")],
    default_model: "gpt-5.2",
    temperature: Some((0.0, 2.0)),
    token_field: "max_tokens",
    truncation_reasons: &[],
};

pub const ADAPTERS: &[Adapter] = &[DEEPSEEK, QWEN, KIMI, MIMO, GLM, TENCENTCLOUD, CUSTOM];

/// Which provider a host belongs to; `custom` claims nothing — inference falls back to it.
pub fn adapter_for_host(host: &str) -> Option<&'static Adapter> {
    let host = host.to_ascii_lowercase();
    ADAPTERS.iter().find(|adapter| {
        adapter.hosts.iter().any(|claimed| *claimed == host)
            || adapter.host_suffixes.iter().any(|suffix| host.ends_with(suffix))
    })
}

/* ---- reasoning ladders per model, upstream's exact decision trees ---- */

fn thinking_disabled() -> Attempt {
    attempt("thinking=disabled", true, &["thinking"])
}

fn plain(reasoning_off: bool) -> Attempt {
    attempt("plain", reasoning_off, &[])
}

/// DeepSeek: both documented switches together first (measured 52s down to 1s on deepseek-v4-flash);
/// either rejected by name moves to the thinking switch alone; the last sends neither.
pub fn deepseek_attempts() -> Vec<Attempt> {
    vec![
        attempt("thinking=disabled+reasoning_effort=none", true, &["reasoning_effort", "thinking"]),
        thinking_disabled(),
        plain(false),
    ]
}

/// Kimi, per model: k2.6 switches off, k3 takes levels only, k2.7-code always thinks; anything else
/// walks switch -> low level -> nothing. Neither k3 nor k2.6 is sent the other's parameter, since
/// what they do with it is not documented.
pub fn kimi_attempts(model: &str) -> Vec<Attempt> {
    let name = model.trim().to_lowercase();
    if regex::Regex::new(r"^kimi-k2\.6(?:-|$)").unwrap().is_match(&name) {
        return vec![thinking_disabled()];
    }
    if regex::Regex::new(r"^kimi-k3(?:-|$)").unwrap().is_match(&name) {
        return vec![attempt("reasoning_effort=low", false, &["reasoning_effort"])];
    }
    if regex::Regex::new(r"^kimi-k2\.7-code(?:-|$)").unwrap().is_match(&name) {
        return vec![plain(false)];
    }
    vec![thinking_disabled(), attempt("reasoning_effort=low", false, &["reasoning_effort"]), plain(false)]
}

pub fn kimi_always_thinks(model: &str) -> bool {
    let name = model.trim().to_lowercase();
    regex::Regex::new(r"^kimi-k3(?:-|$)").unwrap().is_match(&name) || regex::Regex::new(r"^kimi-k2\.7-code(?:-|$)").unwrap().is_match(&name)
}

/// MiMo: the v2.6 models take `thinking: disabled`; anything else starts with the switch and falls
/// back to sending nothing.
pub fn mimo_attempts(model: &str) -> Vec<Attempt> {
    let name = model.trim().to_lowercase();
    if regex::Regex::new(r"^mimo-v2\.6-").unwrap().is_match(&name) {
        vec![thinking_disabled()]
    } else {
        vec![thinking_disabled(), plain(false)]
    }
}

/// Qwen, per model family: thinking-only models are turned down instead of off, qwen-max does not
/// think at all, the hybrids take `enable_thinking: false` — followed by sending nothing, because
/// Model Studio documents models that refuse the switch.
pub fn qwen_attempts(model: &str) -> Vec<Attempt> {
    let name = model.trim().to_lowercase();
    let thinking_off = attempt("enable_thinking=false", true, &["enable_thinking"]);
    if regex::Regex::new(r"^qwen3\.8-2\.4t-a95b(?:$|-)").unwrap().is_match(&name) {
        // qwen3.8 thinking-only: effort levels, never the off-switch.
        return vec![attempt("effort=low", false, &["reasoning_effort"])];
    }
    if matches!(name.as_str(), "qwen3.7-max-preview" | "qwen3.7-max-2026-05-17") {
        // qwen3.7 thinking-only: a cap on the chain of thought, no levels.
        return vec![attempt("thinking_budget=2048", false, &["thinking_budget"])];
    }
    if regex::Regex::new(r"^qwen-max(?:$|-)").unwrap().is_match(&name) {
        // qwen-max does not think at all.
        return vec![plain(true)];
    }
    vec![thinking_off, plain(false)]
}

/// Model Studio's own wording for a switch a model does not take — none of it names the field the
/// way the shared check expects, so the adapter carries its own detector.
pub fn qwen_rejected_parameter(error_body: &str, knob: &str) -> bool {
    let escaped = regex::escape(knob);
    let pattern = format!(r#"(?i)\bthe value of the ["'`]?{escaped}["'`]? parameter is restricted\b|\bdoes not support ["'`]?{escaped}\b|\bthe ["'`]?{escaped}["'`]? parameter must be\b"#);
    regex::Regex::new(&pattern)
    .unwrap()
    .is_match(error_body)
}

/// Custom endpoints: nothing is known — segmentation walks the generic ladder, other asks send no
/// reasoning parameter at all.
pub fn custom_attempts(is_segmentation: bool) -> Vec<Attempt> {
    if !is_segmentation {
        return vec![Attempt { label: "plain".into(), reasoning_off: true, knobs: vec![] }];
    }
    // REASONING_SUPPRESSION_ATTEMPTS as attempts: the last rung sends nothing, so it budgets for
    // the reasoning and the answer; the earlier rungs expect no reasoning at all.
    vec![
        attempt("reasoning_effort", true, &["reasoning_effort"]),
        attempt("chat_template_kwargs", true, &["chat_template_kwargs"]),
        plain(false),
    ]
}

/// The ladder an adapter serves a model, dispatching on the adapter id.
pub fn attempts_for(adapter: &Adapter, is_segmentation: bool, model: &str) -> Vec<Attempt> {
    match adapter.id {
        "deepseek" => deepseek_attempts(),
        "qwen" => qwen_attempts(model),
        "kimi" => kimi_attempts(model),
        "mimo" => mimo_attempts(model),
        "glm" => glm_attempts(model),
        "tencentcloud" => tencentcloud_attempts(model),
        _ => custom_attempts(is_segmentation),
    }
}


/* ---- glm (Zhipu) — glm.mjs verbatim decision tree ---- */

pub const GLM: Adapter = Adapter {
    id: "glm",
    hosts: &["open.bigmodel.cn", "api.z.ai"],
    host_suffixes: &[],
    endpoints: &[("cn", "https://open.bigmodel.cn/api/paas/v4"), ("global", "https://api.z.ai/api/paas/v4")],
    default_model: "glm-5.2",
    temperature: Some((0.0, 1.0)),
    token_field: "max_tokens",
    truncation_reasons: &[],
};

/// glm-5.3 always thinks (levels only); glm-5.2 exactly takes effort=none then the thinking switch;
/// glm-5.x/4.5-7 take the thinking switch alone; glm-4 does not think; anything else walks
/// switch -> low -> nothing.
pub fn glm_attempts(model: &str) -> Vec<Attempt> {
    let name = model.trim().to_lowercase();
    let effort_none = attempt("reasoning_effort=none", true, &["reasoning_effort"]);
    let effort_low = attempt("reasoning_effort=low", false, &["reasoning_effort"]);
    let not_thinking = attempt("plain", true, &[]);
    let last_resort = plain(false);
    if regex::Regex::new(r"^glm-5\.3(?:-|$)").unwrap().is_match(&name) {
        return vec![effort_low, last_resort];
    }
    if regex::Regex::new(r"^glm-5\.2$").unwrap().is_match(&name) {
        return vec![effort_none, thinking_disabled(), last_resort];
    }
    if regex::Regex::new(r"^glm-(?:5(?:\.1)?(?:-|$)|4\.[567])").unwrap().is_match(&name) {
        return vec![thinking_disabled()];
    }
    if regex::Regex::new(r"^glm-4(?:-|$)").unwrap().is_match(&name) {
        return vec![not_thinking];
    }
    vec![thinking_disabled(), effort_low, last_resort]
}

pub fn glm_always_thinks(model: &str) -> bool {
    regex::Regex::new(r"^glm-5\.3(?:-|$)").unwrap().is_match(&model.trim().to_lowercase())
}

/// GLM's rejected-parameter detection: the shared check first, then its own codes — a 1214 naming
/// the knob in backticks (either language), and a 1210 which names nothing and is taken as a
/// rejection so the next attempt is tried (a 1210 caused by something else fails on the last
/// attempt as it came).
pub fn glm_rejected_parameter(status: u16, error_body: &str, knob: &str) -> bool {
    if crate::attempts::rejects_compatible_parameter(status, error_body, knob) {
        return true;
    }
    if status != 400 {
        return false;
    }
    let stripped = match error_body.strip_prefix("OpenAI compatible API error (") {
        Some(_) => error_body.splitn(2, "): ").nth(1).unwrap_or(error_body),
        None => error_body,
    };
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(stripped) else { return false };
    let Some(error) = payload.get("error").filter(|error| error.is_object()) else { return false };
    let Some(code) = error.get("code").map(|code| match code {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }) else { return false };
    if code == "1210" {
        return true;
    }
    if code != "1214" {
        return false;
    }
    // `thinking.type` and `thinking[0]` count as `thinking` — in backticks.
    let message = error.get("message").and_then(serde_json::Value::as_str).unwrap_or_default();
    let escaped = regex::escape(knob);
    regex::Regex::new(&format!(r"`{escaped}(?:[.\[][^`]*)?`")).unwrap().is_match(message)
}

/* ---- tencentcloud (TokenHub) — tencentcloud.mjs verbatim decision tree ---- */

pub const TENCENTCLOUD: Adapter = Adapter {
    id: "tencentcloud",
    hosts: &[
        "tokenhub.tencentmaas.com",
        "tokenhub-intl.tencentmaas.com",
        "tokenhub.tencentmaas.cn",
        "tokenhub-intl.tencentmaas.cn",
        "tokenhub.tencentcloudmaas.com",
        "tokenhub-intl.tencentcloudmaas.com",
        "tokenhub-us.tencentcloudmaas.tech",
    ],
    host_suffixes: &[],
    endpoints: &[
        ("cn", "https://tokenhub.tencentmaas.com/v1"),
        ("global", "https://tokenhub-intl.tencentcloudmaas.com/v1"),
    ],
    default_model: "deepseek-v4-flash",
    temperature: Some((0.0, 2.0)),
    token_field: "max_tokens",
    truncation_reasons: &[],
};

/// TokenHub hosts many providers' models behind one spelling: which thinking control a model
/// takes depends on the model id, not the host.
pub fn tencentcloud_attempts(model: &str) -> Vec<Attempt> {
    let name = model.trim().to_lowercase();
    let switches_off = regex::Regex::new(r"^(?:hy4-preview|hy3|deepseek.*|glm-5\.2|glm-5v-turbo|kimi-k2\.6|kimi-k2\.5|qwen3\.5-.+|minimax-m3(?:-\d.*)?)$").unwrap();
    let turns_down = regex::Regex::new(r"^(?:glm-5\.3.*|kimi-k3(?:-.+)?)$").unwrap();
    let always_on = regex::Regex::new(r"^(?:kimi-k2\.7-code.*|minimax-m2\.7|minimax-m2\.5)$").unwrap();
    if turns_down.is_match(&name) {
        return vec![attempt("effort=low", false, &["reasoning_effort"])];
    }
    if always_on.is_match(&name) {
        return vec![plain(false)];
    }
    if switches_off.is_match(&name) {
        vec![thinking_disabled()]
    } else {
        vec![thinking_disabled(), plain(false)]
    }
}

pub fn tencentcloud_always_thinks(model: &str) -> bool {
    let name = model.trim().to_lowercase();
    regex::Regex::new(r"^(?:glm-5\.3.*|kimi-k3(?:-.+)?)$").unwrap().is_match(&name)
        || regex::Regex::new(r"^(?:kimi-k2\.7-code.*|minimax-m2\.7|minimax-m2\.5)$").unwrap().is_match(&name)
}

/// Temperature is per-model here: only the hy/deepseek/qwen/glm families take it, and glm models
/// clamp to 0..1.
pub fn tencentcloud_sends_temperature(model: &str) -> bool {
    regex::Regex::new(r"^(?:hy|deepseek|qwen|glm)").unwrap().is_match(&model.trim().to_lowercase())
}

pub fn tencentcloud_temperature_range(model: &str) -> Option<(f64, f64)> {
    if model.trim().to_lowercase().starts_with("glm") { Some((0.0, 1.0)) } else { None }
}

/// TokenHub's own wording, on top of the shared check: `request parameter x is invalid`.
pub fn tencentcloud_rejected_parameter(status: u16, error_body: &str, knob: &str) -> bool {
    if crate::attempts::rejects_compatible_parameter(status, error_body, knob) {
        return true;
    }
    if status != 400 && status != 422 {
        return false;
    }
    let escaped = regex::escape(knob);
    regex::Regex::new(&format!(r#"(?i)\brequest parameter ["'`]?{escaped}(?:[.\[][^"'`\s]*)?["'`]? is invalid\b"#))
        .unwrap()
        .is_match(error_body)
}

/* ---- sendOpenAICompatibleRequest: capability negotiation as a pure planner ---- */

/// Per-endpoint+model capabilities, learned: only remembered once a request without the feature
/// succeeds — a rejection may as well have been about another field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointCapabilities {
    /// false: the endpoint rejected `response_format` and a retry without it worked.
    pub response_format_unsupported: bool,
    /// The token field this endpoint accepts once it rejected the other spelling.
    pub token_field: Option<String>,
}

/// One mutation the negotiation applies to a request body before sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Negotiation {
    Send,
    DropResponseFormat,
    RenameMaxTokensToCompletion,
    GiveUp,
}

/// What to do with a failed request, upstream's loop as a pure decision: retry mutations are only
/// ever triggered by explicit 400/422 field rejections, and only for non-openai providers (openai
/// speaks both spellings by definition).
pub fn negotiation_after_failure(
    status: u16,
    raw_error_body: &str,
    has_response_format: bool,
    has_max_tokens: bool,
    rejected: impl Fn(u16, &str, &str) -> bool,
) -> Negotiation {
    if status != 400 && status != 422 {
        return Negotiation::GiveUp;
    }
    if has_response_format && (rejected(status, raw_error_body, "response_format") || rejected(status, raw_error_body, "json_schema")) {
        return Negotiation::DropResponseFormat;
    }
    if has_max_tokens && crate::attempts::rejects_openai_compatible_parameter(status, raw_error_body, "max_tokens") {
        return Negotiation::RenameMaxTokensToCompletion;
    }
    Negotiation::GiveUp
}
