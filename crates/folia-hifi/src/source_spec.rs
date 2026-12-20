// Source-format extraction for the first signal-path stage: local files use lofty metadata, Navidrome uses Subsonic fields.

use std::path::Path;

use lofty::file::AudioFile;

use crate::signal::SourceSpec;

const DSD64_RATE: u64 = 2_822_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceOrigin {
    Local,
    Navidrome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HifiSourceSpec {
    pub origin: SourceOrigin,
    pub codec: Option<String>,
    pub container: Option<String>,
    pub bit_depth: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub lossless: Option<bool>,
    pub is_dsd: bool,
    pub dsd_rate: Option<u64>,
    pub bitrate: Option<u64>,
}

impl HifiSourceSpec {
    fn empty(origin: SourceOrigin) -> Self {
        Self {
            origin,
            codec: None,
            container: None,
            bit_depth: None,
            sample_rate: None,
            channels: None,
            lossless: None,
            is_dsd: false,
            dsd_rate: None,
            bitrate: None,
        }
    }

    pub fn signal_spec(&self) -> SourceSpec {
        SourceSpec {
            sample_rate: self.sample_rate,
            bit_depth: self.bit_depth,
            codec: self.codec.clone(),
            container: self.container.clone(),
            channels: self.channels,
            is_dsd: self.is_dsd,
            dsd_rate: self.dsd_rate,
        }
    }
}

fn positive_u32(value: Option<u32>) -> Option<u32> {
    value.filter(|value| *value > 0)
}

fn normalize_dsd_rate(rate: Option<u32>) -> Option<u64> {
    let rate = u64::from(rate?);
    if rate >= DSD64_RATE / 2 {
        Some(rate)
    } else if rate * 8 >= DSD64_RATE / 2 {
        Some(rate * 8)
    } else {
        None
    }
}

pub fn format_key(suffix: Option<&str>, content_type: Option<&str>) -> Option<String> {
    if let Some(suffix) = suffix.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(suffix.trim_start_matches('.').to_ascii_lowercase());
    }
    let subtype = content_type?.split(';').next()?.split('/').nth(1)?.trim().to_ascii_lowercase();
    if subtype.is_empty() {
        return None;
    }
    let key = subtype.strip_prefix("x-").unwrap_or(&subtype).to_owned();
    Some(if key == "dsd" { "dsf".into() } else { key })
}

pub fn codec_by_suffix(key: &str) -> Option<&'static str> {
    Some(match key {
        "flac" => "FLAC",
        "alac" => "ALAC",
        "wav" | "wave" | "aif" | "aiff" => "PCM",
        "ape" => "Monkey's Audio",
        "wv" => "WavPack",
        "tta" => "TTA",
        "dsf" | "dff" => "DSD",
        "mp3" | "mpeg" => "MPEG 1 Layer 3",
        "aac" => "AAC",
        "opus" => "Opus",
        _ => return None,
    })
}

