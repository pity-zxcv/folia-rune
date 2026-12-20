// Windows exclusive-mode output. The render-side processing intentionally mirrors output.rs:
// both backends must apply identical position accounting, DSP, casting, and recovery semantics.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::PlayerError;
use crate::analyser::push_samples;
use crate::crossfeed::CrossfeedStrength;
use crate::equalizer::{Parameters, Processor};
use crate::output::{
    ActiveOutputMode, BUFFER_SECONDS, Output, OutputStream, OutputTapLink, PositionEventCursor, wasapi_cpal_error,
};
use crate::shared::{Handoff, PlayerState, PositionEvent, Shared};
use crate::stem_mix::{Control as StemMixerControl, Processor as StemMixProcessor};

type ExclusiveSlot = Arc<Mutex<Option<ExclusiveParts>>>;

struct ExclusiveParts {
    consumer: Consumer<f32>,
    tap: Producer<f32>,
    balance_tap: Producer<f32>,
    shared: Arc<Shared>,
    equalizer: rtrb::Consumer<Parameters>,
    crossfeed_control: rtrb::Consumer<CrossfeedStrength>,
    room: crate::room_mix::Mixer,
    stem_mix: StemMixProcessor,
    position_events: rtrb::Consumer<PositionEvent>,
    casting: Producer<f32>,
    casting_capture: Arc<AtomicBool>,
    casting_remote: Arc<AtomicBool>,
    processor: Processor,
    crossfeed: crate::crossfeed::Processor,
    loudness: crate::loudness::Processor,
    limiter: crate::limiter::Limiter,
    tail_frames: usize,
    handoff_seen: u64,
    pending_handoff: Option<Handoff>,
    active_handoff: Option<(u64, u64)>,
    position_cursor: PositionEventCursor,
    rate: u32,
    channels: usize,
    lanes: usize,
    sample_format: folia_wasapi::SampleFormat,
}

impl ExclusiveParts {
    #[allow(clippy::too_many_arguments)]
    fn new(
        consumer: Consumer<f32>,
        tap: Producer<f32>,
        balance_tap: Producer<f32>,
        shared: Arc<Shared>,
        equalizer: rtrb::Consumer<Parameters>,
        crossfeed_control: rtrb::Consumer<CrossfeedStrength>,
        room: crate::room_mix::Mixer,
        stem_mix: StemMixProcessor,
        position_events: rtrb::Consumer<PositionEvent>,
        casting: Producer<f32>,
        casting_capture: Arc<AtomicBool>,
        casting_remote: Arc<AtomicBool>,
        rate: u32,
        channels: usize,
        sample_format: folia_wasapi::SampleFormat,
    ) -> Self {
        let lanes = channels.min(32);
        Self {
            consumer,
            tap,
            balance_tap,
            shared: shared.clone(),
            equalizer,
            crossfeed_control,
            room,
            stem_mix,
            position_events,
            casting,
            casting_capture,
            casting_remote,
            processor: Processor::new(rate as f32),
            crossfeed: crate::crossfeed::Processor::new(rate as f32),
            loudness: crate::loudness::Processor::new(rate as f32, shared.loudness_gain_db()),
            limiter: crate::limiter::Limiter::new(rate as f32, lanes),
            tail_frames: 0,
            handoff_seen: 0,
            pending_handoff: None,
            active_handoff: None,
            position_cursor: PositionEventCursor::default(),
            rate,
            channels,
            lanes,
            sample_format,
        }
    }

