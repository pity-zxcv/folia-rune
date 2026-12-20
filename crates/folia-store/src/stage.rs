// The now-playing card preferences (`stage.toml`) — upstream useStageSettingsStore's
// stageTrackPill fields.

use serde::{Deserialize, Serialize};

use crate::Domain;

fn default_true() -> bool { true }

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrackPillMode {
    /// Shown for a timeout on a song change, then fades.
    #[default]
    Auto,
    /// Always on screen.
    Always,
    /// Never rendered — except while its position is being dragged.
    Never,
}

/// The saved card position, normalized inside the drag bounds (upstream
/// utils/nowPlayingCardPosition.ts's normalizeNowPlayingCardPosition).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CardPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayerCapTimeBasis {
    #[serde(rename = "timestamp")]
    Timestamp,
    #[default]
    #[serde(rename = "play_time")]
    PlayTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebObsThemeMode {
    Static,
    #[default]
    Builtin,
    Ai,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StageSettings {
    /// Main-process `STAGE_MODE_ENABLED`: desktop Stage mode serves or follows one source.
    pub mode_enabled: bool,
    /// Main-process `STAGE_MODE_SOURCE`; absent until Stage mode is first enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_source: Option<String>,
    /// Main-process `STAGE_API_TOKEN`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_token: Option<String>,
    /// Main-process `STAGE_API_PORT`; upstream default 32107.
    pub api_port: u16,
    /// `enable_now_playing_stage` — web Now Playing output.
    pub enable_now_playing_stage: bool,
    /// `enable_playercap_stage` — web PlayerCap output.
    pub enable_playercap_stage: bool,
    /// `playercap_host`.
    pub player_cap_host: String,
    /// `playercap_player`.
    pub player_cap_player: String,
    /// `playercap_time_basis`.
    pub player_cap_time_basis: PlayerCapTimeBasis,
    /// `playercap_sticky`.
    pub player_cap_sticky: bool,
    /// `web_obs_theme_mode`.
    pub web_obs_theme_mode: WebObsThemeMode,
    /// `stage_track_pill_mode`.
    pub track_pill_mode: TrackPillMode,
    /// `stage_track_pill_timeout_sec` — upstream default 10, clamped 3–60 at use.
    pub track_pill_timeout_sec: u32,
    /// `stage_track_pill_on_home` — the home page is opt-in.
    pub track_pill_on_home: bool,
    /// `stage_track_pill_in_obs` — draw the card in browser-source outputs too.
    pub track_pill_in_obs: bool,
    /// `stage_track_pill_position` — null until the listener drags the card.
    pub track_pill_position: Option<CardPosition>,
    /// `obs_keep_main_window_animation` — keep costly main-window animation while OBS is connected.
    pub obs_keep_main_window_animation: bool,
    /// `obs_track_card`: include the now-playing track card in the OBS browser source.
    #[serde(default = "default_true")]
    pub obs_track_card: bool,
}

impl Default for StageSettings {
    fn default() -> Self {
        Self {
            mode_enabled: false,
            mode_source: None,
            api_token: None,
            api_port: 32107,
            enable_now_playing_stage: false,
            enable_playercap_stage: false,
            player_cap_host: "localhost:8765".to_owned(),
            player_cap_player: String::new(),
            player_cap_time_basis: PlayerCapTimeBasis::PlayTime,
            player_cap_sticky: true,
            web_obs_theme_mode: WebObsThemeMode::Builtin,
            track_pill_mode: TrackPillMode::Auto,
            track_pill_timeout_sec: 10,
            track_pill_on_home: false,
            track_pill_in_obs: false,
            track_pill_position: None,
            obs_keep_main_window_animation: false,
            obs_track_card: true,
        }
    }
}

impl StageSettings {
    pub fn normalized(mut self) -> Self {
        if let Some(pos) = &mut self.track_pill_position {
            if !pos.x.is_finite() || !pos.y.is_finite() {
                self.track_pill_position = None;
            } else {
                pos.x = pos.x.clamp(0.0, 1.0);
                pos.y = pos.y.clamp(0.0, 1.0);
            }
        }
        self
    }

    /// Main-process `getStageModeSource`: unknown or absent values fall back to stage-api.
    pub fn stage_mode_source(&self) -> &str {
        match self.mode_source.as_deref() {
            Some("now-playing") => "now-playing",
            Some("playercap") => "playercap",
            _ => "stage-api",
        }
    }

    /// Main-process `setStageEnabled`: first enable writes the default source key.
    pub fn set_stage_mode_enabled(&mut self, enabled: bool) {
        self.mode_enabled = enabled;
        if enabled && self.mode_source.is_none() {
            self.mode_source = Some("stage-api".to_owned());
        }
    }

    /// Main-process `setStageModeSource` accepts the segmented control's exact values.
    pub fn set_stage_mode_source(&mut self, source: impl Into<String>) {
        self.mode_source = Some(source.into());
    }

    /// `setWebStageSource`: the two web outputs are mutually exclusive; the status
    /// notification on the enable/disable edge remains a host UI boundary.
    pub fn set_web_stage_source(&mut self, source: Option<&str>) {
        self.enable_now_playing_stage = source == Some("now-playing");
        self.enable_playercap_stage = source == Some("playercap");
    }
    pub fn set_player_cap_host(&mut self, host: impl Into<String>) {
        self.player_cap_host = host.into();
    }
    pub fn set_player_cap_player(&mut self, player: impl Into<String>) {
        self.player_cap_player = player.into();
    }
    pub fn set_player_cap_time_basis(&mut self, basis: PlayerCapTimeBasis) {
        self.player_cap_time_basis = basis;
    }
    pub fn set_player_cap_sticky(&mut self, sticky: bool) {
        self.player_cap_sticky = sticky;
    }
    pub fn set_web_obs_theme_mode(&mut self, mode: WebObsThemeMode) {
        self.web_obs_theme_mode = mode;
    }
    pub fn set_track_pill_mode(&mut self, mode: TrackPillMode) {
        self.track_pill_mode = mode;
    }
    /// `handleSetStageTrackPillTimeoutSec`: round, then clamp to 3–60.
    pub fn set_track_pill_timeout_sec(&mut self, sec: f64) {
        self.track_pill_timeout_sec = sec.round().clamp(3.0, 60.0) as u32;
    }
    pub fn set_track_pill_on_home(&mut self, enable: bool) {
        self.track_pill_on_home = enable;
    }
    pub fn set_track_pill_in_obs(&mut self, enable: bool) {
        self.track_pill_in_obs = enable;
    }
    pub fn set_obs_keep_main_window_animation(&mut self, enable: bool) {
        self.obs_keep_main_window_animation = enable;
    }
    pub fn set_track_pill_position(&mut self, position: Option<CardPosition>) {
        self.track_pill_position = position.and_then(|mut pos| {
            (pos.x.is_finite() && pos.y.is_finite()).then(|| {
                pos.x = pos.x.clamp(0.0, 1.0);
                pos.y = pos.y.clamp(0.0, 1.0);
                pos
            })
        });
    }
}

impl Domain for StageSettings {
    const FILE: &'static str = "stage.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::StageSettings;

    #[test]
    fn mode_source_missing_or_unknown_reads_stage_api() {
        assert_eq!(StageSettings::default().stage_mode_source(), "stage-api");
        let mut settings = StageSettings { mode_source: Some("bogus".to_owned()), ..StageSettings::default() };
        assert_eq!(settings.stage_mode_source(), "stage-api");
        settings.set_stage_mode_source("playercap");
        assert_eq!(settings.stage_mode_source(), "playercap");
    }

    #[test]
    fn first_enable_writes_default_source_only_once() {
        let mut settings = StageSettings::default();
        settings.set_stage_mode_enabled(true);
        assert_eq!(settings.mode_source.as_deref(), Some("stage-api"));
        settings.set_stage_mode_source("now-playing");
        settings.set_stage_mode_enabled(false);
        settings.set_stage_mode_enabled(true);
        assert_eq!(settings.mode_source.as_deref(), Some("now-playing"));
    }
}
