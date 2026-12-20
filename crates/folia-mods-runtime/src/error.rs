// Error types shared by the runtime, the host boundary and source calls.

use serde_json::Value;

/// A host service refusal. `code` is stable machine text; credentials must never appear in either field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostError {
    pub code: String,
    pub message: String,
    pub details: Option<Value>,
}

impl HostError {
    pub fn new(code: impl Into<String>) -> Self {
        let code = code.into();
        Self { message: code.clone(), code, details: None }
    }

    pub fn with_message(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), details: None }
    }

    pub fn unavailable(service: &str) -> Self {
        Self::new(format!("host-service-unavailable:{service}"))
    }
}

impl std::fmt::Display for HostError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for HostError {}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeError {
    #[error("mod has no client entry")]
    NoClientEntry,
    #[error("cannot read {path}: {message}")]
    Io { path: String, message: String },
    #[error("JavaScript engine initialization failed")]
    Engine,
    #[error("JavaScript error in {phase}: {message}")]
    Script { phase: &'static str, message: String },
    #[error("JavaScript execution timed out in {phase}")]
    Timeout { phase: &'static str },
    #[error("JavaScript memory limit reached in {phase}")]
    Memory { phase: &'static str },
    #[error("mod runtime is stopped")]
    Stopped,
    #[error("runtime protocol violation: {0}")]
    Protocol(String),
    #[error("permission-denied:{0}")]
    PermissionDenied(String),
    #[error("{0}")]
    Host(String),
    #[error("source is not registered: {0}")]
    UnknownSource(String),
    #[error("command is not registered: {0}")]
    UnknownCommand(String),
    #[error("source capability is unsupported: {capability}.{member}")]
    UnsupportedCapability { capability: String, member: String },
}

impl RuntimeError {
    pub(crate) fn script(phase: &'static str, message: impl Into<String>) -> Self {
        Self::Script { phase, message: message.into() }
    }

    pub(crate) fn host(error: HostError) -> Self {
        Self::Host(error.message)
    }
}
