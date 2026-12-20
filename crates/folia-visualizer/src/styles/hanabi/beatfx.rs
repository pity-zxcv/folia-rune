// Original hanabi/hanabiBeatFx.ts: the two smart-beat effects as pure data and envelope math —
// beat-synced shells bloom in the upper sky every beat (downbeats launch from the bottom edge
// and bloom exactly on the beat), and the whole scene pushes in with an alternating sway. The
// full beat table decides where and how big, so the picture stays a pure function of time.

use super::catalog::burst_preset;
use super::types::{BurstKind, BurstSpec};
use crate::seed_hash::Rng;

/// One beat's shell (positions as fractions of the frame; the scene converts into whichever
/// shot it lands in).
#[derive(Debug, Clone)]
pub struct HanabiBeatShell {
    pub t: f64,
    pub downbeat: bool,
    pub sx: f64,
    pub sy: f64,
    pub spec: BurstSpec,
    /// Downbeats launch from the frame's bottom edge, arrival = t.
    pub launch: bool,
    pub seed: String,
}

/// The longest a beat shell lives from bloom to extinguished (seconds).
pub const HANABI_BEAT_SHELL_LIFE: f64 = 1.8;

const BEAT_KINDS: [BurstKind; 6] =
    [BurstKind::Botan, BurstKind::Senrin, BurstKind::Strobe, BurstKind::Star, BurstKind::Heart, BurstKind::Ring];
const DOWNBEAT_KINDS: [BurstKind; 5] =
    [BurstKind::Kiku, BurstKind::Ring, BurstKind::WillowRing, BurstKind::Crossette, BurstKind::Palm];

/// One beat's shell; beats in rhythm-less bars (accent gain 0) return None. `strength` is the
/// effect strength 0..2: particle count and radius both follow it, accent gain scales radius.
pub fn resolve_hanabi_beat_shell(
    t: f64,
    downbeat: bool,
    gain: f64,
    seed: &str,
    strength: f64,
) -> Option<HanabiBeatShell> {
    if gain <= 0.0 || strength <= 0.0 {
        return None;
    }
    let key = format!("{seed}:beat:{}", (t * 1000.0).round());
    let mut random = Rng::from_str(&key);
    let kinds: &[BurstKind] = if downbeat { &DOWNBEAT_KINDS } else { &BEAT_KINDS };
    let kind = kinds[(random.next() * kinds.len() as f64).floor() as usize % kinds.len()];
    let base = (random.next() * 5.0).floor() as u32;
    let colors: Vec<u32> = (0..3).map(|k| (k + base) % 5).collect();
    let size = (0.55 + 0.45 * gain) * (0.7 + 0.3 * strength);
    let preset = burst_preset(kind, colors);
    let spec = if downbeat {
        BurstSpec { count: (80.0 * (0.5 + 0.5 * strength)).round() as u32, radius: 0.2 * size, duration: 1.7, ..preset }
    } else {
        BurstSpec {
            count: (28.0 * (0.5 + 0.5 * strength)).round() as u32,
            radius: 0.09 * size,
            duration: 1.1,
            trail: 0.25,
            ..preset
        }
    };
    Some(HanabiBeatShell {
        t,
        downbeat,
        sx: if downbeat { 0.2 + random.next() * 0.6 } else { 0.06 + random.next() * 0.88 },
        sy: if downbeat { 0.12 + random.next() * 0.2 } else { 0.07 + random.next() * 0.36 },
        spec,
        launch: downbeat,
        seed: key,
    })
}

/// The first index in time-sorted events with t >= time.
pub fn first_beat_at_or_after(events: &[f64], time: f64) -> usize {
    events.partition_point(|t| *t < time)
}

pub const BEAT_PULSE_ZOOM: f64 = 0.035;
pub const BEAT_PULSE_DOWNBEAT_ZOOM: f64 = 0.045;
pub const BEAT_PULSE_KICK_DEG: f64 = 1.6;

pub struct BeatPulse {
    pub scale: f64,
    pub rotation: f64,
}

/// One frame's camera push: k / d are this effect's own beat / downbeat envelopes (0..2).
pub fn resolve_hanabi_beat_pulse(k: f64, d: f64, rotation_sign: f64) -> BeatPulse {
    BeatPulse {
        scale: 1.0 + BEAT_PULSE_ZOOM * k.max(0.0) + BEAT_PULSE_DOWNBEAT_ZOOM * d.max(0.0),
        rotation: (BEAT_PULSE_KICK_DEG * std::f64::consts::PI / 180.0) * k.max(0.0) * rotation_sign,
    }
}

