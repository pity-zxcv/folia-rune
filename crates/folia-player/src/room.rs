// Zero-latency true-stereo convolution: direct FIR head and preallocated partitioned FFT tail.

use std::sync::Arc;

use folia_core::RoomImpulseResponse;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

const BLOCK: usize = 128;
const FFT: usize = BLOCK * 2;
const BINS: usize = BLOCK + 1;

#[derive(Debug, thiserror::Error)]
pub enum RoomError {
    #[error("invalid room impulse response")]
    Invalid,
    #[error("room FFT buffers do not match their plan")]
    Fft,
    #[error("room response sample rate does not match the output device")]
    SampleRate,
}

#[derive(Clone)]
pub struct RoomConvolver {
    sample_rate: u32,
    length: usize,
    gain: f32,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    forward_scratch: Vec<Complex32>,
    inverse_scratch: Vec<Complex32>,
    coefficients: [[f32; BLOCK]; 4],
    spectra_re: [Vec<f32>; 4],
    spectra_im: [Vec<f32>; 4],
    history_re: [Vec<f32>; 2],
    history_im: [Vec<f32>; 2],
    history_at: usize,
    partitions: usize,
    samples: [[f32; BLOCK]; 2],
    recent: [[f32; BLOCK]; 2],
    recent_at: usize,
    offset: usize,
    tail: [[f32; BLOCK]; 2],
    overlap: [[f32; BLOCK]; 2],
    fft_input: Vec<f32>,
    fft_output: Vec<f32>,
    spectrum: Vec<Complex32>,
    sum: Vec<Complex32>,
    sum_re: Vec<f32>,
    sum_im: Vec<f32>,
}

