// The playback engine thread: independent track decoders feed one gapless/crossfaded output stream.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use rtrb::Producer;

use crate::automix::chooser::{BlendShapeRequest, shape_blend};
use crate::automix::curves::plan_blend_shape;
use crate::automix::engine::{AutomixRenderer, outgoing_tempo};
use crate::automix::planner::{TransitionPlan, resolve_overlap};
use crate::automix::{TailPlan, equal_power_in, equal_power_out, incoming_ready, peak, tail_plan};
use crate::gain::NormalizationMode;
use crate::lane::{Lane, LaneFlags};
use crate::pitch::PitchShift;
use crate::shared::{PlayerState, PositionEvent, Shared};
use crate::stretch::TimeStretch;

const FULL_WAIT: Duration = Duration::from_millis(5);
const FLUSH_TIMEOUT: Duration = Duration::from_millis(300);
const UNDERRUN_REPORT: Duration = Duration::from_secs(1);
const CHUNK_FRAMES: usize = 512;

pub enum Command {
    Load(Load),
    Preload(Preload),
    ClearPreload,
    SetNormalization(NormalizationMode),
    SetSpeed(f64),
    SetLoop(Option<(f64, f64)>),
    SetTranspose(i32),
    Stop(Option<std::sync::mpsc::Sender<()>>),
}

pub struct Load {
    pub audio: folia_core::AudioInput,
    pub cancelled: Arc<std::sync::atomic::AtomicBool>,
    pub waiting: Arc<std::sync::atomic::AtomicBool>,
    pub preparing: Arc<std::sync::atomic::AtomicBool>,
    pub position: f64,
    pub replay_gain: Option<folia_core::ReplayGain>,
}

pub struct Preload {
    pub audio: folia_core::AudioInput,
    pub crossfade_seconds: f64,
    pub replay_gain: Option<folia_core::ReplayGain>,
    /// Automix plan when the smart transition mode prepared one; absent on the fixed crossfade path.
    pub plan: Option<TransitionPlan>,
}

struct Transition {
    total_frames: u64,
    done_frames: u64,
    in_gain: f32,
    automix: Option<AutomixRenderer>,
}

pub struct Decoder {
    shared: Arc<Shared>,
    producer: Producer<f32>,
    commands: Receiver<Command>,
    rate: u32,
    channels: usize,
    current: Option<Lane>,
    next: Option<(Lane, f64, Option<TransitionPlan>)>,
    fading: Option<Lane>,
    transition: Option<Transition>,
    /// The outgoing deck's media seconds when the running blend started, plus
    /// the media frames since pulled from it — its true clock while the
    /// overlap plays, tempo-bend-inclusive (upstream reads the outgoing
    /// element's clock directly for the pre-crossover rail).
    blend_outgoing_base: f64,
    blend_outgoing_frames: u64,
    gain_mode: NormalizationMode,
    speed: f64,
    stretch: TimeStretch,
    pitch: PitchShift,
    transpose: i32,
    loop_region: Option<(u64, u64)>,
    loop_wrap_pending: bool,
    output_media_frames: f64,
    lane_pull_frames: u64,
    position_events: rtrb::Producer<PositionEvent>,
    position_segment_pending: bool,
    current_base_frames: u64,
    current_frames: u64,
    silent_run: u64,
    written_frames: u64,
    publish_duration: bool,
    scratch: Vec<f32>,
    mix: Vec<f32>,
    last_report: Instant,
}

fn wrap_loop_position(position: u64, start: u64, end: u64) -> u64 {
    if end <= start || position < end {
        return position;
    }
    start + (position - end) % (end - start)
}

impl Decoder {
    pub fn new(
        shared: Arc<Shared>,
        producer: Producer<f32>,
        channels: usize,
        rate: u32,
        commands: Receiver<Command>,
        position_events: rtrb::Producer<PositionEvent>,
    ) -> Self {
        Self {
            shared,
            producer,
            commands,
            rate,
            channels,
            current: None,
            next: None,
            fading: None,
            transition: None,
            blend_outgoing_base: 0.0,
            blend_outgoing_frames: 0,
            gain_mode: NormalizationMode::Off,
            speed: 1.0,
            stretch: TimeStretch::new(rate, channels),
            pitch: PitchShift::new(channels),
            transpose: 0,
            loop_region: None,
            loop_wrap_pending: false,
            output_media_frames: 0.0,
            lane_pull_frames: 0,
            position_events,
            position_segment_pending: false,
            current_base_frames: 0,
            current_frames: 0,
            silent_run: 0,
            written_frames: 0,
            publish_duration: false,
            scratch: Vec::new(),
            mix: Vec::new(),
            last_report: Instant::now(),
        }
    }

