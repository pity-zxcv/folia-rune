//! The cinema's host wiring: `CinemaHostState` over `AppState` — the per-frame
//! input assembly cross-checked against `cinemaRuntime.ts`'s frame callback.
//!
//! Mapping truth (upstream line references):
//!
//! - `running` = !paused (l131)
//! - `power`/`bass` = music power/bands, zeroed in calm mode — calm is
//!   `host.reducedMotion` upstream; the rune skeleton has no reduced-motion
//!   host flag yet, so calm is false and the pass-through is exact (documented)
//! - `lightsUp` = houseLights setting || queue-end latch (l145); the queue-end
//!   half waits on the queue engine — with no queue it can never latch, which
//!   is the exact behavior of upstream before the first queue ends
//! - `still` = host.staticMode || calm (l147) — same skeleton caveat
//! - `curtainsOnPause` = setting, default true (l102: `!== false`)
//! - `cove` = mixColors(WARM_WHITE, song dark accent, 0.4) — the accent comes
//!   from cover palette analysis, which is not wired yet; the fallback is the
//!   upstream default when a song has no theme: pure WARM_WHITE (the `??`
//!   fallback in coveOf is exactly this constant)
//! - `seat` = settings viewpoint; None falls to the preferred seat upstream too

use folia_ui_rune::cinema_reel::{self, COVE_MIX, WARM_WHITE};
use folia_visualizer_rune::cinema_producer::{CinemaHostState, CinemaInput, CoverFrame};

use crate::state::AppState;

/// `coveOf` reduced: warm white mixed toward the accent at COVE_MIX, output in
/// linear light (the renderer's colorspace). Without an accent — no artwork,
/// no palette — the upstream fallback is the pure warm white.
/// The song's dark-mode accent color in sRGB bytes — cinemaRuntime's
/// `dark accent` input to coveOf. None until the cover theme resolves.
fn theme_accent_srgb(s: &AppState) -> Option<(u8, u8, u8)> {
    let theme = crate::capsule_host::current_theme(s)?;
    let rgb = folia_ui_rune::thememath::parse_theme_color(&theme.dark.accent_color)?;
    Some((rgb.r as u8, rgb.g as u8, rgb.b as u8))
}

pub fn cove_linear(accent: Option<(u8, u8, u8)>) -> [f64; 3] {
    let mixed = match accent {
        Some((ar, ag, ab)) => {
            let mix = |w: u8, a: u8| (w as f64 * (1.0 - COVE_MIX) + a as f64 * COVE_MIX) / 255.0;
            [mix(WARM_WHITE.0, ar), mix(WARM_WHITE.1, ag), mix(WARM_WHITE.2, ab)]
        }
        None => [
            WARM_WHITE.0 as f64 / 255.0,
            WARM_WHITE.1 as f64 / 255.0,
            WARM_WHITE.2 as f64 / 255.0,
        ],
    };
    [
        rune::color::srgb_decode(mixed[0] as f32) as f64,
        rune::color::srgb_decode(mixed[1] as f32) as f64,
        rune::color::srgb_decode(mixed[2] as f32) as f64,
    ]
}

impl AppState {
    /// Assemble this frame's cinema input. Cover handoff: the producer's
    /// change-over animation runs when the track identity changes — detected
    /// here against the last handed-off id, matching upstream's songChange event.
    pub fn assemble_cinema_input(&mut self) -> CinemaInput {
        let cinema = &self.settings.scene.scene_options.cinema;
        let playing = self.playback.is_playing();
        let audio = self.playback.audio();
        let track_id = self.playback.current().map(|t| t.id.to_string());
        let cover = if track_id != self.cinema_last_track {
            self.cinema_last_track = track_id;
            self.playback.portrait().map(|p| {
                // The light sampling upstream reads the screen surface at 24x8 —
                // the reel light comes from what the screen shows, which is the
                // cover. Sampling the cover pixels directly at the same size is
                // the same input one step earlier (documented adaptation).
                let colors = sample_cover_thirds(p.width, p.height, &p.rgba);
                CoverFrame { width: p.width, height: p.height, pixels: p.rgba.to_vec(), colors }
            })
        } else {
            None
        };
        CinemaInput {
            look_drag: self.look_tracker.take(),
            seat: cinema.viewpoint.clone(),
            running: playing,
            power: audio.power as f64,
            bass: audio.bass as f64,
            lights_up: cinema.house_lights,
            still: false,
            curtains_on_pause: cinema.curtains_on_pause,
            cove: cove_linear(theme_accent_srgb(self)),
            cover,
            quality_dpr: cinema_quality_dpr(cinema.quality),
        }
    }
}

