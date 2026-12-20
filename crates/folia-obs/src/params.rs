use serde::{Serialize, Serializer};

use crate::url::read_cfg_param;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsThemeMode {
    Static,
    Builtin,
    Ai,
}

impl Serialize for ObsThemeMode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(match self {
            Self::Static => "static",
            Self::Builtin => "builtin",
            Self::Ai => "ai",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsWebParams {
    pub host: String,
    pub cfg: Option<String>,
    pub is_daylight: bool,
    pub transparent: bool,
    pub visualizer: String,
    pub theme_mode: Option<ObsThemeMode>,
    pub language: Option<String>,
}

fn param(search: &str, wanted: &str) -> Option<String> {
    let input = search.strip_prefix('?').unwrap_or(search);
    for (key, value) in url::form_urlencoded::parse(input.as_bytes()) {
        if key == wanted {
            return Some(value.into_owned());
        }
    }
    None
}

fn sanitize_host(value: &str) -> String {
    value.chars().filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-' | ':' | '[' | ']')).collect()
}

fn normalize_web_ai_provider(value: Option<&str>) -> &'static str {
    if value == Some("openai") { "openai" } else { "gemini" }
}

/// `parseObsAiParams` with the two host configuration inputs explicit. Runtime config wins over
/// the build fallback, exactly like `getWebAiProvider`; neither is a secret.
pub fn parse_obs_ai_params(
    search: &str,
    runtime_provider: Option<&str>,
    fallback_provider: Option<&str>,
) -> Option<&'static str> {
    if param(search, "obsTheme").as_deref() != Some("ai") {
        return None;
    }
    Some(normalize_web_ai_provider(runtime_provider.or(fallback_provider)))
}

/// The URL parameter half of `parseObsWebParams`; appearance cfg decoding is a separate codec layer.
pub fn parse_obs_web_params(search: &str, hash: &str) -> ObsWebParams {
    let host = param(search, "host").map(|value| sanitize_host(value.trim())).unwrap_or_default();
    let visualizer = param(search, "visualizer").map(|value| value.trim().to_owned()).unwrap_or_default();
    let theme_mode = match param(search, "obsTheme").as_deref() {
        Some("static") => Some(ObsThemeMode::Static),
        Some("builtin") => Some(ObsThemeMode::Builtin),
        Some("ai") => Some(ObsThemeMode::Ai),
        _ => None,
    };
    let language = param(search, "lang").map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    ObsWebParams {
        host,
        cfg: read_cfg_param(search, hash),
        is_daylight: param(search, "daylight").as_deref() == Some("1"),
        transparent: param(search, "transparent").as_deref() == Some("1"),
        visualizer,
        theme_mode,
        language,
    }
}
