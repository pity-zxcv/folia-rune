// Native theme generation, endpoint-bound credentials and a source-aware song theme cache.

pub mod adapters;
pub mod anthropic;
pub mod attempts;
pub mod gemini;
mod cache;
mod client;
mod color;
mod credentials;
mod palette;
mod palette_words;
pub mod segmentation;
pub mod senders;
pub mod tasks;
pub mod theme_cache;
pub mod transport;
mod theme;

pub use adapters::{ADAPTERS, Adapter, EndpointCapabilities, Negotiation, adapter_for_host, attempts_for, glm_always_thinks, glm_rejected_parameter, kimi_always_thinks, negotiation_after_failure, qwen_rejected_parameter, tencentcloud_always_thinks, tencentcloud_rejected_parameter, tencentcloud_sends_temperature, tencentcloud_temperature_range};
pub use attempts::{
    Attempt, SendResult, WalkOutcome, attempt_cache_key, process_cache, rejects_compatible_parameter,
    rejects_openai_compatible_parameter, reset_learned_attempts, walk_attempts,
};
pub use cache::{ThemeCache, song_key};
pub use client::{Client, temperature_supported};
pub use credentials::{has_key, remove_key, same_endpoint, save_key};
pub use palette::cover_theme;
pub use segmentation::{
    ParsedSegmentation, SEGMENTATION_DELIMITER, SEGMENTATION_MAX_OUTPUT_TOKENS, SEGMENTATION_SCHEMA_NAME,
    build_segmentation_manual_prompt, build_segmentation_source_prompt, parse_segmentation_response,
    realign_segments_to_text, reasoning_suppression_attempts, segmentation_gemini_generation_config,
    segmentation_gemini_schema, segmentation_json_schema, segmentation_system_prompt,
};
pub use tasks::{AiTask, budget_for};
pub use theme::{default_theme, manual_source_prompt, manual_theme_prompt, parse_theme, theme_json, theme_prompt};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid AI connection settings: {0}")]
    Configuration(&'static str),
    #[error("AI API key is not configured")]
    MissingKey,
    #[error("cannot access the system credential store")]
    Credential(#[from] keyring::Error),
    #[error("AI request failed")]
    Network(#[source] reqwest::Error),
    #[error("AI service returned HTTP {0}")]
    Status(u16),
    #[error("AI response exceeds the size limit")]
    ResponseTooLarge,
    #[error("AI response did not contain a complete theme")]
    InvalidResponse,
    #[error("cannot read the theme cache")]
    Database(#[from] rusqlite::Error),
    #[error("cannot create the theme cache directory")]
    Io(#[from] std::io::Error),
    #[error("cannot parse the cached theme")]
    Json(#[from] serde_json::Error),
    #[error("background AI task ended unexpectedly")]
    Task(#[from] tokio::task::JoinError),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Network(error.without_url())
    }
}
