//! The sora starfield's host wiring: `SoraHostState` over `AppState`.
//! Same scoping as the other shared backgrounds (player surface, not cinema).

use folia_visualizer::Background;
use folia_visualizer_rune::sora_producer::{SoraHostState, SoraInput};

use crate::state::AppState;

impl SoraHostState for AppState {
    fn sora_input(&mut self) -> Option<SoraInput> {
        if Background::resolve(self.settings.appearance.stored_background_mode()) != Background::Sora {
            return None;
        }
        if self.cinema_scene_active() {
            return None;
        }
        if !matches!(self.nav, crate::state::NavSurface::Player) {
            return None;
        }
        let tuning = folia_visualizer::SoraTuning::read(self.settings.visualizer.tables.get("sora_background_tuning"));
        Some(SoraInput {
            theme: self.config.theme.clone(),
            blank: tuning.blank,
            daylight: false,
            paused: !self.playback.is_playing(),
            static_mode: self.config.static_mode,
        })
    }

    fn sora_animating(&self) -> bool {
        // Strict-zero idle: the starfield only changes while it is painting
        // (sora mode on the player surface, no cinema scene) and its clock
        // advances — the producer integrates unpaused wall-clock and holds
        // across pauses, so a paused or static frame is bit-identical.
        if Background::resolve(self.settings.appearance.stored_background_mode()) != Background::Sora {
            return false;
        }
        if self.cinema_scene_active() || !matches!(self.nav, crate::state::NavSurface::Player) {
            return false;
        }
        let tuning = folia_visualizer::SoraTuning::read(self.settings.visualizer.tables.get("sora_background_tuning"));
        !tuning.blank && !self.config.static_mode && self.playback.is_playing()
    }
}
