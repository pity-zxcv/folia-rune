// Presence preferences. Secrets never enter this TOML domain; it stores only account names and switches.

use folia_store::Domain;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PresenceSettings {
    /// Send Last.fm now-playing/scrobbles while a session is connected.
    pub lastfm_enabled: bool,
    /// Last.fm account name for display and queue ownership; the session key stays in the keyring.
    pub lastfm_user: String,
    /// Send ListenBrainz playing-now/listens while a token is connected.
    pub listenbrainz_enabled: bool,
    /// ListenBrainz user name for display and queue ownership; the token stays in the keyring.
    pub listenbrainz_user: String,
    /// Show playback through Discord Rich Presence.
    pub discord_enabled: bool,
    /// Keep the Discord card visible while paused. Elapsed time is omitted then so it does not advance falsely.
    pub discord_when_paused: bool,
    /// Include public source buttons where Discord supports them.
    pub discord_buttons: bool,
}

impl Default for PresenceSettings {
    fn default() -> Self {
        Self {
            lastfm_enabled: true,
            lastfm_user: String::new(),
            listenbrainz_enabled: true,
            listenbrainz_user: String::new(),
            discord_enabled: false,
            discord_when_paused: false,
            discord_buttons: true,
        }
    }
}

impl Domain for PresenceSettings {
    const FILE: &'static str = "presence.toml";
    const SCHEMA_VERSION: u32 = 1;
}
