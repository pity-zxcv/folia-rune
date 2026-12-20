// The cpal output stream: the real-time callback copies decoded samples from the ring buffer to the device.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{
    ErrorKind, FromSample, SampleFormat, SizedSample, Stream as CpalStream, StreamConfig, SupportedStreamConfig,
    SupportedStreamConfigRange,
};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::PlayerError;
use crate::analyser::push_samples;
use crate::crossfeed::CrossfeedStrength;
use crate::equalizer::{Parameters, Processor};
use crate::shared::{Handoff, PlayerState, PositionEvent, Shared};
use crate::stem_mix::{Control as StemMixerControl, Processor as StemMixProcessor};

/// User-selected local output mode. `Exclusive` is Windows/WASAPI-only; other platforms always use shared output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputMode {
    #[default]
    Shared,
    Exclusive,
}

/// The backend that actually opened. Exclusive mode can fall back to shared when Windows rejects it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ActiveOutputMode {
    #[default]
    Shared,
    Exclusive,
}

pub enum OutputStream {
    Shared(CpalStream),
    #[cfg(windows)]
    Exclusive(folia_wasapi::ExclusiveStream),
}

impl OutputStream {
    pub fn play(&self) -> Result<(), cpal::Error> {
        match self {
            Self::Shared(stream) => cpal::traits::StreamTrait::play(stream),
            #[cfg(windows)]
            Self::Exclusive(stream) => stream.play().map_err(wasapi_cpal_error),
        }
    }

    pub fn pause(&self) -> Result<(), cpal::Error> {
        match self {
            Self::Shared(stream) => cpal::traits::StreamTrait::pause(stream),
            #[cfg(windows)]
            Self::Exclusive(stream) => stream.pause().map_err(wasapi_cpal_error),
        }
    }

    pub fn now(&self) -> cpal::StreamInstant {
        match self {
            Self::Shared(stream) => cpal::traits::StreamTrait::now(stream),
            #[cfg(windows)]
            Self::Exclusive(stream) => cpal::StreamInstant::from_nanos(stream.now_nanos()),
        }
    }
}

#[cfg(windows)]
pub(crate) fn wasapi_cpal_error(error: folia_wasapi::WasapiError) -> cpal::Error {
    let kind = match error {
        folia_wasapi::WasapiError::DeviceBusy => ErrorKind::DeviceBusy,
        folia_wasapi::WasapiError::NoDevice => ErrorKind::DeviceNotAvailable,
        folia_wasapi::WasapiError::UnsupportedFormat => ErrorKind::UnsupportedConfig,
        folia_wasapi::WasapiError::ExclusiveModeNotAllowed => ErrorKind::UnsupportedOperation,
        folia_wasapi::WasapiError::DeviceInvalidated => ErrorKind::StreamInvalidated,
        folia_wasapi::WasapiError::Backend { .. } | folia_wasapi::WasapiError::Thread(_) => ErrorKind::BackendError,
    };
    cpal::Error::with_message(kind, error.to_string())
}

pub struct Output {
    pub stream: OutputStream,
    pub rate: u32,
    pub channels: usize,
    pub device_name: String,
    pub mode: ActiveOutputMode,
}

struct TapState {
    consumer: Option<Consumer<f32>>,
    rate: u32,
}

/// The stereo post-limiter tap a network output can read outside the real-time callback.
/// `capture` copies samples into the ring; `remote_output` keeps them off the local device.
pub struct OutputTap {
    state: Arc<Mutex<TapState>>,
    capture: Arc<AtomicBool>,
    remote_output: Arc<AtomicBool>,
}

/// The player-side half of a tap. Rebinding replaces only the ring endpoint inside the tap the
/// network output already owns, so a device rebuild does not invalidate that owner.
pub(crate) struct OutputTapLink {
    state: Arc<Mutex<TapState>>,
    capture: Arc<AtomicBool>,
    remote_output: Arc<AtomicBool>,
}

impl OutputTap {
    pub(crate) fn pair() -> (OutputTapLink, Self) {
        let state = Arc::new(Mutex::new(TapState { consumer: None, rate: 0 }));
        let capture = Arc::new(AtomicBool::new(false));
        let remote_output = Arc::new(AtomicBool::new(false));
        (
            OutputTapLink { state: state.clone(), capture: capture.clone(), remote_output: remote_output.clone() },
            Self { state, capture, remote_output },
        )
    }

