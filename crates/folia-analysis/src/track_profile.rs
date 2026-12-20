// Offline transition-evidence measurement: one pass over decoded audio producing the automix profile.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use folia_core::AudioInput;
use folia_player::automix::profile::{KeyEstimate, TrackProfile};

use crate::AnalysisError;
use crate::audio::AudioReader;

pub const TRACK_PROFILE_VERSION: u32 = 10;
pub const PROFILE_SAMPLE_RATE: u32 = 22_050;
const FFT_SIZE: usize = 2048;
const HOP: usize = 512;
const FLUX_CEILING_HZ: f64 = 5000.0;
const CHROMA_MIN_HZ: f64 = 65.0;
const CHROMA_MAX_HZ: f64 = 2000.0;
const SILENCE_BELOW_PEAK_DB: f64 = 40.0;
const EDGE_WINDOW_SEC: f64 = 10.0;
const HOT_WINDOW_SEC: f64 = 1.5;
const HOT_EDGE_DB: f64 = 6.0;
const VOCAL_LOW_HZ: f64 = 300.0;
const VOCAL_HIGH_HZ: f64 = 3400.0;
const VOCAL_MIN_SEC: f64 = 0.8;
const VOCAL_SMOOTH_SEC: f64 = 0.5;
const VOCAL_RISE: f64 = 0.5;
const DOWNBEAT_CEILING_HZ: f64 = 150.0;
const ENDPOINT_CHROMA_SEC: f64 = 20.0;
const OUTRO_TEMPO_SEC: f64 = 30.0;
const HEAD_TEMPO_TOLERANCE: f64 = 0.1;
const CHROMA_MAX_FLATNESS: f64 = 0.28;
const NOVELTY_BIN_SEC: f64 = 1.0;
const NOVELTY_HALF_KERNEL: usize = 4;
const NOVELTY_MIN_KERNEL: usize = 2;
const NOVELTY_MIN_SEC: f64 = 2.0;
const NOVELTY_SIGMAS: f64 = 1.0;
const SILENCE_DB: f64 = -90.0;
const LUFS_OFFSET_DB: f64 = -0.691;
const BEATS_PER_BAR: f64 = 4.0;
const MIN_BPM: f64 = 60.0;
const MAX_BPM: f64 = 180.0;
const TEMPO_HARMONICS: usize = 4;
const PHASE_BEATS: usize = 96;
const DOWNBEAT_WINDOW_BARS: f64 = 24.0;
const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const RELATIVE_GATE_LU: f64 = 10.0;

fn modulo(value: f64, span: f64) -> f64 {
    value.rem_euclid(span)
}

fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

fn rms_db(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return SILENCE_DB;
    }
    let sum: f64 = samples.iter().map(|sample| f64::from(*sample) * f64::from(*sample)).sum();
    let rms = (sum / samples.len() as f64).sqrt();
    if rms > 0.0 { (20.0 * rms.log10()).max(SILENCE_DB) } else { SILENCE_DB }
}

