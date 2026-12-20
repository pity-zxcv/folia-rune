// Exact gain and band curves of the browser automix renderer, expressed as reusable vectors.

pub const TONE_EDGE_HZ: [f64; 2] = [250.0, 4000.0];
pub const TONE_MID_HZ: f64 = 1000.0;
pub const BASS_KILL_DB: f64 = 24.0;
pub const SWEEP_OUT_HIGH_DB: f64 = 9.0;
pub const MAX_TILT_DB: f64 = 3.0;
pub const BLEND_HEADROOM_DB: f64 = 1.5;
pub const MAX_TRIM_DB: f64 = 6.0;
pub const THROW_FEEDBACK: f64 = 0.45;
pub const THROW_SEND: f64 = 0.6;
pub const THROW_OPEN_SEC: f64 = 0.15;
pub const TONE_RESET_SEC: f64 = 0.12;
const BASS_SWAP_WIDTH: f64 = 0.12;
const LOUD_OUTRO_DB: f64 = -14.0;
const QUIET_OUTRO_DB: f64 = -30.0;
const SILENT_TAIL_DB: f64 = -45.0;
pub const CROSSOVER_EARLY: f64 = 0.35;
pub const CROSSOVER_LATE: f64 = 0.55;
const BEAT_SNAP_TOLERANCE: f64 = 0.25;

fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// How far into the blend the two tracks should change places.
pub fn crossover_for(outgoing_db: Option<f64>) -> f64 {
    let Some(outgoing_db) = outgoing_db.filter(|db| db.is_finite()) else {
        return (CROSSOVER_EARLY + CROSSOVER_LATE) / 2.0;
    };
    if outgoing_db <= SILENT_TAIL_DB {
        return CROSSOVER_EARLY;
    }
    let loudness = clamp((outgoing_db - QUIET_OUTRO_DB) / (LOUD_OUTRO_DB - QUIET_OUTRO_DB), 0.0, 1.0);
    CROSSOVER_LATE + (CROSSOVER_EARLY - CROSSOVER_LATE) * loudness
}

