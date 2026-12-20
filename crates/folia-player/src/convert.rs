// Converts decoded blocks to the device's channel count and sample rate.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};

use crate::PlayerError;
use crate::source::Block;

const CHUNK_FRAMES: usize = 1024;
// Playback has a large real-time margin, so the converter favours stopband attenuation over CPU:
// a 256-point Blackman-Harris² sinc with cubic interpolation is rubato's high-quality preset.
const SINC_LENGTH: usize = 256;
const SINC_OVERSAMPLING_FACTOR: usize = 256;
const RESAMPLE_MAX_RELATIVE_RATIO: f64 = 1.0;

pub struct Converter {
    channels: usize,
    rate: u32,
    resampler: Option<StreamResampler>,
    mapped: Vec<f32>,
}

impl Converter {
    pub fn new(channels: usize, rate: u32) -> Self {
        Self { channels, rate, resampler: None, mapped: Vec::new() }
    }

    /// Drops buffered input, for a new track or after a seek.
    pub fn reset(&mut self) {
        self.mapped.clear();
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
    }

    /// Appends the block, converted to the device format, to `out`.
    pub fn push(&mut self, block: &Block<'_>, out: &mut Vec<f32>) -> Result<(), PlayerError> {
        if block.rate == self.rate {
            // A format must not change rate mid-stream; if one does, start over rather than
            // interpreting old-rate buffered input with the new rate.
            self.resampler = None;
            map_channels(block.samples, block.channels, self.channels, out);
            return Ok(());
        }

        if self.resampler.as_ref().is_none_or(|resampler| resampler.input_rate != block.rate) {
            self.resampler = Some(StreamResampler::new(block.rate, self.rate, self.channels)?);
        }
        let Some(resampler) = &mut self.resampler else {
            return Err(PlayerError::Resample("resampler was not created".to_owned()));
        };
        if block.channels == self.channels {
            return resampler.push(block.samples, out);
        }
        map_channels(block.samples, block.channels, self.channels, &mut self.mapped);
        resampler.push(&self.mapped, out)?;
        self.mapped.clear();
        Ok(())
    }

    /// Flushes the resampler at end of input. Besides the final partial input chunk this also
    /// removes the filter's startup delay, so the stream length and both endpoints stay aligned
    /// with the source instead of starting late and ending early.
    pub fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), PlayerError> {
        if let Some(resampler) = &mut self.resampler {
            resampler.finish(out)?;
        }
        Ok(())
    }
}

struct StreamResampler {
    process: Async<f32>,
    input_rate: u32,
    output_rate: u32,
    channels: usize,
    input_frames: usize,
    produced: usize,
    skip: usize,
    pending: Vec<f32>,
    pending_start: usize,
    scratch: Vec<f32>,
}

impl StreamResampler {
    fn new(input_rate: u32, output_rate: u32, channels: usize) -> Result<Self, PlayerError> {
        if input_rate == 0 || output_rate == 0 || channels == 0 {
            return Err(PlayerError::Resample("invalid sample format".to_owned()));
        }
        let parameters = SincInterpolationParameters::new(SINC_LENGTH, WindowFunction::BlackmanHarris2)
            .oversampling_factor(SINC_OVERSAMPLING_FACTOR)
            .interpolation(SincInterpolationType::Cubic);
        let ratio = f64::from(output_rate) / f64::from(input_rate);
        let process =
            Async::new_sinc(ratio, RESAMPLE_MAX_RELATIVE_RATIO, &parameters, CHUNK_FRAMES, channels, FixedAsync::Input)
                .map_err(|err| PlayerError::Resample(err.to_string()))?;
        let skip = process.output_delay();
        Ok(Self {
            process,
            input_rate,
            output_rate,
            channels,
            input_frames: 0,
            produced: 0,
            skip,
            pending: Vec::new(),
            pending_start: 0,
            scratch: Vec::new(),
        })
    }

    fn reset(&mut self) {
        self.process.reset();
        self.input_frames = 0;
        self.produced = 0;
        self.skip = self.process.output_delay();
        self.pending.clear();
        self.pending_start = 0;
    }