fn fft(real: &mut [f64], imag: &mut [f64]) {
    let n = real.len();
    if n < 2 || imag.len() != n {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        let w_real = angle.cos();
        let w_imag = angle.sin();
        let mut i = 0usize;
        while i < n {
            let mut cur_real = 1.0;
            let mut cur_imag = 0.0;
            for k in 0..len / 2 {
                let a_real = real[i + k];
                let a_imag = imag[i + k];
                let b_real = real[i + k + len / 2] * cur_real - imag[i + k + len / 2] * cur_imag;
                let b_imag = real[i + k + len / 2] * cur_imag + imag[i + k + len / 2] * cur_real;
                real[i + k] = a_real + b_real;
                imag[i + k] = a_imag + b_imag;
                real[i + k + len / 2] = a_real - b_real;
                imag[i + k + len / 2] = a_imag - b_imag;
                let next_real = cur_real * w_real - cur_imag * w_imag;
                cur_imag = cur_real * w_imag + cur_imag * w_real;
                cur_real = next_real;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn spectral_flux(current: &[f32], previous: &[f32], bins: usize) -> f64 {
    let limit = bins.min(current.len()).min(previous.len());
    let mut flux = 0.0;
    for index in 0..limit {
        let now = if current[index].is_finite() { f64::from(current[index]) } else { SILENCE_DB };
        let before = if previous[index].is_finite() { f64::from(previous[index]) } else { SILENCE_DB };
        if now > before {
            flux += now - before;
        }
    }
    flux
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoEstimate {
    pub bpm: f64,
    pub period_sec: f64,
    pub confidence: f64,
    pub beat_offset_hops: usize,
}

fn tempo_prior(bpm: f64) -> f64 {
    (-0.5 * ((bpm / 120.0).log2() / 0.55).powi(2)).exp()
}

/// Tempo and beat phase from an onset-strength envelope, by harmonic-checked autocorrelation.
pub fn estimate_tempo(envelope: &[f64], hop_sec: f64) -> Option<TempoEstimate> {
    if !(hop_sec > 0.0) {
        return None;
    }
    let count = envelope.len();
    let min_lag = (60.0 / (MAX_BPM * hop_sec)).round().max(2.0) as usize;
    let max_lag = (60.0 / (MIN_BPM * hop_sec)).round() as usize;
    if count < max_lag * 3 || max_lag <= min_lag {
        return None;
    }
    let mean = envelope.iter().sum::<f64>() / count as f64;
    let mut centred = vec![0.0; count];
    let mut energy = 0.0;
    for (index, value) in envelope.iter().enumerate() {
        let centred_value = (value - mean).max(0.0);
        centred[index] = centred_value;
        energy += centred_value * centred_value;
    }
    if energy <= 0.0 {
        return None;
    }
    let top_lag = (count / 3).min(max_lag * TEMPO_HARMONICS);
    let mut correlation = vec![0.0; top_lag + 1];
    for lag in min_lag..=top_lag {
        let mut sum = 0.0;
        for index in lag..count {
            sum += centred[index] * centred[index - lag];
        }
        correlation[lag] = sum / (count - lag) as f64;
    }
    let mut best_lag = 0usize;
    let mut best_score = 0.0;
    let mut score_sum = 0.0;
    let mut scored = 0usize;
    for lag in min_lag..=max_lag.min(top_lag) {
        let mut sum = 0.0;
        for harmonic in 1..=TEMPO_HARMONICS {
            let at = lag * harmonic;
            if at > top_lag {
                break;
            }
            sum += correlation[at] / harmonic as f64;
        }
        let score = sum * tempo_prior(60.0 / (lag as f64 * hop_sec));
        score_sum += score;
        scored += 1;
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    let average = if scored > 0 { score_sum / scored as f64 } else { 0.0 };
    if best_lag == 0 || best_score <= 0.0 || average <= 0.0 {
        return None;
    }

    let refine_period = |lag: usize| -> f64 {
        for harmonic in (1..=TEMPO_HARMONICS).rev() {
            let centre = lag * harmonic;
            if centre + 1 > top_lag {
                continue;
            }
            let mut peak = centre;
            let from = (min_lag + 1).max(centre.saturating_sub(harmonic));
            let to = (top_lag - 1).min(centre + harmonic);
            for at in from..=to {
                if correlation[at] > correlation[peak] {
                    peak = at;
                }
            }
            if peak <= min_lag || peak >= top_lag {
                continue;
            }
            let before = correlation[peak - 1];
            let after = correlation[peak + 1];
            let curve = before - 2.0 * correlation[peak] + after;
            if curve >= 0.0 {
                continue;
            }
            let period = (peak as f64 + (before - after) / (2.0 * curve)) / harmonic as f64;
            if (period - lag as f64).abs() <= 0.5 {
                return period;
            }
        }
        lag as f64
    };
    let period = refine_period(best_lag);
    let mut beat_offset_hops = 0usize;
    let mut best_phase = -1.0;
    for offset in 0..best_lag {
        let mut sum = 0.0;
        for beat in 0..PHASE_BEATS {
            let index = (count as f64 - 1.0 - offset as f64 - beat as f64 * period).round() as isize;
            if index < 0 {
                break;
            }
            sum += centred[index as usize];
        }
        if sum > best_phase {
            best_phase = sum;
            beat_offset_hops = offset;
        }
    }
    Some(TempoEstimate {
        bpm: 60.0 / (period * hop_sec),
        period_sec: period * hop_sec,
        confidence: clamp((best_score / average - 1.0) / 2.0, 0.0, 1.0),
        beat_offset_hops,
    })
}

fn middle(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    values[values.len() / 2]
}

fn vote_phase(
    envelope: &[f64],
    hop_sec: f64,
    period_sec: f64,
    beat_offset_sec: f64,
    beats_per_bar: f64,
) -> Option<(usize, f64)> {
    let radius = ((period_sec / hop_sec) / 8.0).round().max(1.0) as isize;
    let at = |seconds: f64| -> Option<f64> {
        let centre = (seconds / hop_sec).round() as isize;
        if centre < 0 || centre as usize >= envelope.len() {
            return None;
        }
        let mut peak = envelope[centre as usize];
        for index in centre - radius..=centre + radius {
            if index >= 0 && (index as usize) < envelope.len() && envelope[index as usize] > peak {
                peak = envelope[index as usize];
            }
        }
        Some(peak)
    };
    let span = envelope.len() as f64 * hop_sec;
    let bar_sec = period_sec * beats_per_bar;
    let mut scores = Vec::new();
    for phase in 0..beats_per_bar as usize {
        let mut hits = Vec::new();
        let first = beat_offset_sec + phase as f64 * period_sec;
        let bars = ((span - first) / bar_sec).floor() as isize + 1;
        for bar in (bars - DOWNBEAT_WINDOW_BARS as isize).max(0)..bars {
            if let Some(value) = at(first + bar as f64 * bar_sec) {
                hits.push(value);
            }
        }
        scores.push(middle(&mut hits));
    }
    let mut best = 0usize;
    for phase in 1..scores.len() {
        if scores[phase] > scores[best] {
            best = phase;
        }
    }
    let mean = scores.iter().sum::<f64>() / scores.len() as f64;
    let window_start = ((span - DOWNBEAT_WINDOW_BARS * bar_sec) / hop_sec).round().max(0.0) as usize;
    let window_start = window_start.min(envelope.len().saturating_sub(1));
    let floor = envelope[window_start..].iter().sum::<f64>() / (envelope.len() - window_start) as f64;
    if !(mean > 0.0) || scores[best] < mean * 1.25 || scores[best] < floor * 1.5 {
        return None;
    }
    Some((best, scores[best] / mean))
}

/// Seconds from the start of the envelope to a downbeat, or none when the phases are indistinct.
pub fn estimate_downbeat(
    low_envelope: &[f64],
    hop_sec: f64,
    period_sec: f64,
    beat_offset_sec: f64,
    beats_per_bar: f64,
    harmonic_envelope: &[f64],
) -> Option<f64> {
    if !(hop_sec > 0.0) || !(period_sec > 0.0) || low_envelope.len() < (beats_per_bar * 4.0) as usize {
        return None;
    }
    let kick = vote_phase(low_envelope, hop_sec, period_sec, beat_offset_sec, beats_per_bar);
    let harmony = if harmonic_envelope.len() >= (beats_per_bar * 4.0) as usize {
        vote_phase(harmonic_envelope, hop_sec, period_sec, beat_offset_sec, beats_per_bar)
    } else {
        None
    };
    let winner = match (kick, harmony) {
        (None, None) => None,
        (Some(kick), None) => Some(kick),
        (None, Some(harmony)) => Some(harmony),
        (Some(kick), Some(harmony)) => Some(if harmony.1 > kick.1 { harmony } else { kick }),
    }?;
    let bar_sec = period_sec * beats_per_bar;
    Some(modulo(beat_offset_sec + winner.0 as f64 * period_sec, bar_sec))
}

fn k_weight_step(sample_rate: f64) -> impl FnMut(f64) -> f64 {
    let shelf_hz = 1681.974450955533;
    let shelf_gain_db = 3.999843853973347;
    let shelf_q = 0.7071752369554196;
    let k1 = (std::f64::consts::PI * shelf_hz / sample_rate).tan();
    let vh = 10f64.powf(shelf_gain_db / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let d0 = 1.0 + k1 / shelf_q + k1 * k1;
    let b = [
        (vh + (vb * k1) / shelf_q + k1 * k1) / d0,
        (2.0 * (k1 * k1 - vh)) / d0,
        (vh - (vb * k1) / shelf_q + k1 * k1) / d0,
    ];
    let a = [(2.0 * (k1 * k1 - 1.0)) / d0, (1.0 - k1 / shelf_q + k1 * k1) / d0];
    let hp_hz = 38.13547087602444;
    let hp_q = 0.5003270373238773;
    let k2 = (std::f64::consts::PI * hp_hz / sample_rate).tan();
    let d1 = 1.0 + k2 / hp_q + k2 * k2;
    let c = [(2.0 * (k2 * k2 - 1.0)) / d1, (1.0 - k2 / hp_q + k2 * k2) / d1];
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let (mut p1, mut p2, mut q1, mut q2) = (0.0, 0.0, 0.0, 0.0);
    move |x| {
        let y = b[0] * x + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = y;
        let z = y - 2.0 * p1 + p2 - c[0] * q1 - c[1] * q2;
        p2 = p1;
        p1 = y;
        q2 = q1;
        q1 = z;
        z
    }
}

fn k_weight(samples: &[f32], sample_rate: f64) -> Vec<f32> {
    let mut step = k_weight_step(sample_rate);
    samples.iter().map(|sample| step(f64::from(*sample)) as f32).collect()
}

fn gated_loudness(steps: &[f64]) -> f64 {
    let mut blocks = Vec::new();
    for index in 3..steps.len() {
        blocks.push((steps[index - 3] + steps[index - 2] + steps[index - 1] + steps[index]) / 4.0);
    }
    let lufs = |power: f64| LUFS_OFFSET_DB + 10.0 * power.log10();
    let mean_above = |gate: f64| {
        let mut sum = 0.0;
        let mut count = 0usize;
        for &block in &blocks {
            if block > 0.0 && lufs(block) > gate {
                sum += block;
                count += 1;
            }
        }
        if count > 0 { sum / count as f64 } else { 0.0 }
    };
    let audible = mean_above(ABSOLUTE_GATE_LUFS);
    if !(audible > 0.0) {
        return SILENCE_DB;
    }
    lufs(mean_above((lufs(audible) - RELATIVE_GATE_LU).max(ABSOLUTE_GATE_LUFS)))
}

fn measure_program_loudness(mid: &[f32], side: Option<&[f32]>, sample_rate: f64) -> Option<(f64, f64)> {
    let step_length = (sample_rate / 10.0).round() as usize;
    if step_length == 0 || mid.len() < step_length * 4 {
        return None;
    }
    let mut left = k_weight_step(sample_rate);
    let mut right = k_weight_step(sample_rate);
    let mut steps = Vec::new();
    let mut power = 0.0;
    let mut filled = 0usize;
    let mut peak = 0.0f64;
    for (index, &mid_sample) in mid.iter().enumerate() {
        let offset = side.and_then(|side| side.get(index)).copied().unwrap_or(0.0);
        let l = f64::from(mid_sample + offset);
        let r = f64::from(mid_sample - offset);
        peak = peak.max(l.abs()).max(r.abs());
        let wl = left(l);
        let wr = right(r);
        power += wl * wl + wr * wr;
        filled += 1;
        if filled == step_length {
            steps.push(power / step_length as f64);
            power = 0.0;
            filled = 0;
        }
    }
    Some((gated_loudness(&steps), peak))
}

const MAJOR_PROFILE: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR_PROFILE: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

fn correlate(a: &[f64; 12], b: &[f64; 12]) -> f64 {
    let mean_a = a.iter().sum::<f64>() / 12.0;
    let mean_b = b.iter().sum::<f64>() / 12.0;
    let mut top = 0.0;
    let mut left_sq = 0.0;
    let mut right_sq = 0.0;
    for index in 0..12 {
        let left = a[index] - mean_a;
        let right = b[index] - mean_b;
        top += left * right;
        left_sq += left * left;
        right_sq += right * right;
    }
    if left_sq > 0.0 && right_sq > 0.0 { top / (left_sq * right_sq).sqrt() } else { 0.0 }
}

/// Krumhansl-Schmuckler key estimate and margin-weighted confidence.
pub fn key_from_chroma(chroma: &[f64; 12]) -> KeyEstimate {
    let mut best_key = -1i32;
    let mut best_major = true;
    let mut best_score = f64::NEG_INFINITY;
    let mut runner_up = f64::NEG_INFINITY;
    for rotation in 0..12 {
        let mut rotated = [0.0; 12];
        for index in 0..12 {
            rotated[index] = chroma[(index + rotation) % 12];
        }
        for major in [true, false] {
            let score = correlate(&rotated, if major { &MAJOR_PROFILE } else { &MINOR_PROFILE });
            if score > best_score {
                runner_up = best_score;
                best_score = score;
                best_key = rotation as i32;
                best_major = major;
            } else if score > runner_up {
                runner_up = score;
            }
        }
    }
    if best_key < 0 || !best_score.is_finite() || best_score <= 0.0 {
        return KeyEstimate { key: -1, major: true, confidence: 0.0 };
    }
    let margin = if runner_up.is_finite() { (best_score - runner_up).max(0.0) } else { 0.0 };
    KeyEstimate {
        key: best_key,
        major: best_major,
        confidence: (best_score.max(0.0) * (margin / 0.15).min(1.0)).min(1.0),
    }
}

fn smooth(values: &[f64], window: usize) -> Vec<f64> {
    let half = window / 2;
    if half == 0 {
        return values.to_vec();
    }
    let mut prefix = vec![0.0; values.len() + 1];
    for (index, value) in values.iter().enumerate() {
        prefix[index + 1] = prefix[index] + value;
    }
    values
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let from = index.saturating_sub(half);
            let to = values.len().min(index + half + 1);
            (prefix[to] - prefix[from]) / (to - from) as f64
        })
        .collect()
}

fn first_sustained(centre: &[f64], hop_sec: f64) -> Option<f64> {
    if centre.is_empty() {
        return None;
    }
    let curve = smooth(centre, (VOCAL_SMOOTH_SEC / hop_sec).round() as usize);
    let low = curve.iter().copied().fold(f64::INFINITY, f64::min);
    let high = curve.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !(high - low > 0.02) {
        return None;
    }
    let threshold = low + (high - low) * VOCAL_RISE;
    let needed = (VOCAL_MIN_SEC / hop_sec).round().max(1.0) as usize;
    let mut run = 0usize;
    for (index, value) in curve.iter().enumerate() {
        if *value <= threshold {
            run = 0;
            continue;
        }
        run += 1;
        if run >= needed {
            return Some((index + 1 - run) as f64 * hop_sec);
        }
    }
    None
}

fn find_boundaries(bins: &[[f64; 12]], bin_sec: f64) -> Vec<f64> {
    let half = NOVELTY_HALF_KERNEL;
    if bins.len() < half * 2 + 3 {
        return Vec::new();
    }
    let unit: Vec<[f64; 12]> = bins
        .iter()
        .map(|bin| {
            let energy: f64 = bin.iter().map(|value| value * value).sum();
            let scale = if energy > 0.0 { 1.0 / energy.sqrt() } else { 0.0 };
            let mut out = [0.0; 12];
            for index in 0..12 {
                out[index] = bin[index] * scale;
            }
            out
        })
        .collect();
    let similarity = |a: usize, b: usize| (0..12).map(|index| unit[a][index] * unit[b][index]).sum::<f64>();
    let mut novelty = vec![0.0; bins.len()];
    let first = NOVELTY_MIN_KERNEL;
    let last = bins.len().saturating_sub(1 + NOVELTY_MIN_KERNEL);
    for centre in first..=last {
        let reach = half.min(centre).min(bins.len() - 1 - centre);
        let mut score = 0.0;
        let mut mass = 0.0;
        for a in -(reach as isize)..reach as isize {
            for b in -(reach as isize)..reach as isize {
                let sign = if (a < 0) == (b < 0) { 1.0 } else { -1.0 };
                let taper = (-(a * a + b * b) as f64 / (2.0 * (half as f64 / 2.0).powi(2))).exp();
                score += sign * taper * similarity((centre as isize + a) as usize, (centre as isize + b) as usize);
                mass += taper;
            }
        }
        novelty[centre] = if mass > 0.0 { score / mass } else { 0.0 };
    }
    let scored = &novelty[half..bins.len().saturating_sub(half)];
    if scored.is_empty() {
        return Vec::new();
    }
    let low = scored.iter().copied().fold(f64::INFINITY, f64::min);
    let high = scored.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if high - low < 1e-6 {
        return Vec::new();
    }
    let mean = scored.iter().sum::<f64>() / scored.len() as f64;
    let variance = scored.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / scored.len() as f64;
    let threshold = mean + NOVELTY_SIGMAS * variance.sqrt();
    let lean = |index: usize| {
        let left = novelty[index - 1];
        let right = novelty[index + 1];
        let curve = left - 2.0 * novelty[index] + right;
        if curve.abs() <= 1e-12 { 0.0 } else { ((left - right) / (2.0 * curve)).clamp(-0.5, 0.5) }
    };
    let earliest = (first + 1).max((NOVELTY_MIN_SEC / bin_sec).ceil() as usize);
    let mut boundaries = Vec::new();
    for index in earliest..last {
        if novelty[index] > novelty[index - 1] && novelty[index] >= novelty[index + 1] && novelty[index] > threshold {
            boundaries.push((index as f64 + lean(index)) * bin_sec);
        }
    }
    boundaries
}

fn over_bins(bin_count: usize, from: usize, to: usize, mut read: impl FnMut(usize)) {
    for index in from..to.min(bin_count) {
        read(index);
    }
}

fn slope_per_sec(values: &[f64], hop_sec: f64) -> f64 {
    let count = values.len();
    if count < 2 {
        return 0.0;
    }
    let mean_x = (count - 1) as f64 / 2.0;
    let mean_y = values.iter().sum::<f64>() / count as f64;
    let mut top = 0.0;
    let mut bottom = 0.0;
    for (index, value) in values.iter().enumerate() {
        let dx = index as f64 - mean_x;
        top += dx * (value - mean_y);
        bottom += dx * dx;
    }
    if bottom > 0.0 { (top / bottom) / hop_sec } else { 0.0 }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackEdges {
    pub lead_in: f64,
    pub sounding_end: f64,
    pub body_end: f64,
    pub starts_hot: bool,
    pub ends_hot: bool,
    pub intro_slope: f64,
    pub outro_slope: f64,
    pub loudness: f64,
    pub head_db: f64,
    pub tail_db: f64,
}

/// Everything about a track's two ends, from frame levels in dBFS.
pub fn measure_edges(levels: &[f64], hop_sec: f64, frame_sec: f64) -> Option<TrackEdges> {
    if levels.is_empty() || !(hop_sec > 0.0) {
        return None;
    }
    let peak = levels.iter().copied().fold(SILENCE_DB, f64::max);
    if peak <= SILENCE_DB {
        return None;
    }
    let floor = peak - SILENCE_BELOW_PEAK_DB;
    let first = levels.iter().position(|level| *level > floor)?;
    let last = levels.iter().rposition(|level| *level > floor)?;
    if last < first {
        return None;
    }
    let sounding = &levels[first..=last];
    let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let edge_frames = (EDGE_WINDOW_SEC / hop_sec).round().max(2.0) as usize;
    let hot_frames = (HOT_WINDOW_SEC / hop_sec).round().max(2.0) as usize;
    let average = mean(sounding);
    let head_len = edge_frames.min(sounding.len());
    let tail_start = sounding.len().saturating_sub(edge_frames);
    let hot_head_len = hot_frames.min(sounding.len());
    let hot_tail_start = sounding.len().saturating_sub(hot_frames);
    let mut prefix = vec![0.0; sounding.len() + 1];
    for (index, value) in sounding.iter().enumerate() {
        prefix[index + 1] = prefix[index] + value;
    }
    let holds_level_at = |end_exclusive: usize| {
        let from = end_exclusive.saturating_sub(hot_frames);
        (prefix[end_exclusive] - prefix[from]) / (end_exclusive - from) as f64 > average - HOT_EDGE_DB
    };
    let mut body = sounding.len();
    while body > 1 && !holds_level_at(body) {
        body -= 1;
    }
    let mut energy = 0.0;
    let mut counted = 0usize;
    for &level in levels {
        if level > SILENCE_DB {
            energy += 10f64.powf(level / 10.0);
            counted += 1;
        }
    }
    let integrated = |values: &[f64]| {
        if values.is_empty() {
            SILENCE_DB
        } else {
            let sum: f64 = values.iter().map(|level| 10f64.powf(level / 10.0)).sum();
            (10.0 * (sum / values.len() as f64).log10() + LUFS_OFFSET_DB).max(SILENCE_DB)
        }
    };
    Some(TrackEdges {
        lead_in: first as f64 * hop_sec,
        sounding_end: last as f64 * hop_sec + frame_sec,
        body_end: ((first + body - 1) as f64 * hop_sec + frame_sec).max(0.0),
        starts_hot: mean(&sounding[..hot_head_len]) > average - HOT_EDGE_DB,
        ends_hot: mean(&sounding[hot_tail_start..]) > average - HOT_EDGE_DB,
        intro_slope: slope_per_sec(&sounding[..head_len], hop_sec),
        outro_slope: slope_per_sec(&sounding[tail_start..], hop_sec),
        loudness: if counted > 0 { 10.0 * (energy / counted as f64).log10() + LUFS_OFFSET_DB } else { SILENCE_DB },
        head_db: integrated(&sounding[..head_len]),
        tail_db: integrated(&sounding[tail_start..]),
    })
}

/// Measures one decoded mono track. `side` is (L-R)/2 when stereo input is available.
pub fn analyse_track(mono: &[f32], sample_rate: u32, side: Option<&[f32]>, partial: bool) -> Option<TrackProfile> {
    let sample_rate_f = f64::from(sample_rate);
    let duration = mono.len() as f64 / sample_rate_f;
    if !(duration > 1.0) || sample_rate == 0 {
        return None;
    }
    let hop_sec = HOP as f64 / sample_rate_f;
    let bins = FFT_SIZE / 2;
    let bin_hz = sample_rate_f / FFT_SIZE as f64;
    let flux_bins = (FLUX_CEILING_HZ / bin_hz).round().max(8.0) as usize;
    let low_flux_bins = (DOWNBEAT_CEILING_HZ / bin_hz).round().max(4.0) as usize;
    let tone_edge_bins =
        [(250.0 / bin_hz).round().min(bins as f64) as usize, (4000.0 / bin_hz).round().min(bins as f64) as usize];
    let weighted = k_weight(mono, sample_rate_f);
    let program = measure_program_loudness(mono, side, sample_rate_f);
    let mut window = vec![0.0; FFT_SIZE];
    for (index, value) in window.iter_mut().enumerate() {
        *value = 0.5 - 0.5 * ((2.0 * std::f64::consts::PI * index as f64) / (FFT_SIZE - 1) as f64).cos();
    }
    let mut bin_pitch = vec![-1i8; bins];
    for (index, pitch) in bin_pitch.iter_mut().enumerate() {
        let hz = index as f64 * bin_hz;
        *pitch = if (CHROMA_MIN_HZ..=CHROMA_MAX_HZ).contains(&hz) {
            (12.0 * (hz / 440.0).log2() + 69.0).round().rem_euclid(12.0) as i8
        } else {
            -1
        };
    }
    let chroma_bins: Vec<usize> = (0..bins).filter(|index| bin_pitch[*index] >= 0).collect();
    let vocal_low_bin = (VOCAL_LOW_HZ / bin_hz).floor().max(1.0) as usize;
    let vocal_high_bin = (VOCAL_HIGH_HZ / bin_hz).ceil().min((bins - 1) as f64) as usize;
    let side = side.filter(|side| side.len() >= mono.len());
    let bin_count = (duration / NOVELTY_BIN_SEC).ceil().max(1.0) as usize;
    let mut section_bins = vec![[0.0f64; 12]; bin_count];
    let mut tone_bins = vec![[0.0f64; 3]; bin_count];
    let mut levels = Vec::new();
    let mut envelope = Vec::new();
    let mut low_envelope = Vec::new();
    let mut centre = Vec::new();
    let mut chroma_envelope = Vec::new();
    let mut chroma = [0.0f64; 12];
    let mut previous = vec![0.0f32; bins];
    let mut previous_chroma = [0.0f64; 12];
    let mut frame = vec![0.0f32; FFT_SIZE];
    let mut real = vec![0.0f64; FFT_SIZE];
    let mut imag = vec![0.0f64; FFT_SIZE];
    let mut spectrum = vec![0.0f32; bins];
    let mut magnitudes = vec![0.0f64; bins];
    let mut side_real = vec![0.0f64; FFT_SIZE];
    let mut side_imag = vec![0.0f64; FFT_SIZE];
    let mut frames = 0usize;

    let mut start = 0usize;
    while start + FFT_SIZE <= mono.len() {
        frame.copy_from_slice(&mono[start..start + FFT_SIZE]);
        levels.push(rms_db(&weighted[start..start + FFT_SIZE]));
        for index in 0..FFT_SIZE {
            real[index] = f64::from(frame[index]) * window[index];
            imag[index] = 0.0;
        }
        fft(&mut real, &mut imag);
        let bin_index = ((start as f64 / sample_rate_f) / NOVELTY_BIN_SEC).floor().min((bin_count - 1) as f64) as usize;
        let mut mid_band = 0.0;
        let mut peak = 0.0f64;
        for index in 0..bins {
            let magnitude = real[index].hypot(imag[index]);
            magnitudes[index] = magnitude;
            spectrum[index] =
                if magnitude > 0.0 { (20.0 * magnitude.log10()).max(SILENCE_DB) as f32 } else { SILENCE_DB as f32 };
            let power = magnitude * magnitude;
            if index < tone_edge_bins[0] {
                tone_bins[bin_index][0] += power;
            } else if index < tone_edge_bins[1] {
                tone_bins[bin_index][1] += power;
            } else {
                tone_bins[bin_index][2] += power;
            }
            if (vocal_low_bin..=vocal_high_bin).contains(&index) {
                mid_band += power;
            }
            if bin_pitch[index] >= 0 && magnitude > peak {
                peak = magnitude;
            }
        }
        let floor = peak * 1e-3;
        let mut arithmetic = 0.0;
        let mut log_sum = 0.0;
        for &index in &chroma_bins {
            let magnitude = magnitudes[index].max(floor);
            arithmetic += magnitude;
            log_sum += magnitude.ln();
        }
        let flatness = if arithmetic > 0.0 && !chroma_bins.is_empty() {
            (log_sum / chroma_bins.len() as f64).exp() / (arithmetic / chroma_bins.len() as f64)
        } else {
            1.0
        };
        let tonality = (1.0 - flatness / CHROMA_MAX_FLATNESS).max(0.0);
        let mut frame_chroma = [0.0f64; 12];
        if tonality > 0.0 {
            for &index in &chroma_bins {
                let contribution = magnitudes[index] * tonality;
                let pitch = bin_pitch[index] as usize;
                chroma[pitch] += contribution;
                section_bins[bin_index][pitch] += contribution;
                frame_chroma[pitch] += contribution;
            }
        }
        let chroma_sum: f64 = frame_chroma.iter().sum();
        let mut harmonic_change = 0.0;
        if chroma_sum > 0.0 {
            for pitch in 0..12 {
                let share = frame_chroma[pitch] / chroma_sum;
                harmonic_change += (share - previous_chroma[pitch]).max(0.0);
                frame_chroma[pitch] = share;
            }
            previous_chroma = frame_chroma;
        }
        if let Some(side) = side {
            for index in 0..FFT_SIZE {
                side_real[index] = f64::from(side[start + index]) * window[index];
                side_imag[index] = 0.0;
            }
            fft(&mut side_real, &mut side_imag);
            let mut side_band = 0.0;
            for index in vocal_low_bin..=vocal_high_bin {
                side_band += side_real[index] * side_real[index] + side_imag[index] * side_imag[index];
            }
            let total = mid_band + side_band;
            centre.push(if total > 0.0 { mid_band / total } else { 0.5 });
        }
        if frames > 0 {
            envelope.push(spectral_flux(&spectrum, &previous, flux_bins));
            low_envelope.push(spectral_flux(&spectrum, &previous, low_flux_bins));
            chroma_envelope.push(harmonic_change);
        }
        previous.copy_from_slice(&spectrum);
        frames += 1;
        start += HOP;
    }

    let edges = measure_edges(&levels, hop_sec, FFT_SIZE as f64 / sample_rate_f)?;
    let tempo = estimate_tempo(&envelope, hop_sec);
    let last_beat_sec = tempo.map_or(0.0, |tempo| {
        (envelope.len() as f64 - 1.0 - tempo.beat_offset_hops as f64) * hop_sec
            + FFT_SIZE as f64 / (2.0 * sample_rate_f)
    });
    let beat_offset =
        tempo.map_or(0.0, |tempo| if tempo.period_sec > 0.0 { modulo(last_beat_sec, tempo.period_sec) } else { 0.0 });
    let key = key_from_chroma(&chroma);
    let envelope_start_sec = FFT_SIZE as f64 / (2.0 * sample_rate_f);
    let bar_sec =
        tempo.map_or(0.0, |tempo| if tempo.period_sec > 0.0 { tempo.period_sec * BEATS_PER_BAR } else { 0.0 });
    let downbeat = if let Some(tempo) = tempo.filter(|_tempo| bar_sec > 0.0) {
        estimate_downbeat(
            &low_envelope,
            hop_sec,
            tempo.period_sec,
            modulo(beat_offset - envelope_start_sec, tempo.period_sec),
            BEATS_PER_BAR,
            &chroma_envelope,
        )
    } else {
        None
    };
    let tempo_frames = (OUTRO_TEMPO_SEC / hop_sec).round() as usize;
    let outro_tempo = if partial || envelope.len() <= tempo_frames {
        None
    } else {
        estimate_tempo(&envelope[envelope.len() - tempo_frames..], hop_sec)
    };
    let head_tempo = if envelope.len() > tempo_frames {
        tempo.and_then(|_| estimate_tempo(&envelope[..tempo_frames], hop_sec))
    } else {
        None
    };
    let head_downbeat = match (tempo, head_tempo) {
        (Some(tempo), Some(head)) if (head.period_sec / tempo.period_sec - 1.0).abs() <= HEAD_TEMPO_TOLERANCE => {
            estimate_downbeat(
                &low_envelope[..tempo_frames.min(low_envelope.len())],
                hop_sec,
                head.period_sec,
                modulo((tempo_frames as f64 - 1.0 - head.beat_offset_hops as f64) * hop_sec, head.period_sec),
                BEATS_PER_BAR,
                &chroma_envelope[..tempo_frames.min(chroma_envelope.len())],
            )
        }
        _ => None,
    };

    let first_bin = (edges.lead_in / NOVELTY_BIN_SEC).floor().max(0.0) as usize;
    let last_bin = (edges.sounding_end / NOVELTY_BIN_SEC).ceil().min(bin_count as f64) as usize;
    let chroma_over = |from: usize, to: usize| {
        let mut total = [0.0f64; 12];
        over_bins(bin_count, from, to, |bin| {
            for pitch in 0..12 {
                total[pitch] += section_bins[bin][pitch];
            }
        });
        key_from_chroma(&total)
    };
    let tone_over = |from: usize, to: usize| {
        let mut total = [0.0f64; 3];
        over_bins(bin_count, from, to, |bin| {
            for band in 0..3 {
                total[band] += tone_bins[bin][band];
            }
        });
        let all: f64 = total.iter().sum();
        if all > 0.0 { [total[0] / all, total[1] / all, total[2] / all] } else { [1.0 / 3.0; 3] }
    };
    let endpoint_bins = (ENDPOINT_CHROMA_SEC / NOVELTY_BIN_SEC) as usize;
    let tone_window = (EDGE_WINDOW_SEC / NOVELTY_BIN_SEC) as usize;
    let sections = find_boundaries(&section_bins, NOVELTY_BIN_SEC);
    let intro_key = chroma_over(first_bin, first_bin + endpoint_bins);
    let intro_tone = tone_over(first_bin, first_bin + tone_window);
    let outro_key = if partial { None } else { Some(chroma_over(last_bin.saturating_sub(endpoint_bins), last_bin)) };
    let outro_tone = if partial { None } else { Some(tone_over(last_bin.saturating_sub(tone_window), last_bin)) };

    Some(TrackProfile {
        partial,
        duration,
        lead_in: edges.lead_in,
        vocal_start: if side.is_some() { first_sustained(&centre, hop_sec) } else { None },
        section_start: sections.first().copied(),
        sections,
        lead_out: if partial { None } else { Some((duration - edges.sounding_end).max(0.0)) },
        body_out: if partial { None } else { Some((duration - edges.body_end).max(0.0)) },
        starts_hot: edges.starts_hot,
        ends_hot: if partial { None } else { Some(edges.ends_hot) },
        intro_slope: edges.intro_slope,
        outro_slope: if partial { None } else { Some(edges.outro_slope) },
        loudness: edges.loudness,
        program_loudness: program.map(|program| program.0),
        peak: program.map(|program| program.1),
        head_db: edges.head_db,
        tail_db: if partial { None } else { Some(edges.tail_db) },
        intro_tone,
        outro_tone,
        bpm: tempo.map(|tempo| tempo.bpm),
        outro_bpm: outro_tempo.map(|tempo| tempo.bpm),
        beat_offset,
        downbeat_offset: downbeat.map(|downbeat| modulo(downbeat + envelope_start_sec, bar_sec)),
        head_downbeat_offset: head_downbeat.map(|downbeat| modulo(downbeat + envelope_start_sec, bar_sec)),
        beats_per_bar: BEATS_PER_BAR as u32,
        key: key.key,
        major: key.major,
        key_confidence: key.confidence,
        intro_key,
        outro_key,
    })
}

pub const HEAD_PROFILE_SEC: f64 = 35.0;

fn analyse_input_window(
    input: &AudioInput,
    cancelled: Arc<AtomicBool>,
    seconds: Option<f64>,
    partial: bool,
) -> Result<Option<TrackProfile>, AnalysisError> {
    let mut reader = AudioReader::open(input, PROFILE_SAMPLE_RATE, cancelled)?;
    let limit = seconds
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map(|seconds| (seconds * f64::from(PROFILE_SAMPLE_RATE)).round() as usize);
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut read_left = Vec::new();
    let mut read_right = Vec::new();
    loop {
        read_left.clear();
        read_right.clear();
        let read = reader.read(4096, &mut read_left, &mut read_right)?;
        if read == 0 {
            break;
        }
        left.extend_from_slice(&read_left);
        right.extend_from_slice(&read_right);
        if limit.is_some_and(|limit| left.len() >= limit) || read < 4096 {
            break;
        }
    }
    let length = left.len().min(right.len());
    if length == 0 {
        return Ok(None);
    }
    let length = limit.map_or(length, |limit| length.min(limit));
    let mut mono = vec![0.0f32; length];
    let mut side = vec![0.0f32; length];
    for index in 0..length {
        mono[index] = (left[index] + right[index]) * 0.5;
        side[index] = (left[index] - right[index]) * 0.5;
    }
    Ok(analyse_track(&mono, PROFILE_SAMPLE_RATE, Some(&side), partial))
}

/// Decodes an input at the profile rate and measures its automix evidence without opening a device.
pub fn analyse_input(input: &AudioInput, cancelled: Arc<AtomicBool>) -> Result<Option<TrackProfile>, AnalysisError> {
    analyse_input_window(input, cancelled, None, false)
}

/// Measures only the incoming track's opening, enough for lead-in, intro, key, tone and tempo evidence.
pub fn analyse_head_input(
    input: &AudioInput,
    cancelled: Arc<AtomicBool>,
) -> Result<Option<TrackProfile>, AnalysisError> {
    analyse_input_window(input, cancelled, Some(HEAD_PROFILE_SEC), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click_track(bpm: f64, seconds: f64, rate: u32) -> Vec<f32> {
        let length = (seconds * f64::from(rate)) as usize;
        let mut out = vec![0.0; length];
        let period = 60.0 / bpm;
        let mut beat = 0.0;
        while beat < seconds {
            let centre = (beat * f64::from(rate)) as usize;
            for index in centre..(centre + 100).min(length) {
                let phase = (index - centre) as f64 / 100.0;
                out[index] += (1.0 - phase) as f32 * 0.8;
            }
            beat += period;
        }
        out
    }

    #[test]
    fn silent_and_constant_edges_are_honest() {
        assert_eq!(measure_edges(&[], 0.023, 0.093), None);
        assert_eq!(measure_edges(&[-90.0; 100], 0.023, 0.093), None);
        let levels = vec![-20.0; 100];
        let edges = match measure_edges(&levels, 0.1, 0.1) {
            Some(edges) => edges,
            None => return assert!(false, "constant levels should measure"),
        };
        assert!(edges.starts_hot);
        assert!(edges.ends_hot);
        assert!((edges.lead_in - 0.0).abs() < 1e-9);
    }

    #[test]
    fn fading_tail_is_not_hot_and_body_end_precedes_silence() {
        let mut levels = vec![-15.0; 150];
        for index in 110..150 {
            levels[index] = -15.0 - (index - 109) as f64 * 2.0;
        }
        levels.extend_from_slice(&[-90.0; 20]);
        let edges = match measure_edges(&levels, 0.1, 0.1) {
            Some(edges) => edges,
            None => return assert!(false, "fading levels should measure"),
        };
        assert!(!edges.ends_hot);
        assert!(edges.outro_slope < 0.0);
        assert!(edges.body_end < edges.sounding_end);
        assert!(edges.tail_db < edges.head_db);
    }

    #[test]
    fn autocorrelation_recovers_click_tempo() {
        let rate = 22_050;
        let samples = click_track(128.0, 35.0, rate);
        let mono: Vec<f32> = samples;
        let hop_sec = HOP as f64 / f64::from(rate);
        let mut envelope = Vec::new();
        let mut previous = vec![0.0f32; FFT_SIZE / 2];
        let mut real = vec![0.0; FFT_SIZE];
        let mut imag = vec![0.0; FFT_SIZE];
        let mut spectrum = vec![0.0f32; FFT_SIZE / 2];
        let mut first = true;
        let mut start = 0usize;
        while start + FFT_SIZE <= mono.len() {
            for index in 0..FFT_SIZE {
                real[index] = f64::from(mono[start + index]);
                imag[index] = 0.0;
            }
            fft(&mut real, &mut imag);
            for index in 0..FFT_SIZE / 2 {
                let magnitude = real[index].hypot(imag[index]);
                spectrum[index] =
                    if magnitude > 0.0 { (20.0 * magnitude.log10()).max(SILENCE_DB) as f32 } else { SILENCE_DB as f32 };
            }
            if first {
                first = false;
            } else {
                envelope.push(spectral_flux(&spectrum, &previous, 100));
            }
            previous.copy_from_slice(&spectrum);
            start += HOP;
        }
        let estimate = estimate_tempo(&envelope, hop_sec);
        assert!(estimate.is_some_and(|tempo| (tempo.bpm - 128.0).abs() < 2.0), "{estimate:?}");
    }

    #[test]
    fn c_major_chroma_selects_c_major() {
        let mut chroma = [0.0; 12];
        chroma[0] = 4.0;
        chroma[4] = 2.0;
        chroma[7] = 3.0;
        let key = key_from_chroma(&chroma);
        assert_eq!(key.key, 0);
        assert!(key.major);
        assert!(key.confidence > 0.0);
    }

    #[test]
    fn synthetic_song_yields_edges_tempo_and_key_together() {
        let rate = 22_050u32;
        let seconds = 20.0;
        let mut mono = vec![0.0f32; (seconds * f64::from(rate)) as usize];
        let mut beat = 1.0;
        while beat < 17.8 {
            let start = (beat * f64::from(rate)) as usize;
            let length = (0.32 * f64::from(rate)) as usize;
            for index in start..(start + length).min(mono.len()) {
                let time = (index - start) as f64 / f64::from(rate);
                let envelope = (1.0 - time / 0.32).powi(2) as f32;
                let t = index as f64 / f64::from(rate);
                let tone = (2.0 * std::f64::consts::PI * 261.63 * t).sin()
                    + 0.7 * (2.0 * std::f64::consts::PI * 329.63 * t).sin()
                    + 0.8 * (2.0 * std::f64::consts::PI * 392.0 * t).sin();
                mono[index] += (tone * 0.22) as f32 * envelope;
            }
            beat += 0.5;
        }
        let Some(profile) = analyse_track(&mono, rate, None, false) else {
            return assert!(false, "synthetic song produced no profile");
        };
        assert!((profile.lead_in - 1.0).abs() < 0.2, "lead-in {}", profile.lead_in);
        assert!(
            profile.lead_out.is_some_and(|lead_out| (lead_out - 2.0).abs() < 0.5),
            "lead-out {:?}",
            profile.lead_out
        );
        assert!(profile.bpm.is_some_and(|bpm| (bpm - 120.0).abs() < 3.0), "bpm {:?}", profile.bpm);
        assert_eq!(profile.key, 0, "key {}", profile.key);
        assert!(profile.major);
    }
}
