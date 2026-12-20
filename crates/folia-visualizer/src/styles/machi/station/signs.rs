// Port of machi/scenes/station/stationSigns.ts — sign orchestration as pure logic: texture
// sizes and scalar levels, pylon repaint keys, ticker text choice, vacancy switching, neon
// group brightness, and the arrow bulbs' chase uniforms.

use crate::seed_hash::{hash_seed, hash01};
use crate::styles::machi::beat_fx::{BeatFrame, lightbox_group, neon_group};

use super::sign_paint::PylonRow;
use super::structures::StationPlacement;

/// One static sign texture specification. Width is fixed; height follows the face aspect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticSignSpec {
    pub width_px: u32,
    pub height_px: u32,
    /// MeshBasicMaterial's scalar color multiplier at full brightness.
    pub level: f64,
}

pub fn rounded_texture_height(width_px: u32, face: StationPlacement) -> u32 {
    (width_px as f64 * face.height / face.width).round() as u32
}

/// Texture specifications exactly as constructed in the original.
pub fn canopy_spec(face: StationPlacement) -> StaticSignSpec {
    StaticSignSpec { width_px: 1024, height_px: rounded_texture_height(1024, face), level: 0.82 }
}

pub fn pylon_spec(face: StationPlacement) -> StaticSignSpec {
    StaticSignSpec { width_px: 360, height_px: rounded_texture_height(360, face), level: 0.92 }
}

pub fn motel_specs(
    tall: StationPlacement,
    name: StationPlacement,
    vacancy: StationPlacement,
) -> (StaticSignSpec, StaticSignSpec, StaticSignSpec) {
    (
        StaticSignSpec { width_px: 256, height_px: rounded_texture_height(256, tall), level: 1.15 },
        StaticSignSpec { width_px: 640, height_px: rounded_texture_height(640, name), level: 1.1 },
        StaticSignSpec { width_px: 384, height_px: rounded_texture_height(384, vacancy), level: 1.1 },
    )
}

/// mm:ss with minutes capped at 99 and padded as in the original.
pub fn format_clock(seconds: f64) -> String {
    let total = seconds.floor().max(0.0) as u32;
    let minutes = (total / 60).min(99);
    format!("{:>2}:{:02}", minutes, total % 60)
}

/// The three price rows: playback clock, song length clock, current lyric number.
pub fn pylon_rows(song_time: f64, total_time: f64, line_index: isize) -> [PylonRow<'static>; 3] {
    // The strings are allocated by the caller-facing helper below; this fixed-label array is
    // assembled in pylon_row_values for exact keying. Kept for API parity and tests.
    let _ = (song_time, total_time, line_index);
    [
        PylonRow { label: "レギュラー", digits: "" },
        PylonRow { label: "ハイオク", digits: "" },
        PylonRow { label: "軽油", digits: "" },
    ]
}

pub fn pylon_row_values(song_time: f64, total_time: f64, line_index: isize) -> [String; 3] {
    [
        format_clock(song_time),
        format_clock(total_time),
        if line_index >= 0 { format!("{:>3}", line_index + 1) } else { "---".to_string() },
    ]
}

pub fn pylon_key(values: &[String; 3]) -> String {
    values.join("|")
}

/// Sign orchestration state: repaint only when the joined pylon values change; swap vacancy
/// only when the full/empty state changes.
#[derive(Debug, Default)]
pub struct StationSignOrchestration {
    pylon_key: String,
    full: bool,
}

impl StationSignOrchestration {
    /// Returns the new row values when they differ from the last painted key.
    pub fn pylon_repaint(&mut self, song_time: f64, total_time: f64, line_index: isize) -> Option<[String; 3]> {
        let values = pylon_row_values(song_time, total_time, line_index);
        let key = pylon_key(&values);
        if key == self.pylon_key {
            None
        } else {
            self.pylon_key = key;
            Some(values)
        }
    }

    /// Chorus over half switches NO on. Returns true when the texture must be swapped.
    pub fn vacancy_full(&mut self, chorus: f64) -> Option<bool> {
        let full = chorus > 0.5;
        if full == self.full {
            None
        } else {
            self.full = full;
            Some(full)
        }
    }

    pub fn is_full(&self) -> bool {
        self.full
    }
}

/// Taxi roof LED content: per-strip role from the original placements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxiStripRole {
    Ticker,
    Credits,
}

