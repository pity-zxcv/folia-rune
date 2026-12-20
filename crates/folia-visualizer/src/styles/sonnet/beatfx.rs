// Sonnet's share of 智能动感模式, ported from sonnetBeatFx.ts plus the envelope mechanics of
// services/beatFx/clock.ts. Seek-stable: the original advances a wall-clock clock, but the
// envelopes are dominated by the most recent fired events, so one scan of the beat list at the
// heard time rebuilds the same values. Camera punch follows the plain-beat envelope, the mono
// tear and glow flare the downbeat's.
use folia_core::BeatEvent;

use super::types::AnimationCue;

pub const ZOOM_PERCENT: f64 = 6.0;
pub const ROTATION_DEG: f64 = 0.6;
pub const DOWNBEAT_ZOOM_PERCENT: f64 = 5.0;
pub const TEAR: f64 = 0.6;
pub const TEAR_RATE: f64 = 24.0;
pub const FLARE: f64 = 0.7;
pub const BEAT_DECAY_MS: f64 = 160.0;
pub const DOWNBEAT_DECAY_MS: f64 = 200.0;
pub const WEAK_BEAT_FLOOR: f64 = 0.35;
pub const ICON_POP: f64 = 0.4;
pub const ICON_DECAY_MS: f64 = 300.0;

/// One frame of the beat effects, before the strengths are applied inside them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatFxFrame {
    /// Camera scale multiplier.
    pub zoom: f64,
    /// Extra camera rotation in radians.
    pub rotation: f64,
    /// Glitch amount from the downbeat envelope, 0 when idle.
    pub tear: f64,
    pub tear_seed: f64,
    /// 0..~0.7 glow flare added to the halo layer.
    pub flare: f64,
}

pub const IDLE_BEAT_FX_FRAME: BeatFxFrame =
    BeatFxFrame { zoom: 1.0, rotation: 0.0, tear: 0.0, tear_seed: 0.0, flare: 0.0 };

/// How high a beat's envelope peaks: the track scale without accents, else its impact over
/// the floor times that scale — resolveBeatFxAccentGain in the original beat clock.
fn accent_gain(event: &BeatEvent, track_scale: f64) -> f64 {
    if event.rhythmic == Some(false) {
        return 0.0;
    }
    match event.impact {
        Some(impact) => (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * f64::from(impact)) * track_scale,
        None => track_scale,
    }
}

fn beat_track_scale(beats: &[BeatEvent]) -> f64 {
    beats.iter().find_map(|event| event.track_scale).map_or(1.0, f64::from)
}

/// The last fired beat's punch shaping: low hits push in more, high hits tilt more, and the
/// beat before the downbeat (bar position 3) tilts half as much. Without accents it is 1.
fn beat_accent(beats: &[BeatEvent], time: f64) -> (f64, f64) {
    let Some(last) = beats.iter().filter(|event| event.time <= time).last() else {
        return (1.0, 1.0);
    };
    let (Some(low), Some(high)) = (last.tone_low, last.tone_high) else {
        return (1.0, 1.0);
    };
    let zoom = 0.85 + 0.3 * f64::from(low);
    let tilt = (0.7 + 0.6 * f64::from(high)) * if last.bar_pos == Some(3) { 0.5 } else { 1.0 };
    (zoom, tilt)
}

fn decay(elapsed_ms: f64, decay_ms: f64) -> f64 {
    (-elapsed_ms / decay_ms * 2.3).exp()
}

/// The plain-beat envelope at `time`: the strongest decaying peak of the beats at or before it.
/// Downbeats count as beats too, exactly like the original clock.
pub fn beat_envelope(beats: &[BeatEvent], time: f64) -> f64 {
    let mut strongest = 0.0f64;
    for event in beats.iter().filter(|event| event.time <= time) {
        if event.rhythmic == Some(false) {
            continue;
        }
        let elapsed_ms = (time - event.time).max(0.0) * 1000.0;
        strongest = strongest.max(accent_gain(event, beat_track_scale(beats)) * decay(elapsed_ms, BEAT_DECAY_MS));
    }
    if strongest < 1e-4 { 0.0 } else { strongest }
}

/// The downbeat envelope at `time`.
pub fn downbeat_envelope(beats: &[BeatEvent], time: f64) -> f64 {
    let mut strongest = 0.0f64;
    for event in beats.iter().filter(|event| event.downbeat && event.time <= time) {
        if event.rhythmic == Some(false) {
            continue;
        }
        let elapsed_ms = (time - event.time).max(0.0) * 1000.0;
        strongest = strongest.max(accent_gain(event, beat_track_scale(beats)) * decay(elapsed_ms, DOWNBEAT_DECAY_MS));
    }
    if strongest < 1e-4 { 0.0 } else { strongest }
}

/// The camera tilt swings left/right on every fired event; seek-stable as the parity of the
/// number of events at or before `time` (the original clock starts at +1 and flips per event).
pub fn rotation_sign(beats: &[BeatEvent], time: f64) -> f64 {
    let fired = beats.iter().filter(|event| event.time <= time).count();
    if fired % 2 == 0 { 1.0 } else { -1.0 }
}