    fn render(&mut self, out: &mut [u8], frames: usize, playback_ns: u64) {
        self.processor.drain(&mut self.equalizer);
        self.crossfeed.drain(&mut self.crossfeed_control);
        self.room.drain();
        self.stem_mix.drain();
        if self.shared.take_flush() {
            self.room.reset();
            self.crossfeed.reset();
            self.limiter.reset();
            self.tail_frames = 0;
            self.pending_handoff = None;
            self.active_handoff = None;
            self.position_cursor.reset();
            self.stem_mix.reset_position();
            while self.position_events.pop().is_ok() {}
            self.shared.set_automix_progress(None);
            let stale = self.consumer.slots();
            if let Ok(chunk) = self.consumer.read_chunk(stale) {
                chunk.commit_all();
            }
        }
        if self.shared.state() != PlayerState::Playing {
            self.room.silent(frames);
            self.limiter.reset();
            self.tail_frames = 0;
            self.shared.starved.store(false, std::sync::atomic::Ordering::Release);
            write_exclusive_silence(out, frames, self.channels, self.sample_format);
            return;
        }

        if let Some(handoff) = self.shared.handoff()
            && handoff.serial != self.handoff_seen
        {
            self.handoff_seen = handoff.serial;
            self.pending_handoff = Some(handoff);
        }

        let volume = self.shared.volume();
        let out_samples = frames.saturating_mul(self.channels);
        let available = self.consumer.slots().min(out_samples);
        let available = available - available % self.channels;
        let decoder_done = self.shared.decoder_done.load(std::sync::atomic::Ordering::Acquire);
        self.shared.starved.store(available < out_samples && !decoder_done, std::sync::atomic::Ordering::Release);
        if available < out_samples && !decoder_done && self.shared.started() {
            self.shared.add_underrun(((out_samples - available) / self.channels) as u64);
        }
        let capture_cast = self.casting_capture.load(std::sync::atomic::Ordering::Acquire);
        let mute_local = self.casting_remote.load(std::sync::atomic::Ordering::Acquire);
        let loudness_db = self.shared.loudness_gain_db();
        let available_frames = available / self.channels;
        let stream_start = self.shared.stream_frames();
        let mut latest_position_event = None;
        self.stem_mix.begin(available_frames);
        if let Ok(chunk) = self.consumer.read_chunk(available) {
            let (first, second) = chunk.as_slices();
            let mut source = first.iter().chain(second);
            let mut mono = [0.0f32; 256];
            let mut mono_len = 0usize;
            let mut stereo = [0.0f32; 512];
            let mut stereo_len = 0usize;
            for frame_index in 0..available_frames {
                let mut values = [0.0f32; 32];
                for channel in 0..self.channels {
                    let sample = *source.next().unwrap_or(&0.0);
                    if channel < self.lanes {
                        values[channel] = sample;
                    }
                }
                let frame_clock = stream_start + frame_index as u64;
                if self.pending_handoff.is_some_and(|handoff| handoff.frame == frame_clock) {
                    self.stem_mix.stop();
                }
                if let Some(event) = self.position_cursor.take_due(&mut self.position_events, frame_clock) {
                    self.stem_mix.position_event(event);
                    latest_position_event = Some(event);
                }
                let (mut left, mut right) = (values[0], values[if self.channels > 1 { 1 } else { 0 }]);
                if self.balance_tap.slots() >= 2 {
                    let _ = self.balance_tap.push(left);
                    let _ = self.balance_tap.push(right);
                }
                self.stem_mix.process(&mut left, &mut right);
                self.processor.process(&mut left, &mut right);
                self.crossfeed.process(&mut left, &mut right);
                self.room.process(&mut left, &mut right);
                values[0] = left;
                if self.lanes > 1 {
                    values[1] = right;
                }
                self.loudness.process_frame(&mut values[..self.lanes], loudness_db);
                for value in values.iter_mut().take(self.lanes) {
                    *value *= volume;
                }
                self.limiter.process_frame(&mut values[..self.lanes]);
                write_exclusive_frame(
                    out,
                    frame_index,
                    self.channels,
                    self.sample_format,
                    &values[..self.lanes],
                    mute_local,
                );
                if capture_cast {
                    stereo[stereo_len * 2] = values[0];
                    stereo[stereo_len * 2 + 1] = values[if self.lanes > 1 { 1 } else { 0 }];
                    stereo_len += 1;
                    if stereo_len == stereo.len() / 2 {
                        push_samples(&mut self.casting, &stereo);
                        stereo_len = 0;
                    }
                }
                mono[mono_len] = (values[0] + values[if self.lanes > 1 { 1 } else { 0 }]) * 0.5;
                mono_len += 1;
                if mono_len == mono.len() {
                    push_samples(&mut self.tap, &mono);
                    mono_len = 0;
                }
            }
            if mono_len > 0 {
                push_samples(&mut self.tap, &mono[..mono_len]);
            }
            if capture_cast && stereo_len > 0 {
                push_samples(&mut self.casting, &stereo[..stereo_len * 2]);
            }
            chunk.commit_all();
        }

        if available_frames < frames {
            for frame_index in available_frames..frames {
                let mut values = [0.0f32; 32];
                if decoder_done {
                    self.limiter.process_frame(&mut values[..self.lanes]);
                    self.tail_frames += 1;
                }
                write_exclusive_frame(
                    out,
                    frame_index,
                    self.channels,
                    self.sample_format,
                    &values[..self.lanes],
                    mute_local,
                );
            }
        }
        if available > 0 {
            self.tail_frames = 0;
        }

        let played_frames = available_frames as u64;
        let mut credit = played_frames;
        if let Some(handoff) = self.pending_handoff
            && handoff.frame <= stream_start.saturating_add(played_frames)
        {
            let incoming = handoff.frame.saturating_sub(stream_start).min(played_frames);
            self.shared.begin_handoff(handoff.base, handoff.duration);
            self.shared.mark_handoff_audible(handoff.serial);
            credit = played_frames - incoming;
            if handoff.frames > 0 {
                self.active_handoff = Some((handoff.frames, 0));
                self.shared.set_automix_progress(Some(0.0));
            }
            self.pending_handoff = None;
        }
        let end = stream_start.saturating_add(played_frames);
        let mut rebased = false;
        if let Some(event) = latest_position_event {
            let after = end.saturating_sub(event.frame);
            self.shared.rebase_position(event.base, after, event.scale);
            rebased = true;
        }
        if !rebased {
            self.shared.add_played(credit);
        }
        self.shared.add_stream_frames(played_frames);

        if let Some((total, hold)) = &mut self.active_handoff {
            let done = self.shared.position_frames().min(*total);
            let progress = if *total == 0 { 1.0 } else { done as f64 / *total as f64 };
            self.shared.set_automix_progress(Some(progress));
            if done >= *total {
                *hold += played_frames;
                if *hold >= u64::from(self.rate) / 10 {
                    self.shared.set_automix_progress(None);
                    self.active_handoff = None;
                }
            }
        }

        self.shared.record_output(playback_ns, played_frames, self.rate);
        if available == 0 && decoder_done && self.tail_frames >= self.limiter.latency_frames() {
            self.shared.set_state(PlayerState::Ended);
        }
    }
}