/// The credits strip's fixed text template.
pub fn credits_text(title: &str, artist: &str) -> String {
    let title = if title.is_empty() { "MACHI" } else { title };
    let artist_part = if artist.is_empty() { String::new() } else { format!(" — {artist}") };
    format!("♪ {title}{artist_part}   ◆   空車   ◆   ")
}

pub fn ticker_speed(chorus: f64) -> f64 {
    0.8 + 0.4 * chorus
}

/// Frame inputs for the sign brightness drivers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationSignFrame {
    pub ambient_time: f64,
    pub delta: f64,
    pub static_mode: bool,
    pub audio: f64,
    pub flicker: f64,
    pub artificial: f64,
}

/// Scalar color multipliers for the five static signs in one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticSignBrightness {
    pub motel_tall: f64,
    pub motel_name: f64,
    pub vacancy: f64,
    pub canopy: f64,
    pub pylon: f64,
    pub specs: SignLevels,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignLevels {
    pub motel_tall: f64,
    pub motel_name: f64,
    pub vacancy: f64,
    pub canopy: f64,
    pub pylon: f64,
}

pub const SIGN_LEVELS: SignLevels =
    SignLevels { motel_tall: 1.15, motel_name: 1.1, vacancy: 1.1, canopy: 0.82, pylon: 0.92 };

/// Resolve sign brightness exactly as update() does.
pub fn static_sign_brightness(frame: &StationSignFrame, beat: &BeatFrame, chorus: f64) -> StaticSignBrightness {
    let neon = (0.8 + 0.2 * frame.flicker) * (1.0 + 0.15 * chorus) * neon_group(beat, 0);
    StaticSignBrightness {
        motel_tall: SIGN_LEVELS.motel_tall * neon * frame.artificial,
        motel_name: SIGN_LEVELS.motel_name * frame.artificial * neon_group(beat, 1),
        vacancy: SIGN_LEVELS.vacancy * frame.artificial * neon_group(beat, 2),
        canopy: SIGN_LEVELS.canopy * (0.7 + 0.3 * frame.artificial) * lightbox_group(beat, 1),
        pylon: SIGN_LEVELS.pylon * (0.75 + 0.25 * frame.artificial) * lightbox_group(beat, 2),
        specs: SIGN_LEVELS,
    }
}

/// Arrow bulb shader constants, ported as data.
pub const BULB_RADIUS: f64 = 0.04;
pub const BULB_SEGMENTS: (u32, u32) = (8, 6);
pub const BULB_COUNT_PER_CYCLE: f64 = 4.0;
pub const BULB_CHASE_SPEED: f64 = 6.0;
pub const BULB_DIM: f64 = 0.18;
pub const BULB_LIT: f64 = 1.9;
pub const BULB_DEFAULT_COLOR: [f64; 3] = [1.0, 0.82, 0.48];

/// Vertex-shader chase state for one bulb index: fract((index - time*6)/4).
pub fn bulb_phase(index: usize, time: f64) -> f64 {
    let x = (index as f64 - time * BULB_CHASE_SPEED) / BULB_COUNT_PER_CYCLE;
    x - x.floor()
}

pub fn bulb_on(index: usize, time: f64) -> bool {
    bulb_phase(index, time) >= 0.5
}

/// Fragment multiplier before uLevel and the blended streetLight color.
pub fn bulb_brightness(index: usize, time: f64) -> f64 {
    if bulb_on(index, time) { BULB_LIT } else { BULB_DIM }
}

/// uTime is zero in static mode, otherwise ambient time.
pub fn bulb_time(frame: &StationSignFrame) -> f64 {
    if frame.static_mode { 0.0 } else { frame.ambient_time }
}