impl RoomConvolver {
    /// Prepares all FFT plans, spectra and memory on a worker before handing the convolver to audio output.
    pub fn new(impulse: &RoomImpulseResponse) -> Result<Self, RoomError> {
        let length = impulse.channels[0].len();
        if !(8000..=192000).contains(&impulse.sample_rate)
            || length == 0
            || length > impulse.sample_rate as usize * 3
            || !impulse.gain.is_finite()
            || impulse.gain < 0.0
            || impulse
                .channels
                .iter()
                .any(|channel| channel.len() != length || channel.iter().any(|value| !value.is_finite()))
        {
            return Err(RoomError::Invalid);
        }
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(FFT);
        let inverse = planner.plan_fft_inverse(FFT);
        let partitions = length.div_ceil(BLOCK).saturating_sub(1);
        let mut result = Self {
            sample_rate: impulse.sample_rate,
            length,
            gain: impulse.gain,
            forward_scratch: forward.make_scratch_vec(),
            inverse_scratch: inverse.make_scratch_vec(),
            coefficients: [[0.0; BLOCK]; 4],
            spectra_re: std::array::from_fn(|_| vec![0.0; partitions * BINS]),
            spectra_im: std::array::from_fn(|_| vec![0.0; partitions * BINS]),
            history_re: std::array::from_fn(|_| vec![0.0; partitions * BINS]),
            history_im: std::array::from_fn(|_| vec![0.0; partitions * BINS]),
            history_at: 0,
            partitions,
            samples: [[0.0; BLOCK]; 2],
            recent: [[0.0; BLOCK]; 2],
            recent_at: 0,
            offset: 0,
            tail: [[0.0; BLOCK]; 2],
            overlap: [[0.0; BLOCK]; 2],
            fft_input: forward.make_input_vec(),
            fft_output: inverse.make_output_vec(),
            spectrum: forward.make_output_vec(),
            sum: inverse.make_input_vec(),
            sum_re: vec![0.0; BINS],
            sum_im: vec![0.0; BINS],
            forward,
            inverse,
        };
        for (channel, samples) in impulse.channels.iter().enumerate() {
            result.coefficients[channel][..length.min(BLOCK)].copy_from_slice(&samples[..length.min(BLOCK)]);
            for partition in 0..partitions {
                result.fft_input.fill(0.0);
                let start = (partition + 1) * BLOCK;
                let count = BLOCK.min(length - start);
                result.fft_input[..count].copy_from_slice(&samples[start..start + count]);
                result
                    .forward
                    .process_with_scratch(&mut result.fft_input, &mut result.spectrum, &mut result.forward_scratch)
                    .map_err(|_| RoomError::Fft)?;
                let base = partition * BINS;
                for bin in 0..BINS {
                    result.spectra_re[channel][base + bin] = result.spectrum[bin].re;
                    result.spectra_im[channel][base + bin] = result.spectrum[bin].im;
                }
            }
        }
        Ok(result)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    pub fn length(&self) -> usize {
        self.length
    }

    pub fn reset(&mut self) {
        for channel in 0..2 {
            self.history_re[channel].fill(0.0);
            self.history_im[channel].fill(0.0);
        }
        self.samples = [[0.0; BLOCK]; 2];
        self.recent = [[0.0; BLOCK]; 2];
        self.tail = [[0.0; BLOCK]; 2];
        self.overlap = [[0.0; BLOCK]; 2];
        self.offset = 0;
        self.recent_at = 0;
        self.history_at = 0;
    }

    /// Processes one stereo frame without allocating, locking or changing the signal's arrival time.
    pub fn process(&mut self, input: [f32; 2]) -> Result<[f32; 2], RoomError> {
        let mut output = [self.tail[0][self.offset], self.tail[1][self.offset]];
        for (channel, value) in input.into_iter().enumerate() {
            self.recent[channel][self.recent_at] = value;
            self.samples[channel][self.offset] = value;
        }
        for tap in 0..BLOCK.min(self.length) {
            let at = (self.recent_at + BLOCK - tap) % BLOCK;
            let left = self.recent[0][at];
            let right = self.recent[1][at];
            output[0] += left * self.coefficients[0][tap] + right * self.coefficients[2][tap];
            output[1] += left * self.coefficients[1][tap] + right * self.coefficients[3][tap];
        }
        self.recent_at = (self.recent_at + 1) % BLOCK;
        self.offset += 1;
        if self.offset == BLOCK {
            self.offset = 0;
            if self.partitions > 0 {
                self.block()?;
            }
        }
        Ok(output.map(|sample| sample * self.gain))
    }

    fn block(&mut self) -> Result<(), RoomError> {
        for channel in 0..2 {
            self.fft_input.fill(0.0);
            self.fft_input[..BLOCK].copy_from_slice(&self.samples[channel]);
            self.forward
                .process_with_scratch(&mut self.fft_input, &mut self.spectrum, &mut self.forward_scratch)
                .map_err(|_| RoomError::Fft)?;
            let start = self.history_at * BINS;
            for bin in 0..BINS {
                self.history_re[channel][start + bin] = self.spectrum[bin].re;
                self.history_im[channel][start + bin] = self.spectrum[bin].im;
            }
        }
        for output in 0..2 {
            self.sum_re.fill(0.0);
            self.sum_im.fill(0.0);
            for partition in 0..self.partitions {
                let frame = (self.history_at + self.partitions - partition) % self.partitions;
                let history_base = frame * BINS;
                let spectrum_base = partition * BINS;
                multiply_accumulate(
                    &mut self.sum_re,
                    &mut self.sum_im,
                    &self.history_re[0][history_base..history_base + BINS],
                    &self.history_im[0][history_base..history_base + BINS],
                    &self.history_re[1][history_base..history_base + BINS],
                    &self.history_im[1][history_base..history_base + BINS],
                    &self.spectra_re[output][spectrum_base..spectrum_base + BINS],
                    &self.spectra_im[output][spectrum_base..spectrum_base + BINS],
                    &self.spectra_re[2 + output][spectrum_base..spectrum_base + BINS],
                    &self.spectra_im[2 + output][spectrum_base..spectrum_base + BINS],
                );
            }
            for ((sum, re), im) in self.sum.iter_mut().zip(&self.sum_re).zip(&self.sum_im) {
                *sum = Complex32::new(*re, *im);
            }
            self.inverse
                .process_with_scratch(&mut self.sum, &mut self.fft_output, &mut self.inverse_scratch)
                .map_err(|_| RoomError::Fft)?;
            for sample in 0..BLOCK {
                self.tail[output][sample] = self.fft_output[sample] / FFT as f32 + self.overlap[output][sample];
                self.overlap[output][sample] = self.fft_output[sample + BLOCK] / FFT as f32;
            }
        }
        self.history_at = (self.history_at + 1) % self.partitions;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn multiply_accumulate(
    sum_re: &mut [f32],
    sum_im: &mut [f32],
    left_re: &[f32],
    left_im: &[f32],
    right_re: &[f32],
    right_im: &[f32],
    direct_re: &[f32],
    direct_im: &[f32],
    cross_re: &[f32],
    cross_im: &[f32],
) {
    let sum_re = &mut sum_re[..BINS];
    let sum_im = &mut sum_im[..BINS];
    let left_re = &left_re[..BINS];
    let left_im = &left_im[..BINS];
    let right_re = &right_re[..BINS];
    let right_im = &right_im[..BINS];
    let direct_re = &direct_re[..BINS];
    let direct_im = &direct_im[..BINS];
    let cross_re = &cross_re[..BINS];
    let cross_im = &cross_im[..BINS];
    for bin in 0..BINS {
        let direct_out_re = left_re[bin] * direct_re[bin] - left_im[bin] * direct_im[bin];
        let cross_out_re = right_re[bin] * cross_re[bin] - right_im[bin] * cross_im[bin];
        sum_re[bin] += direct_out_re + cross_out_re;
        let direct_out_im = left_re[bin] * direct_im[bin] + left_im[bin] * direct_re[bin];
        let cross_out_im = right_re[bin] * cross_im[bin] + right_im[bin] * cross_re[bin];
        sum_im[bin] += direct_out_im + cross_out_im;
    }
}