/// resolveSonnetIconOnsetPop: latest lyric onset at or before `time`, decaying over ~300 ms.
/// Stateless like the original, so seeks rebuild the same envelope; cue order is not assumed.
pub fn icon_onset_pop(time: f64, cues: &[AnimationCue]) -> f64 {
    let mut last_at = f64::NEG_INFINITY;
    for cue in cues {
        if cue.at <= time && cue.at > last_at {
            last_at = cue.at;
        }
    }
    let elapsed_ms = (time - last_at) * 1000.0;
    if elapsed_ms >= 0.0 && elapsed_ms.is_finite() { (-elapsed_ms / ICON_DECAY_MS * 2.3).exp() } else { 0.0 }
}

/// resolveSonnetIconPopScale.
pub fn icon_pop_scale(k: f64) -> f64 {
    1.0 + ICON_POP * k * (1.15 - 0.15 * k)
}

/// The frame the effects pose, from the two envelopes. `wall_time` seeds the tear exactly like
/// the original's `performance.now()`; the strengths scale the beat-driven lines (轻拍 scales the
/// plain beat's share, 重拍 the downbeat's), matching how the original beat clock applies the
/// lensTear strengths to the two signals before the modes read them.
pub fn resolve_frame(
    k: f64,
    d: f64,
    sign: f64,
    wall_time: f64,
    light_strength: f64,
    heavy_strength: f64,
    accent: (f64, f64),
) -> BeatFxFrame {
    let k = k * light_strength;
    let d = d * heavy_strength;
    BeatFxFrame {
        zoom: 1.0 + (ZOOM_PERCENT / 100.0) * k * accent.0 + (DOWNBEAT_ZOOM_PERCENT / 100.0) * d,
        rotation: (ROTATION_DEG * std::f64::consts::PI / 180.0) * k * sign * accent.1,
        tear: if d > 0.02 { TEAR * d } else { 0.0 },
        tear_seed: (wall_time * TEAR_RATE).floor() % 997.0,
        flare: FLARE * d,
    }
}

/// The persistent-clock form of `beatFxFrame`: envelopes, rotation parity and fired-event accents
/// come from the shared wall-clock state machine rather than from scanning the timeline at `time`.
pub fn beat_fx_clock_frame(
    clock: &crate::beat_clock::Frame,
    wall_time: f64,
    strengths: [f32; 2],
    enabled: bool,
) -> Option<BeatFxFrame> {
    if !enabled || !clock.active {
        return None;
    }
    let latest = match (&clock.last_beat, &clock.last_downbeat) {
        (Some(beat), Some(downbeat)) => Some(if beat.time >= downbeat.time { beat } else { downbeat }),
        (Some(beat), None) => Some(beat),
        (None, Some(downbeat)) => Some(downbeat),
        (None, None) => None,
    };
    let accent = latest.map_or((1.0, 1.0), |event| {
        let (Some(low), Some(high)) = (event.tone_low, event.tone_high) else { return (1.0, 1.0) };
        let zoom = 0.85 + 0.3 * f64::from(low);
        let tilt = (0.7 + 0.6 * f64::from(high)) * if event.bar_pos == Some(3) { 0.5 } else { 1.0 };
        (zoom, tilt)
    });
    Some(resolve_frame(
        clock.beat_impact,
        clock.downbeat_impact,
        clock.rotation_sign,
        wall_time,
        f64::from(strengths[0]),
        f64::from(strengths[1]),
        accent,
    ))
}

/// The whole read at one heard time: envelopes, sign and the posed frame. Returns the idle frame
/// when the track carries no beats — the original answers null until the beat list is installed,
/// and callers keep their original frame.
pub fn beat_fx_frame(
    beats: Option<&[BeatEvent]>,
    time: f64,
    wall_time: f64,
    strengths: [f32; 2],
    enabled: bool,
) -> Option<BeatFxFrame> {
    let beats = beats?;
    if !enabled || beats.is_empty() {
        return None;
    }
    let k = beat_envelope(beats, time);
    let d = downbeat_envelope(beats, time);
    let sign = rotation_sign(beats, time);
    Some(resolve_frame(
        k,
        d,
        sign,
        wall_time,
        f64::from(strengths[0]),
        f64::from(strengths[1]),
        beat_accent(beats, time),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::sonnet::types::CueKind;

    fn cue(at: f64) -> AnimationCue {
        AnimationCue { at, duration: 0.2, kind: CueKind::Enter, segment_start: 0, segment_end: 1 }
    }

    #[test]
    fn icon_onset_pop_uses_latest_prior_cue_and_decays_like_the_original() {
        let cues = [cue(1.0), cue(2.0), cue(4.0)];
        assert_eq!(icon_onset_pop(0.9, &cues), 0.0);
        assert_eq!(icon_onset_pop(2.0, &cues), 1.0);
        let expected = (-150.0 / ICON_DECAY_MS * 2.3f64).exp();
        assert!((icon_onset_pop(2.15, &cues) - expected).abs() < 1e-12);
        assert!(icon_onset_pop(2.15, &cues) > icon_onset_pop(2.45, &cues));
    }

    #[test]
    fn icon_pop_scale_matches_original_curve() {
        assert_eq!(icon_pop_scale(0.0), 1.0);
        assert!((icon_pop_scale(1.0) - 1.4).abs() < 1e-12);
        assert!((icon_pop_scale(0.5) - (1.0 + 0.4 * 0.5 * (1.15 - 0.15 * 0.5))).abs() < 1e-12);
    }
}
