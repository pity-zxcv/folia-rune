use serde::{Deserialize, Serialize};

use crate::Domain;

// Navidrome connection metadata. The password is deliberately absent: it lives in the OS keyring session.

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NavidromeSettings {
    /// The independent Navidrome source is shown in search and can be chosen as a home tab.
    pub enabled: bool,
    pub server_url: String,
    pub username: String,
    /// `manual` or `server`, matching the original's config-origin marker.
    pub config_origin: String,
    /// The user declined the server-provided preset; internal config refreshes must not clear this.
    pub preset_dismissed: bool,
    /// Last selected home section; empty means the default albums section.
    pub home_section: String,
}

impl NavidromeSettings {
    pub fn configured(&self) -> bool {
        !self.server_url.trim().is_empty() && !self.username.trim().is_empty()
    }
}

impl Domain for NavidromeSettings {
    const FILE: &'static str = "navidrome.toml";
    const SCHEMA_VERSION: u32 = 1;
}