/// dB to pull the outgoing deck down by so the incoming track is not buried under it.
pub fn trim_for_balance(outgoing_db: f64, incoming_db: f64) -> f64 {
    clamp(outgoing_db - incoming_db, 0.0, MAX_TRIM_DB)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendShapeInput {
    pub overlap: f64,
    pub outgoing_db: Option<f64>,
    pub next_beat_in: Option<f64>,
    pub period_sec: Option<f64>,
    pub min_overlap: f64,
    pub max_overlap: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendShape {
    pub overlap: f64,
    pub crossover: f64,
    pub snapped_to_beat: bool,
}

/// Moves the crossover onto a beat by adjusting length at most ﾂｱ25%, never the start.
pub fn plan_blend_shape(input: BlendShapeInput) -> BlendShape {
    let crossover = crossover_for(input.outgoing_db);
    let shape = BlendShape { overlap: input.overlap, crossover, snapped_to_beat: false };
    let (Some(next_beat), Some(period)) = (input.next_beat_in, input.period_sec) else { return shape };
    if !(period > 0.0) {
        return shape;
    }
    let low = input.min_overlap.max(input.overlap * (1.0 - BEAT_SNAP_TOLERANCE));
    let high = input.max_overlap.min(input.overlap * (1.0 + BEAT_SNAP_TOLERANCE));
    if low > high {
        return shape;
    }
    let target = input.overlap * crossover;
    let beat = next_beat + ((target - next_beat) / period).round() * period;
    if !(beat > 0.0) {
        return shape;
    }
    let overlap = beat / crossover;
    if overlap < low || overlap > high {
        return shape;
    }
    BlendShape { overlap, crossover, snapped_to_beat: true }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GainCurves {
    pub out: Vec<f32>,
    pub incoming: Vec<f32>,
}

/// Equal-power curves with an optional level plateau centred on the crossover.
pub fn build_crossfade_curves(crossover: f64, together: f64, points: usize) -> GainCurves {
    let points = points.max(2);
    let pivot = clamp(crossover, 0.15, 0.85);
    let held = clamp(together, 0.0, 0.8);
    let lead = pivot * (1.0 - held);
    let trail = pivot + (1.0 - pivot) * held;
    let mut out = vec![0.0; points];
    let mut incoming = vec![0.0; points];
    for (index, value) in out.iter_mut().enumerate() {
        let progress = index as f64 / (points - 1) as f64;
        let warped = if progress <= lead {
            (progress / lead.max(1e-3)) * 0.5
        } else if progress >= trail {
            0.5 + ((progress - trail) / (1.0 - trail).max(1e-3)) * 0.5
        } else {
            0.5
        };
        let angle = warped * std::f64::consts::FRAC_PI_2;
        let headroom = db_to_gain(-BLEND_HEADROOM_DB * (progress.clamp(0.0, 1.0) * std::f64::consts::PI).sin());
        *value = (angle.cos() * headroom) as f32;
        incoming[index] = (angle.sin() * headroom) as f32;
    }
    GainCurves { out, incoming }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BandBlendCurves {
    pub out: [Vec<f32>; 3],
    pub incoming: [Vec<f32>; 3],
}

/// Per-band dB shape for one blend, in low/mid/high order.
pub fn build_band_curves(
    crossover: f64,
    swap_bass: bool,
    sweep_out: bool,
    tilt_db: [f64; 2],
    points: usize,
) -> BandBlendCurves {
    let points = points.max(2);
    let seam = clamp(crossover, 0.15, 0.85);
    let width = (BASS_SWAP_WIDTH.min(seam).min(1.0 - seam)).max(0.02);
    let tilt_mid = clamp(tilt_db[0], -MAX_TILT_DB, MAX_TILT_DB);
    let tilt_high = clamp(tilt_db[1], -MAX_TILT_DB, MAX_TILT_DB);
    let zero = || vec![0.0; points];
    let mut out = [zero(), zero(), zero()];
    let mut incoming = [zero(), zero(), zero()];
    for index in 0..points {
        let progress = index as f64 / (points - 1) as f64;
        let handover = clamp((progress - (seam - width / 2.0)) / width, 0.0, 1.0);
        let leaving = clamp((progress - seam) / (1.0 - seam).max(1e-3), 0.0, 1.0).powi(2);
        let settling = clamp(1.0 - progress / seam.max(1e-3), 0.0, 1.0);
        if swap_bass {
            out[0][index] = (-BASS_KILL_DB * handover) as f32;
            incoming[0][index] = (-BASS_KILL_DB * (1.0 - handover)) as f32;
        }
        if sweep_out {
            out[2][index] = (-SWEEP_OUT_HIGH_DB * leaving) as f32;
        }
        incoming[1][index] = (tilt_mid * settling) as f32;
        incoming[2][index] = (tilt_high * settling) as f32;
    }
    BandBlendCurves { out, incoming }
}

/// Mid/high bend in dB that makes the incoming track arrive wearing the outgoing track's tone.
pub fn tone_tilt(outgoing: Option<&[f64; 3]>, incoming: Option<&[f64; 3]>) -> [f64; 2] {
    let (Some(outgoing), Some(incoming)) = (outgoing, incoming) else { return [0.0, 0.0] };
    let bend = |band: usize| {
        let a = outgoing[band];
        let b = incoming[band];
        if !(a > 0.0) || !(b > 0.0) { 0.0 } else { clamp(10.0 * (a / b).log10(), -MAX_TILT_DB, MAX_TILT_DB) }
    };
    [bend(1), bend(2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossover_uses_the_measured_tail_level() {
        assert_eq!(crossover_for(None), 0.45);
        assert_eq!(crossover_for(Some(-50.0)), 0.35);
        assert_eq!(crossover_for(Some(-30.0)), 0.55);
        assert_eq!(crossover_for(Some(-14.0)), 0.35);
        assert!((crossover_for(Some(-22.0)) - 0.45).abs() < 1e-9);
    }

    #[test]
    fn equal_power_curves_hold_constant_power() {
        let curves = build_crossfade_curves(0.45, 0.0, 65);
        for index in 0..65 {
            let progress = index as f64 / 64.0;
            let headroom = 10f64.powf(-1.5 * (progress * std::f64::consts::PI).sin() / 20.0) as f32;
            let power = curves.out[index] * curves.out[index] + curves.incoming[index] * curves.incoming[index];
            assert!((power - headroom * headroom).abs() < 1e-4, "{index} power {power}");
        }
        assert_eq!(curves.out[0], 1.0);
        assert_eq!(curves.incoming[0], 0.0);
        assert!((curves.out[64] - 0.0).abs() < 1e-6);
        assert!((curves.incoming[64] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn held_middle_is_flat_at_equal_power() {
        let curves = build_crossfade_curves(0.5, 0.6, 65);
        for index in 25..40 {
            let progress = index as f64 / 64.0;
            let headroom = 10f64.powf(-1.5 * (progress * std::f64::consts::PI).sin() / 20.0) as f32;
            let plateau = headroom * 0.5f32.sqrt();
            assert!((curves.out[index] - plateau).abs() < 1e-3, "{index} {}", curves.out[index]);
        }
    }

    #[test]
    fn bass_changes_hands_at_the_seam() {
        let bands = build_band_curves(0.5, true, true, [2.0, -2.0], 65);
        assert_eq!(bands.out[0][0], 0.0);
        assert!(bands.out[0][32] < -10.0);
        assert!(bands.incoming[0][0] < -20.0);
        assert_eq!(bands.out[2][0], 0.0);
        assert!(bands.out[2][64] < -8.9);
        assert!(bands.incoming[1][0] > 1.9);
        assert!(bands.incoming[1][64].abs() < 1e-6);
    }
}
