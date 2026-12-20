// Tempo estimation from decoded audio: ShadeTube's onset-envelope autocorrelation and octave checks.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_core::AudioInput;
use realfft::{RealFftPlanner, num_complex::Complex};

use crate::AnalysisError;
use crate::audio::AudioReader;

/// Analysis sample rate; 512-sample frames every 128 samples give 86.1 envelope frames a second.
pub const RATE: u32 = 11025;
pub const MIN_BPM: f64 = 50.0;
pub const MAX_BPM: f64 = 210.0;
pub const MIN_CONFIDENCE: f64 = 0.08;

const BANDS: usize = 20;
const LOW_HZ: f64 = 40.0;
const HIGH_HZ: f64 = 5000.0;
const COMB_WEIGHTS: [f64; 4] = [1.0, 0.8, 0.6, 0.4];
const COMB_SUM: f64 = 2.8;
const PRIOR_CENTER: f64 = 120.0;
const PRIOR_OCTAVES: f64 = 1.4;
const UP_RATIO: f64 = 0.78;
const UP_RATIO_FAST: f64 = 0.92;
const FAST_BPM: f64 = 180.0;
const DOWN_RATIO: f64 = 0.55;
const MAX_HARMONICS: usize = 8;
const MIN_ONSETS: f64 = 0.15;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Estimate {
    /// Beats per minute at 0.1 resolution; zero means no steady beat was found.
    pub bpm: f64,
    /// How strongly the onset envelope repeats at the winning period, clamped to 0..1.
    pub confidence: f64,
}

/// Spectral-flux onset envelope of mono samples and its frame rate.
pub fn onset_envelope(mono: &[f32], rate: u32) -> Result<(Vec<f32>, f64), AnalysisError> {
    if rate < 4000 {
        return Ok((Vec::new(), 0.0));
    }
    let width = pow2_at_least((f64::from(rate) * 0.0464).round() as usize);
    let hop = width / 4;
    let frame_rate = f64::from(rate) / hop as f64;
    if mono.len() < width {
        return Ok((Vec::new(), frame_rate));
    }
    let frames = (mono.len() - width) / hop + 1;
    let rms =
        (mono.iter().map(|sample| f64::from(*sample) * f64::from(*sample)).sum::<f64>() / mono.len() as f64).sqrt();
    if rms < 1e-6 {
        return Ok((vec![0.0; frames], frame_rate));
    }
    let gain = 0.1 / rms;
    if mono.iter().any(|sample| !sample.is_finite()) {
        return Err(AnalysisError::Model("non-finite PCM cannot be analysed".to_owned()));
    }

    let window: Vec<f64> =
        (0..width).map(|index| 0.5 - 0.5 * (std::f64::consts::TAU * index as f64 / width as f64).cos()).collect();
    let high = HIGH_HZ.min(f64::from(rate) * 0.45);
    let mut edges = [0usize; BANDS + 1];
    for band in 0..=BANDS {
        let hz = LOW_HZ * (high / LOW_HZ).powf(band as f64 / BANDS as f64);
        edges[band] = ((hz * width as f64 / f64::from(rate)).round() as usize).clamp(1, width / 2);
        if band > 0 && edges[band] <= edges[band - 1] {
            edges[band] = (edges[band - 1] + 1).min(width / 2);
        }
    }

    let plan = RealFftPlanner::<f64>::new().plan_fft_forward(width);
    let mut input = plan.make_input_vec();
    let mut spectrum = plan.make_output_vec();
    let mut scratch = vec![Complex::default(); plan.get_scratch_len()];
    let mut flux = vec![0.0f32; frames];
    let mut previous = [0.0f32; BANDS];
    for frame in 0..frames {
        let start = frame * hop;
        for (index, target) in input.iter_mut().enumerate() {
            *target = f64::from(mono[start + index]) * window[index] * gain;
        }
        plan.process_with_scratch(&mut input, &mut spectrum, &mut scratch)
            .map_err(|error| AnalysisError::Model(error.to_string()))?;
        let mut difference = 0.0f64;
        for band in 0..BANDS {
            let width = edges[band + 1] - edges[band];
            let energy: f64 = spectrum[edges[band]..edges[band + 1]].iter().map(|bin| bin.norm_sqr()).sum();
            let magnitude = (energy / width as f64).sqrt();
            let current = (100.0 * magnitude).ln_1p() as f32;
            if frame > 0 {
                difference += (f64::from(current - previous[band])).max(0.0);
            }
            previous[band] = current;
        }
        flux[frame] = difference as f32;
    }

    // Remove the one-second moving average, then smooth triangularly so fractional beat periods keep their peaks.
    let mut prefix = vec![0.0f64; frames + 1];
    for (index, value) in flux.iter().enumerate() {
        prefix[index + 1] = prefix[index] + f64::from(*value);
    }
    let half = (frame_rate * 0.5).round() as usize;
    let mut high_pass = vec![0.0f32; frames];
    for index in 0..frames {
        let from = index.saturating_sub(half);
        let to = (index + half + 1).min(frames);
        let mean = (prefix[to] - prefix[from]) / (to - from) as f64;
        high_pass[index] = (f64::from(flux[index]) - mean).max(0.0) as f32;
    }
    const TRIANGLE: [f32; 5] = [1.0 / 9.0, 2.0 / 9.0, 3.0 / 9.0, 2.0 / 9.0, 1.0 / 9.0];
    let mut envelope = vec![0.0f32; frames];
    for index in 0..frames {
        let mut sum = 0.0;
        for (offset, weight) in TRIANGLE.iter().enumerate() {
            let at = index as i64 + offset as i64 - 2;
            if (0..frames as i64).contains(&at) {
                sum += weight * high_pass[at as usize];
            }
        }
        envelope[index] = sum;
    }
    Ok((envelope, frame_rate))
}