/// Hazard flashers: every 18 seconds a hashed window decides whether the car flashes for 6
/// seconds, at floor(local*2.8)%2 on/off cadence. `seed` is the song seed in string form.
pub fn hazard_on(time: f64, seed: &str) -> bool {
    let window = 18.0;
    let index = (time / window).floor().max(0.0) as u32;
    let key = hash_seed(&format!("hazard:{seed}"));
    if hash01(key, index, 0x21) > 0.5 {
        return false;
    }
    let local = time - index as f64 * window - hash01(key, index, 0x42) * 10.0;
    if !(0.0..=6.0).contains(&local) {
        return false;
    }
    (local * 2.8).floor() as i32 % 2 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(width: f64, height: f64) -> StationPlacement {
        StationPlacement { position: [0.0, 0.0, 0.0], rotation_y: 0.0, width, height }
    }

    #[test]
    fn texture_heights_follow_aspect_exactly() {
        assert_eq!(rounded_texture_height(1024, face(2.3, 0.34)), 151);
        let spec = canopy_spec(face(2.3, 0.34));
        assert_eq!((spec.width_px, spec.height_px, spec.level), (1024, 151, 0.82));
        let pylon = pylon_spec(face(1.92, 3.1));
        assert_eq!(pylon.width_px, 360);
        assert_eq!(pylon.level, 0.92);
    }

    #[test]
    fn clock_formatting_pads_and_caps() {
        assert_eq!(format_clock(0.0), " 0:00");
        assert_eq!(format_clock(75.9), " 1:15");
        assert_eq!(format_clock(6000.0), "99:00");
    }

    #[test]
    fn pylon_rows_and_repaint_key_change_only_on_new_values() {
        let values = pylon_row_values(65.0, 180.0, 4);
        assert_eq!(values, [" 1:05", " 3:00", "  5"]);
        assert_eq!(pylon_key(&values), " 1:05| 3:00|  5");
        let mut signs = StationSignOrchestration::default();
        assert!(signs.pylon_repaint(65.0, 180.0, 4).is_some());
        assert!(signs.pylon_repaint(65.0, 180.0, 4).is_none(), "same joined key skips repaint");
        assert!(signs.pylon_repaint(66.0, 180.0, 4).is_some(), "clock digit changed");
    }

    #[test]
    fn vacancy_swaps_only_at_state_edges() {
        let mut signs = StationSignOrchestration::default();
        assert_eq!(signs.vacancy_full(0.6), Some(true));
        assert_eq!(signs.vacancy_full(0.9), None);
        assert_eq!(signs.vacancy_full(0.2), Some(false));
    }

    #[test]
    fn credits_text_matches_the_taxi_template() {
        assert_eq!(credits_text("Title", "Artist"), "♪ Title — Artist   ◆   空車   ◆   ");
        assert_eq!(credits_text("", ""), "♪ MACHI   ◆   空車   ◆   ");
    }

    #[test]
    fn brightness_drivers_match_the_group_assignments() {
        let frame = StationSignFrame {
            ambient_time: 10.0,
            delta: 0.016,
            static_mode: false,
            audio: 0.5,
            flicker: 1.0,
            artificial: 0.8,
        };
        let mut beat = BeatFrame::normal();
        beat.neon_groups[0] = 2.0;
        beat.neon_groups[1] = 0.5;
        beat.neon_groups[2] = 1.5;
        let b = static_sign_brightness(&frame, &beat, 1.0);
        assert!((b.motel_tall - 1.15 * 1.15 * 2.0 * 0.8).abs() < 1e-9);
        assert!((b.motel_name - 1.1 * 0.8 * 0.5).abs() < 1e-9);
        assert!((b.vacancy - 1.1 * 0.8 * 1.5).abs() < 1e-9);
        assert!(b.canopy < 0.82, "lightbox group dimmed below normal");
    }

    #[test]
    fn bulb_chase_cycles_every_four_indices() {
        assert_eq!(bulb_on(0, 0.0), false);
        assert_eq!(bulb_on(2, 0.0), true);
        assert_eq!(bulb_brightness(2, 0.0), BULB_LIT);
        assert_eq!(bulb_on(6, 0.0), true, "period four");
        let frame = StationSignFrame {
            ambient_time: 7.0,
            delta: 0.0,
            static_mode: true,
            audio: 0.0,
            flicker: 1.0,
            artificial: 1.0,
        };
        assert_eq!(bulb_time(&frame), 0.0);
    }

    #[test]
    fn hazard_pattern_is_deterministic_bounded_and_alternating() {
        assert_eq!(hazard_on(12.3, "42"), hazard_on(12.3, "42"));
        let mut active = None;
        'outer: for seed in 0..20 {
            for step in 0..360 {
                let t = step as f64 * 0.05;
                if hazard_on(t, &seed.to_string()) {
                    active = Some((seed, t));
                    break 'outer;
                }
            }
        }
        let (seed, t) = active.expect("some seed/window flashes");
        assert!(!hazard_on(t + 6.1, &seed.to_string()), "the flash window lasts at most six seconds");
        let on = (0..40).filter(|i| hazard_on(*i as f64 * 0.5, &seed.to_string())).count();
        assert!(on <= 13, "at most half of one six-second run in 20 seconds: {on}");
    }
}
