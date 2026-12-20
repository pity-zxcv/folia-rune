// crates/folia-analysis/src/stem_window.rs
// Separates one automix head/tail window out of a whole-track decode, ported from upstream
// stems.ts `cutWindow` + stemRange.ts `separateStemRange`: the shared segment grid, triangular
// overlap-add with per-sample weight normalisation, `other` as the residual, then int16
// peak-scaled storage with `vocalEnd` measured on the floats before quantisation.

use folia_core::{STEM_WINDOW_RATE, STEM_WINDOW_SEC, StemWindow, StemWindowRole};
use folia_player::automix::stem_gesture::{CELL_SEC, envelope_of, last_vocal_moment};

use crate::htdemucs::{Htdemucs, Stems};
use crate::stem_range;
use crate::stem_range::{STEM_SEGMENT, segment_window, segments_over};
use folia_core::StemSource;

/// Stem indices in the window's pcm arrays, matching upstream STEM_NAMES order.
pub const STEM_VOCALS: usize = 0;
pub const STEM_DRUMS: usize = 1;
pub const STEM_BASS: usize = 2;
pub const STEM_OTHER: usize = 3;

/// The media-time extent of the window a track of `total` samples would produce, without
/// separating anything: `(start_sample, length_samples)`.
pub fn window_extent(total: usize, role: StemWindowRole) -> (usize, usize) {
    let length = total.min((STEM_WINDOW_SEC * f64::from(STEM_WINDOW_RATE)).round() as usize);
    let start = if role == StemWindowRole::Tail { total - length } else { 0 };
    (start, length)
}

/// Weight-normalised overlap-add of every segment reaching into `[from, to)`, mirroring upstream
/// `separateStemRange`. Returns per-stem stereo floats over exactly that span, in stem order
/// vocals/drums/bass/other, where `other` is the residual of the mix minus the three model stems.
///
/// Inference is run by `run`, which separates one zero-padded grid segment — injected so tests
/// can drive the accumulation with synthetic stems.
pub fn separate_range(
    left: &[f32],
    right: &[f32],
    from: usize,
    to: usize,
    mut run: impl FnMut(&[f32], &[f32], usize) -> Option<Stems>,
) -> Option<[[Vec<f32>; 2]; 4]> {
    let total = left.len();
    if right.len() != total || to <= from || to > total {
        return None;
    }
    let span = to - from;
    let starts = stem_range::segment_starts(total);
    let window = segment_window();
    let indices = segments_over(total, from, to);
    if indices.is_empty() {
        return None;
    }
    let mut acc: [[Vec<f32>; 2]; 3] = std::array::from_fn(|_| [vec![0.0; span], vec![0.0; span]]);
    let mut weights = vec![0.0_f32; span];
    let mut in_left = vec![0.0_f32; STEM_SEGMENT];
    let mut in_right = vec![0.0_f32; STEM_SEGMENT];
    for index in indices {
        let start = starts[index];
        let n = STEM_SEGMENT.min(total - start);
        in_left.fill(0.0);
        in_right.fill(0.0);
        in_left[..n].copy_from_slice(&left[start..start + n]);
        in_right[..n].copy_from_slice(&right[start..start + n]);
        let stems = run(&in_left, &in_right, index)?;
        for (stem_index, source) in [StemSource::Drums, StemSource::Bass, StemSource::Vocals].into_iter().enumerate() {
            let Some((stem_left, stem_right)) = stems.stereo(source) else { continue };
            for (channel, samples) in [stem_left, stem_right].into_iter().enumerate() {
                for at in start..(start + n) {
                    if at < from || at >= to {
                        continue;
                    }
                    let weight = window[at - start];
                    acc[stem_index][channel][at - from] += samples[at - start] * weight;
                }
            }
        }
        for at in start..(start + n) {
            if at >= from && at < to {
                weights[at - from] += window[at - start];
            }
        }
    }
    // Divide each stem by the accumulated window weight — the moving-window average upstream
    // scores every segment by. `weight_at` agrees with the accumulated sum on the shared grid;
    // the accumulated sum is used directly since it costs nothing extra here.
    let stems_order = [StemSource::Vocals, StemSource::Drums, StemSource::Bass];
    let mut out: [[Vec<f32>; 2]; 4] = std::array::from_fn(|_| [vec![0.0; span], vec![0.0; span]]);
    for stem_index in 0..3 {
        for channel in 0..2 {
            for at in 0..span {
                let weight = weights[at].max(1e-8);
                out[stem_index][channel][at] = acc[stem_index][channel][at] / weight;
            }
        }
    }
    // Reorder into upstream STEM_NAMES order: the accumulation indexes drums=0, bass=1, vocals=2
    // after the model; the window wants vocals=0, drums=1, bass=2.
    let mut ordered: [[Vec<f32>; 2]; 4] = std::array::from_fn(|_| [vec![0.0; span], vec![0.0; span]]);
    for (window_index, source) in stems_order.into_iter().enumerate() {
        let acc_index = match source {
            StemSource::Drums => 0,
            StemSource::Bass => 1,
            StemSource::Vocals => 2,
            _ => continue,
        };
        for channel in 0..2 {
            ordered[window_index][channel].copy_from_slice(&out[acc_index][channel]);
        }
    }
    // `other` is a difference of four signals: the mix minus the three model stems.
    #[allow(clippy::needless_range_loop)]
    for channel in 0..2 {
        let mix: &[f32] = if channel == 0 { left } else { right };
        for at in 0..span {
            ordered[STEM_OTHER][channel][at] = mix[from + at]
                - ordered[STEM_VOCALS][channel][at]
                - ordered[STEM_DRUMS][channel][at]
                - ordered[STEM_BASS][channel][at];
        }
    }
    Some(ordered)
}

