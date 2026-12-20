// One visualiser frame of loudness, on the same 0–255 scale as Web Audio byte frequency data.

use serde::{Deserialize, Serialize};

pub const AUTOMIX_MIN_SECONDS: f32 = 1.0;
pub const AUTOMIX_MAX_SECONDS: f32 = 12.0;
pub const AUTOMIX_DEFAULT_SECONDS: f32 = 6.0;

/// htdemucs' four sources in the graph's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StemSource {
    Drums,
    Bass,
    Other,
    Vocals,
}

impl StemSource {
    pub const ALL: [StemSource; 4] = [StemSource::Drums, StemSource::Bass, StemSource::Other, StemSource::Vocals];

    pub fn index(self) -> usize {
        match self {
            StemSource::Drums => 0,
            StemSource::Bass => 1,
            StemSource::Other => 2,
            StemSource::Vocals => 3,
        }
    }
}

/// Persisted stem-mixer settings. Gains are ordered as `StemSource::ALL`: drums, bass, other, vocals.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StemMixerSettings {
    pub enabled: bool,
    pub gains: [f32; 4],
}

impl Default for StemMixerSettings {
    fn default() -> Self {
        Self { enabled: false, gains: [1.0; 4] }
    }
}

impl StemMixerSettings {
    pub fn normalized(self) -> Self {
        let mut gains = [1.0; 4];
        for (target, value) in gains.iter_mut().zip(self.gains) {
            *target = if value.is_finite() { (value * 100.0).round().clamp(0.0, 200.0) / 100.0 } else { 1.0 };
        }
        Self { enabled: self.enabled, gains }
    }

    pub fn unity(self) -> bool {
        !self.enabled || self.gains.iter().all(|gain| (*gain - 1.0).abs() <= f32::EPSILON)
    }
}

/// One contiguous separated interval at 44.1 kHz. `data` is planar in the upstream worklet's order:
/// original L/R, drums L/R, bass L/R, vocals L/R, each `to - from` Int16 samples at ±2 full scale.
#[derive(Debug, Clone)]
pub struct StemChunk {
    pub generation: u64,
    pub from: usize,
    pub to: usize,
    pub data: Vec<i16>,
}

impl StemChunk {
    pub const CHANNELS: usize = 8;

    pub fn new(generation: u64, from: usize, to: usize, data: Vec<i16>) -> Option<Self> {
        (to > from && data.len() == Self::CHANNELS * (to - from)).then_some(Self { generation, from, to, data })
    }

    pub fn len(&self) -> usize {
        self.to - self.from
    }

    pub fn channel(&self, index: usize) -> Option<&[i16]> {
        let len = self.len();
        (index < Self::CHANNELS).then(|| &self.data[index * len..(index + 1) * len])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomixSettings {
    pub enabled: bool,
    pub duration_seconds: f32,
}

impl AutomixSettings {
    pub fn normalized(self) -> Self {
        let duration_seconds = if self.duration_seconds.is_finite() {
            self.duration_seconds.clamp(AUTOMIX_MIN_SECONDS, AUTOMIX_MAX_SECONDS)
        } else {
            AUTOMIX_DEFAULT_SECONDS
        };
        Self { enabled: self.enabled, duration_seconds }
    }
}

impl Default for AutomixSettings {
    fn default() -> Self {
        Self { enabled: false, duration_seconds: AUTOMIX_DEFAULT_SECONDS }
    }
}

/// Bands and `power` are `0.0..=255.0`. `spectrum` is the 1024 analyser bins; it is meaningful only when
/// `has_spectrum` is set. While playback is stopped the bins are empty and every level is the idle breath.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioFrame {
    pub power: f32,
    pub bass: f32,
    pub low_mid: f32,
    pub mid: f32,
    pub vocal: f32,
    pub treble: f32,
    pub spectrum: [u8; 1024],
    pub has_spectrum: bool,
}

impl AudioFrame {
    pub const SILENT: Self = Self {
        power: 0.0,
        bass: 0.0,
        low_mid: 0.0,
        mid: 0.0,
        vocal: 0.0,
        treble: 0.0,
        spectrum: [0; 1024],
        has_spectrum: false,
    };

