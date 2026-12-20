//! The queue-collage preferences (`lattice.toml`) — upstream
//! useLatticeSettingsStore. Deliberately separate from runtime wall state.
//! Upstream note (2026-11-08/15): these keys are excluded from the
//! appearance config import/export by explicit user decision (OBS pages
//! cannot see the wall) — do not add them to config-code surfaces.

use serde::{Deserialize, Serialize};

use crate::Domain;

/// `LatticeWallForm` — poster wall or the ring of radio cards. Personal FM
/// always uses radio (N/A in the port — no FM).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WallForm {
    #[default]
    Poster,
    Radio,
}

pub const DEFAULT_POSTER_TINT_COLOR: &str = "#161419";

/// `clampPosterTintIntensity`.
pub fn clamp_poster_tint_intensity(value: f64) -> f64 {
    value.max(0.0).min(1.0)
}

/// `normalizePosterTintColor` — `#rrggbb` lowercase, default otherwise.
pub fn normalize_poster_tint_color(value: &str) -> String {
    let trimmed = value.trim();
    let valid = trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit());
    if valid {
        trimmed.to_lowercase()
    } else {
        DEFAULT_POSTER_TINT_COLOR.to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LatticeSettings {
    /// `lattice_vignette`.
    pub vignette: bool,
    /// `lattice_auto_focus_on_song_change`.
    pub auto_focus_on_song_change: bool,
    /// `lattice_lights_on`.
    pub lights_on: bool,
    /// `lattice_poster_tint_enabled`.
    pub poster_tint_enabled: bool,
    /// `lattice_poster_tint_use_custom_color`.
    pub poster_tint_use_custom_color: bool,
    /// `lattice_poster_tint_color`.
    pub poster_tint_color: String,
    /// `lattice_poster_tint_intensity` — clamped 0..=1 at use, stored default 0.5.
    pub poster_tint_intensity: f64,
    /// `lattice_badge_current_only` (#930) — only the playing song keeps its
    /// number badge. Default off.
    pub badge_current_only: bool,
    /// `wall_tools_queue_island_open` — the queue island's last open state;
    /// not a setting, rides along for the bravais <-> lattice handoff.
    pub queue_island_open: bool,
    /// `lattice_wall_form`.
    pub wall_form: WallForm,
    /// `lattice_radio_hide_upcoming` — upcoming cards face-down on the radio
    /// wall. Default off: a plain queue's upcoming order is known.
    pub radio_hide_upcoming: bool,
}

impl Default for LatticeSettings {
    fn default() -> Self {
        Self {
            vignette: true,
            auto_focus_on_song_change: true,
            lights_on: true,
            poster_tint_enabled: true,
            poster_tint_use_custom_color: false,
            poster_tint_color: DEFAULT_POSTER_TINT_COLOR.to_owned(),
            poster_tint_intensity: 0.5,
            badge_current_only: false,
            queue_island_open: false,
            wall_form: WallForm::Poster,
            radio_hide_upcoming: false,
        }
    }
}

impl LatticeSettings {
    pub fn normalized(mut self) -> Self {
        if !self.poster_tint_intensity.is_finite() {
            self.poster_tint_intensity = 0.5;
        } else {
            self.poster_tint_intensity = clamp_poster_tint_intensity(self.poster_tint_intensity);
        }
        self.poster_tint_color = normalize_poster_tint_color(&self.poster_tint_color);
        self
    }
}

impl Domain for LatticeSettings {
    const FILE: &'static str = "lattice.toml";
    const SCHEMA_VERSION: u32 = 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poster_tint_color_normalization() {
        assert_eq!(normalize_poster_tint_color("#A1B2C3"), "#a1b2c3");
        assert_eq!(normalize_poster_tint_color("  #161419 "), "#161419");
        assert_eq!(normalize_poster_tint_color("red"), DEFAULT_POSTER_TINT_COLOR);
        assert_eq!(normalize_poster_tint_color("#12345"), DEFAULT_POSTER_TINT_COLOR);
        assert_eq!(normalize_poster_tint_color("#1234567"), DEFAULT_POSTER_TINT_COLOR);
    }

    #[test]
    fn intensity_clamp() {
        assert_eq!(clamp_poster_tint_intensity(1.4), 1.0);
        assert_eq!(clamp_poster_tint_intensity(-0.2), 0.0);
        assert_eq!(clamp_poster_tint_intensity(0.5), 0.5);
    }
}