fn write_exclusive_silence(out: &mut [u8], frames: usize, channels: usize, format: folia_wasapi::SampleFormat) {
    let samples = frames.saturating_mul(channels);
    let width = format.bytes();
    for index in 0..samples.min(out.len() / width) {
        out[index * width..(index + 1) * width].fill(0);
    }
}

fn write_exclusive_frame(
    out: &mut [u8],
    frame: usize,
    channels: usize,
    format: folia_wasapi::SampleFormat,
    values: &[f32],
    mute: bool,
) {
    for channel in 0..channels {
        let value = if mute { 0.0 } else { values.get(channel).copied().unwrap_or(0.0) };
        write_exclusive_sample(out, frame.saturating_mul(channels).saturating_add(channel), format, value);
    }
}

fn write_exclusive_sample(out: &mut [u8], sample: usize, format: folia_wasapi::SampleFormat, value: f32) {
    let width = format.bytes();
    let start = sample.saturating_mul(width);
    let Some(end) = start.checked_add(width).filter(|end| *end <= out.len()) else { return };
    let slot = &mut out[start..end];
    let value = if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
    match format {
        folia_wasapi::SampleFormat::F32 => slot.copy_from_slice(&value.to_le_bytes()),
        folia_wasapi::SampleFormat::I16 => {
            let quantized = quantize_pcm(value, 16) as i16;
            slot.copy_from_slice(&quantized.to_le_bytes());
        }
        folia_wasapi::SampleFormat::I24 => {
            let quantized = quantize_pcm(value, 24) as u32;
            slot[0] = quantized as u8;
            slot[1] = (quantized >> 8) as u8;
            slot[2] = (quantized >> 16) as u8;
        }
        folia_wasapi::SampleFormat::I24In32 => {
            let quantized = quantize_pcm(value, 24) << 8;
            slot.copy_from_slice(&quantized.to_le_bytes());
        }
        folia_wasapi::SampleFormat::I32 => {
            let quantized = quantize_pcm(value, 32);
            slot.copy_from_slice(&quantized.to_le_bytes());
        }
    }
}

