// Original pendoloClockworkMotion.ts: balance-wheel phase and the seconds-gear spring.
//
// Unlike metaphor, this is a carried simulation: the state advances frame by frame. With the
// smart-beat input the transmission and seconds gears turn against each other on the beats —
// one tooth per beat, a whole turn per downbeat — on an underdamped escapement that overshoots
// a little and settles, and the balance wheel swings metronome-like instead of riding the bass.
// Without the beat input every output is the pre-beat one. Only beats in bars with rhythm count.
use super::motion::MotionProfile;

pub struct ClockworkState {
    pub phase: f64,
    pub smoothed_bass: f64,
    pub second_gear_elapsed: f64,
    pub second_gear_step: i64,
    pub second_gear_angle: f64,
    pub second_gear_velocity: f64,
    /// Metronome swing: which side the balance swings to, how far, where it is.
    pub balance_direction: f64,
    pub balance_amplitude: f64,
    pub balance_angle: f64,
    pub balance_velocity: f64,
    /// The transmission gear's beat turn: target, angle and spring velocity, rad.
    pub trans_beat_target: f64,
    pub trans_beat_angle: f64,
    pub trans_beat_velocity: f64,
}

impl ClockworkState {
    pub fn new() -> Self {
        ClockworkState {
            phase: 0.0,
            smoothed_bass: 0.15,
            second_gear_elapsed: 0.0,
            second_gear_step: 0,
            second_gear_angle: 0.0,
            second_gear_velocity: 0.0,
            balance_direction: 1.0,
            balance_amplitude: 0.0,
            balance_angle: 0.0,
            balance_velocity: 0.0,
            trans_beat_target: 0.0,
            trans_beat_angle: 0.0,
            trans_beat_velocity: 0.0,
        }
    }
}

impl Default for ClockworkState {
    fn default() -> Self {
        Self::new()
    }
}

/// Teeth of the transmission and seconds gears: one step is one tooth.
const TRANS_TEETH: f64 = 24.0;
const SECOND_TEETH: f64 = 15.0;
/// The beat escapement: stiff and a little underdamped (damping ratio ~0.6), so a step lands in
/// ~0.1 s and overshoots by under a tenth before it settles — a light jolt. A whole turn ~0.3 s.
const BEAT_GEAR_STIFFNESS: f64 = 260.0;
const BEAT_GEAR_DAMPING: f64 = 19.0;
/// Metronome swing: amplitude at gain 0 and the share the gain adds, before the profile multiplier.
const SWING_BASE: f64 = 0.25;
const SWING_GAIN: f64 = 0.6;
const SWING_STIFFNESS: f64 = 140.0;
const SWING_DAMPING: f64 = 9.0;

/// What the beat clock fired since the last step (rhythmic beats only); gains are the strengths.
pub struct BeatInput {
    pub beats: u32,
    pub downbeats: u32,
    pub beat_gain: f64,
    pub downbeat_gain: f64,
}

pub struct MotionStep {
    pub bass: f64,
    pub bass_oscillation: f64,
    pub second_gear_angle: f64,
    /// Added to the transmission gear's turn; exactly 0 without beats.
    pub trans_beat_angle: f64,
    pub phase: f64,
}

/// Normalizes analyser bass values that may arrive as 0..1 or 0..255.
pub fn normalize_bass(value: f64) -> f64 {
    let norm = if value > 1.0 { value / 255.0 } else { value };
    norm.clamp(0.0, 1.0)
}

/// Advances balance-wheel phase and the seconds-gear spring toward the next tooth.
/// When paused, only the derived oscillation of the frozen state comes back.
pub fn step(
    state: &mut ClockworkState,
    dt: f64,
    raw_bass: f64,
    paused: bool,
    profile: &MotionProfile,
    beat: Option<&BeatInput>,
) -> MotionStep {
    let clamped_bass = normalize_bass(raw_bass);
    state.smoothed_bass += (clamped_bass - state.smoothed_bass) * (0.12 * profile.bass_response).min(0.24);
    let bass = state.smoothed_bass;

    // 1. Balance-wheel phase accumulation and harmonic swing (the audio bass regulator).
    if !paused {
        state.phase += dt * (2.8 + bass * 3.5 * profile.bass_response) * profile.balance_speed;
        if let Some(beat) = beat {
            // Against each other: the transmission gear forward, the seconds gear back. A downbeat
            // is a beat too; it turns both a whole turn instead of a tooth. The per-second count
            // waits where it is.
            if beat.downbeats > 0 {
                state.trans_beat_target += std::f64::consts::PI * 2.0;
                state.second_gear_step -= SECOND_TEETH as i64;
            } else if beat.beats > 0 {
                state.trans_beat_target += (std::f64::consts::PI * 2.0) / TRANS_TEETH;
                state.second_gear_step -= 1;
            }
            let second_target = state.second_gear_step as f64 * (std::f64::consts::PI * 2.0 / SECOND_TEETH);
            let damping = (-BEAT_GEAR_DAMPING * dt).exp();
            state.second_gear_velocity += (second_target - state.second_gear_angle) * BEAT_GEAR_STIFFNESS * dt;
            state.second_gear_velocity *= damping;
            state.second_gear_angle += state.second_gear_velocity * dt;
            state.trans_beat_velocity += (state.trans_beat_target - state.trans_beat_angle) * BEAT_GEAR_STIFFNESS * dt;
            state.trans_beat_velocity *= damping;
            state.trans_beat_angle += state.trans_beat_velocity * dt;
            if beat.beats > 0 || beat.downbeats > 0 {
                state.balance_direction = -state.balance_direction;
                let gain = if beat.downbeats > 0 { beat.downbeat_gain } else { beat.beat_gain };
                state.balance_amplitude = (SWING_BASE + SWING_GAIN * gain.min(1.0)) * profile.balance_amplitude;
            }
            let target = state.balance_direction * state.balance_amplitude;
            state.balance_velocity += (target - state.balance_angle) * SWING_STIFFNESS * dt;
            state.balance_velocity *= (-SWING_DAMPING * dt).exp();
            state.balance_angle += state.balance_velocity * dt;
        } else {
            state.second_gear_elapsed += dt;
            let completed = state.second_gear_elapsed.floor() as i64;
            if completed > 0 {
                state.second_gear_step += completed;
                state.second_gear_elapsed -= completed as f64;
            }
            let target = state.second_gear_step as f64 * (std::f64::consts::PI * 2.0 / 15.0);
            let displacement = target - state.second_gear_angle;
            state.second_gear_velocity += displacement * 92.0 * profile.escapement_spring * dt;
            state.second_gear_velocity *= (-13.0 * profile.escapement_damping * dt).exp();
            state.second_gear_angle += state.second_gear_velocity * dt;
        }
    }

    let bass_oscillation = if beat.is_some() {
        state.balance_angle
    } else {
        state.phase.sin() * (0.15 + bass * 0.70 * profile.bass_response) * profile.balance_amplitude
    };

    MotionStep {
        bass,
        bass_oscillation,
        second_gear_angle: state.second_gear_angle,
        trans_beat_angle: if beat.is_some() { state.trans_beat_angle } else { 0.0 },
        phase: state.phase,
    }
}