    /// Runs until the control side drops its sender.
    pub fn run(mut self) {
        loop {
            let idle = self.current.is_none() && self.next.is_none() && self.fading.is_none();
            if idle || self.last_report.elapsed() >= UNDERRUN_REPORT {
                self.report_underruns();
            }
            let command = if idle {
                match self.commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return,
                }
            } else {
                match self.commands.try_recv() {
                    Ok(command) => Some(command),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            };
            if let Some(command) = command {
                self.handle(command);
                continue;
            }

            let wrote = self.pump();
            // Windows rounds a millisecond-scale recv timeout to the system timer tick
            // (~15.6ms). Sleeping after every productive 512-frame chunk caps the pump
            // near 32k frames/s — below the 48kHz output — even when the decode lane is
            // full. Productive turns therefore loop immediately; the timeout is only the
            // idle/backpressure wait it was meant to be.
            if wrote > 0 {
                continue;
            }
            match self.commands.recv_timeout(FULL_WAIT) {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Load(Load { audio, cancelled, waiting, preparing, position, replay_gain }) => {
                self.stop_lanes();
                self.reset(position);
                self.shared.decoder_done.store(false, Ordering::Release);
                self.publish_duration = true;
                let flags = LaneFlags { cancelled, waiting, preparing };
                let lane = Lane::start(audio, position, false, self.channels, self.rate, flags, replay_gain);
                lane.set_loop(self.loop_region);
                self.current_base_frames = self.frames(position);
                self.output_media_frames = self.current_base_frames as f64;
                self.loop_wrap_pending = false;
                self.lane_pull_frames = self.current_base_frames;
                self.stretch.clear();
                self.pitch.clear();
                self.position_segment_pending = true;
                self.current_frames = 0;
                self.silent_run = 0;
                self.current = Some(lane);
                tracing::info!("track load queued");
            }
            Command::Preload(Preload { audio, crossfade_seconds, replay_gain, plan }) => {
                if let Some((mut lane, ..)) = self.next.take() {
                    lane.stop();
                }
                let flags = LaneFlags::default();
                let position = plan.as_ref().map_or(0.0, |plan| plan.in_start.max(0.0));
                // A planned entry already carries the leading-silence decision; only the fixed path skips it itself.
                let skip = plan.is_none() && crossfade_seconds > 0.0;
                let lane = Lane::start(audio, position, skip, self.channels, self.rate, flags, replay_gain);
                self.next = Some((lane, crossfade_seconds.max(0.0), plan));
            }
            Command::ClearPreload => {
                if let Some((mut lane, ..)) = self.next.take() {
                    lane.stop();
                }
            }
            Command::SetNormalization(mode) => {
                self.gain_mode = mode;
            }
            Command::SetSpeed(speed) => {
                self.speed = speed.clamp(0.5, 2.0);
                self.position_segment_pending = true;
                if self.speed != 1.0 && self.transition.is_some() {
                    if let Some(mut lane) = self.fading.take() {
                        lane.stop();
                    }
                    self.transition = None;
                }
            }
            Command::SetTranspose(semitones) => {
                self.transpose = semitones.clamp(-12, 12);
                self.position_segment_pending = true;
                self.stretch.clear();
                self.pitch.clear();
            }
            Command::SetLoop(loop_seconds) => {
                self.loop_region = loop_seconds.and_then(|(start, end)| {
                    let start = self.frames(start);
                    let end = self.frames(end);
                    (end > start).then_some((start, end))
                });
                self.loop_wrap_pending = false;
                if let Some(lane) = &self.current {
                    lane.set_loop(self.loop_region);
                }
            }
            Command::Stop(acknowledged) => {
                self.clear(0.0);
                self.stop_lanes();
                self.shared.set_automix_progress(None);
                if let Some(acknowledged) = acknowledged {
                    let _ = acknowledged.send(());
                }
            }
        }
    }

    fn stop_lanes(&mut self) {
        self.shared.set_blend_outgoing_position(None);
        if let Some(mut lane) = self.current.take() {
            lane.stop();
        }
        if let Some((mut lane, ..)) = self.next.take() {
            lane.stop();
        }
        if let Some(mut lane) = self.fading.take() {
            lane.stop();
        }
        self.transition = None;
        self.current_frames = 0;
        self.silent_run = 0;
    }

    fn pump(&mut self) -> usize {
        if self.shared.decoder_done.load(Ordering::Acquire) && self.current.is_none() {
            return 0;
        }
        if self.publish_duration
            && let Some(current) = &self.current
            && current.duration() > 0.0
        {
            self.shared.duration.store(current.duration());
            self.publish_duration = false;
        }
        if let Some(current) = &self.current {
            let source_rate = current.source_rate();
            if source_rate != 0 {
                self.shared.set_source_rate(source_rate);
            }
        }
        if let Some(current) = &self.current
            && current.failed()
            && current.available_frames(self.channels) == 0
        {
            self.shared.set_state(PlayerState::Failed);
            self.current = None;
            return 0;
        }
        if self.next.as_ref().is_some_and(|(lane, ..)| lane.failed())
            && let Some((mut lane, ..)) = self.next.take()
        {
            lane.stop();
        }
        if self.shared.flush_pending() {
            return 0;
        }
        let frames = (self.producer.slots() / self.channels).min(CHUNK_FRAMES);
        if frames == 0 {
            return 0;
        }
        let mut scratch = std::mem::take(&mut self.scratch);
        scratch.resize(frames * self.channels, 0.0);
        let written = self.render_frames(&mut scratch, frames);
        if written == 0 {
            self.scratch = scratch;
            return 0;
        }
        let count = written * self.channels;
        if let Ok(chunk) = self.producer.write_chunk_uninit(count) {
            let samples: Vec<f32> = scratch[..count].to_vec();
            let wrote = chunk.fill_from_iter(samples.into_iter());
            self.written_frames += (wrote / self.channels) as u64;
        }
        self.scratch = scratch;
        written
    }

    fn render_frames(&mut self, scratch: &mut [f32], frames: usize) -> usize {
        let mut done = 0usize;
        while done < frames {
            if self.current.is_none() {
                if !self.promote_next(done, false) {
                    break;
                }
            }
            if self.transition.is_none() {
                self.maybe_start_transition(done);
            }
            let mut available = frames - done;
            if self.transition.is_none()
                && let Some(wait) = self.automix_frames_until_start()
            {
                if wait == 0 {
                    self.maybe_start_transition(done);
                } else {
                    available = available.min(wait.min(usize::MAX as u64) as usize);
                }
            }
            let got = if self.transition.is_some() {
                self.render_transition(&mut scratch[done * self.channels..], available)
            } else {
                self.render_primary(&mut scratch[done * self.channels..], available, self.written_frames + done as u64)
            };
            if got > 0 {
                done += got;
                continue;
            }
            if self.current.as_ref().is_some_and(|lane| lane.ended(self.channels)) && self.stretch.empty() {
                if self.promote_next(done, true) {
                    continue;
                }
                if self.next.is_some() {
                    break;
                }
                self.shared.decoder_done.store(true, Ordering::Release);
                if let Some(mut lane) = self.current.take() {
                    lane.stop();
                }
            }
            break;
        }
        done
    }

    /// Applies the output-side loop boundary. The decode lane is already a continuous looped
    /// stream, so the DSP stages keep running through the wrap; only the media clock and the
    /// automix position rebase here. That is what makes the wrap seamless instead of a seek.
    fn prepare_loop_wrap(&mut self) {
        let Some((start, end)) = self.loop_region else { return };
        if self.output_media_frames < end as f64 {
            return;
        }
        let length = (end - start) as f64;
        let wrapped = start as f64 + (self.output_media_frames - end as f64).rem_euclid(length);
        self.output_media_frames = wrapped;
        self.current_base_frames = wrapped as u64;
        self.current_frames = 0;
        self.silent_run = 0;
        self.loop_wrap_pending = true;
    }

    fn loop_output_limit(&self, frames: usize) -> usize {
        let Some((_, end)) = self.loop_region else { return frames };
        let remaining = end as f64 - self.output_media_frames;
        if remaining <= 0.0 {
            return 0;
        }
        let scale = self.speed.max(0.001);
        let whole = (remaining / scale).floor() as usize;
        let limit = if whole == 0 { 1 } else { whole };
        frames.min(limit.max(1))
    }

    /// Builds the output-time media segment after a seek, speed change, transpose change, or loop wrap.
    /// `output_media_frames` is the media time of the first frame in this render batch. Unlike lane pull
    /// positions it is not inflated by audio already buffered inside WSOLA or the pitch resampler.
    fn position_segment_event(&self, output_frame: u64) -> Option<PositionEvent> {
        if !self.position_segment_pending && !self.loop_wrap_pending {
            return None;
        }
        let rate = f64::from(self.rate);
        let base = Some(self.output_media_frames / rate);
        base.map(|base| PositionEvent { frame: output_frame, base, scale: self.speed.max(0.0) })
    }

    fn render_primary(&mut self, dst: &mut [f32], frames: usize, output_frame: u64) -> usize {
        self.prepare_loop_wrap();
        let frames = self.loop_output_limit(frames);
        if frames == 0 {
            return 0;
        }
        let channels = self.channels;
        let rate = self.rate;
        let mode = self.gain_mode;
        let (got, _) = self.read_current(dst, frames);
        let input_peak = peak(&dst[..got * channels]);
        if let Some(lane) = self.current.as_mut() {
            for frame in 0..got {
                let gain = lane.gain(mode, rate);
                if gain != 1.0 {
                    for sample in &mut dst[frame * channels..(frame + 1) * channels] {
                        *sample *= gain;
                    }
                }
            }
        }
        if got > 0 {
            // Silence detection follows the un-normalized recording, as in ShadeTube: ReplayGain must not make a
            // quiet ending look silent earlier or hide a loud ending that is attenuated.
            if let Some(event) = self.position_segment_event(output_frame) {
                if self.position_events.push(event).is_ok() {
                    self.position_segment_pending = false;
                    self.loop_wrap_pending = false;
                }
            }
            let scale = if self.speed == 1.0 { 1.0 } else { self.speed };
            self.observe_primary_level(input_peak, got as f64 * scale);
        }
        got
    }

    /// Reads pitch-shifted output. Tempo compensation happens before this resampler: for a pitch
    /// ratio `r` and user speed `s`, WSOLA runs at `s / r`, so media time still advances at `s`.
    fn read_current(&mut self, dst: &mut [f32], frames: usize) -> (usize, i64) {
        if self.transpose == 0 {
            return self.read_unpitched(dst, frames);
        }
        let (_, ratio) = crate::pitch::transpose_stages(self.speed, self.transpose);
        self.pitch.set_ratio(ratio);
        let first = self.lane_pull_frames as i64;
        let input_ended = self.current.as_ref().is_some_and(|lane| lane.ended(self.channels));
        let channels = self.channels;
        let mut pitch = std::mem::replace(&mut self.pitch, PitchShift::new(channels));
        let got = {
            let mut pull = |buf: &mut [f32], wanted: usize| self.read_unpitched(buf, wanted);
            pitch.process(dst, frames, &mut pull, || input_ended)
        };
        self.pitch = pitch;
        (got, first)
    }

    /// Reads the current lane directly at 1x, or through WSOLA at another tempo. The returned position is
    /// the input frame represented by the first output frame. When speed returns to 1x the stretcher first
    /// drains what it already buffered, then decoding goes direct again.
    fn read_unpitched(&mut self, dst: &mut [f32], frames: usize) -> (usize, i64) {
        let channels = self.channels;
        let (tempo, _) = crate::pitch::transpose_stages(self.speed, self.transpose);
        let stretching = tempo != 1.0 || !self.stretch.empty();
        if stretching {
            if tempo != 1.0 {
                if (0.5..=2.0).contains(&tempo) {
                    self.stretch.set_tempo(tempo);
                } else {
                    self.stretch.set_practice_tempo(tempo);
                }
            }
            let speed = tempo;
            let loop_region = self.loop_region;
            let stretch = &mut self.stretch;
            let mut pull_position = self.lane_pull_frames;
            let Some(lane) = self.current.as_mut() else { return (0, -1) };
            let lane_input_ended = lane.ended(channels);
            let mut pull = |buf: &mut [f32], wanted: usize| {
                Self::read_looping_lane(lane, &mut pull_position, loop_region, buf, wanted, channels)
            };
            let (got, first) = if speed != 1.0 {
                stretch.process(dst, frames, Some(&mut pull), || lane_input_ended)
            } else {
                stretch.process(dst, frames, None, || true)
            };
            self.lane_pull_frames = pull_position;
            if got > 0 || speed != 1.0 || !stretch.empty() {
                return (got, first);
            }
        }
        let loop_region = self.loop_region;
        let mut position = self.lane_pull_frames;
        let Some(lane) = self.current.as_mut() else { return (0, -1) };
        let (got, first) = Self::read_looping_lane(lane, &mut position, loop_region, dst, frames, channels);
        self.lane_pull_frames = position;
        (got, first)
    }

    /// Reads the lane's continuous looped stream. Media positions are kept modulo the loop:
    /// the worker writes A immediately after B, so audio simply continues while the logical
    /// input position wraps the same way a musician expects the loop's clock to wrap.
    fn read_looping_lane(
        lane: &mut Lane,
        position: &mut u64,
        loop_region: Option<(u64, u64)>,
        dst: &mut [f32],
        frames: usize,
        channels: usize,
    ) -> (usize, i64) {
        let first = *position;
        let got = lane.read(dst, frames, channels);
        *position = position.saturating_add(got as u64);
        if let Some((start, end)) = loop_region {
            *position = wrap_loop_position(*position, start, end);
        }
        (got, first as i64)
    }

    fn render_transition(&mut self, dst: &mut [f32], frames: usize) -> usize {
        let channels = self.channels;
        let rate = self.rate;
        if self.transition.as_ref().is_some_and(|transition| transition.automix.is_some()) {
            self.mix.resize(frames * channels, 0.0);
            let (got_in, handoff_done, finished, out_frames) = {
                let Some(incoming) = self.current.as_mut() else { return 0 };
                let Some(transition) = self.transition.as_mut() else { return 0 };
                let Some(renderer) = transition.automix.as_mut() else { return 0 };
                let before = renderer.outgoing_media_frames;
                let got_in = renderer.render(
                    incoming,
                    self.fading.as_mut(),
                    dst,
                    &mut self.mix,
                    frames,
                    channels,
                    rate,
                    self.gain_mode,
                );
                transition.done_frames = transition.done_frames.saturating_add(got_in as u64);
                let pulled = renderer.outgoing_media_frames;
                (got_in, renderer.handoff_done(), renderer.finished(), pulled)
            };
            if got_in == 0 {
                return 0;
            }
            self.blend_outgoing_frames = out_frames;
            self.shared.set_blend_outgoing_position(Some(
                self.blend_outgoing_base + self.blend_outgoing_frames as f64 / f64::from(self.rate),
            ));
            let input_peak = peak(&dst[..got_in * channels]);
            self.lane_pull_frames = self.lane_pull_frames.saturating_add(got_in as u64);
            self.observe_primary_level(input_peak, got_in as f64);
            if handoff_done && let Some(mut lane) = self.fading.take() {
                lane.stop();
            }
            if finished {
                self.transition = None;
                self.shared.set_blend_outgoing_position(None);
            }
            return got_in;
        }
        let Some(incoming) = self.current.as_mut() else { return 0 };
        let got_in = incoming.read(dst, frames, channels);
        if got_in == 0 {
            return 0;
        }
        let input_peak = peak(&dst[..got_in * channels]);
        self.mix.resize(got_in * channels, 0.0);
        let got_out = match self.fading.as_mut() {
            Some(outgoing) => outgoing.read(&mut self.mix, got_in, channels),
            None => 0,
        };
        let mode = self.gain_mode;
        let Some(transition) = self.transition.as_mut() else { return 0 };
        let ramp = 1.0 / (0.05 * rate as f32);
        for frame in 0..got_in {
            let progress =
                ((transition.done_frames + frame as u64) as f64 / transition.total_frames.max(1) as f64).min(1.0);
            let mut out_gain;
            if frame < got_out {
                transition.in_gain = equal_power_in(progress);
                out_gain = equal_power_out(progress);
            } else {
                transition.in_gain = (transition.in_gain + ramp).min(1.0);
                out_gain = 0.0;
            }
            // Loudness belongs to each side of the overlap. The incoming and outgoing songs keep their own
            // ReplayGain while their equal-power crossfade gains move, instead of the whole mix switching gain
            // at the handoff boundary.
            let in_gain = transition.in_gain * incoming.gain(mode, rate);
            if let Some(outgoing) = self.fading.as_mut() {
                out_gain *= outgoing.gain(mode, rate);
            }
            for channel in 0..channels {
                let at = frame * channels + channel;
                let outgoing = if frame < got_out { self.mix[at] * out_gain } else { 0.0 };
                dst[at] = dst[at] * in_gain + outgoing;
            }
        }
        transition.done_frames += got_in as u64;
        self.blend_outgoing_frames = self.blend_outgoing_frames.saturating_add(got_out as u64);
        self.shared.set_blend_outgoing_position(Some(
            self.blend_outgoing_base + self.blend_outgoing_frames as f64 / f64::from(self.rate),
        ));
        self.lane_pull_frames = self.lane_pull_frames.saturating_add(got_in as u64);
        let transition_done = transition.done_frames >= transition.total_frames;
        let in_gain = transition.in_gain;
        self.observe_primary_level(input_peak, got_in as f64);
        if got_out < got_in || transition_done {
            if let Some(mut lane) = self.fading.take() {
                lane.stop();
            }
        }
        if self.fading.is_none() && in_gain >= 1.0 {
            self.transition = None;
            self.shared.set_blend_outgoing_position(None);
        }
        got_in
    }

    fn observe_primary_level(&mut self, level: f32, media_frames: f64) {
        let frames = media_frames.round().max(0.0) as u64;
        self.output_media_frames += media_frames.max(0.0);
        self.current_frames += frames;
        if level < crate::automix::SILENCE_PEAK {
            self.silent_run += frames;
        } else {
            self.silent_run = 0;
        }
    }

    /// Output frames remaining until a planned automix start. None for the legacy fixed-crossfade path.
    fn automix_frames_until_start(&self) -> Option<u64> {
        if self.transition.is_some()
            || self.current.is_none()
            || self.speed != 1.0
            || self.transpose != 0
            || !self.stretch.empty()
        {
            return None;
        }
        let (_, _, Some(plan)) = self.next.as_ref()? else { return None };
        let current = self.current.as_ref()?;
        if current.duration() <= 0.0 {
            return None;
        }
        let target = self.frames(plan.out_start);
        let position = self.current_base_frames.saturating_add(self.current_frames);
        Some(target.saturating_sub(position))
    }

    fn maybe_start_transition(&mut self, offset: usize) {
        if self.transition.is_some() || self.current.is_none() || self.next.is_none() {
            return;
        }
        if self.speed != 1.0 || self.transpose != 0 || !self.stretch.empty() {
            return;
        }
        let Some((next, crossfade_seconds, preload_plan)) = self.next.as_ref() else { return };
        if *crossfade_seconds <= 0.0 || !next.opened() || next.failed() {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        if current.failed() || current.duration() <= 0.0 {
            return;
        }
        let duration_frames = self.frames(current.duration());
        let position = self.current_base_frames.saturating_add(self.current_frames);
        let remaining = duration_frames.saturating_sub(position);
        if remaining == 0 {
            return;
        }
        if let Some(plan) = preload_plan.clone() {
            if plan.kind != crate::automix::planner::TransitionKind::Fade || position < self.frames(plan.out_start) {
                return;
            }
            let remaining_sec = remaining as f64 / f64::from(self.rate);
            let room = resolve_overlap(&plan, remaining_sec);
            if room <= 0.0 {
                return;
            }
            if !incoming_ready(
                next.available_frames(self.channels),
                next.capacity_frames(),
                next.decoder_done(),
                self.rate,
            ) {
                return;
            }
            let period = plan.outgoing_bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0).map(|bpm| 60.0 / bpm);
            let position_sec = position as f64 / f64::from(self.rate);
            let bend = outgoing_tempo(&plan, room); // grid-alignment approximation: the resolved overlap is not final yet (circular), and room bounds it — engine.rs applies the faithful check on the resolved overlap at render time
            let next_beat = match (period, plan.outgoing_beat_offset) {
                (Some(period), Some(offset)) => Some((offset - position_sec).rem_euclid(period) / bend),
                _ => None,
            };
            let blend_shape = plan_blend_shape(crate::automix::curves::BlendShapeInput {
                overlap: room,
                outgoing_db: plan.outgoing_tail_db,
                next_beat_in: next_beat,
                period_sec: period,
                min_overlap: plan.min_overlap,
                max_overlap: remaining_sec,
            });
            let styled = shape_blend(BlendShapeRequest {
                style: plan.style,
                room,
                overlap: blend_shape.overlap,
                crossover: blend_shape.crossover,
                next_beat_in: next_beat,
                period_sec: period,
                incoming_lead_in: plan.incoming_lead_in,
            });
            let Some((incoming, ..)) = self.next.take() else { return };
            let Some(outgoing) = self.current.take() else { return };
            let base = incoming.first_position();
            let duration = incoming.duration();
            let start = self.written_frames + offset as u64;
            let renderer = AutomixRenderer::new(&plan, &styled, self.rate, self.channels, position_sec, base);
            self.blend_outgoing_base = position_sec;
            self.blend_outgoing_frames = 0;
            self.shared.set_blend_outgoing_position(Some(position_sec));
            // Upstream automixSession's announceTransition: the wall-clock
            // shape of what actually runs — hold folded into the length,
            // the crossover re-expressed against that span, the beat period
            // bent by the same rate the deck is. Seconds here are output
            // time: hold + overlap already divided by the bend inside the
            // renderer, so frame counts over the rate are exact.
            {
                let hold_out = renderer.hold_frames_pub() as f64 / f64::from(self.rate);
                let wall_out = renderer.curve_frames_pub() as f64 / f64::from(self.rate);
                let seconds = hold_out + wall_out;
                let crossover = if seconds > 0.0 { (hold_out + wall_out * styled.crossover) / seconds } else { 0.0 };
                let bend = renderer.outgoing_tempo_pub();
                let period = plan.outgoing_bpm.filter(|bpm| bpm.is_finite() && *bpm > 0.0)
                    .map_or(0.0, |bpm| 60.0 / bpm / bend);
                let plain = styled.style == crate::automix::TransitionStyle::PlainBlend;
                self.shared.publish_cue(seconds, crossover, period, plain);
            }
            let frames = renderer.total_frames();
            self.shared.set_automix_crossover(blend_shape.crossover);
            self.shared.schedule_handoff(start, renderer.handoff_frames(), base, duration);
            self.fading = Some(outgoing);
            self.current_base_frames = self.frames(base);
            self.output_media_frames = self.current_base_frames as f64;
            self.loop_wrap_pending = false;
            self.lane_pull_frames = self.current_base_frames;
            self.stretch.clear();
            self.pitch.clear();
            self.current_frames = 0;
            self.silent_run = 0;
            self.current = Some(incoming);
            self.transition =
                Some(Transition { total_frames: frames, done_frames: 0, in_gain: 0.0, automix: Some(renderer) });
            tracing::debug!(frames, style = ?plan.style, reason = %plan.reason, "automix transition started");
            return;
        }
        let requested = self.frames(*crossfade_seconds);
        match tail_plan(self.rate, remaining, requested, self.silent_run) {
            TailPlan::Wait | TailPlan::Gapless => {}
            TailPlan::Crossfade { frames, silent_end } => {
                if !incoming_ready(
                    next.available_frames(self.channels),
                    next.capacity_frames(),
                    next.decoder_done(),
                    self.rate,
                ) {
                    return;
                }
                let Some((incoming, ..)) = self.next.take() else { return };
                let Some(outgoing) = self.current.take() else { return };
                let base = incoming.first_position();
                let duration = incoming.duration();
                let start = self.written_frames + offset as u64;
                self.shared.set_automix_crossover(0.5);
                // A plain fade is announced too — upstream's crossfade planner
                // emits plainBlend shapes and the remote aligns to every
                // handover; the animations refuse it as not-a-mix.
                self.shared.publish_cue(frames as f64 / f64::from(self.rate), 0.5, 0.0, true);
                self.shared.schedule_handoff(start, frames, base, duration);
                self.blend_outgoing_base = position as f64 / f64::from(self.rate);
                self.blend_outgoing_frames = 0;
                self.shared.set_blend_outgoing_position(Some(self.blend_outgoing_base));
                self.fading = Some(outgoing);
                self.current_base_frames = self.frames(base);
                self.output_media_frames = self.current_base_frames as f64;
                self.loop_wrap_pending = false;
                self.lane_pull_frames = self.current_base_frames;
                self.stretch.clear();
                self.pitch.clear();
                self.current_frames = 0;
                self.silent_run = 0;
                self.current = Some(incoming);
                self.transition =
                    Some(Transition { total_frames: frames, done_frames: 0, in_gain: 0.0, automix: None });
                tracing::debug!(frames, silent_end, "automix crossfade started");
            }
        }
    }

    fn promote_next(&mut self, offset: usize, required: bool) -> bool {
        let ready = self.next.as_ref().is_some_and(|(lane, ..)| {
            lane.opened() && !lane.failed() && (lane.available_frames(self.channels) > 0 || lane.decoder_done())
        });
        if !ready {
            if required && self.next.as_ref().is_some_and(|(lane, ..)| lane.failed()) {
                self.next = None;
            }
            return false;
        }
        let Some((incoming, ..)) = self.next.take() else { return false };
        if let Some(mut outgoing) = self.current.take() {
            outgoing.stop();
        }
        let base = incoming.first_position();
        let duration = incoming.duration();
        let start = self.written_frames + offset as u64;
        self.shared.schedule_handoff(start, 0, base, duration);
        self.current_base_frames = self.frames(base);
        self.output_media_frames = self.current_base_frames as f64;
        self.loop_wrap_pending = false;
        self.lane_pull_frames = self.current_base_frames;
        self.stretch.clear();
        self.pitch.clear();
        self.current_frames = 0;
        self.silent_run = 0;
        self.current = Some(incoming);
        self.shared.decoder_done.store(false, Ordering::Release);
        true
    }

    fn frames(&self, seconds: f64) -> u64 {
        if !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        (seconds * f64::from(self.rate)).round() as u64
    }

    /// Drops everything buffered and waits until the callback has done the same.
    fn reset(&mut self, position: f64) {
        let epoch = self.clear(position);
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        while !self.shared.flush_done(epoch) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Drops the decoder's buffers and asks the callback to drop its own; returns the flush epoch.
    fn clear(&mut self, position: f64) -> u64 {
        self.written_frames = 0;
        self.output_media_frames = self.frames(position) as f64;
        self.loop_wrap_pending = false;
        self.current_frames = 0;
        self.silent_run = 0;
        self.shared.decoder_done.store(false, Ordering::Release);
        self.shared.request_flush(position)
    }

    fn report_underruns(&mut self) {
        self.last_report = Instant::now();
        let (count, frames) = self.shared.take_underruns();
        if count > 0 {
            let silent_ms = frames * 1000 / u64::from(self.rate.max(1));
            let (lane_opened, lane_failed, lane_done, lane_available, lane_duration) = self
                .current
                .as_ref()
                .map(|lane| {
                    (
                        lane.opened(),
                        lane.failed(),
                        lane.decoder_done(),
                        lane.available_frames(self.channels),
                        lane.duration(),
                    )
                })
                .unwrap_or((false, false, false, 0, 0.0));
            tracing::warn!(
                count,
                silent_ms,
                state = ?self.shared.state(),
                output_slots = self.producer.slots(),
                written_frames = self.written_frames,
                lane_opened,
                lane_failed,
                lane_done,
                lane_available,
                lane_duration,
                "audio underrun"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoder(rate: u32) -> Decoder {
        let shared = Arc::new(Shared::new());
        let (producer, _consumer) = rtrb::RingBuffer::new(1024);
        let (_commands, commands) = std::sync::mpsc::channel();
        let (events, _event_consumer) = rtrb::RingBuffer::new(8);
        Decoder::new(shared, producer, 1, rate, commands, events)
    }

    #[test]
    fn looped_positions_wrap_modulo_the_region() {
        assert_eq!(wrap_loop_position(199, 100, 200), 199);
        assert_eq!(wrap_loop_position(200, 100, 200), 100);
        assert_eq!(wrap_loop_position(250, 100, 200), 150);
        assert_eq!(wrap_loop_position(500, 100, 200), 100);
        assert_eq!(wrap_loop_position(250, 100, 100), 250);
    }

    #[test]
    fn loop_wrap_rebases_the_media_clock_and_limits_output_to_b() {
        let mut decoder = decoder(48_000);
        decoder.speed = 1.5;
        decoder.loop_region = Some((1_000, 1_100));
        decoder.output_media_frames = 1_100.0;
        decoder.prepare_loop_wrap();
        assert_eq!(decoder.output_media_frames, 1_000.0);
        assert!(decoder.loop_wrap_pending);
        // One hundred media frames remain; at 1.5x they occupy 66 whole output frames.
        assert_eq!(decoder.loop_output_limit(512), 66);
        decoder.speed = 1.0;
        assert_eq!(decoder.loop_output_limit(512), 100);
    }

    #[test]
    fn loop_wrap_preserves_fractional_overshoot_instead_of_drifting() {
        let mut decoder = decoder(48_000);
        decoder.speed = 1.5;
        decoder.loop_region = Some((1_000, 1_100));
        decoder.output_media_frames = 1_100.5;
        decoder.prepare_loop_wrap();
        assert!((decoder.output_media_frames - 1_000.5).abs() < 1e-12, "{}", decoder.output_media_frames);
        let event = decoder.position_segment_event(7).expect("loop segment");
        assert!((event.base - 1_000.5 / 48_000.0).abs() < 1e-12, "{}", event.base);
    }

    #[test]
    fn loop_position_segment_starts_exactly_at_a() {
        let mut decoder = decoder(48_000);
        decoder.speed = 1.25;
        decoder.loop_region = Some((9_600, 19_200));
        decoder.output_media_frames = 19_200.0;
        decoder.prepare_loop_wrap();
        let event = decoder.position_segment_event(12_345).expect("loop segment");
        assert_eq!(event.frame, 12_345);
        assert!((event.base - 0.2).abs() < 1e-12, "{}", event.base);
        assert!((event.scale - 1.25).abs() < 1e-12);
    }

    #[test]
    fn speed_segment_uses_the_output_media_clock_not_the_pull_cursor() {
        let mut decoder = decoder(48_000);
        decoder.speed = 1.5;
        decoder.position_segment_pending = true;
        decoder.output_media_frames = 2_400.0;
        // WSOLA or the pitch resampler may have pulled far ahead; the rendered media clock stays exact.
        decoder.lane_pull_frames = 24_000;
        let event = decoder.position_segment_event(999).expect("speed segment");
        assert!((event.base - 0.05).abs() < 1e-12, "{}", event.base);
        assert!((event.scale - 1.5).abs() < 1e-12);
    }
}