pub(crate) fn quantize_pcm(value: f32, bits: u32) -> i32 {
    let exponent = i32::try_from(bits.saturating_sub(1)).unwrap_or(31);
    let scale = 2f64.powi(exponent);
    (f64::from(value) * scale).round().clamp(-scale, scale - 1.0) as i32
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_exclusive(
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
    let slot: ExclusiveSlot = Arc::new(Mutex::new(None));
    let render_slot = slot.clone();
    let error_shared = shared.clone();
    let opened = folia_wasapi::open_exclusive(
        requested_device,
        preferred_rate,
        move |out, frames, playback_ns| {
            let mut guard = render_slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(parts) = guard.as_mut() {
                parts.render(out, frames, playback_ns);
            } else {
                out.fill(0);
            }
        },
        move |error| {
            tracing::error!(error = &error as &dyn std::error::Error, "exclusive audio output error");
            error_shared.report_output_reopen_needed();
        },
    )
    .map_err(wasapi_cpal_error)
    .map_err(PlayerError::Device)?;
    let rate = opened.format.rate;
    let channels = usize::from(opened.format.channels);
    let capacity = (f64::from(rate) * BUFFER_SECONDS) as usize * channels;
    let (producer, consumer) = RingBuffer::new(capacity);
    let (room, room_mixer) = crate::room_mix::Control::pair(rate);
    let (stem_mixer, stem_mix_processor) = StemMixerControl::pair(rate);
    let tap_capacity = rate as usize * 8 * 2;
    let (casting_producer, casting_consumer) = RingBuffer::new(tap_capacity);
    let casting_capture = tap_link.capture();
    let casting_remote = tap_link.remote_output();
    let parts = ExclusiveParts::new(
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
        casting_capture,
        casting_remote,
        rate,
        channels,
        opened.format.sample_format,
    );
    slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(parts);
    tap_link.rebind(casting_consumer, rate);
    tracing::info!(
        rate,
        channels,
        format = ?opened.format.sample_format,
        buffer_frames = opened.buffer_frames,
        period_ms = opened.period_hns as f64 / 10_000.0,
        device = %opened.device_name,
        "exclusive WASAPI output opened"
    );
    Ok((
        Output {
            stream: OutputStream::Exclusive(opened.stream),
            rate,
            channels,
            device_name: opened.device_name,
            mode: ActiveOutputMode::Exclusive,
        },
        producer,
        room,
        stem_mixer,
    ))
}

#[cfg(test)]
mod tests {
    use super::{quantize_pcm, write_exclusive_sample};

    #[test]
    fn pcm_quantization_uses_full_scale_and_clips() {
        assert_eq!(quantize_pcm(1.0, 16), 32767);
        assert_eq!(quantize_pcm(-1.0, 16), -32768);
        assert_eq!(quantize_pcm(1.5, 24), 8_388_607);
        assert_eq!(quantize_pcm(-1.5, 24), -8_388_608);
        assert_eq!(quantize_pcm(f32::NAN, 16), 0);
    }

    #[test]
    fn i24_is_packed_little_endian_and_i24in32_is_msb_aligned() {
        let mut packed = [0u8; 3];
        write_exclusive_sample(&mut packed, 0, folia_wasapi::SampleFormat::I24, 0.5);
        assert_eq!(packed, [0x00, 0x00, 0x40]);
        let mut container = [0u8; 4];
        write_exclusive_sample(&mut container, 0, folia_wasapi::SampleFormat::I24In32, 0.5);
        assert_eq!(container, [0x00, 0x00, 0x00, 0x40]);
    }

    #[test]
    fn negotiation_prefers_the_exact_source_rate_even_with_a_lower_quality_sample_format() {
        let selected = folia_wasapi::negotiate_format(Some(44_100), 48_000, 2, |candidate| {
            candidate.rate == 44_100 && candidate.sample_format == folia_wasapi::SampleFormat::I16
                || candidate.rate == 48_000 && candidate.sample_format == folia_wasapi::SampleFormat::F32
        });
        assert_eq!(selected.map(|candidate| candidate.rate), Some(44_100));
    }

    #[test]
    fn negotiation_uses_the_nearest_rate_when_the_source_rate_is_rejected() {
        let selected = folia_wasapi::negotiate_format(Some(44_100), 96_000, 2, |candidate| {
            candidate.rate == 48_000 || candidate.rate == 88_200
        });
        assert_eq!(selected.map(|candidate| candidate.rate), Some(48_000));
    }

    #[test]
    fn negotiation_prefers_stereo_before_the_device_mix_layout() {
        let selected = folia_wasapi::negotiate_format(Some(48_000), 48_000, 6, |candidate| {
            candidate.channels == 2 && candidate.sample_format == folia_wasapi::SampleFormat::I16
                || candidate.channels == 6 && candidate.sample_format == folia_wasapi::SampleFormat::F32
        });
        assert_eq!(selected.map(|candidate| candidate.channels), Some(2));
    }
}