    fn push(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<(), PlayerError> {
        if !input.len().is_multiple_of(self.channels) || input.iter().any(|sample| !sample.is_finite()) {
            return Err(PlayerError::Resample("invalid PCM block".to_owned()));
        }
        self.input_frames += input.len() / self.channels;

        // Complete one pending chunk when necessary, then feed aligned chunks straight from the
        // decoder's slice. Only the unaligned tail is copied into `pending`.
        let mut offset = 0;
        while offset < input.len() {
            let needed = self.process.input_frames_next() * self.channels;
            if self.pending_len() > 0 {
                let take = needed.saturating_sub(self.pending_len()).min(input.len() - offset);
                self.pending.extend_from_slice(&input[offset..offset + take]);
                offset += take;
                if self.pending_len() < needed {
                    break;
                }
                self.step_pending(false, out)?;
                continue;
            }
            if input.len() - offset < needed {
                break;
            }
            let frames = (input.len() - offset) / self.channels;
            let used = self.step_input(input, offset, frames, false, out)?;
            if used == 0 {
                return Err(PlayerError::Resample("resampler made no progress".to_owned()));
            }
            offset += used;
        }
        if offset < input.len() {
            self.pending.extend_from_slice(&input[offset..]);
        }
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), PlayerError> {
        while self.produced < self.expected() {
            self.step_pending(true, out)?;
        }
        self.pending.clear();
        self.pending_start = 0;
        Ok(())
    }

    fn expected(&self) -> usize {
        (self.input_frames as u128 * u128::from(self.output_rate)).div_ceil(u128::from(self.input_rate)) as usize
    }

    fn pending_len(&self) -> usize {
        self.pending.len() - self.pending_start
    }

    fn compact_pending(&mut self) {
        if self.pending_start == self.pending.len() {
            self.pending.clear();
            self.pending_start = 0;
        } else if self.pending_start >= CHUNK_FRAMES * self.channels {
            self.pending.copy_within(self.pending_start.., 0);
            let keep = self.pending.len() - self.pending_start;
            self.pending.truncate(keep);
            self.pending_start = 0;
        }
    }

    fn step_pending(&mut self, final_chunk: bool, out: &mut Vec<f32>) -> Result<(), PlayerError> {
        let expected = self.expected();
        let input = &self.pending[self.pending_start..];
        let used = Self::step(
            &mut self.process,
            &mut self.scratch,
            &mut self.skip,
            &mut self.produced,
            expected,
            input,
            self.channels,
            input.len() / self.channels,
            final_chunk,
            out,
        )?;
        self.pending_start += used;
        self.compact_pending();
        Ok(())
    }

    fn step_input(
        &mut self,
        input: &[f32],
        offset: usize,
        frames: usize,
        final_chunk: bool,
        out: &mut Vec<f32>,
    ) -> Result<usize, PlayerError> {
        let expected = self.expected();
        Self::step(
            &mut self.process,
            &mut self.scratch,
            &mut self.skip,
            &mut self.produced,
            expected,
            &input[offset..],
            self.channels,
            frames,
            final_chunk,
            out,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn step(
        process: &mut Async<f32>,
        scratch: &mut Vec<f32>,
        skip: &mut usize,
        produced: &mut usize,
        expected: usize,
        input: &[f32],
        channels: usize,
        frames: usize,
        final_chunk: bool,
        out: &mut Vec<f32>,
    ) -> Result<usize, PlayerError> {
        let frames_to_read = if final_chunk { frames.min(process.input_frames_next()) } else { frames };
        let input = InterleavedSlice::new(input, channels, frames_to_read).map_err(resample_error)?;
        let max_out = process.output_frames_max();
        scratch.resize(max_out * channels, 0.0);
        let mut output = InterleavedSlice::new_mut(scratch, channels, max_out).map_err(resample_error)?;
        let index = Indexing {
            input_offset: 0,
            output_offset: 0,
            partial_len: final_chunk.then_some(frames_to_read),
            active_channels_mask: None,
        };
        let (used, written) = process.process_into_buffer(&input, &mut output, Some(&index)).map_err(resample_error)?;
        let skipped = (*skip).min(written);
        *skip -= skipped;
        let keep =
            if final_chunk { (written - skipped).min(expected.saturating_sub(*produced)) } else { written - skipped };
        out.extend_from_slice(&scratch[skipped * channels..(skipped + keep) * channels]);
        *produced += keep;
        Ok(used.min(frames) * channels)
    }
}

fn resample_error(err: impl std::fmt::Display) -> PlayerError {
    PlayerError::Resample(err.to_string())
}

/// Appends `src` with `from` channels to `out` as `to` channels: mono is copied to every channel,
/// extra source channels are dropped and missing ones repeat the last source channel.
pub fn map_channels(src: &[f32], from: usize, to: usize, out: &mut Vec<f32>) {
    if from == to {
        out.extend_from_slice(src);
        return;
    }
    out.reserve(src.len() / from.max(1) * to);
    for frame in src.chunks_exact(from.max(1)) {
        out.extend((0..to).map(|channel| frame[channel.min(frame.len() - 1)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_blocks(converter: &mut Converter, input: &[f32], chunk: usize, out: &mut Vec<f32>) {
        for samples in input.chunks(chunk) {
            converter.push(&Block { samples, channels: 1, rate: 44_100 }, out).unwrap();
        }
    }

    #[test]
    fn resampled_stream_trims_the_filter_startup_delay() {
        let mut input = vec![0.0; 4_410];
        input[0] = 1.0;
        let mut converter = Converter::new(1, 48_000);
        let mut out = Vec::new();
        push_blocks(&mut converter, &input, 997, &mut out);
        converter.finish(&mut out).unwrap();
        let first = out.iter().position(|sample| sample.abs() > 1e-5).unwrap_or(usize::MAX);
        assert!(first < 24, "resampled input still starts after {first} silent frames");
    }

    #[test]
    fn resampled_stream_flushes_its_final_input_and_preserves_length() {
        let mut input = vec![0.0; 4_410];
        *input.last_mut().unwrap() = 1.0;
        let mut converter = Converter::new(1, 48_000);
        let mut out = Vec::new();
        push_blocks(&mut converter, &input, 997, &mut out);
        converter.finish(&mut out).unwrap();
        assert_eq!(out.len(), 4_800);
        let last = out.iter().rposition(|sample| sample.abs() > 1e-5);
        assert!(last.is_some_and(|last| last >= out.len() - 32), "final input impulse is missing: {last:?}");
    }

    #[test]
    fn reset_restarts_resampler_timing() {
        let input = vec![0.25; 2_000];
        let mut converter = Converter::new(1, 48_000);
        let mut out = Vec::new();
        push_blocks(&mut converter, &input, 1_000, &mut out);
        converter.reset();
        out.clear();
        push_blocks(&mut converter, &input, 1_000, &mut out);
        converter.finish(&mut out).unwrap();
        assert_eq!(out.len(), (2_000 * 48_000usize).div_ceil(44_100));
    }

    #[test]
    fn sinc_resampling_keeps_a_sine_clean_above_100db_snr() {
        let frequency = 9_997.0f64;
        let input: Vec<f32> = (0..44_100)
            .map(|frame| (2.0 * std::f64::consts::PI * frequency * frame as f64 / 44_100.0).sin() as f32 * 0.5)
            .collect();
        let mut converter = Converter::new(1, 48_000);
        let mut out = Vec::new();
        push_blocks(&mut converter, &input, 997, &mut out);
        converter.finish(&mut out).unwrap();
        assert_eq!(out.len(), 48_000);

        // Skip only the finite-filter edges. Fit the sine rather than assuming zero phase: a
        // fraction of an output frame of constant group delay is inaudible and depends on the
        // rate ratio, while images and distortion remain outside the fitted tone.
        let edge = 256;
        let mut cos_cos = 0.0f64;
        let mut sin_sin = 0.0f64;
        let mut cos_sin = 0.0f64;
        let mut out_cos = 0.0f64;
        let mut out_sin = 0.0f64;
        let mut signal = 0.0f64;
        for (frame, got) in out.iter().enumerate().skip(edge).take(48_000 - edge * 2) {
            let phase = 2.0 * std::f64::consts::PI * frequency * frame as f64 / 48_000.0;
            let (sin, cos) = phase.sin_cos();
            let got = f64::from(*got);
            cos_cos += cos * cos;
            sin_sin += sin * sin;
            cos_sin += cos * sin;
            out_cos += got * cos;
            out_sin += got * sin;
            signal += got * got;
        }
        let determinant = cos_cos * sin_sin - cos_sin * cos_sin;
        let cos_gain = (out_cos * sin_sin - out_sin * cos_sin) / determinant;
        let sin_gain = (cos_cos * out_sin - cos_sin * out_cos) / determinant;
        let mut error = 0.0f64;
        for (frame, got) in out.iter().enumerate().skip(edge).take(48_000 - edge * 2) {
            let phase = 2.0 * std::f64::consts::PI * frequency * frame as f64 / 48_000.0;
            let (sin, cos) = phase.sin_cos();
            error += (f64::from(*got) - cos_gain * cos - sin_gain * sin).powi(2);
        }
        let snr = 10.0 * (signal / error.max(1e-30)).log10();
        assert!(snr > 100.0, "44.1→48 kHz sine SNR was {snr:.1} dB");
    }
}
