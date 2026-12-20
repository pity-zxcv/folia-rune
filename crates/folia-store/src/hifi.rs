// HiFi mpv engine preferences. The UI is a later stage; the route already reads this versioned domain.

use serde::{Deserialize, Serialize};

use crate::Domain;

/// DSD handling on the mpv route. `pcm` is the safe default because DoP frames are noise on a DAC
/// that does not understand them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HifiDsdMode {
    #[default]
    Pcm,
    Dop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HifiSettings {
    /// `folia_hifi_enabled`: when off every track uses the normal decoded engine.
    pub enabled: bool,
    /// `folia_hifi_mpv_path`: empty means automatic detection.
    pub mpv_path: String,
    /// `folia_hifi_audio_device`: `auto` follows the system default.
    pub audio_device: String,
    /// `folia_hifi_audio_device_label`: display name retained after unplugging.
    pub audio_device_label: String,
    /// `folia_hifi_exclusive`: take the output device exclusively where the platform supports it.
    pub exclusive: bool,
    /// `folia_hifi_dsd_mode`.
    pub dsd_mode: HifiDsdMode,
    /// `folia_hifi_navidrome`: Navidrome songs may use the original-file mpv route once wired.
    pub navidrome: bool,
    /// `folia_hifi_software_volume`: let the application volume drive mpv, no longer bit-perfect.
    pub software_volume: bool,
    /// `folia_hifi_volume_confirmed`: retained for the settings flow ported in a later stage.
    pub volume_confirmed: bool,
}

impl Default for HifiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            mpv_path: String::new(),
            audio_device: "auto".to_owned(),
            audio_device_label: String::new(),
            exclusive: true,
            dsd_mode: HifiDsdMode::Pcm,
            navidrome: true,
            software_volume: false,
            volume_confirmed: false,
        }
    }
}

impl Domain for HifiSettings {
    const FILE: &'static str = "hifi.toml";
    const SCHEMA_VERSION: u32 = 1;
}
