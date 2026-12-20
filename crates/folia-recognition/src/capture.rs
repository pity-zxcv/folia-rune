// Microphone and desktop loopback capture, converted locally to 16 kHz mono.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::signature::SAMPLE_RATE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// System output. On Windows cpal's WASAPI backend opens render loopback when an input
    /// stream is requested on the output device. Unlike ShadeTube there is no process-tree
    /// exclusion, so Folia's own playback is included; the interface says so.
    System,
    Microphone,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum CaptureError {
    #[error("no suitable audio device")]
    NoDevice,
    #[error("audio device is busy")]
    DeviceBusy,
    #[error("audio device access was denied")]
    AccessDenied,
    #[error("unsupported capture format: {0}")]
    UnsupportedFormat(String),
    #[error("capture failed: {0}")]
    Failed(String),
}

struct Shared {
    samples: Mutex<Vec<f32>>,
    level: AtomicU32,
    failed: AtomicBool,
}

pub struct Capture {
    stream: Stream,
    shared: Arc<Shared>,
    /// Whether this stream is whole-system loopback rather than process-isolated.
    pub system_includes_own_playback: bool,
}

impl Capture {
    pub fn start(source: Source) -> Result<Self, CaptureError> {
        let host = cpal::default_host();
        let (device, supported) = match source {
            Source::Microphone => {
                let device = host.default_input_device().ok_or(CaptureError::NoDevice)?;
                let config = device.default_input_config().map_err(device_error)?;
                (device, config)
            }
            Source::System => {
                let device = host.default_output_device().ok_or(CaptureError::NoDevice)?;
                let config = device.default_output_config().map_err(device_error)?;
                (device, config)
            }
        };
        let config: StreamConfig = supported.clone().into();
        let channels = usize::from(config.channels);
        let rate = config.sample_rate;
        let shared = Arc::new(Shared {
            samples: Mutex::new(Vec::new()),
            level: AtomicU32::new(0),
            failed: AtomicBool::new(false),
        });
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, channels, rate, shared.clone()),
            SampleFormat::F64 => build::<f64>(&device, config, channels, rate, shared.clone()),
            SampleFormat::I8 => build::<i8>(&device, config, channels, rate, shared.clone()),
            SampleFormat::I16 => build::<i16>(&device, config, channels, rate, shared.clone()),
            SampleFormat::I32 => build::<i32>(&device, config, channels, rate, shared.clone()),
            SampleFormat::U8 => build::<u8>(&device, config, channels, rate, shared.clone()),
            SampleFormat::U16 => build::<u16>(&device, config, channels, rate, shared.clone()),
            other => return Err(CaptureError::UnsupportedFormat(format!("{other:?}"))),
        }
        .map_err(device_error)?;
        stream.play().map_err(device_error)?;
        Ok(Self { stream, shared, system_includes_own_playback: source == Source::System })
    }

    /// Take all pending 16 kHz mono samples. The buffer is intentionally local-only.
    pub fn drain(&self) -> Vec<f32> {
        let mut out = Vec::new();
        if let Ok(mut samples) = self.shared.samples.lock() {
            std::mem::swap(&mut out, &mut samples);
        }
        out
    }

    /// Latest full-scale block peak for the listening animation.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stream.pause();
    }
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    rate: u32,
    shared: Arc<Shared>,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
{
    let err_shared = shared.clone();
    let mut converter = Converter::new(rate);
    device.build_input_stream(
        config,
        move |input: &[T], _| {
            let channels = channels.max(1);
            let mut mono = Vec::with_capacity(input.len() / channels);
            let mut peak = 0.0f32;
            for frame in input.chunks_exact(channels) {
                let mut sum = 0.0f32;
                for sample in frame {
                    sum += <f32 as Sample>::from_sample(*sample);
                }
                let sample = sum / frame.len() as f32;
                peak = peak.max(sample.abs());
                mono.push(sample);
            }
            shared.level.store(peak.to_bits(), Ordering::Relaxed);
            let converted = converter.push(&mono);
            if !converted.is_empty()
                && let Ok(mut samples) = shared.samples.lock()
            {
                samples.extend_from_slice(&converted);
            }
        },
        move |err| {
            tracing::warn!(error = %err, "recognition capture stream failed");
            err_shared.failed.store(true, Ordering::Relaxed);
        },
        None,
    )
}

fn device_error(error: impl std::fmt::Display) -> CaptureError {
    let text = error.to_string();
    let lower = text.to_ascii_lowercase();
    if lower.contains("busy") {
        CaptureError::DeviceBusy
    } else if lower.contains("permission") || lower.contains("access") || lower.contains("denied") {
        CaptureError::AccessDenied
    } else {
        CaptureError::Failed(text)
    }
}

/// Mono device-rate to 16 kHz conversion using the same rubato FFT resampler family as playback.
struct Converter {
    rate: u32,
    resampler: Option<Fft<f32>>,
    input: Vec<f32>,
    output: Vec<f32>,
}

impl Converter {
    fn new(rate: u32) -> Self {
        Self { rate, resampler: None, input: Vec::new(), output: Vec::new() }
    }

    fn push(&mut self, samples: &[f32]) -> Vec<f32> {
        if self.rate == SAMPLE_RATE {
            return samples.to_vec();
        }
        if self.resampler.is_none() {
            let Ok(resampler) = Fft::new(self.rate as usize, SAMPLE_RATE as usize, 1024, 1, FixedSync::Input) else {
                return Vec::new();
            };
            self.resampler = Some(resampler);
        }
        self.input.extend_from_slice(samples);
        let Some(resampler) = self.resampler.as_mut() else { return Vec::new() };
        let mut out = Vec::new();
        let mut consumed = 0usize;
        while self.input.len() - consumed >= resampler.input_frames_next() {
            let frames_in = resampler.input_frames_next();
            let frames_out = resampler.output_frames_max();
            self.output.resize(frames_out, 0.0);
            let input = &self.input[consumed..consumed + frames_in];
            let Ok(input) = InterleavedSlice::new(input, 1, frames_in) else { break };
            let Ok(mut output) = InterleavedSlice::new_mut(&mut self.output, 1, frames_out) else { break };
            let Ok((used, written)) = resampler.process_into_buffer(&input, &mut output, None) else { break };
            out.extend_from_slice(&self.output[..written]);
            consumed += used;
        }
        self.input.drain(..consumed);
        out
    }
}
