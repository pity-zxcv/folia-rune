//! Small WASAPI exclusive-mode backend used by folia-player.
//!
//! The crate deliberately keeps format negotiation independent of COM so the policy is testable
//! without an audio device. The Windows implementation lives in `windows_imp`.

use std::fmt;

/// Interleaved sample representation accepted by the endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SampleFormat {
    F32,
    I32,
    /// 24 valid bits left-aligned in a 32-bit container.
    I24In32,
    /// Packed 24-bit samples.
    I24,
    I16,
}

impl SampleFormat {
    pub const fn bytes(self) -> usize {
        match self {
            Self::F32 | Self::I32 | Self::I24In32 => 4,
            Self::I24 => 3,
            Self::I16 => 2,
        }
    }

    pub const fn valid_bits(self) -> u16 {
        match self {
            Self::F32 | Self::I32 => 32,
            Self::I24In32 | Self::I24 => 24,
            Self::I16 => 16,
        }
    }
}

/// One exact endpoint format candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FormatCandidate {
    pub rate: u32,
    pub channels: u16,
    pub sample_format: SampleFormat,
}

impl FormatCandidate {
    pub const fn frame_bytes(self) -> usize {
        self.sample_format.bytes() * self.channels as usize
    }
}

const COMMON_RATES: [u32; 14] = [
    8_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 768_000,
];

const FORMAT_PRIORITY: [SampleFormat; 5] =
    [SampleFormat::F32, SampleFormat::I24In32, SampleFormat::I24, SampleFormat::I32, SampleFormat::I16];

/// Chooses the first endpoint format in rate/channel/sample-format priority order.
///
/// The source rate is always tried first. Remaining candidates are ordered by numerical distance
/// from it (or from the mix rate when there is no source rate), so a fallback causes the smallest
/// practical resampling step. Stereo is preferred because Folia's pipeline is stereo-first; the
/// device mix layout is tried next for endpoints that do not accept a stereo stream.
pub fn negotiate_format(
    preferred_rate: Option<u32>,
    mix_rate: u32,
    mix_channels: u16,
    mut probe: impl FnMut(FormatCandidate) -> bool,
) -> Option<FormatCandidate> {
    let target = preferred_rate.filter(|rate| *rate != 0).unwrap_or(mix_rate);
    if target == 0 {
        return None;
    }
    let mut rates = Vec::with_capacity(COMMON_RATES.len() + 2);
    if let Some(preferred) = preferred_rate.filter(|rate| *rate != 0) {
        rates.push(preferred);
    }
    if mix_rate != 0 {
        rates.push(mix_rate);
    }
    rates.extend(COMMON_RATES);
    rates.sort_by_key(|rate| (rate.abs_diff(target), *rate));
    rates.dedup();

    let mut channels = Vec::with_capacity(3);
    for count in [2, mix_channels, 1] {
        if count != 0 && !channels.contains(&count) {
            channels.push(count);
        }
    }

    for rate in rates {
        for channel_count in &channels {
            for sample_format in FORMAT_PRIORITY {
                let candidate = FormatCandidate { rate, channels: *channel_count, sample_format };
                if probe(candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a.max(1)
}

fn lcm(a: u32, b: u32) -> u32 {
    a / gcd(a, b) * b
}

/// Rounds a desired device period to a frame count whose byte size satisfies both the audio frame
/// and a hardware alignment, never going below the device minimum period.
pub fn aligned_period_near(
    desired_hns: i64,
    minimum_hns: i64,
    rate: u32,
    frame_bytes: u32,
    align_bytes: Option<u32>,
) -> i64 {
    if rate == 0 || frame_bytes == 0 {
        return desired_hns.max(minimum_hns);
    }
    let adjusted = desired_hns.max(minimum_hns).max(1);
    let alignment = match align_bytes {
        Some(0) | None => frame_bytes,
        Some(bytes) => lcm(frame_bytes, bytes),
    };
    let alignment_frames = i64::from((alignment / frame_bytes).max(1));
    let desired_frames = (adjusted as f64 * f64::from(rate) / 10_000_000.0).round() as i64;
    let minimum_frames = (minimum_hns as f64 * f64::from(rate) / 10_000_000.0).ceil() as i64;
    let mut segments = desired_frames / alignment_frames;
    if segments * alignment_frames < minimum_frames.max(1) {
        segments += 1;
    }
    let frames = (segments * alignment_frames).max(1);
    ((frames as f64 * 10_000_000.0 / f64::from(rate)) + 0.5) as i64
}

/// Errors are plain values so the player crate can transport and map them without exposing
/// windows-rs types in its public API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasapiError {
    NoDevice,
    DeviceBusy,
    UnsupportedFormat,
    ExclusiveModeNotAllowed,
    DeviceInvalidated,
    Backend { code: i32, message: String },
    Thread(String),
}

impl WasapiError {
    pub fn backend(code: i32, context: impl Into<String>) -> Self {
        Self::Backend { code, message: context.into() }
    }
}

impl fmt::Display for WasapiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => f.write_str("no matching WASAPI output device"),
            Self::DeviceBusy => f.write_str("the output device is already used in exclusive mode"),
            Self::UnsupportedFormat => {
                f.write_str("the output device does not accept a supported exclusive-mode format")
            }
            Self::ExclusiveModeNotAllowed => f.write_str("exclusive mode is disabled for this output device"),
            Self::DeviceInvalidated => f.write_str("the exclusive output device was invalidated"),
            Self::Backend { code, message } => write!(f, "{message} (HRESULT {code:#010x})"),
            Self::Thread(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for WasapiError {}

#[cfg(windows)]
mod windows_imp;

#[cfg(windows)]
pub use windows_imp::{ExclusiveOpen, ExclusiveStream, open_exclusive};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_source_rate_wins_over_a_higher_quality_fallback_rate() {
        let selected = negotiate_format(Some(44_100), 48_000, 2, |candidate| {
            candidate.rate == 44_100 && candidate.sample_format == SampleFormat::I16
                || candidate.rate == 48_000 && candidate.sample_format == SampleFormat::F32
        });
        assert_eq!(selected, Some(FormatCandidate { rate: 44_100, channels: 2, sample_format: SampleFormat::I16 }));
    }

    #[test]
    fn nearest_supported_rate_is_the_fallback() {
        let selected =
            negotiate_format(Some(44_100), 96_000, 2, |candidate| candidate.rate == 48_000 || candidate.rate == 88_200);
        assert_eq!(selected.map(|candidate| candidate.rate), Some(48_000));
    }

    #[test]
    fn period_alignment_never_drops_below_the_device_minimum() {
        let aligned = aligned_period_near(30_000, 30_000, 48_000, 8, Some(128));
        assert!(aligned >= 30_000);
        let frames = (aligned as f64 * 48_000.0 / 10_000_000.0).round() as u32;
        assert_eq!(frames * 8 % 128, 0);
    }
}
