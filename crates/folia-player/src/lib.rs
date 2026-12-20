// Audio playback: a decoder thread feeds a lock-free ring buffer that the device callback drains.

mod analyser;
pub mod automix;
pub mod balance;
mod convert;
mod crossfeed;
mod decoder;
mod equalizer;
#[cfg(windows)]
mod exclusive;
mod gain;
mod lane;
mod limiter;
mod loudness;
mod opus;
mod output;
mod pitch;
mod room;
mod room_mix;
mod shared;
mod source;
mod stem_mix;
mod stretch;

pub use analyser::{Analyser, TAP_CAPACITY, push_samples};
pub use automix::{BoundaryDecision, decide_boundary};
pub use convert::map_channels;
pub use crossfeed::CrossfeedStrength;
pub use equalizer::{Biquad, Coefficients, Control, Parameters, Processor};
pub use folia_core::AudioFrame;
pub use gain::{NormalizationMode, target_gain as replay_gain_target};
pub use output::{ActiveOutputMode, OutputDeviceInfo, OutputMode, OutputTap, output_devices};
pub use pitch::{lowest_semitones, semitone_ratio};
mod listen;
pub mod transcode;
pub use listen::ListenTracker;
pub use room::{RoomConvolver, RoomError};
pub use room_mix::{Control as RoomControl, Mixer as RoomMixer};
pub use shared::PlayerState;
/// Packet decoding for playback and offline audio inspection, without opening an output device.
pub use source::Source as DecodedSource;
pub use stem_mix::{Control as StemMixerControl, STEM_RATE as STEM_MIXER_RATE};

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use crate::decoder::{Command, Decoder};
use crate::shared::{PositionEvent, Shared};

#[derive(Debug, thiserror::Error)]
pub enum PlayerError {
    #[error("no audio output device")]
    NoDevice,
    #[error("audio output device error")]
    Device(#[source] cpal::Error),
    #[error("unsupported output sample format {0}")]
    UnsupportedFormat(String),
    #[error("cannot open {path}")]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("file has no playable audio track")]
    NoAudioTrack,
    #[error("cannot decode audio")]
    Decode(#[from] symphonia::core::errors::Error),
    #[error("cannot resample audio: {0}")]
    Resample(String),
    #[error("cannot start the decoder thread")]
    Thread(#[source] std::io::Error),
}

impl Drop for Player {
    fn drop(&mut self) {
        self.cancel_input();
    }
}

/// What the UI needs to draw the transport: state, position and length in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Status {
    pub state: PlayerState,
    pub position: f64,
    pub duration: f64,
}

/// Local output routing and bit-perfect state for display in settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputStatus {
    pub requested_mode: OutputMode,
    pub active_mode: ActiveOutputMode,
    pub rate: u32,
    pub source_rate: u32,
    pub bitperfect: bool,
    pub dsp_active: bool,
}

pub struct Player {
    commands: Sender<Command>,
    shared: Arc<Shared>,
    stream: Option<output::OutputStream>,
    rate: u32,
    analyser: Analyser,
    balance_consumer: std::sync::Mutex<rtrb::Consumer<f32>>,
    balance_meter: std::sync::Mutex<balance::Meter>,
    casting_tap: Option<OutputTap>,
    casting_link: output::OutputTapLink,
    equalizer: equalizer::Control,
    crossfeed: crossfeed::Control,
    room: room_mix::Control,
    stem_mixer: stem_mix::Control,
    room_source: Option<Box<RoomConvolver>>,
    input: std::sync::Mutex<InputControl>,
    speed: AtomicU32,
    transpose: AtomicI32,
    normalization: std::sync::Mutex<NormalizationMode>,
    loop_region: std::sync::Mutex<Option<(f64, f64)>>,
    output_device: Option<String>,
    output_mode: OutputMode,
    active_output_device: String,
    active_output_mode: ActiveOutputMode,
    recovery: output::OutputRecovery,
    last_device_check: Instant,
    rate_followed: u32,
    source_rate_support: Option<(u32, bool)>,
}

struct Pipeline {
    output: output::Output,
    decoder_input: rtrb::Producer<f32>,
    room: room_mix::Control,
    stem_mixer: stem_mix::Control,
    equalizer: equalizer::Control,
    crossfeed: crossfeed::Control,
    analyser_consumer: rtrb::Consumer<f32>,
    balance_consumer: rtrb::Consumer<f32>,
    position_events: rtrb::Producer<PositionEvent>,
}

#[derive(Default)]
struct InputControl {
    audio: Option<folia_core::AudioInput>,
    replay_gain: Option<folia_core::ReplayGain>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    waiting: Arc<std::sync::atomic::AtomicBool>,
    preparing: Arc<std::sync::atomic::AtomicBool>,
}

const DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

fn normalized_device_name(name: Option<&str>) -> Option<String> {
    name.map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned)
}