/// Beat-clock envelope decay times (seconds), matching services/beatFx/clock.ts.
pub const BEAT_DECAY: f64 = 0.160;
pub const DOWNBEAT_DECAY: f64 = 0.200;
const WEAK_BEAT_FLOOR: f64 = 0.35;

/// The accent gain of one beat-table entry: absent accents read as a full beat, explicit
/// non-rhythmic bars rest, and the track dynamics scale multiplies the result.
pub fn beat_gain(downbeat: bool, impact: Option<f32>, rhythmic: Option<bool>, track_scale: Option<f32>) -> f64 {
    let _ = downbeat;
    if rhythmic == Some(false) {
        return 0.0;
    }
    let scale = f64::from(track_scale.unwrap_or(1.0)).clamp(0.0, 1.0);
    match impact {
        Some(impact) => (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * f64::from(impact).clamp(0.0, 1.0)) * scale,
        None => scale,
    }
}

/// Deterministic beat/downbeat envelopes at `time`, plus the alternating rotation sign.
/// This is the steady-state read of the original clock's event list: seeks and pauses do not
/// fire a backlog because only the events' ages at this time decide the envelopes.
pub fn pulse_envelopes(events: &[super::scene::SceneBeat], time: f64, strength: f64) -> (f64, f64, f64) {
    if strength <= 0.0 || events.is_empty() {
        return (0.0, 0.0, 1.0);
    }
    let mut beat = 0.0f64;
    let mut downbeat = 0.0f64;
    let mut fired = 0u64;
    for event in events.iter().filter(|event| event.t <= time) {
        fired += 1;
        let age = (time - event.t).max(0.0);
        let gain = event.gain * strength;
        beat = beat.max(gain * (-age / BEAT_DECAY * 2.3).exp());
        if event.downbeat {
            downbeat = downbeat.max(gain * (-age / DOWNBEAT_DECAY * 2.3).exp());
        }
    }
    let sign = if fired % 2 == 0 { 1.0 } else { -1.0 };
    (beat, downbeat, sign)
}

/// The clock's envelopes arrive multiplied by the first effect's strength; hanabi has two
/// beat readers, so each rescales to its own: divide the clock's out, multiply its own in.
pub fn rescale_beat_envelope(envelope: f64, clock_strength: f64, own_strength: f64) -> f64 {
    if clock_strength > 1e-3 { (envelope / clock_strength) * own_strength } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rhythmless_beats_bloom_nothing() {
        assert!(resolve_hanabi_beat_shell(1.0, false, 0.0, "s", 1.0).is_none());
        assert!(resolve_hanabi_beat_shell(1.0, false, 1.0, "s", 0.0).is_none());
    }

    #[test]
    fn deterministic_per_beat() {
        let a = resolve_hanabi_beat_shell(2.5, true, 1.0, "s", 1.0).unwrap();
        let b = resolve_hanabi_beat_shell(2.5, true, 1.0, "s", 1.0).unwrap();
        assert_eq!(a.sx, b.sx);
        assert_eq!(a.spec.kind, b.spec.kind);
        assert!(a.launch, "downbeats launch");
    }

    #[test]
    fn downbeats_are_bigger() {
        let down = resolve_hanabi_beat_shell(2.0, true, 1.0, "s", 1.0).unwrap();
        let beat = resolve_hanabi_beat_shell(2.5, false, 1.0, "s", 1.0).unwrap();
        assert!(down.spec.count > beat.spec.count);
        assert!(down.spec.radius > beat.spec.radius);
    }

    #[test]
    fn envelope_rescale() {
        assert!((rescale_beat_envelope(1.5, 1.0, 0.6) - 0.9).abs() < 1e-9);
        assert_eq!(rescale_beat_envelope(1.5, 0.0, 0.6), 0.0);
    }

    #[test]
    fn pulse_zooms_and_kicks() {
        let pulse = resolve_hanabi_beat_pulse(1.0, 0.5, -1.0);
        assert!(pulse.scale > 1.0 + BEAT_PULSE_ZOOM);
        assert!(pulse.rotation < 0.0);
    }

    #[test]
    fn partition_finds_first() {
        let events = [0.5, 1.0, 1.5, 2.0];
        assert_eq!(first_beat_at_or_after(&events, 1.2), 2);
        assert_eq!(first_beat_at_or_after(&events, 0.5), 0);
        assert_eq!(first_beat_at_or_after(&events, 3.0), 4);
    }
}