/// The model-backed segment runner used in production: zero-padded grid segment inference.
pub fn model_runner<'a>(model: &'a mut Htdemucs) -> impl FnMut(&[f32], &[f32], usize) -> Option<Stems> + 'a {
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    move |left, right, _index| model.run(left, right, &cancelled).ok()
}

/// Measures `vocalEnd` on a tail window's floats, before anything is quantised — upstream measures
/// the vocal stem's envelope against the SUM of the four stems, so quiet means quiet against what
/// else is playing.
pub fn measure_vocal_end(stems: &[[Vec<f32>; 2]; 4]) -> Option<f64> {
    let vocals = envelope_of(&[&stems[STEM_VOCALS][0], &stems[STEM_VOCALS][1]], STEM_WINDOW_RATE, CELL_SEC);
    let span = stems[STEM_VOCALS][0].len();
    let mut mix_left = vec![0.0_f32; span];
    let mut mix_right = vec![0.0_f32; span];
    for stem in stems.iter() {
        for at in 0..span {
            mix_left[at] += stem[0][at];
            mix_right[at] += stem[1][at];
        }
    }
    let mix = envelope_of(&[&mix_left, &mix_right], STEM_WINDOW_RATE, CELL_SEC);
    last_vocal_moment(&vocals, &mix, CELL_SEC)
}

/// Quantises one window's floats into the kept form: per-stem peak gain, int16 planar.
pub fn quantize_window(
    stems: &[[Vec<f32>; 2]; 4],
    from: f64,
    role: StemWindowRole,
    vocal_end: Option<f64>,
) -> StemWindow {
    let length = stems[0][0].len();
    let mut pcm: [Vec<i16>; 4] = std::array::from_fn(|_| Vec::new());
    let mut gain = [1.0_f32; 4];
    for stem in 0..4 {
        let peak = StemWindow::peak_of(&stems[stem][0], &stems[stem][1]);
        gain[stem] = peak;
        pcm[stem] = StemWindow::to_pcm(&stems[stem][0], &stems[stem][1], peak);
    }
    StemWindow { from, duration: length as f64 / f64::from(STEM_WINDOW_RATE), role, vocal_end, length, pcm, gain }
}