impl Player {
    pub fn new() -> Result<Self, PlayerError> {
        Self::new_with_device(None)
    }

    /// Opens the selected output device, or the system default when `device_name` is `None`.
    pub fn new_with_device(device_name: Option<&str>) -> Result<Self, PlayerError> {
        Self::new_with_device_and_mode(device_name, OutputMode::Shared)
    }

    /// Opens the selected output device using the requested local output mode.
    pub fn new_with_device_and_mode(device_name: Option<&str>, output_mode: OutputMode) -> Result<Self, PlayerError> {
        let shared = Arc::new(Shared::new());
        let device = normalized_device_name(device_name);
        let (casting_link, casting_tap) = OutputTap::pair();
        let pipeline = Self::open_pipeline(&shared, device.as_deref(), &casting_link, None, output_mode)?;
        let Pipeline {
            output,
            decoder_input,
            room,
            stem_mixer,
            equalizer,
            crossfeed,
            analyser_consumer,
            balance_consumer,
            position_events,
        } = pipeline;
        let commands =
            Self::spawn_decoder(shared.clone(), decoder_input, output.channels, output.rate, position_events)?;
        tracing::info!(rate = output.rate, channels = output.channels, device = %output.device_name, "audio output opened");
        let rate = output.rate;
        let active_output_device = output.device_name.clone();
        Ok(Self {
            commands,
            shared,
            stream: Some(output.stream),
            rate,
            analyser: Analyser::new(analyser_consumer),
            balance_meter: std::sync::Mutex::new(balance::Meter::new(f64::from(rate))),
            balance_consumer: std::sync::Mutex::new(balance_consumer),
            casting_tap: Some(casting_tap),
            casting_link,
            equalizer,
            crossfeed,
            room,
            stem_mixer,
            room_source: None,
            input: Default::default(),
            speed: AtomicU32::new(1f32.to_bits()),
            transpose: AtomicI32::new(0),
            normalization: std::sync::Mutex::new(NormalizationMode::Off),
            loop_region: std::sync::Mutex::new(None),
            output_device: device,
            output_mode,
            active_output_device,
            recovery: output::OutputRecovery::new(),
            last_device_check: Instant::now(),
            active_output_mode: output.mode,
            rate_followed: 0,
            source_rate_support: None,
        })
    }

