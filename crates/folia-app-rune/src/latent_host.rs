//! The latent background's host wiring: `LatentHostState` over `AppState`.
//!
//! Mapping truth (upstream `backgrounds/latent/LatentBackground.tsx` and the
//! iced shell's `shell/view.rs` ground assembly):
//!
//! - tuning comes from `visualizer.toml`'s `latent_background_tuning` table,
//!   read through the verified `LatentTuning::read` port (missing keys keep
//!   the upstream defaults)
//! - audio is the playback analyzer frame the visualizer scene already
//!   consumes; `paused` is the transport state
//! - `staticMode` freezes the driver exactly like the iced shell
//! - `player` is whether the player surface is showing — the upstream
//!   `dynamicOnlyInPlayer` gate reads it
//! - the cover palette feeds cover-derived color sources; empty degrades to
//!   the upstream theme-only fallback inside `resolve_colors`
//! - the background is active when `visualizerBackgroundMode` resolves to
//!   `latent` — the upstream default, so an unset preference produces it

use folia_visualizer::Background;
use folia_visualizer_rune::latent_producer::{LatentHostState, LatentInput};

use crate::state::AppState;

impl LatentHostState for AppState {
    fn latent_animating(&self) -> bool {
        // Strict-zero idle: the latent shader only changes when it is actually
        // painting (latent mode on the player surface, no cinema scene) and its
        // driver advances. The driver freezes in static mode and while paused
        // (input.paused pins the clock) — the one exception is the automix
        // handoff palette blend, which plays on its own progress even paused.
        if Background::resolve(self.settings.appearance.stored_background_mode()) != Background::Latent {
            return false;
        }
        let grid_home = matches!(self.nav, crate::state::NavSurface::Collection)
            && !self.library_nav.in_collection()
            && self.settings.home.library_suite == "grid";
        if self.cinema_scene_active() || (!matches!(self.nav, crate::state::NavSurface::Player) && !grid_home) {
            return false;
        }
        if self.config.static_mode {
            return false;
        }
        self.playback.is_playing() || self.playback.automix_handoff_progress.is_some()
    }

    fn latent_input(&mut self) -> Option<LatentInput> {
        // Only the latent mode paints through this producer; every other mode
        // leaves the slot unpainted (their producers are the pending slices).
        if Background::resolve(self.settings.appearance.stored_background_mode()) != Background::Latent {
            return None;
        }
        // The cinema scene replaces the whole player surface upstream — the
        // background never shows behind it.
        if self.cinema_scene_active() {
            return None;
        }
        // Upstream keeps the player visualizer mounted behind the grid home:
        // the suite is translucent and the home surface never reports full
        // player occlusion. Detail collection layers paint their own wall, so
        // only the unpushed home root joins the player surface here.
        let grid_home = matches!(self.nav, crate::state::NavSurface::Collection)
            && !self.library_nav.in_collection()
            && self.settings.home.library_suite == "grid";
        if !matches!(self.nav, crate::state::NavSurface::Player) && !grid_home {
            return None;
        }
        let tuning =
            folia_visualizer::LatentTuning::read(self.settings.visualizer.tables.get("latent_background_tuning"));
        let audio = self.playback.audio().clone();
        // `extractRepresentativeColors(coverUrl, 6)` — the population-weighted
        // median-cut palette, a different algorithm from the theme extraction.
        // Empty without artwork reads as the upstream no-cover fallback inside
        // `resolve_colors`.
        let target: Vec<folia_core::Rgb> = self
            .playback
            .current()
            .map(|track| {
                crate::capsule_host::representative_swatches(self, track.id as u64)
                    .iter()
                    .filter_map(|hex| {
                        let hex = hex.trim_start_matches('#');
                        u32::from_str_radix(hex, 16).ok().map(folia_core::Rgb::hex)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Upstream useBlendedColors: outside a handoff there is no transition
        // driving blendMs, so colours change at once; during one the blend
        // plays along the hand-off's own progress (progressSince curve — the
        // port's progress already carries the hand-off easing). The snapshot
        // at the blend's start is what is on screen, so a mid-blend change
        // blends on from there.
        let handoff = self.playback.automix_handoff_progress;
        let cover = if let Some(progress) = handoff {
            if self.latent_blend_from.is_none() {
                // Handoff just began: the blend starts from what the previous
                // song was showing. The target is the incoming song's palette
                // (the queue advances current at the handoff start upstream).
                self.latent_blend_from = Some(self.last_latent_colors.clone());
            }
            let from = self.latent_blend_from.clone().unwrap_or_default();
            target
                .iter()
                .enumerate()
                .map(|(index, to)| {
                    let Some(f) = from.get(index) else { return *to };
                    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * progress as f32).round() as u8;
                    folia_core::Rgb { r: mix(f.r, to.r), g: mix(f.g, to.g), b: mix(f.b, to.b) }
                })
                .collect()
        } else {
            self.latent_blend_from = None;
            target.clone()
        };
        self.last_latent_colors = cover.clone();
        Some(LatentInput {
            tuning,
            theme: self.config.theme.clone(),
            cover,
            audio,
            paused: !self.playback.is_playing(),
            static_mode: self.config.static_mode,
            player: matches!(self.nav, crate::state::NavSurface::Player),
        })
    }
}