    fn state(&self) -> MutexGuard<'_, TapState> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn sample_rate(&self) -> u32 {
        self.state().rate
    }

    pub fn set_capture(&self, on: bool) {
        self.capture.store(on, std::sync::atomic::Ordering::Release);
    }

    pub fn set_remote_output(&self, on: bool) {
        self.remote_output.store(on, std::sync::atomic::Ordering::Release);
    }

    pub fn capturing(&self) -> bool {
        self.capture.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Drops everything still queued, for a seek or a hard track change.
    pub fn clear(&mut self) {
        let mut state = self.state();
        let Some(consumer) = state.consumer.as_mut() else { return };
        let count = consumer.slots();
        if let Ok(chunk) = consumer.read_chunk(count) {
            chunk.commit_all();
        }
    }

    /// Drains up to `max` interleaved stereo samples without blocking.
    pub fn read(&mut self, max: usize) -> Vec<f32> {
        let mut state = self.state();
        let Some(consumer) = state.consumer.as_mut() else { return Vec::new() };
        let count = consumer.slots().min(max);
        if count == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count);
        for _ in 0..count {
            match consumer.pop() {
                Ok(sample) => out.push(sample),
                Err(_) => break,
            }
        }
        out
    }
}

impl OutputTapLink {
    pub(crate) fn rebind(&self, consumer: Consumer<f32>, rate: u32) {
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.consumer = Some(consumer);
        state.rate = rate;
    }

    pub(crate) fn capture(&self) -> Arc<AtomicBool> {
        self.capture.clone()
    }

    pub(crate) fn remote_output(&self) -> Arc<AtomicBool> {
        self.remote_output.clone()
    }
}

/// Seconds of audio the ring buffer between decoder and device holds.
pub(crate) const BUFFER_SECONDS: f64 = 2.0;

