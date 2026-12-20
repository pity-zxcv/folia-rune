// Playback preferences that survive a restart: volume, repeat mode and queue behavior.

use folia_core::{AudioQuality, CrossProviderMode, Repeat};
use serde::{Deserialize, Serialize};

use crate::Domain;

/// Where songs go when the listener chooses “add to queue” (`queue_add_behavior`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueAddBehavior {
    #[default]
    Append,
    Next,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    pub volume: f32,
    pub muted: bool,
    pub repeat: Repeat,
    /// One quality preference for every platform (`default_audio_quality`).
    pub audio_quality: AudioQuality,
    /// Pitch-preserving playback tempo (`1.0` is normal speed).
    pub speed: f32,
    pub netease_scrobble_enabled: bool,
    /// The sleep timer's preferred duration in minutes. Like the original, the duration persists but an
    /// armed timer never does: a sleep timer is a one-shot action.
    pub sleep_timer_minutes: u32,
    /// `sleep_timer_hours` upstream: the hours half of the preferred
    /// duration, clamped 0..=999 at write like upstream's setter.
    #[serde(default)]
    pub sleep_timer_hours: u32,
    /// The preferred action is stopping after the current track instead of after `sleep_timer_minutes`.
    pub sleep_timer_end_of_track: bool,
    /// How playback may substitute audio from another provider when it improves quality or availability.
    pub cross_provider_resolution: CrossProviderMode,
    /// `queue_add_behavior`: append to the end or insert after the current song.
    pub queue_add_behavior: QueueAddBehavior,
    /// `folia_auto_skip_unplayable`: count down and skip songs that cannot be played.
    pub auto_skip_unplayable: bool,
    /// `folia_shuffle_round_no_repeat`: shuffled queues finish one round before repeating songs.
    pub shuffle_round_no_repeat: bool,
    /// `folia_playback_fade_enabled`: short fades around pause, resume and seeks. Unlike most switches this one is on.
    pub playback_fade_enabled: bool,
    /// `folia_auto_play_on_launch`: resume the restored session by itself after launch.
    pub auto_play_on_launch: bool,
    /// `folia_enable_transcode_fallback`: decode otherwise unsupported local audio through the fallback path.
    pub transcode_fallback: bool,
    /// `playbackReportEnabled` upstream: whether finished plays of a provider's songs are
    /// reported to its account, keyed by provider. Netease predates the map: its flag is the
    /// legacy `netease_scrobble_enabled` exactly as upstream's legacy keys, read first.
    #[serde(default)]
    pub playback_report_enabled: std::collections::HashMap<String, bool>,
    /// `playback_entry_view` upstream: where pressing play lands. Unknown
    /// stored values read back as `player`, upstream isPlaybackEntryView.
    #[serde(default)]
    pub entry_view: PlaybackEntryView,
}

/// `PlaybackEntryView` upstream: `player` the visualizer page, `lattice` the
/// queue collage, `stay` leaves the listener where they pressed play.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackEntryView {
    #[default]
    Player,
    Lattice,
    Stay,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            muted: false,
            volume: 1.0,
            repeat: Repeat::Off,
            audio_quality: AudioQuality::High,
            speed: 1.0,
            netease_scrobble_enabled: false,
            sleep_timer_minutes: 30,
            sleep_timer_hours: 0,
            sleep_timer_end_of_track: false,
            cross_provider_resolution: CrossProviderMode::default(),
            queue_add_behavior: QueueAddBehavior::Append,
            auto_skip_unplayable: false,
            shuffle_round_no_repeat: false,
            playback_fade_enabled: true,
            auto_play_on_launch: false,
            transcode_fallback: false,
            playback_report_enabled: std::collections::HashMap::new(),
            entry_view: PlaybackEntryView::Player,
        }
    }
}

impl Domain for PlaybackSettings {
    const FILE: &'static str = "playback.toml";
    const SCHEMA_VERSION: u32 = 7;
}

#[derive(Default, Serialize, Deserialize)]
struct PreviousPlayback<const VERSION: u32> {
    #[serde(flatten)]
    settings: PlaybackSettings,
}

impl<const VERSION: u32> Domain for PreviousPlayback<VERSION> {
    const FILE: &'static str = PlaybackSettings::FILE;
    const SCHEMA_VERSION: u32 = VERSION;
}

impl PlaybackSettings {
    pub fn load(store: &crate::Store) -> Result<Self, crate::StoreError> {
        match store.load::<Self>() {
            Err(crate::StoreError::SchemaVersion { found: 1, .. }) => Self::migrate::<1>(store),
            Err(crate::StoreError::SchemaVersion { found: 2, .. }) => Self::migrate::<2>(store),
            Err(crate::StoreError::SchemaVersion { found: 3, .. }) => Self::migrate::<3>(store),
            Err(crate::StoreError::SchemaVersion { found: 4, .. }) => Self::migrate::<4>(store),
            Err(crate::StoreError::SchemaVersion { found: 5, .. }) => Self::migrate::<5>(store),
            Err(crate::StoreError::SchemaVersion { found: 6, .. }) => Self::migrate::<6>(store),
            result => result,
        }
    }

    fn migrate<const VERSION: u32>(store: &crate::Store) -> Result<Self, crate::StoreError> {
        let previous: PreviousPlayback<VERSION> = store.load()?;
        store.save(&previous.settings)?;
        Ok(previous.settings)
    }
}
