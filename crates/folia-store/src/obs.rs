// OBS browser-source process settings (`obs.toml`) — upstream electron-main's
// OBS_BROWSER_SOURCE_ENABLED/TOKEN/PORT keys, adapted to the Rust store's domain files.

use serde::{Deserialize, Serialize};

use crate::Domain;

pub const DEFAULT_OBS_BROWSER_SOURCE_PORT: u16 = 32108;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsSettings {
    /// `OBS_BROWSER_SOURCE_ENABLED`; off by default, and the server does not bind while off.
    pub browser_source_enabled: bool,
    /// `OBS_BROWSER_SOURCE_TOKEN`; absent until the first enabled start generates one.
    pub browser_source_token: Option<String>,
    /// `OBS_BROWSER_SOURCE_PORT`; invalid persisted values fall back to 32108.
    pub browser_source_port: u16,
}

impl Default for ObsSettings {
    fn default() -> Self {
        Self {
            browser_source_enabled: false,
            browser_source_token: None,
            browser_source_port: DEFAULT_OBS_BROWSER_SOURCE_PORT,
        }
    }
}

impl ObsSettings {
    pub fn normalized(mut self) -> Self {
        if self.browser_source_port == 0 {
            self.browser_source_port = DEFAULT_OBS_BROWSER_SOURCE_PORT;
        }
        if self.browser_source_token.as_deref().is_some_and(str::is_empty) {
            self.browser_source_token = None;
        }
        self
    }
}

impl Domain for ObsSettings {
    const FILE: &'static str = "obs.toml";
    const SCHEMA_VERSION: u32 = 1;
}
