// Pure signal-path verdicts: compare source, mpv decode, mpv output and optional PipeWire system observations.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignalVerdict {
    BitPerfect,
    Dop,
    RatePassthrough,
    Converted,
    SharedMixer,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SignalConversion {
    DsdToPcm,
    Volume,
    Dop,
    Resample,
    Channels,
    FloatToInt,
    ToFloat,
    Format,
    SharedMixer,
    Filter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SignalStageStatus {
    Passthrough,
    Converted,
    Bypassed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalFormat {
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub sample_format: String,
    pub channels: Option<u32>,
    pub dsd_rate: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalStage {
    pub id: String,
    pub status: SignalStageStatus,
    pub conversions: Vec<SignalConversion>,
    pub format: Option<SignalFormat>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalOutput {
    pub ao: Option<String>,
    pub device: Option<String>,
    pub exclusive: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemCheck {
    pub id: String,
    pub ok: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemReport {
    pub backend: String,
    pub checks: Vec<SystemCheck>,
    pub device_name: Option<String>,
    pub device_rate: Option<u32>,
    pub device_format: Option<String>,
    pub allowed_rates: Vec<u32>,
    pub force_rate: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalPath {
    pub verdict: SignalVerdict,
    pub stages: Vec<SignalStage>,
    pub conversions: Vec<SignalConversion>,
    pub output: SignalOutput,
    pub system: Option<SystemReport>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SourceSpec {
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub codec: Option<String>,
    pub container: Option<String>,
    pub channels: Option<u32>,
    pub is_dsd: bool,
    pub dsd_rate: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MpvAudioParams {
    pub samplerate: u32,
    pub channel_count: u32,
    pub channels: String,
    pub format: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MpvTrackInfo {
    pub codec: Option<String>,
    pub decoder: Option<String>,
    pub demux_samplerate: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignalMpvState {
    pub source_kind: Option<String>,
    pub audio_params: Option<MpvAudioParams>,
    pub audio_out_params: Option<MpvAudioParams>,
    pub current_ao: Option<String>,
    pub audio_device: Option<String>,
    pub exclusive: bool,
    pub spdif: Option<String>,
    pub volume: f64,
    pub track: Option<MpvTrackInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignalSettings {
    pub exclusive: bool,
    pub dsd_mode_dop: bool,
    pub software_volume: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireFormat {
    pub rate: Option<u32>,
    pub format: String,
    pub channels: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireVolume {
    pub volume: Option<f64>,
    pub channel_volumes: Vec<f64>,
    pub soft_volumes: Option<Vec<f64>>,
    pub mute: bool,
    pub soft_mute: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireStream {
    pub format: PipewireFormat,
    pub volume: Option<PipewireVolume>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireDevice {
    pub name: String,
    pub description: String,
    pub format: PipewireFormat,
    pub volume: Option<PipewireVolume>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireFilter {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireOtherStream {
    pub name: String,
    pub own: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PipewireGraph {
    pub allowed_rates: Vec<u32>,
    pub force_rate: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputProbe {
    pub stream: PipewireStream,
    pub device: Option<PipewireDevice>,
    pub filters: Vec<PipewireFilter>,
    pub other_streams: Vec<PipewireOtherStream>,
    pub graph: PipewireGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SampleFormatKind {
    Int,
    Float,
    Spdif,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SampleFormatInfo {
    kind: SampleFormatKind,
    base: String,
    width: Option<u32>,
}

fn integer_width(base: &str) -> Option<u32> {
    let (sign, digits) = base.split_at_checked(1)?;
    if sign != "s" && sign != "u" {
        return None;
    }
    match digits {
        "8" | "16" | "24" | "32" | "64" => digits.parse().ok(),
        _ => None,
    }
}

fn parse_sample_format(format: &str) -> SampleFormatInfo {
    let name = format.trim().to_ascii_lowercase();
    if name.starts_with("spdif") {
        return SampleFormatInfo { kind: SampleFormatKind::Spdif, base: name, width: None };
    }
    let stripped = name.strip_suffix('p').unwrap_or(&name);
    let valid_planar_base = integer_width(stripped).is_some() || stripped == "float" || stripped == "double";
    let without_planar = if valid_planar_base { stripped } else { name.as_str() };
    let (base, width, kind) = if let Some(width) = integer_width(without_planar) {
        (without_planar.to_owned(), Some(width), SampleFormatKind::Int)
    } else if without_planar == "float" {
        (without_planar.to_owned(), Some(32), SampleFormatKind::Float)
    } else if without_planar == "double" {
        (without_planar.to_owned(), Some(64), SampleFormatKind::Float)
    } else {
        (name.clone(), None, SampleFormatKind::Other)
    };
    SampleFormatInfo { kind, base, width }
}

fn positive(value: Option<u32>) -> Option<u32> {
    value.filter(|value| *value > 0)
}

fn format_of_params(params: &MpvAudioParams, dsd_rate: Option<u64>) -> SignalFormat {
    SignalFormat {
        sample_rate: positive(Some(params.samplerate)),
        bit_depth: parse_sample_format(&params.format).width,
        sample_format: params.format.clone(),
        channels: positive(Some(params.channel_count)),
        dsd_rate,
    }
}

fn stage_status(conversions: &[SignalConversion]) -> SignalStageStatus {
    if conversions.iter().any(|conversion| *conversion != SignalConversion::Dop) {
        SignalStageStatus::Converted
    } else {
        SignalStageStatus::Passthrough
    }
}

fn is_dsd_source(spec: Option<&SourceSpec>, state: &SignalMpvState) -> bool {
    spec.is_some_and(|spec| spec.is_dsd)
        || state
            .track
            .as_ref()
            .and_then(|track| track.codec.as_deref())
            .is_some_and(|codec| codec.to_ascii_lowercase().starts_with("dsd"))
}

fn dsd_rate_of(spec: Option<&SourceSpec>, state: &SignalMpvState) -> Option<u64> {
    spec.and_then(|spec| spec.dsd_rate).filter(|rate| *rate > 0).or_else(|| {
        state.track.as_ref().and_then(|track| track.demux_samplerate).filter(|rate| *rate > 0).map(|rate| rate * 8)
    })
}

fn is_dop_output(
    input: Option<&MpvAudioParams>,
    out: &MpvAudioParams,
    spdif: Option<&str>,
    dsd_rate: Option<u64>,
) -> bool {
    let format = out.format.to_ascii_lowercase();
    if format.contains("dsd") || format.contains("dop") || format.contains("spdif") {
        return true;
    }
    if spdif != Some("dsd") {
        return false;
    }
    let Some(input) = input else { return false };
    if parse_sample_format(&input.format).kind == SampleFormatKind::Float || input.samplerate != out.samplerate {
        return false;
    }
    let parsed = parse_sample_format(&out.format);
    if parsed.kind != SampleFormatKind::Int || parsed.width.is_none_or(|width| width < 24) {
        return false;
    }
    match dsd_rate {
        Some(rate) => u64::from(out.samplerate) * 16 == rate,
        None => matches!(out.samplerate, 176400 | 352800 | 705600 | 1411200 | 192000 | 384000 | 768000 | 1536000),
    }
}

fn lossless_format_change(input: &MpvAudioParams, out: &MpvAudioParams, spec: Option<&SourceSpec>) -> bool {
    let from = parse_sample_format(&input.format);
    let to = parse_sample_format(&out.format);
    if from.base == to.base {
        return true;
    }
    if from.kind != SampleFormatKind::Int || to.kind != SampleFormatKind::Int {
        return false;
    }
    let (Some(from_width), Some(to_width)) = (from.width, to.width) else { return false };
    let source_bits = spec.filter(|spec| !spec.is_dsd).and_then(|spec| spec.bit_depth).filter(|bits| *bits > 0);
    let effective = source_bits.filter(|bits| *bits <= from_width).unwrap_or(from_width);
    to_width >= effective
}

fn float_to_s32(input: &MpvAudioParams, out: &MpvAudioParams) -> bool {
    parse_sample_format(&input.format).base == "float" && parse_sample_format(&out.format).base == "s32"
}

fn exact_to_float(input: &MpvAudioParams, out: &MpvAudioParams, spec: Option<&SourceSpec>) -> bool {
    let from = parse_sample_format(&input.format);
    let to = parse_sample_format(&out.format);
    let exact_bits = match (to.kind, to.width) {
        (SampleFormatKind::Float, Some(32)) => 24,
        (SampleFormatKind::Float, Some(64)) => 53,
        _ => return false,
    };
    let Some(from_width) = from.width else { return false };
    if from.kind == SampleFormatKind::Float {
        return to.width.is_some_and(|width| width > from_width);
    }
    if from.kind != SampleFormatKind::Int {
        return false;
    }
    let source_bits = spec.filter(|spec| !spec.is_dsd).and_then(|spec| spec.bit_depth).filter(|bits| *bits > 0);
    let effective = source_bits.filter(|bits| *bits <= from_width).unwrap_or(from_width);
    effective <= exact_bits
}

/// Linux is bit-perfect only through direct ALSA hw:. PipeWire/PulseAudio/JACK are always shared-mixer paths.
pub fn is_shared_output(ao: Option<&str>, device: Option<&str>, exclusive: bool) -> bool {
    let driver = ao.unwrap_or("").trim().to_ascii_lowercase();
    if driver == "alsa" {
        return !device.unwrap_or("").to_ascii_lowercase().starts_with("hw:")
            && !device.unwrap_or("").to_ascii_lowercase().starts_with("alsa/hw:");
    }
    if driver == "coreaudio_exclusive" {
        return false;
    }
    if driver.is_empty() || driver == "wasapi" || driver == "coreaudio" {
        return !exclusive;
    }
    true
}

fn app_volume_percent(mpv_volume: f64) -> u32 {
    ((mpv_volume / 100.0).powi(3) * 100.0).round() as u32
}

fn output_detail(ao: Option<&str>, device: Option<&str>) -> Option<String> {
    match (ao, device) {
        (None, device) => device.map(str::to_owned),
        (Some(ao), None | Some("auto")) => Some(ao.to_owned()),
        (Some(ao), Some(device)) if device.starts_with(&format!("{ao}/")) => Some(device.to_owned()),
        (Some(ao), Some(device)) => Some(format!("{ao} {device}")),
    }
}

fn unity(value: f64) -> bool {
    value.is_finite() && (value - 1.0).abs() <= 1e-4
}

fn percent_text(values: &[f64]) -> String {
    let mut texts = Vec::new();
    for value in values.iter().filter(|value| value.is_finite()) {
        let text = format!("{}%", (value * 100.0).round() as u32);
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts.join(" / ")
}

fn stream_volume_check(volume: Option<&PipewireVolume>) -> Option<SystemCheck> {
    let volume = volume?;
    let mut values = Vec::new();
    if let Some(master) = volume.volume {
        values.push(master);
    }
    values.extend(volume.channel_volumes.iter().copied());
    if let Some(soft) = &volume.soft_volumes {
        values.extend(soft.iter().copied());
    }
    let muted = volume.mute || volume.soft_mute == Some(true);
    let ok = !muted && values.iter().all(|value| unity(*value));
    let effective: Vec<f64> =
        volume.channel_volumes.iter().map(|channel| channel * volume.volume.unwrap_or(1.0)).collect();
    let shown = if effective.iter().any(|value| !unity(*value)) {
        effective
    } else if volume.soft_volumes.as_ref().is_some_and(|soft| soft.iter().any(|value| !unity(*value))) {
        volume.soft_volumes.clone().unwrap_or_default()
    } else {
        values
    };
    Some(SystemCheck {
        id: "streamVolume".to_owned(),
        ok,
        detail: if ok {
            None
        } else if muted {
            Some("0%".to_owned())
        } else {
            Some(percent_text(&shown))
        },
    })
}

fn device_volume_check(volume: Option<&PipewireVolume>) -> Option<SystemCheck> {
    let soft = volume?.soft_volumes.as_ref()?;
    let muted = volume.is_some_and(|volume| volume.soft_mute == Some(true));
    let ok = !muted && soft.iter().all(|value| unity(*value));
    Some(SystemCheck {
        id: "deviceVolume".to_owned(),
        ok,
        detail: if ok {
            None
        } else if muted {
            Some("0%".to_owned())
        } else {
            Some(percent_text(soft))
        },
    })
}

fn filters_check(probe: &OutputProbe) -> SystemCheck {
    SystemCheck {
        id: "filters".to_owned(),
        ok: probe.filters.is_empty(),
        detail: (!probe.filters.is_empty()).then(|| {
            probe
                .filters
                .iter()
                .map(
                    |filter| {
                        if filter.description.is_empty() { filter.name.clone() } else { filter.description.clone() }
                    },
                )
                .collect::<Vec<_>>()
                .join(", ")
        }),
    }
}

fn pipewire_width(format: &str) -> Option<u32> {
    let trimmed = format.trim();
    let width: String = trimmed.chars().skip(1).take_while(|character| character.is_ascii_digit()).collect();
    match width.as_str() {
        "8" | "16" | "24" | "32" | "64" if trimmed.starts_with(['S', 'U', 'F', 's', 'u', 'f']) => width.parse().ok(),
        _ => None,
    }
}

fn pipewire_signal_format(format: &PipewireFormat) -> SignalFormat {
    SignalFormat {
        sample_rate: positive(format.rate),
        bit_depth: pipewire_width(&format.format),
        sample_format: format.format.clone(),
        channels: positive(format.channels),
        dsd_rate: None,
    }
}

fn stale_probe(out: &MpvAudioParams, probe: &OutputProbe) -> bool {
    (probe.stream.format.rate.is_some_and(|rate| rate != out.samplerate))
        || (probe.stream.format.channels.is_some_and(|channels| channels != out.channel_count))
}

pub struct SystemFindings {
    pub stage: SignalStage,
    pub report: SystemReport,
    pub rate_passes: bool,
}

fn unknown_device_findings(probe: &OutputProbe) -> SystemFindings {
    let stream_volume = stream_volume_check(probe.stream.volume.as_ref());
    let mut checks = vec![
        SystemCheck { id: "rate".to_owned(), ok: false, detail: Some("unknown".to_owned()) },
        filters_check(probe),
    ];
    if let Some(check) = stream_volume.clone() {
        checks.push(check);
    }
    let mut conversions = vec![SignalConversion::Filter];
    if stream_volume.is_some_and(|check| !check.ok) {
        conversions.push(SignalConversion::Volume);
    }
    let detail = probe
        .filters
        .last()
        .map(|filter| if filter.description.is_empty() { filter.name.clone() } else { filter.description.clone() });
    SystemFindings {
        stage: SignalStage {
            id: "system".to_owned(),
            status: SignalStageStatus::Unknown,
            conversions,
            format: None,
            detail,
        },
        report: SystemReport {
            backend: "pipewire".to_owned(),
            checks,
            device_name: None,
            device_rate: None,
            device_format: None,
            allowed_rates: probe.graph.allowed_rates.clone(),
            force_rate: probe.graph.force_rate,
        },
        rate_passes: false,
    }
}

pub fn build_system_findings(out: &MpvAudioParams, probe: &OutputProbe) -> Option<SystemFindings> {
    if stale_probe(out, probe) {
        return None;
    }
    let Some(device) = &probe.device else {
        return (!probe.filters.is_empty()).then(|| unknown_device_findings(probe));
    };
    let device_rate = positive(device.format.rate);
    let device_channels = positive(device.format.channels);
    let rate_passes = device_rate == Some(out.samplerate);
    let mut checks = vec![
        SystemCheck {
            id: "rate".to_owned(),
            ok: rate_passes,
            detail: (!rate_passes).then(|| {
                format!(
                    "{} → {}",
                    out.samplerate,
                    device_rate.map(|rate| rate.to_string()).unwrap_or_else(|| "?".to_owned())
                )
            }),
        },
        filters_check(probe),
    ];
    let stream_volume = stream_volume_check(probe.stream.volume.as_ref());
    if let Some(check) = stream_volume.clone() {
        checks.push(check);
    }
    let device_volume = device_volume_check(device.volume.as_ref());
    if let Some(check) = device_volume.clone() {
        checks.push(check);
    }
    checks.push(SystemCheck {
        id: "otherStreams".to_owned(),
        ok: probe.other_streams.is_empty(),
        detail: (!probe.other_streams.is_empty()).then(|| {
            probe
                .other_streams
                .iter()
                .map(|stream| if stream.own { format!("{} (Folia)", stream.name) } else { stream.name.clone() })
                .collect::<Vec<_>>()
                .join(", ")
        }),
    });
    let channels_pass = device_channels.is_none_or(|channels| channels == out.channel_count);
    if device_channels.is_some() {
        checks.push(SystemCheck {
            id: "channels".to_owned(),
            ok: channels_pass,
            detail: (!channels_pass).then(|| format!("{} → {}", out.channel_count, device_channels.unwrap_or(0))),
        });
    }
    let mut conversions = Vec::new();
    if !rate_passes && device_rate.is_some() {
        conversions.push(SignalConversion::Resample);
    }
    if !channels_pass {
        conversions.push(SignalConversion::Channels);
    }
    if !probe.filters.is_empty() {
        conversions.push(SignalConversion::Filter);
    }
    if stream_volume.is_some_and(|check| !check.ok) || device_volume.is_some_and(|check| !check.ok) {
        conversions.push(SignalConversion::Volume);
    }
    Some(SystemFindings {
        stage: SignalStage {
            id: "system".to_owned(),
            status: SignalStageStatus::Unknown,
            conversions,
            format: Some(pipewire_signal_format(&device.format)),
            detail: Some(if device.description.is_empty() { device.name.clone() } else { device.description.clone() }),
        },
        report: SystemReport {
            backend: "pipewire".to_owned(),
            checks,
            device_name: Some(if device.description.is_empty() {
                device.name.clone()
            } else {
                device.description.clone()
            }),
            device_rate,
            device_format: Some(device.format.format.clone()),
            allowed_rates: probe.graph.allowed_rates.clone(),
            force_rate: probe.graph.force_rate,
        },
        rate_passes,
    })
}

fn is_pipewire_output_driver(ao: Option<&str>) -> bool {
    matches!(ao.unwrap_or("").to_ascii_lowercase().as_str(), "pipewire" | "pulse" | "pulseaudio")
}

fn unknown_stage(id: &str) -> SignalStage {
    SignalStage {
        id: id.to_owned(),
        status: SignalStageStatus::Unknown,
        conversions: Vec::new(),
        format: None,
        detail: None,
    }
}

/// Builds the five-stage signal path and verdict. PipeWire evidence can at most rate-passthrough; it never proves DAC bit-perfect delivery.
pub fn build_signal_path(
    source_spec: Option<&SourceSpec>,
    mpv_state: Option<&SignalMpvState>,
    settings: SignalSettings,
    probe: Option<&OutputProbe>,
) -> SignalPath {
    let source_stage = SignalStage {
        id: "source".to_owned(),
        status: if source_spec.is_some() { SignalStageStatus::Passthrough } else { SignalStageStatus::Unknown },
        conversions: Vec::new(),
        format: source_spec.map(|spec| SignalFormat {
            sample_rate: spec.sample_rate,
            bit_depth: spec.bit_depth,
            sample_format: spec.codec.clone().unwrap_or_default(),
            channels: spec.channels,
            dsd_rate: spec.dsd_rate,
        }),
        detail: source_spec.and_then(|spec| spec.codec.clone().or(spec.container.clone())),
    };
    let Some(state) = mpv_state else {
        return SignalPath {
            verdict: SignalVerdict::Unknown,
            stages: vec![
                source_stage,
                unknown_stage("transport"),
                unknown_stage("decode"),
                unknown_stage("process"),
                unknown_stage("output"),
            ],
            conversions: Vec::new(),
            output: SignalOutput { ao: None, device: None, exclusive: settings.exclusive },
            system: None,
        };
    };

    let input = state.audio_params.as_ref();
    let out = state.audio_out_params.as_ref();
    let dsd = is_dsd_source(source_spec, state);
    let dsd_rate = if dsd { dsd_rate_of(source_spec, state) } else { None };
    let spdif = state.spdif.as_deref().or(if settings.dsd_mode_dop { Some("dsd") } else { None });
    let dop = dsd && out.is_some_and(|out| is_dop_output(input, out, spdif, dsd_rate));

    let transport_stage = SignalStage {
        id: "transport".to_owned(),
        status: if state.source_kind.is_some() { SignalStageStatus::Passthrough } else { SignalStageStatus::Unknown },
        conversions: Vec::new(),
        format: None,
        detail: (state.source_kind.as_deref() == Some("navidrome")).then(|| "format=raw".to_owned()),
    };

    let decode_conversions: Vec<SignalConversion> =
        if dsd && !dop && input.is_some() { vec![SignalConversion::DsdToPcm] } else { Vec::new() };
    let decode_stage = SignalStage {
        id: "decode".to_owned(),
        status: if input.is_some() { stage_status(&decode_conversions) } else { SignalStageStatus::Unknown },
        conversions: decode_conversions.clone(),
        format: input.map(|input| format_of_params(input, if dop { dsd_rate } else { None })),
        detail: state.track.as_ref().and_then(|track| track.decoder.clone().or(track.codec.clone())),
    };

    let volume_applied = !dop && (settings.software_volume || (state.volume.is_finite() && state.volume != 100.0));
    let process_conversions: Vec<SignalConversion> =
        if volume_applied { vec![SignalConversion::Volume] } else { Vec::new() };
    let process_stage = SignalStage {
        id: "process".to_owned(),
        status: if volume_applied { SignalStageStatus::Converted } else { SignalStageStatus::Bypassed },
        conversions: process_conversions.clone(),
        format: None,
        detail: volume_applied.then(|| format!("{}%", app_volume_percent(state.volume))),
    };

    let mut output_conversions = Vec::new();
    let shared =
        out.is_some() && is_shared_output(state.current_ao.as_deref(), state.audio_device.as_deref(), state.exclusive);
    if let (Some(input), Some(out)) = (input, out) {
        if dop {
            output_conversions.push(SignalConversion::Dop);
        } else {
            if input.samplerate != out.samplerate {
                output_conversions.push(SignalConversion::Resample);
            }
            if input.channel_count != out.channel_count {
                output_conversions.push(SignalConversion::Channels);
            }
            if !lossless_format_change(input, out, source_spec) {
                output_conversions.push(if float_to_s32(input, out) {
                    SignalConversion::FloatToInt
                } else if exact_to_float(input, out, source_spec) {
                    SignalConversion::ToFloat
                } else {
                    SignalConversion::Format
                });
            }
        }
    } else if out.is_some() && dop {
        output_conversions.push(SignalConversion::Dop);
    }
    let system = match (out, input, probe) {
        (Some(out), Some(_), Some(probe)) if !dop && is_pipewire_output_driver(state.current_ao.as_deref()) => {
            build_system_findings(out, probe)
        }
        _ => None,
    };
    if shared && !dop && system.is_none() {
        output_conversions.push(SignalConversion::SharedMixer);
    }
    let output_stage = SignalStage {
        id: "output".to_owned(),
        status: if out.is_some() && (input.is_some() || dop) {
            stage_status(&output_conversions)
        } else {
            SignalStageStatus::Unknown
        },
        conversions: output_conversions.clone(),
        format: out.map(|out| format_of_params(out, if dop { dsd_rate } else { None })),
        detail: output_detail(state.current_ao.as_deref(), state.audio_device.as_deref()),
    };

    let mut mpv_conversions = decode_conversions;
    mpv_conversions.extend(process_conversions);
    mpv_conversions.extend(output_conversions);
    let mut conversions = mpv_conversions.clone();
    if let Some(system) = &system {
        conversions.extend(system.stage.conversions.iter().copied());
    }
    let verdict = if out.is_none() || (input.is_none() && !dop) {
        SignalVerdict::Unknown
    } else if dop {
        SignalVerdict::Dop
    } else if mpv_conversions.iter().any(|conversion| *conversion != SignalConversion::SharedMixer) {
        SignalVerdict::Converted
    } else if let Some(system) = &system {
        if system.rate_passes { SignalVerdict::RatePassthrough } else { SignalVerdict::SharedMixer }
    } else if shared {
        SignalVerdict::SharedMixer
    } else {
        SignalVerdict::BitPerfect
    };

    let mut stages = vec![source_stage, transport_stage, decode_stage, process_stage, output_stage];
    if let Some(mut system_stage) = system.as_ref().map(|system| system.stage.clone()) {
        system_stage.status = stage_status(&system_stage.conversions);
        stages.push(system_stage);
    }
    SignalPath {
        verdict,
        stages,
        conversions,
        output: SignalOutput {
            ao: state.current_ao.clone(),
            device: state.audio_device.clone(),
            exclusive: state.exclusive,
        },
        system: system.map(|system| system.report),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(rate: u32, channels: u32, format: &str) -> MpvAudioParams {
        MpvAudioParams { samplerate: rate, channel_count: channels, channels: "stereo".into(), format: format.into() }
    }

    fn state(input: MpvAudioParams, out: MpvAudioParams, ao: &str, exclusive: bool) -> SignalMpvState {
        SignalMpvState {
            source_kind: Some("local".into()),
            audio_params: Some(input),
            audio_out_params: Some(out),
            current_ao: Some(ao.into()),
            audio_device: Some("device".into()),
            exclusive,
            spdif: None,
            volume: 100.0,
            track: None,
        }
    }

    fn settings() -> SignalSettings {
        SignalSettings { exclusive: true, dsd_mode_dop: false, software_volume: false }
    }

    #[test]
    fn wasapi_exclusive_same_format_is_bit_perfect() {
        let signal = build_signal_path(
            None,
            Some(&state(params(96000, 2, "s32"), params(96000, 2, "s32"), "wasapi", true)),
            settings(),
            None,
        );
        assert_eq!(signal.verdict, SignalVerdict::BitPerfect);
    }

    #[test]
    fn resampling_or_shared_output_are_not_bit_perfect() {
        let resampled = build_signal_path(
            None,
            Some(&state(params(44100, 2, "s16"), params(48000, 2, "s16"), "wasapi", true)),
            settings(),
            None,
        );
        assert_eq!(resampled.verdict, SignalVerdict::Converted);
        let shared = build_signal_path(
            None,
            Some(&state(params(44100, 2, "s16"), params(44100, 2, "s16"), "wasapi", false)),
            SignalSettings { exclusive: false, ..settings() },
            None,
        );
        assert_eq!(shared.verdict, SignalVerdict::SharedMixer);
    }

    #[test]
    fn integer_zero_extension_is_lossless_but_rate_must_match() {
        let mut st = state(params(44100, 2, "s16"), params(44100, 2, "s32"), "wasapi", true);
        st.track = Some(MpvTrackInfo::default());
        let signal = build_signal_path(None, Some(&st), settings(), None);
        assert_eq!(signal.verdict, SignalVerdict::BitPerfect);
    }

    #[test]
    fn dop_output_wins_over_pcm_conversion() {
        let mut st = state(params(176400, 2, "s32"), params(176400, 2, "s32"), "wasapi", true);
        st.spdif = Some("dsd".into());
        st.track = Some(MpvTrackInfo { codec: Some("dsd".into()), decoder: None, demux_samplerate: Some(352800) });
        let spec = SourceSpec { is_dsd: true, dsd_rate: Some(176400 * 16), ..Default::default() };
        let signal =
            build_signal_path(Some(&spec), Some(&st), SignalSettings { dsd_mode_dop: true, ..settings() }, None);
        assert_eq!(signal.verdict, SignalVerdict::Dop);
    }

    #[test]
    fn pipewire_matching_device_rate_is_only_rate_passthrough() {
        let st = state(params(48000, 2, "s32"), params(48000, 2, "s32"), "pipewire", false);
        let probe = OutputProbe {
            stream: PipewireStream {
                format: PipewireFormat { rate: Some(48000), format: "S32LE".into(), channels: Some(2) },
                volume: None,
            },
            device: Some(PipewireDevice {
                name: "dac".into(),
                description: "USB DAC".into(),
                format: PipewireFormat { rate: Some(48000), format: "S32LE".into(), channels: Some(2) },
                volume: None,
            }),
            ..Default::default()
        };
        let signal =
            build_signal_path(None, Some(&st), SignalSettings { exclusive: false, ..settings() }, Some(&probe));
        assert_eq!(signal.verdict, SignalVerdict::RatePassthrough);
        assert_eq!(signal.stages.len(), 6);
    }

    #[test]
    fn pipewire_mismatched_rate_or_filter_is_shared_mixer() {
        let st = state(params(44100, 2, "s32"), params(44100, 2, "s32"), "pipewire", false);
        let probe = OutputProbe {
            stream: PipewireStream {
                format: PipewireFormat { rate: Some(44100), format: "S32LE".into(), channels: Some(2) },
                volume: None,
            },
            device: Some(PipewireDevice {
                name: "dac".into(),
                description: "USB DAC".into(),
                format: PipewireFormat { rate: Some(48000), format: "S32LE".into(), channels: Some(2) },
                volume: None,
            }),
            ..Default::default()
        };
        let signal =
            build_signal_path(None, Some(&st), SignalSettings { exclusive: false, ..settings() }, Some(&probe));
        assert_eq!(signal.verdict, SignalVerdict::SharedMixer);
        assert!(signal.conversions.contains(&SignalConversion::Resample));
    }
}