pub fn lossless_by_suffix(key: &str) -> Option<bool> {
    Some(match key {
        "flac" | "alac" | "wav" | "wave" | "aif" | "aiff" | "ape" | "wv" | "tta" | "dsf" | "dff" => true,
        "mp3" | "mpeg" | "aac" | "ogg" | "oga" | "opus" | "wma" | "mpc" => false,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavidromeSourceFields {
    pub suffix: Option<String>,
    pub content_type: Option<String>,
    /// Subsonic bitRate, in kbps.
    pub bit_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sampling_rate: Option<u32>,
    pub channel_count: Option<u32>,
}

pub fn navidrome_source_spec(fields: &NavidromeSourceFields) -> HifiSourceSpec {
    let key = format_key(fields.suffix.as_deref(), fields.content_type.as_deref());
    let is_dsd = matches!(key.as_deref(), Some("dsf" | "dff"));
    let sample_rate = positive_u32(fields.sampling_rate);
    let mut spec = HifiSourceSpec::empty(SourceOrigin::Navidrome);
    spec.codec = key.as_deref().and_then(codec_by_suffix).map(str::to_owned);
    spec.container = key.clone();
    spec.bit_depth = positive_u32(fields.bit_depth).or(is_dsd.then_some(1));
    spec.sample_rate = sample_rate;
    spec.channels = positive_u32(fields.channel_count);
    spec.lossless = key.as_deref().and_then(lossless_by_suffix);
    spec.is_dsd = is_dsd;
    spec.dsd_rate = is_dsd.then(|| normalize_dsd_rate(sample_rate)).flatten();
    spec.bitrate = positive_u32(fields.bit_rate).map(|kbps| u64::from(kbps) * 1000);
    spec
}

/// Reads local audio properties with lofty. Unsupported or corrupt files return an empty local spec, as upstream does after a metadata failure.
pub fn read_local_source_spec(path: &Path) -> HifiSourceSpec {
    let key = path.extension().and_then(|extension| extension.to_str()).map(|extension| extension.to_ascii_lowercase());
    let Ok(file) = lofty::read_from_path(path) else {
        return HifiSourceSpec::empty(SourceOrigin::Local);
    };
    let properties = file.properties();
    let bit_depth = properties.bit_depth().and_then(|depth| positive_u32(Some(u32::from(depth))));
    let sample_rate = positive_u32(properties.sample_rate());
    let dsd_container = matches!(key.as_deref(), Some("dsf" | "dff"));
    let is_dsd = bit_depth == Some(1) || dsd_container;
    let mut spec = HifiSourceSpec::empty(SourceOrigin::Local);
    spec.codec = key.as_deref().and_then(codec_by_suffix).map(str::to_owned).or(is_dsd.then(|| "DSD".to_owned()));
    spec.container = key.clone();
    spec.bit_depth = bit_depth;
    spec.sample_rate = sample_rate;
    spec.channels = properties.channels().and_then(|channels| positive_u32(Some(u32::from(channels))));
    spec.lossless = key.as_deref().and_then(lossless_by_suffix);
    spec.is_dsd = is_dsd;
    spec.dsd_rate = is_dsd.then(|| normalize_dsd_rate(sample_rate)).flatten();
    spec.bitrate =
        properties.audio_bitrate().and_then(|kbps| positive_u32(Some(kbps))).map(|kbps| u64::from(kbps) * 1000);
    spec
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navidrome_suffixes_drive_codec_lossless_and_dsd() {
        let flac = navidrome_source_spec(&NavidromeSourceFields {
            suffix: Some("flac".into()),
            bit_rate: Some(900),
            bit_depth: Some(24),
            sampling_rate: Some(96000),
            channel_count: Some(2),
            ..Default::default()
        });
        assert_eq!(flac.codec.as_deref(), Some("FLAC"));
        assert_eq!(flac.lossless, Some(true));
        assert_eq!(flac.bitrate, Some(900000));
        let dsf = navidrome_source_spec(&NavidromeSourceFields {
            suffix: Some("dsf".into()),
            sampling_rate: Some(352800),
            ..Default::default()
        });
        assert!(dsf.is_dsd);
        assert_eq!(dsf.bit_depth, Some(1));
        assert_eq!(dsf.dsd_rate, Some(352800 * 8));
    }

    #[test]
    fn content_type_is_only_a_suffix_fallback() {
        assert_eq!(format_key(None, Some("audio/x-flac; charset=binary")), Some("flac".into()));
        assert_eq!(format_key(Some(".opus"), Some("audio/x-flac")), Some("opus".into()));
    }

    #[test]
    fn wav_properties_are_read_from_local_metadata() {
        let path = std::env::temp_dir().join(format!("folia-hifi-spec-{}.wav", std::process::id()));
        let mut bytes = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00\x44\xac\x00\x00\x10\xb1\x02\x00\x04\x00\x10\x00data\x00\x00\x00\x00".to_vec();
        bytes.resize(44 + 4, 0);
        bytes[36 + 4] = 4;
        std::fs::write(&path, bytes).unwrap();
        let spec = read_local_source_spec(&path);
        let _ = std::fs::remove_file(path);
        assert_eq!(spec.codec.as_deref(), Some("PCM"));
        assert_eq!(spec.sample_rate, Some(44100));
        assert_eq!(spec.channels, Some(2));
        assert_eq!(spec.bit_depth, Some(16));
    }
}