/// Downsample the cover to the 24x8 sample grid and run `third_colors` — the
/// upstream screen-light pipeline with the screen readback shortcut (see above).
fn sample_cover_thirds(width: u32, height: u32, rgba: &[u8]) -> [[f64; 3]; 3] {
    const SW: usize = cinema_reel::SAMPLE_WIDTH;
    const SH: usize = cinema_reel::SAMPLE_HEIGHT;
    let mut sample = vec![0u8; SW * SH * 4];
    for y in 0..SH {
        for x in 0..SW {
            // Nearest-neighbor box centers — the upstream canvas drawImage scaling
            // is bilinear; nearest is the documented approximation until the exact
            // filter matters in pixel verification.
            let sx = ((x as u64 * width as u64 + width as u64 / 2) / SW as u64).min(width as u64 - 1) as u32;
            let sy = ((y as u64 * height as u64 + height as u64 / 2) / SH as u64).min(height as u64 - 1) as u32;
            let src = (sy * width + sx) as usize * 4;
            let dst = (y * SW + x) * 4;
            if src + 4 <= rgba.len() {
                sample[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
            }
        }
    }
    cinema_reel::third_colors(&sample)
}

/// The manifest's quality presets (entry.ts) — the resolution multiplier fed to
/// setPixelRatio upstream.
pub fn cinema_quality_dpr(quality: folia_core::SceneQuality) -> f64 {
    match quality {
        folia_core::SceneQuality::Low => 1.0,
        folia_core::SceneQuality::Medium => 1.25,
        folia_core::SceneQuality::High => 1.5,
    }
}

impl CinemaHostState for AppState {
    fn cinema_animating(&self) -> bool {
        // The scene animates continuously while it is selected (camera drift
        // and audio-reactive light); off-scene the producer must not keep the
        // pipeline hot.
        self.cinema_scene_active()
    }

    fn cinema_input(&mut self) -> Option<CinemaInput> {
        // The cinema only produces when the scene is selected — the host decides.
        if !self.cinema_scene_active() {
            return None;
        }
        Some(self.assemble_cinema_input())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cove_fallback_is_pure_warm_white() {
        let cove = cove_linear(None);
        let expect = |c: u8| rune::color::srgb_decode(c as f32 / 255.0) as f64;
        assert_eq!(cove, [expect(WARM_WHITE.0), expect(WARM_WHITE.1), expect(WARM_WHITE.2)]);
    }

    #[test]
    fn quality_presets_match_the_manifest() {
        assert_eq!(cinema_quality_dpr(folia_core::SceneQuality::Low), 1.0);
        assert_eq!(cinema_quality_dpr(folia_core::SceneQuality::Medium), 1.25);
        assert_eq!(cinema_quality_dpr(folia_core::SceneQuality::High), 1.5);
    }

    #[test]
    fn cove_mixes_at_point_four() {
        // Pure black accent: 60% warm white remains.
        let cove = cove_linear(Some((0, 0, 0)));
        let expect = |c: u8| rune::color::srgb_decode((c as f32 * 0.6) / 255.0) as f64;
        assert!((cove[0] - expect(WARM_WHITE.0)).abs() < 1e-6);
    }
}