/// Autocorrelation-comb tempo estimate of an onset envelope; needs at least six seconds.
pub fn estimate_envelope(envelope: &[f32], frame_rate: f64) -> Estimate {
    let mut out = Estimate::default();
    let len = envelope.len();
    if frame_rate <= 0.0 || (len as f64) < frame_rate * 6.0 {
        return out;
    }
    let mean = envelope.iter().map(|value| f64::from(*value)).sum::<f64>() / len as f64;
    let centered: Vec<f64> = envelope.iter().map(|value| f64::from(*value) - mean).collect();
    let lag_min = frame_rate * 60.0 / MAX_BPM;
    let lag_max = frame_rate * 60.0 / MIN_BPM;
    let max_lag = ((len / 3 * 2) as f64).min((lag_max * 4.0).ceil() + 4.0) as usize;
    let mut acf = vec![0.0f64; max_lag + 1];
    for (lag, target) in acf.iter_mut().enumerate() {
        let count = len - lag;
        *target = centered[..count].iter().zip(&centered[lag..]).map(|(a, b)| a * b).sum::<f64>() / count as f64;
    }
    if acf[0] <= 1e-12 {
        return out;
    }
    let zero = acf[0];
    for value in &mut acf {
        *value /= zero;
    }

    let a = |lag: f64| {
        if lag < 0.0 || lag >= max_lag as f64 {
            return 0.0;
        }
        let index = lag as usize;
        let fraction = lag - index as f64;
        acf[index] * (1.0 - fraction) + acf[index + 1] * fraction
    };
    let comb = |period: f64| {
        COMB_WEIGHTS.iter().enumerate().map(|(index, weight)| weight * a(period * (index + 1) as f64)).sum::<f64>()
            / COMB_SUM
    };
    let peak_near = |lag: f64, radius: f64| {
        let low = (lag - radius).floor().max(1.0) as usize;
        let high = (lag + radius).ceil().min(max_lag as f64 - 1.0) as usize;
        if low > high {
            return lag;
        }
        let mut best = low;
        for index in low..=high {
            if acf[index] > acf[best] {
                best = index;
            }
        }
        let before = acf[best - 1];
        let at = acf[best];
        let after = acf[best + 1];
        let denominator = before - 2.0 * at + after;
        let delta =
            if denominator.abs() > 1e-12 { (0.5 * (before - after) / denominator).clamp(-0.5, 0.5) } else { 0.0 };
        best as f64 + delta
    };
    let prior = |bpm: f64| {
        let octaves = (bpm / PRIOR_CENTER).log2() / PRIOR_OCTAVES;
        (-0.5 * octaves * octaves).exp()
    };

    let mut best_period = 0.0;
    let mut best_score = f64::NEG_INFINITY;
    let mut period = lag_min;
    while period <= lag_max {
        let score = comb(period) * prior(60.0 * frame_rate / period);
        if score > best_score {
            best_score = score;
            best_period = period;
        }
        period += 0.125;
    }
    if best_period <= 0.0 {
        return out;
    }
    let mut period = peak_near(best_period, 1.0);

    // Prefer the half period when the events between beats are nearly as strong; otherwise prefer twice the period
    // when the envelope repeats there much more strongly than at the winning subdivision.
    let mut doubled = false;
    if 60.0 * frame_rate / (period / 2.0) <= MAX_BPM + 0.5 {
        let half = peak_near(period / 2.0, 1.0);
        let fast = 60.0 * frame_rate / half > FAST_BPM;
        let ratio = if fast { UP_RATIO_FAST } else { UP_RATIO };
        if a(half) >= ratio * a(period) && (!fast || comb(half) >= UP_RATIO_FAST * comb(period)) {
            period = half;
            doubled = true;
        }
    }
    if !doubled && 60.0 * frame_rate / (period * 2.0) >= MIN_BPM - 0.5 && 2.0 * period + 3.0 < max_lag as f64 {
        let twice = peak_near(period * 2.0, 2.0);
        if a(period) < DOWN_RATIO * a(twice) {
            period = twice;
        }
    }

    // Fit the harmonics' interpolated peaks through the origin; weak missing harmonics do not vote.
    let mut numerator = 0.0;
    let mut denominator = 0.0;
    for harmonic in 1..=MAX_HARMONICS {
        let target = period * harmonic as f64;
        if target + 2.0 >= max_lag as f64 {
            break;
        }
        let peak = peak_near(target, (0.5 * harmonic as f64).max(1.0));
        if a(peak) < 0.5 * a(period) && harmonic > 1 {
            continue;
        }
        numerator += harmonic as f64 * peak;
        denominator += (harmonic * harmonic) as f64;
    }
    if denominator > 0.0 {
        period = numerator / denominator;
    }
    out.confidence = a(period).clamp(0.0, 1.0);
    if mean < MIN_ONSETS {
        return Estimate::default();
    }
    if out.confidence < MIN_CONFIDENCE {
        return Estimate { bpm: 0.0, confidence: out.confidence };
    }
    out.bpm = (600.0 * frame_rate / period).round() / 10.0;
    out
}