    fn open_pipeline(
        shared: &Arc<Shared>,
        device_name: Option<&str>,
        casting_link: &output::OutputTapLink,
        preferred_rate: Option<u32>,
        output_mode: OutputMode,
    ) -> Result<Pipeline, PlayerError> {
        let (tap, analyser_consumer) = rtrb::RingBuffer::new(TAP_CAPACITY);
        // Stereo meter tap ahead of every compensation and effect; the host drains it each frame.
        let (balance_tap, balance_consumer) = rtrb::RingBuffer::new(TAP_CAPACITY * 2);
        let (equalizer, equalizer_consumer) = equalizer::Control::pair();
        let (crossfeed, crossfeed_consumer) = crossfeed::Control::pair();
        let (position_events, position_consumer) = rtrb::RingBuffer::new(256);
        let opened = output::open(
            shared.clone(),
            tap,
            balance_tap,
            equalizer_consumer,
            crossfeed_consumer,
            position_consumer,
            device_name,
            preferred_rate,
            casting_link,
            output_mode,
        );
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) if output_mode == OutputMode::Exclusive => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "exclusive output unavailable; falling back to shared mode"
                );
                return Self::open_pipeline(shared, device_name, casting_link, preferred_rate, OutputMode::Shared);
            }
            Err(error) => return Err(error),
        };
        let (output, decoder_input, room, stem_mixer) = opened;
        Ok(Pipeline {
            output,
            decoder_input,
            room,
            stem_mixer,
            equalizer,
            crossfeed,
            analyser_consumer,
            balance_consumer,
            position_events,
        })
    }

    fn spawn_decoder(
        shared: Arc<Shared>,
        producer: rtrb::Producer<f32>,
        channels: usize,
        rate: u32,
        position_events: rtrb::Producer<PositionEvent>,
    ) -> Result<Sender<Command>, PlayerError> {
        let (commands, receiver) = mpsc::channel();
        let decoder = Decoder::new(shared, producer, channels, rate, receiver, position_events);
        std::thread::Builder::new()
            .name("folia-decoder".into())
            .spawn(move || decoder.run())
            .map_err(PlayerError::Thread)?;
        Ok(commands)
    }

    /// Hands the equalizer and effect settings to the audio callback. No lock is taken there.
    pub fn set_equalizer(&mut self, parameters: equalizer::Parameters) {
        self.equalizer.set(parameters);
    }

    /// Selects headphone crossfeed. `Off` is the default and bypasses the stage bit-exactly.
    pub fn set_crossfeed(&mut self, strength: CrossfeedStrength) {
        self.crossfeed.set(strength);
    }

    pub fn crossfeed(&self) -> CrossfeedStrength {
        self.crossfeed.latest()
    }

    /// The latest spectrum. `playing` selects analysis; otherwise the frame is the idle breath.
    pub fn audio_frame(&mut self, playing: bool, wall_ms: f64) -> AudioFrame {
        self.room.collect();
        self.stem_mixer.collect();
        *self.analyser.frame(playing, wall_ms)
    }

    /// Takes the single network-output tap. Later callers get `None`: one consumer owns the ring.
    pub fn take_casting_tap(&mut self) -> Option<OutputTap> {
        self.casting_tap.take()
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// The user's selected output, `None` when following the system default.
    pub fn output_device(&self) -> Option<&str> {
        self.output_device.as_deref()
    }

    pub fn active_output_device(&self) -> &str {
        &self.active_output_device
    }

    /// The output mode requested by the user. `Exclusive` may still open as shared after fallback.
    pub fn output_mode(&self) -> OutputMode {
        self.output_mode
    }

    pub fn active_output_mode(&self) -> ActiveOutputMode {
        self.active_output_mode
    }

    /// Switches local output mode by rebuilding the pipeline on the currently selected device.
    pub fn set_output_mode(&mut self, mode: OutputMode) -> Result<(), PlayerError> {
        if self.output_mode == mode {
            return Ok(());
        }
        self.output_mode = mode;
        if self.stream.is_none() {
            return Ok(());
        }
        let device = self.output_device.clone();
        self.reopen_output(device.as_deref())
    }

    /// Whether the current stream is bit-perfect in the strict end-to-end sense. Any active DSP,
    /// non-unity volume or speed/pitch control makes this false even in exclusive mode.
    /// Updates the stem-mixer state in the output callback. `media_gain` is the ReplayGain already
    /// applied to the original ring samples, so the separated voice can be scaled by the same factor.
    pub fn set_stem_mixer(&mut self, settings: folia_core::StemMixerSettings, media_gain: f32) {
        self.stem_mixer.configure(settings, media_gain);
    }

    /// Starts a new stem generation; old chunks remain only while the 5 ms dry transition finishes.
    pub fn stem_mixer_load(&mut self, generation: u64) {
        self.stem_mixer.load(generation);
    }

    /// Queues one separated 44.1 kHz chunk for the output callback.
    pub fn stem_mixer_add_chunk(&mut self, chunk: folia_core::StemChunk) -> bool {
        self.stem_mixer.add_chunk(chunk)
    }

    /// Evicts chunks outside the controller's keep window on the output side.
    pub fn stem_mixer_keep(&mut self, from: usize, to: usize) {
        self.stem_mixer.keep(from, to);
    }

    /// Immediately stops following the current stem track while the existing voice fades dry.
    pub fn stem_mixer_stop(&mut self) {
        self.stem_mixer.stop();
    }

    pub fn output_status(&self) -> OutputStatus {
        let source_rate = self.shared.source_rate();
        let equalizer = self.equalizer.latest();
        let normalization = *self.normalization.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dsp_active = equalizer.enabled
            || self.crossfeed.latest() != CrossfeedStrength::Off
            || self.room.enabled()
            || self.shared.loudness_gain_db().abs() > f32::EPSILON
            || (self.shared.volume() - 1.0).abs() > f32::EPSILON
            || (self.speed() - 1.0).abs() > f32::EPSILON
            || self.transpose() != 0
            || normalization != NormalizationMode::Off;
        let bitperfect = self.active_output_mode == ActiveOutputMode::Exclusive
            && source_rate != 0
            && source_rate == self.rate
            && !dsp_active;
        OutputStatus {
            requested_mode: self.output_mode,
            active_mode: self.active_output_mode,
            rate: self.rate,
            source_rate,
            bitperfect,
            dsp_active,
        }
    }

    /// Releases the operating-system output stream while retaining the decoder control state.
    /// This is the HiFi handoff point: a paused cpal/WASAPI stream still owns the device, so it
    /// must be dropped rather than merely paused. `resume_output` rebuilds it later.
    pub fn yield_output(&mut self) {
        if self.stream.take().is_some() {
            tracing::info!("audio output yielded");
        }
    }

    /// Reopens a previously yielded output on the player's selected device.
    pub fn resume_output(&mut self) -> Result<(), PlayerError> {
        let device = self.output_device.clone();
        self.reopen_output(device.as_deref())
    }

    /// Whether the operating-system stream is currently absent because another engine owns output.
    pub fn output_yielded(&self) -> bool {
        self.stream.is_none()
    }

    /// Rebuilds the output stream and decoder pipeline on the selected device. Playback resumes at
    /// the current media position; decoder controls are replayed before the replacement load.
    pub fn reopen_output(&mut self, device_name: Option<&str>) -> Result<(), PlayerError> {
        let device = normalized_device_name(device_name);
        // Even a failed open changes the requested route: the maintenance loop keeps retrying it,
        // which is what lets an explicitly selected hotplug device return later.
        self.output_device = device.clone();
        let position = self.status().position;
        let state = self.shared.state();
        let preferred_rate = match self.shared.source_rate() {
            0 => None,
            rate => Some(rate),
        };
        if let Some(rate) = preferred_rate {
            self.rate_followed = rate;
        }
        self.source_rate_support = None;
        if self.active_output_mode == ActiveOutputMode::Exclusive || self.output_mode == OutputMode::Exclusive {
            drop(self.stream.take());
        }
        let pipeline = match Self::open_pipeline(
            &self.shared,
            device.as_deref(),
            &self.casting_link,
            preferred_rate,
            self.output_mode,
        ) {
            Ok(pipeline) => pipeline,
            Err(error) if preferred_rate.is_some() => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    rate = preferred_rate.unwrap_or(0),
                    "source-rate output open failed; falling back to the device default rate"
                );
                match Self::open_pipeline(&self.shared, device.as_deref(), &self.casting_link, None, self.output_mode) {
                    Ok(pipeline) => pipeline,
                    Err(error) => {
                        self.recovery.failure(Instant::now());
                        return Err(error);
                    }
                }
            }
            Err(error) => {
                self.recovery.failure(Instant::now());
                return Err(error);
            }
        };
        let Pipeline {
            output,
            decoder_input,
            room,
            stem_mixer,
            equalizer,
            crossfeed,
            analyser_consumer,
            balance_consumer,
            position_events,
        } = pipeline;
        let rate = output.rate;
        let channels = output.channels;
        let opened_device = output.device_name.clone();
        let commands = match Self::spawn_decoder(self.shared.clone(), decoder_input, channels, rate, position_events) {
            Ok(commands) => commands,
            Err(error) => {
                self.recovery.failure(Instant::now());
                return Err(error);
            }
        };
        let parameters = self.equalizer.latest();
        let mut equalizer = equalizer;
        equalizer.set(parameters);
        let strength = self.crossfeed.latest();
        let mut crossfeed = crossfeed;
        crossfeed.set(strength);
        let stem_settings = self.stem_mixer.latest();
        let stem_gain = self.stem_mixer.media_gain();
        let mut stem_mixer = stem_mixer;
        stem_mixer.configure(stem_settings, stem_gain);

        self.analyser.rebind(analyser_consumer);
        *self.balance_consumer.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = balance_consumer;
        *self.balance_meter.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = balance::Meter::new(f64::from(rate));
        self.commands = commands;
        self.stream = Some(output.stream);
        self.rate = rate;
        self.equalizer = equalizer;
        self.crossfeed = crossfeed;
        self.room = room;
        self.stem_mixer = stem_mixer;
        self.active_output_device = opened_device.clone();
        self.active_output_mode = output.mode;
        self.last_device_check = Instant::now();

        // A rate-following reopen may temporarily disagree with the impulse response's rate.
        // Keep the user's source so it becomes active again if a later output rate matches it.
        let restore_room = self
            .room_source
            .as_ref()
            .and_then(|source| (source.sample_rate() == self.rate).then(|| Box::new((**source).clone())));
        if let Some(convolver) = restore_room
            && let Err(error) = self.room.set(Some(convolver))
        {
            tracing::warn!(error = &error as &dyn std::error::Error, "room sound could not be restored");
        }

        let normalization = *self.normalization.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.send(Command::SetNormalization(normalization));
        self.send(Command::SetSpeed(f64::from(self.speed())));
        self.send(Command::SetTranspose(self.transpose()));
        let loop_region = *self.loop_region.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.send(Command::SetLoop(loop_region));

        let has_input = self.input.lock().unwrap_or_else(std::sync::PoisonError::into_inner).audio.is_some();
        if matches!(state, PlayerState::Playing | PlayerState::Paused) && has_input {
            self.seek(position);
        } else {
            self.run_stream(matches!(state, PlayerState::Playing | PlayerState::Paused));
        }
        self.shared.take_output_reopen_needed();
        self.recovery.success();
        tracing::info!(rate, channels, device = %opened_device, "audio output reopened");
        Ok(())
    }

    /// Applies stream-error recovery and follows system-default device changes. The cpal enum is
    /// intentionally throttled inside this method; callers may invoke it on every UI tick.
    pub fn maintain_output(&mut self) -> Result<bool, PlayerError> {
        let now = Instant::now();
        let mut reason = self.shared.take_output_reopen_needed();
        if now.duration_since(self.last_device_check) >= DEVICE_CHECK_INTERVAL {
            self.last_device_check = now;
            if self.output_device.is_none()
                && output::default_output_device_name().is_some_and(|name| name != self.active_output_device)
            {
                reason = true;
            }
        }
        let source_rate = self.shared.source_rate();
        if source_rate != 0 && source_rate != self.rate && self.rate_followed != source_rate {
            let supported = match self.source_rate_support {
                Some((rate, supported)) if rate == source_rate => supported,
                _ => {
                    let supported = output::device_supports_output_rate(
                        self.output_device.as_deref(),
                        source_rate,
                        self.output_mode,
                    );
                    self.source_rate_support = Some((source_rate, supported));
                    supported
                }
            };
            if supported {
                reason = true;
            }
        }
        if !self.recovery.should_attempt(now, reason) {
            return Ok(false);
        }
        let device = self.output_device.clone();
        match self.reopen_output(device.as_deref()) {
            Ok(()) => Ok(true),
            Err(error) => Err(error),
        }
    }

    pub fn set_room(&mut self, convolver: Option<Box<RoomConvolver>>) -> Result<(), RoomError> {
        if convolver.as_ref().is_some_and(|convolver| convolver.sample_rate() != self.rate) {
            return Err(RoomError::SampleRate);
        }
        let release = self.room.enabled() && convolver.is_none();
        let stored = convolver.as_ref().map(|convolver| Box::new((**convolver).clone()));
        self.room.set(convolver)?;
        self.room_source = stored;
        if release && matches!(self.shared.state(), PlayerState::Idle | PlayerState::Ended | PlayerState::Failed) {
            self.run_stream(true);
        }
        Ok(())
    }

    pub fn collect_room(&mut self) {
        self.room.collect();
    }

    /// Collects a disabled room once its callback has finished fading, returning whether release is complete.
    pub fn finish_room_change(&mut self) -> bool {
        self.room.collect();
        if self.room.enabled() {
            return true;
        }
        if !self.room.released() {
            return false;
        }
        if matches!(self.shared.state(), PlayerState::Idle | PlayerState::Ended | PlayerState::Failed) {
            self.run_stream(false);
        }
        true
    }

    /// Starts playing `path` from the beginning.
    pub fn load(&self, path: &Path) {
        self.load_input(path.to_owned().into());
    }

    pub fn load_input(&self, input: folia_core::AudioInput) {
        self.load_input_at(input, 0.0);
    }

    /// Starts decoding at the saved media time without emitting the beginning of the track first.
    pub fn load_input_at(&self, input: folia_core::AudioInput, position: f64) {
        self.load_input_at_with_gain(input, position, None);
    }

    /// Starts decoding with the loudness metadata read from the track's tags.
    pub fn load_input_at_with_gain(
        &self,
        input: folia_core::AudioInput,
        position: f64,
        replay_gain: Option<folia_core::ReplayGain>,
    ) {
        let position = if position.is_finite() { position.max(0.0) } else { 0.0 };
        let load = self.prepare_input(Some(input), position, replay_gain);
        self.shared.duration.store(0.0);
        self.shared.request_flush(position);
        // Mark the new track as playing now, so a status read before the decoder starts never sees the old end.
        self.shared.decoder_done.store(false, std::sync::atomic::Ordering::Release);
        self.shared.set_state(PlayerState::Playing);
        // Track change: the new song must not start silent — snap the
        // transport fade to unity and drop any pending pause (upstream
        // playbackFade flush on track change).
        self.shared.snap_fade_to_unity();
        self.run_stream(true);
        if let Some(load) = load {
            self.send(Command::Load(load));
        }
    }

    /// Prepares the following track for a gapless or crossfaded handoff.
    pub fn preload_input(&self, input: folia_core::AudioInput, crossfade_seconds: f64) {
        self.preload_input_with_gain(input, crossfade_seconds, None);
    }

    /// Prepares the following track with the loudness metadata read from its tags.
    pub fn preload_input_with_gain(
        &self,
        input: folia_core::AudioInput,
        crossfade_seconds: f64,
        replay_gain: Option<folia_core::ReplayGain>,
    ) {
        let crossfade_seconds = if crossfade_seconds.is_finite() { crossfade_seconds.max(0.0) } else { 0.0 };
        self.send(Command::Preload(decoder::Preload { audio: input, crossfade_seconds, replay_gain, plan: None }));
    }

    /// Prepares the following track with a planned automix handoff. The fixed path passes `None`.
    pub fn preload_input_with_plan(
        &self,
        input: folia_core::AudioInput,
        crossfade_seconds: f64,
        replay_gain: Option<folia_core::ReplayGain>,
        plan: Option<crate::automix::planner::TransitionPlan>,
    ) {
        let crossfade_seconds = if crossfade_seconds.is_finite() { crossfade_seconds.max(0.0) } else { 0.0 };
        self.send(Command::Preload(decoder::Preload { audio: input, crossfade_seconds, replay_gain, plan }));
    }

    /// Changes how each decoded lane interprets its ReplayGain tags. Existing lanes update without reloading.
    /// Feeds the live balance meter with whatever the output tap caught since the
    /// last drain. Upstream reads its analyser chain on a timer; the rust tap
    /// loses nothing as long as the host drains each frame.
    pub fn drain_balance_meter(&self) {
        let mut consumer = self.balance_consumer.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut meter = self.balance_meter.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut frame = [0.0f32; 2];
        let mut have_left = false;
        while let Ok(sample) = consumer.pop() {
            if have_left {
                frame[1] = sample;
                meter.feed(frame[0], frame[1]);
                have_left = false;
            } else {
                frame[0] = sample;
                have_left = true;
            }
        }
    }

    /// The live loudness meter of what is playing — upstream's balanceMeter.
    pub fn balance_meter(&self) -> std::sync::MutexGuard<'_, balance::Meter> {
        self.balance_meter.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_normalization(&self, mode: gain::NormalizationMode) {
        *self.normalization.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = mode;
        self.send(Command::SetNormalization(mode));
    }

    pub fn clear_preload(&self) {
        self.send(Command::ClearPreload);
    }

    /// The decoder's published transition cue — upstream transitionCue.ts's
    /// channel, seqlocked in shared.rs. The tuple is (sequence, seconds,
    /// crossover, beat period or 0, plain, flush epoch).
    pub fn transition_cue(&self) -> Option<(u64, f64, f64, f64, bool, u64)> {
        self.shared.cue()
    }

    pub fn cue_flush_epoch(&self) -> u64 {
        self.shared.cue_flush_epoch()
    }

    pub fn handoff_serial(&self) -> u64 {
        self.shared.handoff_audible_serial()
    }

        /// The OUTGOING deck's media position while a blend runs — upstream reads
    /// the outgoing element's clock directly for the pre-crossover lyric rail.
    pub fn blend_outgoing_position(&self) -> Option<f64> {
        self.shared.blend_outgoing_position()
    }

