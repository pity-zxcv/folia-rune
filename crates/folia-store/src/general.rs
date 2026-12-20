// App-wide preferences: the interface language, the home tab last opened and startup update checks.

use folia_core::LanguagePreference;
use serde::{Deserialize, Serialize};

use crate::Domain;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HomeTab {
    Folia,
    #[default]
    Playlist,
    Radio,
    Explore,
    Albums,
    Local,
    Navidrome,
}

/// The original `home_tabs_visibility` object. Every capsule is visible by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeTabsVisibility {
    pub folia: bool,
    pub playlist: bool,
    pub radio: bool,
    pub explore: bool,
    pub albums: bool,
    pub local: bool,
}

impl Default for HomeTabsVisibility {
    fn default() -> Self {
        Self { folia: true, playlist: true, radio: true, explore: true, albums: true, local: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub language: LanguagePreference,
    pub home_tab: HomeTab,
    /// 当前在线平台 (`online_provider`).
    pub online_provider: Option<String>,
    /// Home wall tools: the queue island's open state.
    pub wall_tools_queue_island_open: bool,
    /// Home wall tools: shuffle the wall again whenever it is entered.
    pub wall_randomize_on_entry: bool,
    /// 是否在启动时自动检查更新 (`auto_check_update`). Off by default:
    /// a release check is outbound network traffic and only runs after the
    /// user explicitly opts in (or presses Check now).
    pub auto_check_update: bool,
    /// 自动更新的检查通道：stable 或 beta (`update_channel`).
    pub update_channel: String,
    pub home_tabs_visibility: HomeTabsVisibility,
    /// Onboarding prompt host acknowledgements (`onboarding.toml`-style keys kept here).
    #[serde(default)]
    pub onboarding_seen: Vec<String>,
}

impl HomeTab {
    pub fn is_online(self) -> bool {
        matches!(self, HomeTab::Playlist | HomeTab::Radio | HomeTab::Explore | HomeTab::Albums | HomeTab::Navidrome)
    }
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: LanguagePreference::System,
            home_tab: HomeTab::Playlist,
            online_provider: None,
            wall_tools_queue_island_open: false,
            wall_randomize_on_entry: false,
            auto_check_update: false,
            update_channel: "stable".to_string(),
            home_tabs_visibility: HomeTabsVisibility::default(),
            onboarding_seen: Vec::new(),
        }
    }
}

impl Domain for GeneralSettings {
    const FILE: &'static str = "general.toml";
    const SCHEMA_VERSION: u32 = 3;
}

#[derive(Default, Serialize, Deserialize)]
struct PreviousGeneral<const VERSION: u32> {
    #[serde(flatten)]
    settings: GeneralSettings,
}

impl<const VERSION: u32> Domain for PreviousGeneral<VERSION> {
    const FILE: &'static str = GeneralSettings::FILE;
    const SCHEMA_VERSION: u32 = VERSION;
}

impl GeneralSettings {
    pub fn load(store: &crate::Store) -> Result<Self, crate::StoreError> {
        match store.load::<Self>() {
            Err(crate::StoreError::SchemaVersion { found: 1, .. }) => Self::migrate::<1>(store),
            Err(crate::StoreError::SchemaVersion { found: 2, .. }) => Self::migrate::<2>(store),
            result => result,
        }
    }

    fn migrate<const VERSION: u32>(store: &crate::Store) -> Result<Self, crate::StoreError> {
        let previous: PreviousGeneral<VERSION> = store.load()?;
        store.save(&previous.settings)?;
        Ok(previous.settings)
    }
}