/// Envelope construction plus tempo estimation.
pub fn estimate_samples(mono: &[f32], rate: u32) -> Result<Estimate, AnalysisError> {
    let (envelope, frame_rate) = onset_envelope(mono, rate)?;
    Ok(estimate_envelope(&envelope, frame_rate))
}

/// Decodes up to `max_seconds` from about 20% into an audio input and estimates its steady tempo.
///
/// A stream off a single-consumer host (its download is marked exclusive) is measured only after
/// the download completes: the analysis is background work whose latency does not matter, while
/// every reader piled onto the fragile window — probing, a mid-file seek, decoding ahead of
/// playback — is one more thing competing with the piecewise fetch the host barely tolerates.
pub fn measure_input(
    input: &AudioInput,
    max_seconds: f64,
    cancelled: Arc<AtomicBool>,
) -> Result<Estimate, AnalysisError> {
    if let Some(download) = &input.download
        && download.exclusive()
    {
        loop {
            if cancelled.load(Ordering::Acquire) {
                return Err(AnalysisError::Cancelled);
            }
            // Completion in either outcome: an errored download is done too, and the reader
            // below surfaces its failure exactly as it would have without the wait.
            if download.progress().1 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    let probe = folia_player::DecodedSource::open_input(input, cancelled.clone())?;
    let start = if probe.duration > max_seconds + 10.0 {
        (probe.duration * 0.2).min((probe.duration - max_seconds).max(0.0))
    } else {
        0.0
    };
    drop(probe);
    let mut reader = AudioReader::open_seeked(input, RATE, start, cancelled.clone())?;
    let wanted = (max_seconds.max(0.0) * f64::from(RATE)) as usize;
    let mut mono = Vec::with_capacity(wanted.min(4 * 60 * RATE as usize));
    let (mut left, mut right) = (Vec::new(), Vec::new());
    while mono.len() < wanted {
        if cancelled.load(Ordering::Acquire) {
            return Err(AnalysisError::Cancelled);
        }
        left.clear();
        right.clear();
        if reader.read(8192, &mut left, &mut right)? == 0 {
            break;
        }
        mono.extend(left.iter().zip(&right).map(|(left, right)| (*left + *right) * 0.5));
    }
    mono.truncate(wanted);
    if mono.len() < 8 * RATE as usize {
        return Ok(Estimate::default());
    }
    estimate_samples(&mono, RATE)
}

/// [`measure_input`] for a local file path.
pub fn measure_path(path: &Path, max_seconds: f64, cancelled: Arc<AtomicBool>) -> Result<Estimate, AnalysisError> {
    measure_input(&path.to_owned().into(), max_seconds, cancelled)
}

fn pow2_at_least(count: usize) -> usize {
    count.next_power_of_two()
}

#[cfg(test)]
mod tests {
    // The exclusive-download deferral: measurement of a single-consumer stream must not begin
    // while its download is still open, and must begin the moment it finishes.
    use super::*;
    use std::time::{Duration, Instant};

    /// A few seconds of 8 kHz mono WAV: a quiet sine, enough for the decoder, tempo irrelevant.
    fn write_wav(path: &Path, seconds: f64) -> u64 {
        let rate = 8_000u32;
        let frames = (seconds * f64::from(rate)) as usize;
        let data_len = (frames * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for frame in 0..frames {
            let wave = (frame as f64 * 440.0 * std::f64::consts::TAU / f64::from(rate)).sin() * 0.3;
            bytes.extend_from_slice(&((wave * 32_000.0) as i16).to_le_bytes());
        }
        std::fs::write(path, &bytes).unwrap();
        bytes.len() as u64
    }

    fn scratch_wav(name: &str) -> (std::path::PathBuf, u64) {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let path = std::env::temp_dir().join(format!("folia-tempo-test-{name}-{}-{nanos}.wav", std::process::id()));
        let len = write_wav(&path, 2.0);
        (path, len)
    }

    fn progressive_input(path: &Path, len: u64, exclusive: bool) -> (AudioInput, folia_core::Download) {
        let reader = std::fs::File::open(path).unwrap();
        let download = folia_core::Download::new(reader, Some(len));
        if exclusive {
            download.mark_exclusive();
        }
        // Every byte is already written, only the completion signal is missing: the deferral —
        // not data availability — is what keeps the measurement waiting.
        download.publish(len);
        let input = AudioInput {
            path: path.to_owned(),
            download: Some(download.clone()),
            resolved_via: None,
            replay_gain: None,
            clip_start_ms: None,
        };
        (input, download)
    }

    #[test]
    fn exclusive_download_is_measured_only_after_completion() {
        let (path, len) = scratch_wav("exclusive");
        let (input, download) = progressive_input(&path, len, true);
        let cancelled = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let measuring = {
            let input = input.clone();
            let cancelled = cancelled.clone();
            std::thread::spawn(move || {
                let result = measure_input(&input, 70.0, cancelled);
                let _ = tx.send(result);
            })
        };
        std::thread::sleep(Duration::from_millis(400));
        assert!(rx.try_recv().is_err(), "measurement must wait while the exclusive download is open");
        download.finish(Ok(()));
        let deadline = Instant::now() + Duration::from_secs(10);
        let result = loop {
            match rx.try_recv() {
                Ok(result) => break result,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    assert!(Instant::now() < deadline, "measurement never started after completion");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("measurement thread dropped the result"),
            }
        };
        result.unwrap();
        measuring.join().unwrap();
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn shared_download_is_measured_without_waiting_for_completion() {
        let (path, len) = scratch_wav("shared");
        let (input, _download) = progressive_input(&path, len, false);
        let cancelled = Arc::new(AtomicBool::new(false));
        let began = Instant::now();
        // Never finished at all: an ordinary progressive stream is measured as it fills.
        measure_input(&input, 70.0, cancelled).unwrap();
        assert!(began.elapsed() < Duration::from_secs(10), "measurement of a shared stream must not wait");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn exclusive_wait_stops_when_cancelled() {
        let (path, len) = scratch_wav("cancelled");
        let (input, _download) = progressive_input(&path, len, true);
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(measure_input(&input, 70.0, cancelled));
        });
        std::thread::sleep(Duration::from_millis(150));
        flag.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.try_recv() {
                Ok(result) => {
                    assert!(matches!(result, Err(AnalysisError::Cancelled)), "{result:?}");
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    assert!(Instant::now() < deadline, "cancellation never stopped the wait");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("measurement thread dropped the result"),
            }
        }
        let _ = std::fs::remove_file(&path);
    }
}