/// Separates one head/tail window out of a whole-track decode at the model rate. This is the
/// production entry point: extent, separation, vocalEnd, quantisation.
pub fn separate_window(model: &mut Htdemucs, left: &[f32], right: &[f32], role: StemWindowRole) -> Option<StemWindow> {
    let total = left.len();
    if total == 0 || right.len() != total {
        return None;
    }
    let (start, length) = window_extent(total, role);
    if length == 0 {
        return None;
    }
    let stems = separate_range(left, right, start, start + length, model_runner(model))?;
    let vocal_end = if role == StemWindowRole::Tail { measure_vocal_end(&stems) } else { None };
    let from = start as f64 / f64::from(STEM_WINDOW_RATE);
    Some(quantize_window(&stems, from, role, vocal_end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stem_range::STEM_STRIDE;

    /// A synthetic inference run: the "mix" split into deterministic stem shapes so the
    /// overlap-add reconstruction can be checked against the input.
    fn synthetic_run(left: &[f32], right: &[f32], _index: usize) -> Option<Stems> {
        // Flat layout per source in order: SEGMENT of L then SEGMENT of R.
        let scales = [(StemSource::Drums, 0.5_f32), (StemSource::Bass, 0.25), (StemSource::Vocals, 0.125)];
        let mut samples = Vec::new();
        for (_, scale) in scales {
            samples.extend(left.iter().map(|v| v * scale));
            samples.extend(right.iter().map(|v| v * scale));
        }
        Some(Stems::from_parts(samples, scales.iter().map(|(source, _)| *source).collect()))
    }

    #[test]
    fn extent_covers_thirty_seconds_at_ends() {
        let total = STEM_WINDOW_RATE as usize * 200;
        let (start, length) = window_extent(total, StemWindowRole::Tail);
        assert_eq!(length, STEM_WINDOW_RATE as usize * 30);
        assert_eq!(start + length, total);
        let (start, length) = window_extent(total, StemWindowRole::Head);
        assert_eq!(start, 0);
        assert_eq!(length, STEM_WINDOW_RATE as usize * 30);
        // A short track: the window is the whole track from zero either way.
        let short = STEM_WINDOW_RATE as usize * 10;
        let (start, length) = window_extent(short, StemWindowRole::Tail);
        assert_eq!((start, length), (0, short));
    }

    #[test]
    fn separation_reconstructs_weighted_stems() {
        // Two strides plus a bit: exercises overlap-add across segment boundaries.
        let total = STEM_STRIDE * 2 + 1000;
        let left: Vec<f32> = (0..total).map(|i| ((i as f32) * 0.01).sin() * 0.8).collect();
        let right = left.clone();
        let from = 100_usize;
        let to = total - 100;
        let Some(stems) = separate_range(&left, &right, from, to, synthetic_run) else {
            panic!("range separates");
        };
        let span = to - from;
        assert_eq!(stems[STEM_VOCALS][0].len(), span);
        // Interior positions (well inside the grid, away from edge taper): drums should be half
        // the mix, vocals an eighth — the weights normalise the triangular overlap away.
        let interior = STEM_STRIDE / 2;
        for at in (interior..span - interior).step_by(977) {
            let mix = left[from + at];
            let drums = stems[STEM_DRUMS][0][at];
            let vocals = stems[STEM_VOCALS][0][at];
            assert!((drums - mix * 0.5).abs() < 1e-4, "at {at}: drums {drums} vs {}", mix * 0.5);
            assert!((vocals - mix * 0.125).abs() < 1e-4, "at {at}: vocals {vocals} vs {}", mix * 0.125);
            // other = mix - d - b - v = 0.125 of the mix with this synthetic split.
            let other = stems[STEM_OTHER][0][at];
            assert!((other - mix * 0.125).abs() < 1e-4, "at {at}: other {other} vs {}", mix * 0.125);
        }
    }

    #[test]
    fn stems_sum_back_to_mix() {
        let total = STEM_STRIDE + 500;
        let left: Vec<f32> = (0..total).map(|i| ((i as f32) * 0.013).cos() * 0.6).collect();
        let right = left.clone();
        let Some(stems) = separate_range(&left, &right, 0, total, synthetic_run) else {
            panic!("range separates");
        };
        for at in (100..total - 100).step_by(331) {
            let sum = stems[STEM_VOCALS][0][at]
                + stems[STEM_DRUMS][0][at]
                + stems[STEM_BASS][0][at]
                + stems[STEM_OTHER][0][at];
            assert!((sum - left[at]).abs() < 1e-4, "at {at}: sum {sum} vs mix {}", left[at]);
        }
    }

    #[test]
    fn quantize_roundtrips_within_int16_error() {
        let length = 1000_usize;
        let stems: [[Vec<f32>; 2]; 4] = std::array::from_fn(|stem| {
            // Scales straddle 1.0: quiet stems keep gain 1 (never amplified), loud ones divide.
            let scale = 0.3 + stem as f32;
            [
                (0..length).map(|i| (i as f32 * 0.01).sin() * scale).collect(),
                (0..length).map(|i| (i as f32 * 0.011).cos() * scale).collect(),
            ]
        });
        let window = quantize_window(&stems, 12.5, StemWindowRole::Tail, Some(20.0));
        assert_eq!(window.length, length);
        assert!((window.from - 12.5).abs() < 1e-9);
        assert_eq!(window.vocal_end, Some(20.0));
        for stem in 0..4 {
            // Peak normalised: gain is the stem's peak, and the loudest int16 is near full scale.
            let expected_peak = (0.3 + stem as f32).max(1.0);
            assert!((window.gain[stem] - expected_peak).abs() < 0.01, "gain {} vs {expected_peak}", window.gain[stem]);
            let restored = window.channel_f32(stem, 0);
            for at in [100, 500, 900] {
                let error = (restored[at] - stems[stem][0][at]).abs();
                assert!(error < 1e-4, "stem {stem} at {at}: error {error}");
            }
        }
    }

    #[test]
    fn vocal_end_none_when_window_is_quiet() {
        let span = 4410_usize;
        let stems: [[Vec<f32>; 2]; 4] = std::array::from_fn(|_| [vec![0.0; span], vec![0.0; span]]);
        assert!(measure_vocal_end(&stems).is_none());
    }
}
