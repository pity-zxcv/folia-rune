// Port of the frame-driving half of konbiniSigns.ts — how bright every static sign is each
// frame. The flicker only touches the fascia and the pylon lightbox and is suppressed during
// the chorus, when everything burns brighter instead; the window neon pulses slowly and
// follows the beat groups. Text canvas repainting happens on song/theme changes, not frames.

use super::beat_fx::{BeatFrame, lightbox_group, neon_group};

/// Per-frame brightness levels for the static signs, all multipliers on their base levels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignLevels {
    pub fascia: f64,
    pub pylon: f64,
    pub neon: f64,
    /// The LED scroll speed multiplier — the chorus runs it faster.
    pub led_speed: f64,
}

/// Resolve this frame's sign levels.
///
/// `lift` brightens everything gently with the chorus and the audio follower. The flicker
/// schedule is skipped in the chorus (> 0.5 counts as inside) because the chorus lift already
/// reads as emphasis. The window neon breathes at 2.2 rad/s, swells in the chorus, and holds
/// steady in static mode. Beat groups: fascia follows lightbox group 2, pylon lightbox group
/// 0, the neon follows neon group 0 — they take turns coming up slowly.
pub fn sign_levels(
    chorus: f64,
    audio: f64,
    flicker: f64,
    ambient_time: f64,
    static_mode: bool,
    beat: &BeatFrame,
) -> SignLevels {
    let flicker = if chorus > 0.5 { 1.0 } else { flicker };
    let lift = 1.0 + 0.08 * chorus + 0.05 * audio;
    let neon_pulse = if static_mode { 1.0 } else { 0.85 + 0.15 * (ambient_time * 2.2).sin() + 0.4 * chorus };
    SignLevels {
        fascia: lift * lightbox_group(beat, 2),
        pylon: flicker * lift * lightbox_group(beat, 0),
        neon: neon_pulse * neon_group(beat, 0),
        led_speed: 1.0 + 0.5 * chorus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm_beat() -> BeatFrame {
        BeatFrame::normal()
    }

    #[test]
    fn flicker_suppressed_during_chorus() {
        let verse = sign_levels(0.0, 0.0, 0.4, 10.0, false, &calm_beat());
        let chorus = sign_levels(1.0, 0.0, 0.4, 10.0, false, &calm_beat());
        assert!(verse.pylon < 1.0, "the flicker dips the pylon");
        assert!(chorus.pylon >= 1.0, "the chorus overrides the dip: {}", chorus.pylon);
    }

    #[test]
    fn chorus_and_audio_lift_everything() {
        let quiet = sign_levels(0.0, 0.0, 1.0, 10.0, false, &calm_beat());
        let loud = sign_levels(1.0, 1.0, 1.0, 10.0, false, &calm_beat());
        assert!(loud.fascia > quiet.fascia);
        assert!(loud.pylon > quiet.pylon);
    }

    #[test]
    fn neon_breathes_and_swells_in_chorus() {
        let at_crest = sign_levels(0.0, 0.0, 1.0, std::f64::consts::FRAC_PI_2 / 2.2, false, &calm_beat());
        let at_trough = sign_levels(0.0, 0.0, 1.0, 3.0 * std::f64::consts::FRAC_PI_2 / 2.2, false, &calm_beat());
        assert!(at_crest.neon > at_trough.neon, "the pulse breathes");
        let chorus = sign_levels(1.0, 0.0, 1.0, std::f64::consts::FRAC_PI_2 / 2.2, false, &calm_beat());
        assert!(chorus.neon > at_crest.neon, "the chorus swells the neon");
    }

    #[test]
    fn static_mode_steadies_the_neon() {
        let a = sign_levels(0.0, 0.0, 1.0, 1.0, true, &calm_beat());
        let b = sign_levels(0.0, 0.0, 1.0, 99.0, true, &calm_beat());
        assert_eq!(a.neon, b.neon, "no breathing in static mode");
    }

    #[test]
    fn chorus_speeds_the_led() {
        let verse = sign_levels(0.0, 0.0, 1.0, 0.0, false, &calm_beat());
        let chorus = sign_levels(1.0, 0.0, 1.0, 0.0, false, &calm_beat());
        assert!(chorus.led_speed > verse.led_speed);
    }
}