pub fn automix_handoff_progress(&self) -> Option<f64> {
        // Consumers draw on upstream's shared handoff curve, never the raw time
        // fraction: the mapping keeps 50% on the audio crossover.
        self.shared
            .automix_progress()
            .map(|progress| crate::automix::handoff::map_track_handoff_progress(progress, self.shared.automix_crossover()))
    }

    /// Pause with the transport fade when enabled: the ramp runs on the
    /// audio callback and the state flips to Paused at silence (upstream
    /// playbackFade fadeOutThen). With the setting off, immediate as before.
    pub fn pause(&self) {
        if self.shared.state() != PlayerState::Playing {
            return;
        }
        if self.shared.transport_fade_enabled() {
            self.shared.start_fade_out();
        } else {
            self.shared.set_state(PlayerState::Paused);
        }
    }

    pub fn resume(&self) {
        // During a fade-out the state is still Playing; resume must undo the
        // pending pause, turning the ramp around from its current gain, as
        // upstream's cancelPendingPause.
        if self.shared.state() == PlayerState::Playing && self.shared.transport_fade_enabled() {
            self.shared.start_fade_in();
            return;
        }
        // Upstream's audio element restarts an ended track when play is
        // pressed (the ended element resumes at the earliest position).
        if self.shared.state() == PlayerState::Ended {
            self.seek(0.0);
        }
        if self.shared.state() == PlayerState::Paused {
            if self.shared.transport_fade_enabled() {
                self.shared.start_fade_in();
            }
            self.shared.set_state(PlayerState::Playing);
        }
    }

    pub fn seek(&self, seconds: f64) {
        let Some(load) = self.prepare_input(None, seconds.max(0.0), None) else { return };
        // Seeking clears the ended flag in upstream's element: the track
        // becomes paused at the landing position, ready for play.
        if self.shared.state() == PlayerState::Ended {
            self.shared.set_state(PlayerState::Paused);
        }
        self.shared.request_flush(seconds.max(0.0));
        self.shared.decoder_done.store(false, std::sync::atomic::Ordering::Release);
        self.run_stream(true);
        self.send(Command::Load(load));
    }

    /// Initial decoding, an outstanding seek, or uncached reads while the output has run dry.
    pub fn is_buffering(&self) -> bool {
        let input = self.input.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        input.preparing.load(std::sync::atomic::Ordering::Acquire)
            || (input.waiting.load(std::sync::atomic::Ordering::Acquire)
                && self.shared.starved.load(std::sync::atomic::Ordering::Acquire)
                && self.shared.state() == PlayerState::Playing)
    }

    pub fn stop(&self) {
        self.stop_with_ack(None);
    }

    /// Stops playback and acknowledges once the decoder has released its input file.
    pub fn stop_and_release(&self) -> std::sync::mpsc::Receiver<()> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.stop_with_ack(Some(sender));
        receiver
    }

    fn stop_with_ack(&self, acknowledged: Option<std::sync::mpsc::Sender<()>>) {
        self.cancel_input();
        self.shared.set_automix_progress(None);
        self.shared.set_state(PlayerState::Idle);
        self.send(Command::Stop(acknowledged));
        self.run_stream(!self.room.enabled() && !self.room.released());
    }

    fn prepare_input(
        &self,
        audio: Option<folia_core::AudioInput>,
        position: f64,
        replay_gain: Option<folia_core::ReplayGain>,
    ) -> Option<decoder::Load> {
        let mut input = self.input.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(audio) = audio {
            input.audio = Some(audio);
            input.replay_gain = replay_gain;
        }
        let audio = input.audio.clone()?;
        let replay_gain = input.replay_gain;
        input.cancelled.store(true, std::sync::atomic::Ordering::Release);
        input.cancelled = Default::default();
        input.waiting = Default::default();
        input.preparing = Arc::new(std::sync::atomic::AtomicBool::new(true));
        Some(decoder::Load {
            audio,
            cancelled: input.cancelled.clone(),
            waiting: input.waiting.clone(),
            preparing: input.preparing.clone(),
            position,
            replay_gain,
        })
    }

    fn cancel_input(&self) {
        let mut input = self.input.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        input.cancelled.store(true, std::sync::atomic::Ordering::Release);
        input.waiting.store(false, std::sync::atomic::Ordering::Release);
        input.preparing.store(false, std::sync::atomic::Ordering::Release);
        input.audio = None;
        input.replay_gain = None;
    }

    /// Playback tempo multiplier, clamped to the practice range ShadeTube exposes.
    pub fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Ordering::Acquire))
    }

    /// Changes tempo without changing pitch. Already decoded audio finishes its short buffered transition.
    pub fn set_speed(&self, speed: f32) {
        let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
        let old = self.speed.swap(speed.to_bits(), Ordering::AcqRel);
        if old != speed.to_bits() {
            self.send(Command::SetSpeed(f64::from(speed)));
        }
    }

    /// A-B loop bounds in seconds. The loop is intentionally session-local; callers clear it when
    /// the song changes. The worker keeps the loop inside the decode lane so wrapping has no seek gap.
    pub fn set_loop(&self, loop_seconds: Option<(f64, f64)>) {
        *self.loop_region.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = loop_seconds;
        self.send(Command::SetLoop(loop_seconds));
    }

    /// Signed semitone shift in `-12..=12`; zero bypasses the practice pitch stage.
    pub fn transpose(&self) -> i32 {
        self.transpose.load(Ordering::Acquire)
    }

    pub fn set_transpose(&self, semitones: i32) {
        let semitones = semitones.clamp(-12, 12);
        let old = self.transpose.swap(semitones, Ordering::AcqRel);
        if old != semitones {
            self.send(Command::SetTranspose(semitones));
        }
    }

    /// Sets the output-side loudness normalization target in dB; `0.0` is neutral.
    /// The callback ramps live changes over 20 ms, and values are clamped to `-60..=12` dB.
    pub fn set_loudness_gain_db(&self, gain_db: f32) {
        self.shared.set_loudness_gain_db(gain_db);
    }

    pub fn loudness_gain_db(&self) -> f32 {
        self.shared.loudness_gain_db()
    }

    pub fn volume(&self) -> f32 {
        self.shared.volume()
    }

    /// Sets the output gain, clamped to `0.0..=1.0`.
    pub fn set_volume(&self, volume: f32) {
        self.shared.set_volume(volume);
    }

    /// The playback-fade setting (upstream playbackFadeEnabled): transport
    /// pause/resume ramp over 0.2s instead of cutting instantly.
    pub fn set_transport_fade_enabled(&self, enabled: bool) {
        if !enabled {
            // Off means no ramping state may linger: a fade mid-flight snaps.
            self.shared.snap_fade_to_unity();
        }
        self.shared.set_transport_fade_enabled(enabled);
    }

    /// Non-destructive callback/decoder counters for diagnosing playback stalls.
    pub fn diag_counters(&self) -> (u64, u64, bool) {
        self.shared.diag_counters()
    }

    pub fn status(&self) -> Status {
        let state = self.shared.state();
        let duration = self.shared.duration.load();
        let position = match state {
            PlayerState::Idle => 0.0,
            _ => self.shared.position(self.rate).min(if duration > 0.0 { duration } else { f64::MAX }),
        };
        Status { state, position, duration }
    }

    /// The current track position at the output device, corrected for already queued audio.
    pub fn heard_position(&self) -> f64 {
        if self.shared.state() == PlayerState::Idle {
            return 0.0;
        }
        let Some(stream) = &self.stream else { return self.status().position };
        let now = u64::try_from(stream.now().as_nanos()).unwrap_or(u64::MAX);
        let duration = self.shared.duration.load();
        self.shared.heard_position(now, self.rate).min(if duration > 0.0 { duration } else { f64::MAX })
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_err() {
            tracing::error!("decoder thread has stopped");
        }
    }

    // The stream runs while a track is loaded, paused included, so flushes are always acknowledged.
    fn run_stream(&self, running: bool) {
        let Some(stream) = &self.stream else { return };
        let result = if running { stream.play() } else { stream.pause() };
        if let Err(err) = result {
            tracing::warn!(error = &err as &dyn std::error::Error, running, "cannot change output stream state");
            self.shared.report_output_reopen_needed();
        }
    }
}
