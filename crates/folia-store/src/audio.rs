// Audio processing preferences: the equalizer and the ReplayGain mode, under the original's storage keys.

use folia_core::{AutomixSettings, EqualizerSettings, StemMixerSettings};
use serde::{Deserialize, Serialize};

use crate::{Domain, Store, StoreError};

/// Headphone crossfeed strength stored with the audio preferences.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrossfeedStrength {
    #[default]
    Off,
    Light,
    Strong,
}

/// Local output mode. Exclusive mode is only meaningful on Windows; other platforms open shared output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioOutputMode {
    #[default]
    Shared,
    Exclusive,
}

/// `ReplayGainMode`: off, auto, the track's tag or the album's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransitionMode {
    #[default]
    Crossfade,
    Automix,
}

/// ReplayGain mode: off, auto, the track's tag or the album's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Auto,
    Track,
    Album,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// `audio_equalizer_settings`.
    #[serde(rename = "audio_equalizer_settings")]
    pub equalizer: EqualizerSettings,
    pub replay_gain_mode: ReplayGainMode,
    pub crossfeed: CrossfeedStrength,
    pub output_mode: AudioOutputMode,
    pub loudness_normalization: bool,
    pub automix: AutomixSettings,
    /// `stem_mixer_enabled` and `stem_mixer_gains`: the stem mixer is off and unity by default.
    pub stem_mixer: StemMixerSettings,
    /// `transitionMode`: fixed crossfade or the smarter automix planner.
    pub transition_mode: TransitionMode,
    /// `transitionPerformance`: pre-analyze transitions when the platform supports it.
    pub transition_performance: bool,
    /// `transitionAnimation` ring and card halves of the original object.
    pub transition_animation_ring: bool,
    pub transition_animation_card: bool,
    /// `audioOutputDeviceId`: the picked output device, empty for the system
    /// default. Upstream stores a Chromium sink id; the port keys devices by
    /// the CPAL display name, the only stable handle the native stack has.
    #[serde(default)]
    pub output_device: String,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            equalizer: EqualizerSettings::default(),
            replay_gain_mode: ReplayGainMode::Off,
            crossfeed: CrossfeedStrength::Off,
            output_mode: AudioOutputMode::Shared,
            loudness_normalization: false,
            automix: AutomixSettings::default(),
            stem_mixer: StemMixerSettings::default(),
            transition_mode: TransitionMode::Crossfade,
            transition_performance: false,
            transition_animation_ring: false,
            transition_animation_card: false,
            output_device: String::new(),
        }
    }
}

impl Domain for AudioSettings {
    const FILE: &'static str = "audio.toml";
    const SCHEMA_VERSION: u32 = 5;
}

#[derive(Default, Serialize, Deserialize)]
struct AudioVersion<const VERSION: u32> {
    #[serde(flatten)]
    settings: AudioSettings,
}

impl<const VERSION: u32> Domain for AudioVersion<VERSION> {
    const FILE: &'static str = AudioSettings::FILE;
    const SCHEMA_VERSION: u32 = VERSION;
}

impl AudioSettings {
    pub fn load(store: &Store) -> Result<Self, StoreError> {
        match store.load::<Self>() {
            Err(StoreError::SchemaVersion { found: 1, .. }) => Self::migrate::<1>(store),
            Err(StoreError::SchemaVersion { found: 2, .. }) => Self::migrate::<2>(store),
            Err(StoreError::SchemaVersion { found: 3, .. }) => Self::migrate::<3>(store),
            Err(StoreError::SchemaVersion { found: 4, .. }) => Self::migrate::<4>(store),
            result => result,
        }
    }

    fn migrate<const VERSION: u32>(store: &Store) -> Result<Self, StoreError> {
        let previous: AudioVersion<VERSION> = store.load()?;
        store.save(&previous.settings)?;
        tracing::info!(from = VERSION, "audio settings migrated to schema 5");
        Ok(previous.settings)
    }
}
