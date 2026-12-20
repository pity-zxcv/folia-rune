// The capability-gated boundary through which a mod may reach host services.

use std::sync::Arc;

use serde_json::Value;

use crate::error::HostError;

/// One validated service invocation. The runtime whitelists `service`/`action` and checks the
/// manifest permission before this ever reaches the host.
#[derive(Debug, Clone, PartialEq)]
pub struct HostCall {
    pub mod_id: String,
    pub service: String,
    pub action: String,
    pub payload: Value,
}

/// Host services supplied by the embedding application. The default implementation is deliberately
/// closed: a host that does not implement a service makes it unavailable rather than silently allowing it.
pub trait RuntimeHost: Send + Sync + 'static {
    fn invoke(&self, call: HostCall) -> Result<Value, HostError> {
        Err(HostError::unavailable(&call.service))
    }

    /// UI language code used for client-side mod translations. Hosts with no language surface use English,
    /// which is also upstream i18next's fallback language.
    fn language_code(&self) -> String {
        "en".to_owned()
    }
}

/// A host with no services. Useful for trust/loading tests and for running fully declarative mods.
#[derive(Debug, Default)]
pub struct NullHost;

impl RuntimeHost for NullHost {}

pub type SharedHost = Arc<dyn RuntimeHost>;
