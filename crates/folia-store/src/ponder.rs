// Ponder tutorial preferences and the one-time onboarding checkpoint (`ponder.toml`).

use serde::{Deserialize, Serialize};

use crate::Domain;

/// The original `ponder_hint_visibility` values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PonderHintVisibility {
    Always,
    #[default]
    Unseen,
    Off,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PonderSettings {
    /// `ponder_hint_visibility`.
    pub hint_visibility: PonderHintVisibility,
    /// `ponder_touch_button`; unlike a normal bool preference the original default is on.
    #[serde(default = "default_true")]
    pub touch_button: bool,
    /// `folia_ponder_seen`, expanded from the original comma-separated record into TOML.
    pub seen: Vec<String>,
    /// `folia_last_seen_ponder_onboarding_version`; `None` means the gate is still owed.
    pub last_seen_onboarding_version: Option<String>,
}

impl Default for PonderSettings {
    fn default() -> Self {
        Self {
            hint_visibility: PonderHintVisibility::Unseen,
            touch_button: true,
            seen: Vec::new(),
            last_seen_onboarding_version: None,
        }
    }
}

impl PonderSettings {
    /// The upstream record intentionally fails open toward unseen and caps itself at 64 entries.
    pub fn normalized(mut self) -> Self {
        let mut seen = Vec::new();
        for entry in self.seen.into_iter().map(|entry| entry.trim().to_owned()).filter(|entry| !entry.is_empty()) {
            if !seen.contains(&entry) {
                seen.push(entry);
            }
            if seen.len() == 64 {
                break;
            }
        }
        self.seen = seen;
        if self.last_seen_onboarding_version.as_deref().is_some_and(str::is_empty) {
            self.last_seen_onboarding_version = None;
        }
        self
    }
}

impl Domain for PonderSettings {
    const FILE: &'static str = "ponder.toml";
    const SCHEMA_VERSION: u32 = 1;
}