    /// Idle breath from the original bridge: `(sin(wall_ms / 2000) + 1) * 20`, with an empty spectrum.
    pub fn breath(wall_ms: f64) -> Self {
        let value = ((wall_ms / 2000.0).sin() + 1.0) * 20.0;
        let value = value as f32;
        Self {
            power: value,
            bass: value,
            low_mid: value,
            mid: value,
            vocal: value,
            treble: value,
            spectrum: [0; 1024],
            has_spectrum: false,
        }
    }
}

impl Default for AudioFrame {
    fn default() -> Self {
        Self::SILENT
    }
}

/// Which end of a track a stem window covers. Upstream `StemRole`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StemWindowRole {
    Head,
    Tail,
}

impl StemWindowRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Tail => "tail",
        }
    }
}

/// Seconds of head/tail each automix stem window covers. Upstream STEM_WINDOW_SEC.
pub const STEM_WINDOW_SEC: f64 = 30.0;
/// The htdemucs model rate every stem window is separated and stored at.
pub const STEM_WINDOW_RATE: u32 = 44_100;

/// A separated head/tail window as it is KEPT, ported from upstream stems.ts: sixteen-bit planar
/// with each stem's own peak divided out first, so quantization noise sits 65 dB under the error
/// htdemucs itself introduces and the float copy exists only while a transition is using it.
///
/// `pcm[stem]` lays the two channels end to end: `[L..., R...]`, each `length` samples.
/// Stem order matches upstream STEM_NAMES: 0=vocals, 1=drums, 2=bass, 3=other.
#[derive(Debug, Clone, PartialEq)]
pub struct StemWindow {
    /// Media time of the window's first sample, seconds. Everything in `pcm` is relative to this.
    pub from: f64,
    /// Window length in seconds.
    pub duration: f64,
    pub role: StemWindowRole,
    /// Seconds from `from` to the last moment this track is still singing, measured on tail windows
    /// only. None means the wrong role or no singing anywhere in the window.
    pub vocal_end: Option<f64>,
    /// Samples per channel.
    pub length: usize,
    /// One array per stem, planar `[L..., R...]`.
    pub pcm: [Vec<i16>; 4],
    /// What each stem was divided by going in, and is multiplied by coming back out.
    pub gain: [f32; 4],
}

impl StemWindow {
    pub const FULL_SCALE: f32 = 32767.0;

    /// How far a stem overshoots full scale, or 1 — the divisor that keeps it inside the format.
    /// Never below 1: quiet stems are never amplified.
    pub fn peak_of(left: &[f32], right: &[f32]) -> f32 {
        let mut peak = 1.0_f32;
        for (l, r) in left.iter().zip(right.iter()) {
            peak = peak.max(l.abs()).max(r.abs());
        }
        peak
    }

    /// Float to int, divided by `gain` on the way in and clamped rather than wrapped. With `gain`
    /// from `peak_of` the clamp never fires; it stays because wrapping a sample turns the loudest
    /// moment of a blend into its own negation.
    pub fn to_pcm(left: &[f32], right: &[f32], gain: f32) -> Vec<i16> {
        let length = left.len();
        let scale = Self::FULL_SCALE / gain.max(1e-12);
        let mut out = vec![0_i16; length * 2];
        for i in 0..length {
            let l = (left[i] * scale).round().clamp(-32768.0, 32767.0);
            let r = (right[i] * scale).round().clamp(-32768.0, 32767.0);
            out[i] = l as i16;
            out[length + i] = r as i16;
        }
        out
    }

    /// One stem channel as float, gain multiplied back. `channel` is 0 for L, 1 for R.
    pub fn channel_f32(&self, stem: usize, channel: usize) -> Vec<f32> {
        let base = channel * self.length;
        let gain = self.gain[stem];
        self.pcm[stem][base..base + self.length]
            .iter()
            .map(|sample| f32::from(*sample) / Self::FULL_SCALE * gain)
            .collect()
    }
}
