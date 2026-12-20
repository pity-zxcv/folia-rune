// Original pendoloMotionProfile.ts: per-intensity motion physics and the chorus emphasis.
use folia_core::AnimationIntensity;

pub struct MotionProfile {
    pub balance_speed: f64,
    pub balance_amplitude: f64,
    pub bass_response: f64,
    pub escapement_spring: f64,
    pub escapement_damping: f64,
    pub chorus_halo_opacity: f64,
    pub chorus_halo_scale: f64,
    pub chorus_glow: f64,
    pub chorus_transition: f64,
}

pub fn motion_profile(intensity: AnimationIntensity) -> MotionProfile {
    match intensity {
        AnimationIntensity::Calm => MotionProfile {
            balance_speed: 0.72,
            balance_amplitude: 0.58,
            bass_response: 0.62,
            escapement_spring: 0.72,
            escapement_damping: 1.2,
            chorus_halo_opacity: 0.22,
            chorus_halo_scale: 1.012,
            chorus_glow: 0.72,
            chorus_transition: 0.52,
        },
        AnimationIntensity::Chaotic => MotionProfile {
            balance_speed: 1.3,
            balance_amplitude: 1.42,
            bass_response: 1.38,
            escapement_spring: 1.3,
            escapement_damping: 0.84,
            chorus_halo_opacity: 0.5,
            chorus_halo_scale: 1.045,
            chorus_glow: 1.42,
            chorus_transition: 0.3,
        },
        _ => MotionProfile {
            balance_speed: 1.0,
            balance_amplitude: 1.0,
            bass_response: 1.0,
            escapement_spring: 1.0,
            escapement_damping: 1.0,
            chorus_halo_opacity: 0.34,
            chorus_halo_scale: 1.026,
            chorus_glow: 1.0,
            chorus_transition: 0.42,
        },
    }
}

pub struct ChorusPresentation {
    pub active: bool,
    pub accent_mix: f64,
    pub halo_opacity: f64,
    pub halo_scale: f64,
    pub glow: f64,
    pub transition: f64,
}

/// Keeps chorus emphasis limited to the lyric line currently being sung.
pub fn chorus_presentation(is_chorus: bool, playback_active: bool, profile: &MotionProfile) -> ChorusPresentation {
    let active = is_chorus && playback_active;
    ChorusPresentation {
        active,
        accent_mix: if active { 0.58 } else { 0.32 },
        halo_opacity: if active { profile.chorus_halo_opacity } else { 0.0 },
        halo_scale: if active { profile.chorus_halo_scale } else { 1.0 },
        glow: if active { profile.chorus_glow } else { 0.0 },
        transition: profile.chorus_transition,
    }
}