/// One user-visible output device. Selection uses the same display name CPAL reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Enumerates the currently attached output devices, best-effort because hotplug can race enumeration.
pub fn output_devices() -> Vec<OutputDeviceInfo> {
    let host = cpal::default_host();
    let default = host.default_output_device().as_ref().map(device_name);
    host.output_devices()
        .map(|devices| {
            devices
                .map(|device| {
                    let name = device_name(&device);
                    OutputDeviceInfo { is_default: default.as_deref() == Some(name.as_str()), name }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn default_output_device_name() -> Option<String> {
    cpal::default_host().default_output_device().as_ref().map(device_name)
}

fn device_name(device: &cpal::Device) -> String {
    device.description().map(|description| description.name().to_owned()).unwrap_or_else(|_| device.to_string())
}

fn select_output_device(requested: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    match requested {
        None => host.default_output_device(),
        Some(name) => host.output_devices().ok()?.find(|device| device_name(device) == name),
    }
}

fn rebuild_after_error(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::DeviceChanged
            | ErrorKind::DeviceNotAvailable
            | ErrorKind::HostUnavailable
            | ErrorKind::StreamInvalidated
            | ErrorKind::BackendError
    )
}

/// Retry state for a lost output. The first retry is immediate; repeated failures back off but never stop.
#[derive(Debug)]
pub(crate) struct OutputRecovery {
    failures: u32,
    retry_at: Option<Instant>,
}

impl OutputRecovery {
    pub(crate) fn new() -> Self {
        Self { failures: 0, retry_at: None }
    }

    fn pending(&self) -> bool {
        self.retry_at.is_some()
    }

    fn due(&self, now: Instant) -> bool {
        self.retry_at.is_none_or(|at| now >= at)
    }

    pub(crate) fn should_attempt(&self, now: Instant, reason: bool) -> bool {
        self.due(now) && (reason || self.pending())
    }

    pub(crate) fn success(&mut self) {
        self.failures = 0;
        self.retry_at = None;
    }

    pub(crate) fn failure(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1).min(5);
        let seconds = match self.failures {
            0 | 1 => 1,
            2 => 2,
            3 => 4,
            4 => 8,
            _ => 15,
        };
        self.retry_at = Some(now + Duration::from_secs(seconds));
    }
}

fn choose_supported_config(
    ranges: impl IntoIterator<Item = SupportedStreamConfigRange>,
    default: SupportedStreamConfig,
    preferred_rate: u32,
) -> SupportedStreamConfig {
    ranges
        .into_iter()
        .filter_map(|range| range.try_with_sample_rate(preferred_rate))
        .max_by_key(|config| {
            (
                config.channels() == default.channels(),
                config.sample_format() == default.sample_format(),
                config.channels() == 2,
                config.sample_format() == SampleFormat::F32,
            )
        })
        .unwrap_or(default)
}

fn output_config(device: &cpal::Device, preferred_rate: Option<u32>) -> Result<SupportedStreamConfig, cpal::Error> {
    let default = device.default_output_config()?;
    let Some(preferred_rate) = preferred_rate else { return Ok(default) };
    if default.sample_rate() == preferred_rate {
        return Ok(default);
    }
    let Ok(ranges) = device.supported_output_configs() else { return Ok(default) };
    Ok(choose_supported_config(ranges, default, preferred_rate))
}

pub(crate) fn device_supports_output_rate(requested_device: Option<&str>, rate: u32, mode: OutputMode) -> bool {
    if rate == 0 {
        return false;
    }
    #[cfg(windows)]
    if mode == OutputMode::Exclusive {
        // Exclusive probing is exact-rate only, but a false negative here would prevent the one
        // source-rate reopen that performs real negotiation. A wrong positive costs one reopen;
        // the negotiator then chooses the nearest supported rate and `rate_followed` stops repeats.
        return true;
    }
    let Some(device) = select_output_device(requested_device) else { return false };
    let Ok(config) = output_config(&device, Some(rate)) else { return false };
    config.sample_rate() == rate
}

/// Opens an output device and returns the stream with the producer end of its ring buffer.
#[allow(clippy::too_many_arguments)]
pub fn open(
    shared: Arc<Shared>,
    tap: Producer<f32>,
    balance_tap: Producer<f32>,
    equalizer: rtrb::Consumer<Parameters>,
    crossfeed: rtrb::Consumer<CrossfeedStrength>,
    position_events: rtrb::Consumer<PositionEvent>,
    requested_device: Option<&str>,
    preferred_rate: Option<u32>,
    tap_link: &OutputTapLink,
    output_mode: OutputMode,
) -> Result<(Output, Producer<f32>, crate::room_mix::Control, StemMixerControl), PlayerError> {
    #[cfg(windows)]
    if output_mode == OutputMode::Exclusive {
        match crate::exclusive::open_exclusive(
            shared.clone(),
            tap,
            balance_tap,
            equalizer,
            crossfeed,
            position_events,
            requested_device,
            preferred_rate,
            tap_link,
        ) {
            Ok(opened) => return Ok(opened),
            Err(error) => return Err(error),
        }
    }
    open_shared(shared, tap, balance_tap, equalizer, crossfeed, position_events, requested_device, preferred_rate, tap_link)
}

fn open_shared(
    shared: Arc<Shared>,
    tap: Producer<f32>,
    balance_tap: Producer<f32>,
    equalizer: rtrb::Consumer<Parameters>,
    crossfeed: rtrb::Consumer<CrossfeedStrength>,
    position_events: rtrb::Consumer<PositionEvent>,
    requested_device: Option<&str>,
    preferred_rate: Option<u32>,
    tap_link: &OutputTapLink,
) -> Result<(Output, Producer<f32>, crate::room_mix::Control, StemMixerControl), PlayerError> {
    let device = select_output_device(requested_device).ok_or(PlayerError::NoDevice)?;
    let opened_device_name = device_name(&device);
    let supported = output_config(&device, preferred_rate).map_err(PlayerError::Device)?;
    let config = supported.config();
    let channels = usize::from(config.channels);
    let capacity = (f64::from(config.sample_rate) * BUFFER_SECONDS) as usize * channels;
    let (producer, consumer) = RingBuffer::new(capacity);
    let (room, room_mixer) = crate::room_mix::Control::pair(config.sample_rate);
    let (stem_mixer, stem_mix_processor) = StemMixerControl::pair(config.sample_rate);
    let tap_capacity = config.sample_rate as usize * 8 * 2;
    let (casting_producer, casting_consumer) = RingBuffer::new(tap_capacity);
    let casting_capture = tap_link.capture();
    let casting_remote = tap_link.remote_output();

    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(
            &device,
            config,
            consumer,
            tap,
            balance_tap,
            shared,
            equalizer,
            crossfeed,
            room_mixer,
            stem_mix_processor,
            position_events,
            casting_producer,
            casting_capture.clone(),
            casting_remote.clone(),
        ),
        SampleFormat::F64 => build::<f64>(
            &device,
            config,
            consumer,
            tap,
            balance_tap,
            shared,
            equalizer,
            crossfeed,
            room_mixer,
            stem_mix_processor,
            position_events,
            casting_producer,
            casting_capture.clone(),
            casting_remote.clone(),
        ),
        SampleFormat::I16 => build::<i16>(
            &device,
            config,
            consumer,
            tap,
            balance_tap,
            shared,
            equalizer,
            crossfeed,
            room_mixer,
            stem_mix_processor,
            position_events,
            casting_producer,
            casting_capture.clone(),
            casting_remote.clone(),
        ),
        SampleFormat::I32 => build::<i32>(
            &device,
            config,
            consumer,
            tap,
            balance_tap,
            shared,
            equalizer,
            crossfeed,
            room_mixer,
            stem_mix_processor,
            position_events,
            casting_producer,
            casting_capture.clone(),
            casting_remote.clone(),
        ),
        SampleFormat::U16 => build::<u16>(
            &device,
            config,
            consumer,
            tap,
            balance_tap,
            shared,
            equalizer,
            crossfeed,
            room_mixer,
            stem_mix_processor,
            position_events,
            casting_producer,
            casting_capture.clone(),
            casting_remote.clone(),
        ),
        other => return Err(PlayerError::UnsupportedFormat(format!("{other:?}"))),
    }?;
    tap_link.rebind(casting_consumer, config.sample_rate);
    Ok((
        Output {
            stream: OutputStream::Shared(stream),
            rate: config.sample_rate,
            channels,
            device_name: opened_device_name,
            mode: ActiveOutputMode::Shared,
        },
        producer,
        room,
        stem_mixer,
    ))
}

/// Keeps one decoder position event pending until its exact output frame. The callback consumes the
/// single-producer ring once and applies each event both to the stem mixer and the shared media clock.
#[derive(Default)]
pub(crate) struct PositionEventCursor {
    pending: Option<PositionEvent>,
}

impl PositionEventCursor {
    pub(crate) fn reset(&mut self) {
        self.pending = None;
    }

    pub(crate) fn take_due(&mut self, events: &mut rtrb::Consumer<PositionEvent>, frame: u64) -> Option<PositionEvent> {
        if self.pending.is_none() {
            self.pending = events.pop().ok();
        }
        let event = self.pending?;
        if event.frame > frame {
            return None;
        }
        self.pending = None;
        Some(event)
    }
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut consumer: Consumer<f32>,
    mut tap: Producer<f32>,
    mut balance_tap: Producer<f32>,
    shared: Arc<Shared>,
    mut equalizer: rtrb::Consumer<Parameters>,
    mut crossfeed_control: rtrb::Consumer<CrossfeedStrength>,
    mut room: crate::room_mix::Mixer,
    mut stem_mix: StemMixProcessor,
    mut position_events: rtrb::Consumer<PositionEvent>,
    mut casting: Producer<f32>,
    casting_capture: std::sync::Arc<std::sync::atomic::AtomicBool>,
    casting_remote: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<CpalStream, PlayerError>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    // The pipeline copies frames through a 32-lane stack buffer; wider layouts keep their extra lanes direct.
    let lanes = channels.min(32);
    let mut processor = Processor::new(rate as f32);
    let mut crossfeed = crate::crossfeed::Processor::new(rate as f32);
    let mut loudness = crate::loudness::Processor::new(rate as f32, shared.loudness_gain_db());
    // ShadeTube's always-on final stage: normalisation boosts and hot effects turn down instead of clipping.
    let mut limiter = crate::limiter::Limiter::new(rate as f32, lanes);
    let mut tail_frames = 0usize;
    let mut handoff_seen = 0u64;
    let mut pending_handoff: Option<Handoff> = None;
    let mut active_handoff: Option<(u64, u64)> = None;
    let mut position_cursor = PositionEventCursor::default();
    let error_shared = shared.clone();
    let callback = move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
        processor.drain(&mut equalizer);
        crossfeed.drain(&mut crossfeed_control);
        room.drain();
        stem_mix.drain();
        if shared.take_flush() {
            room.reset();
            crossfeed.reset();
            limiter.reset();
            tail_frames = 0;
            pending_handoff = None;
            active_handoff = None;
            position_cursor.reset();
            stem_mix.reset_position();
            while position_events.pop().is_ok() {}
            shared.set_automix_progress(None);
            let stale = consumer.slots();
            if let Ok(chunk) = consumer.read_chunk(stale) {
                chunk.commit_all();
            }
        }
        if shared.state() != PlayerState::Playing {
            room.silent(out.len() / channels);
            // Drop the delayed tail so a pause never replays stale audio on resume.
            limiter.reset();
            tail_frames = 0;
            shared.starved.store(false, std::sync::atomic::Ordering::Release);
            out.fill(T::EQUILIBRIUM);
            return;
        }

        if let Some(handoff) = shared.handoff()
            && handoff.serial != handoff_seen
        {
            handoff_seen = handoff.serial;
            pending_handoff = Some(handoff);
        }

        let volume = shared.volume();
        let fade_rate = rate;
        let available = consumer.slots().min(out.len());
        let available = available - available % channels;
        let decoder_done = shared.decoder_done.load(std::sync::atomic::Ordering::Acquire);
        shared.starved.store(available < out.len() && !decoder_done, std::sync::atomic::Ordering::Release);
        if available < out.len() && !decoder_done && shared.started() {
            shared.add_underrun(((out.len() - available) / channels) as u64);
        }
        let capture_cast = casting_capture.load(std::sync::atomic::Ordering::Acquire);
        let mute_local = casting_remote.load(std::sync::atomic::Ordering::Acquire);
        let loudness_db = shared.loudness_gain_db();
        let stream_start = shared.stream_frames();
        let available_frames = available / channels;
        let mut latest_position_event = None;
        stem_mix.begin(available_frames);
        if let Ok(chunk) = consumer.read_chunk(available) {
            let (first, second) = chunk.as_slices();
            let mut source = first.iter().chain(second);
            let mut mono = [0.0f32; 256];
            let mut mono_len = 0usize;
            let mut stereo = [0.0f32; 512];
            let mut stereo_len = 0usize;
            for (frame_index, frame) in out[..available].chunks_exact_mut(channels).enumerate() {
                let mut values = [0.0f32; 32];
                for value in values.iter_mut().take(lanes) {
                    *value = *source.next().unwrap_or(&0.0);
                }
                let frame_clock = stream_start + frame_index as u64;
                if pending_handoff.is_some_and(|handoff| handoff.frame == frame_clock) {
                    stem_mix.stop();
                }
                if let Some(event) = position_cursor.take_due(&mut position_events, frame_clock) {
                    stem_mix.position_event(event);
                    latest_position_event = Some(event);
                }
                let (mut left, mut right) = (values[0], values[if channels > 1 { 1 } else { 0 }]);
                // Tapped at the source, ahead of every compensation and effect: upstream's balance
                // meter reads the song itself, never what the balance or the tone stack made of it.
                if balance_tap.slots() >= 2 {
                    let _ = balance_tap.push(left);
                    let _ = balance_tap.push(right);
                }
                stem_mix.process(&mut left, &mut right);
                processor.process(&mut left, &mut right);
                crossfeed.process(&mut left, &mut right);
                room.process(&mut left, &mut right);
                values[0] = left;
                if lanes > 1 {
                    values[1] = right;
                }
                loudness.process_frame(&mut values[..lanes], loudness_db);
                let fade = shared.step_transport_fade(fade_rate);
                let gain = volume * fade;
                for value in values.iter_mut().take(lanes) {
                    *value *= gain;
                }
                // The limiter is the final stage: everything above, volume included, stays under the ceiling.
                limiter.process_frame(&mut values[..lanes]);
                for (slot, value) in frame.iter_mut().zip(values.iter()) {
                    *slot = if mute_local { T::EQUILIBRIUM } else { T::from_sample(*value) };
                }
                if capture_cast {
                    stereo[stereo_len * 2] = values[0];
                    stereo[stereo_len * 2 + 1] = values[if lanes > 1 { 1 } else { 0 }];
                    stereo_len += 1;
                    if stereo_len == stereo.len() / 2 {
                        push_samples(&mut casting, &stereo);
                        stereo_len = 0;
                    }
                }
                mono[mono_len] = (values[0] + values[if lanes > 1 { 1 } else { 0 }]) * 0.5;
                mono_len += 1;
                if mono_len == mono.len() {
                    push_samples(&mut tap, &mono);
                    mono_len = 0;
                }
            }
            if mono_len > 0 {
                push_samples(&mut tap, &mono[..mono_len]);
            }
            if capture_cast && stereo_len > 0 {
                push_samples(&mut casting, &stereo[..stereo_len * 2]);
            }
            chunk.commit_all();
        }
        if available < out.len() && decoder_done {
            // The input has ended: feed silence so the last frames still inside the lookahead window play out.
            tail_frames += fill_limiter_tail(&mut out[available..], channels, lanes, &mut limiter, mute_local);
        } else {
            out[available..].fill(T::EQUILIBRIUM);
        }
        if available > 0 {
            tail_frames = 0;
        }

        let frames = available_frames as u64;
        let mut credit = frames;
        if let Some(handoff) = pending_handoff
            && handoff.frame <= stream_start + frames
        {
            let incoming = handoff.frame.saturating_sub(stream_start).min(frames);
            shared.begin_handoff(handoff.base, handoff.duration);
            shared.mark_handoff_audible(handoff.serial);
            credit = frames - incoming;
            if handoff.frames > 0 {
                active_handoff = Some((handoff.frames, 0));
                shared.set_automix_progress(Some(0.0));
            }
            pending_handoff = None;
        }
        // Speed segments are produced in output-frame order. A handoff is applied first because it is
        // tracked separately; when a speed change lands later in the same callback its newer segment wins.
        let end = stream_start + frames;
        let mut rebased = false;
        if let Some(event) = latest_position_event {
            let after = end.saturating_sub(event.frame);
            shared.rebase_position(event.base, after, event.scale);
            rebased = true;
        }
        if !rebased {
            shared.add_played(credit);
        }
        shared.add_stream_frames(frames);

        if let Some((total, hold)) = &mut active_handoff {
            let done = shared.position_frames().min(*total);
            let progress = if *total == 0 { 1.0 } else { done as f64 / *total as f64 };
            shared.set_automix_progress(Some(progress));
            if done >= *total {
                *hold += frames;
                if *hold >= u64::from(rate) / 10 {
                    shared.set_automix_progress(None);
                    active_handoff = None;
                }
            }
        }

        shared.record_output(u64::try_from(info.timestamp().playback.as_nanos()).unwrap_or(u64::MAX), frames, rate);

        // ShadeTube factors `latencyFrames()` into end-of-track tracking: the input is done only after
        // the frames still inside the lookahead window have reached the device.
        if available == 0 && decoder_done && tail_frames >= limiter.latency_frames() {
            shared.set_state(PlayerState::Ended);
        }
    };
    let on_error = move |err: cpal::Error| {
        let kind = err.kind();
        tracing::error!(error = &err as &dyn std::error::Error, ?kind, "audio output error");
        if rebuild_after_error(kind) {
            error_shared.report_output_reopen_needed();
        }
    };
    device.build_output_stream::<T, _, _>(config, callback, on_error, None).map_err(PlayerError::Device)
}

fn fill_limiter_tail<T>(
    out: &mut [T],
    channels: usize,
    lanes: usize,
    limiter: &mut crate::limiter::Limiter,
    mute_local: bool,
) -> usize
where
    T: SizedSample + FromSample<f32>,
{
    let mut frames = 0;
    for frame in out.chunks_exact_mut(channels) {
        let mut values = [0.0f32; 32];
        limiter.process_frame(&mut values[..lanes]);
        for (slot, value) in frame.iter_mut().zip(values.iter()) {
            *slot = if mute_local { T::EQUILIBRIUM } else { T::from_sample(*value) };
        }
        frames += 1;
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prime_limiter(limiter: &mut crate::limiter::Limiter, channels: usize) {
        for _ in 0..=limiter.latency_frames() {
            limiter.process_frame(&mut vec![0.5; channels]);
        }
    }

    #[test]
    fn muted_limiter_tail_writes_digital_silence() {
        let channels = 2;
        let mut limiter = crate::limiter::Limiter::new(48_000.0, channels);
        prime_limiter(&mut limiter, channels);
        let mut out = [1.0f32; 8];
        let frames = fill_limiter_tail(&mut out, channels, channels, &mut limiter, true);
        assert_eq!(frames, 4);
        assert!(out.iter().all(|sample| *sample == 0.0), "{out:?}");
    }

    #[test]
    fn unmuted_limiter_tail_keeps_the_delayed_audio() {
        let channels = 2;
        let mut limiter = crate::limiter::Limiter::new(48_000.0, channels);
        prime_limiter(&mut limiter, channels);
        let mut out = [0.0f32; 8];
        fill_limiter_tail(&mut out, channels, channels, &mut limiter, false);
        assert!(out.iter().any(|sample| *sample != 0.0), "{out:?}");
    }

    fn supported_config(channels: u16, rate: u32, format: SampleFormat) -> SupportedStreamConfig {
        SupportedStreamConfig::new(channels, rate, cpal::SupportedBufferSize::Unknown, format)
    }

    fn config_range(channels: u16, min_rate: u32, max_rate: u32, format: SampleFormat) -> SupportedStreamConfigRange {
        SupportedStreamConfigRange::new(channels, min_rate, max_rate, cpal::SupportedBufferSize::Unknown, format)
    }

    #[test]
    fn source_rate_is_selected_when_the_device_exposes_it() {
        let default = supported_config(2, 48_000, SampleFormat::F32);
        let ranges =
            [config_range(2, 32_000, 96_000, SampleFormat::I16), config_range(2, 32_000, 96_000, SampleFormat::F32)];
        let selected = choose_supported_config(ranges, default, 44_100);
        assert_eq!(selected.sample_rate(), 44_100);
        assert_eq!(selected.channels(), 2);
        assert_eq!(selected.sample_format(), SampleFormat::F32);
    }

    #[test]
    fn unsupported_source_rate_falls_back_to_the_default_config() {
        let default = supported_config(2, 48_000, SampleFormat::F32);
        let ranges = [config_range(2, 48_000, 96_000, SampleFormat::F32)];
        let selected = choose_supported_config(ranges, default, 44_100);
        assert_eq!(selected, default);
    }

    #[test]
    fn source_rate_selection_prefers_the_default_channel_layout() {
        let default = supported_config(2, 48_000, SampleFormat::F32);
        let ranges =
            [config_range(1, 32_000, 96_000, SampleFormat::F32), config_range(2, 32_000, 96_000, SampleFormat::I16)];
        let selected = choose_supported_config(ranges, default, 44_100);
        assert_eq!(selected.channels(), 2);
        assert_eq!(selected.sample_rate(), 44_100);
    }

    #[test]
    fn stream_loss_kinds_request_a_rebuild_but_xrun_does_not() {
        assert!(rebuild_after_error(ErrorKind::DeviceNotAvailable));
        assert!(rebuild_after_error(ErrorKind::StreamInvalidated));
        assert!(rebuild_after_error(ErrorKind::DeviceChanged));
        assert!(!rebuild_after_error(ErrorKind::Xrun));
    }

    #[test]
    fn output_recovery_retries_after_failures_and_stops_after_success() {
        let start = Instant::now();
        let mut recovery = OutputRecovery::new();
        assert!(!recovery.should_attempt(start, false));
        assert!(recovery.should_attempt(start, true));

        recovery.failure(start);
        assert!(!recovery.should_attempt(start + Duration::from_millis(500), true));
        assert!(recovery.should_attempt(start + Duration::from_millis(1_100), false));

        recovery.success();
        assert!(!recovery.should_attempt(start + Duration::from_secs(2), false));
        assert!(recovery.should_attempt(start + Duration::from_secs(2), true));
    }
}
