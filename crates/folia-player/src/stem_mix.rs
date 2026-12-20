// The stem mixer in the output callback: separated chunks arrive over lock-free rings, while the
// callback itself only moves boxes between fixed slots and never drops their storage.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use folia_core::{StemChunk, StemMixerSettings};
use rtrb::{Consumer, Producer, PushError, RingBuffer};

use crate::shared::PositionEvent;

pub const STEM_RATE: f64 = 44_100.0;
const SCALE: f32 = 2.0 / 32767.0;
const BLEND_SECONDS: f32 = 0.005;
const GAIN_TAU_SECONDS: f32 = 0.015;
const MEDIA_GAIN_TAU_SECONDS: f32 = 0.020;
const LIMIT_KNEE: f32 = 0.95;
const SLOTS: usize = 32;
const COMMANDS: usize = 64;
const RETIRED: usize = 32;

enum Command {
    Configure { settings: StemMixerSettings, media_gain: f32 },
    Load { generation: u64 },
    Chunk(Box<StemChunk>),
    Keep { from: usize, to: usize },
    Stop,
}

/// The control half owned by `Player`. Allocation and chunk destruction happen here, never in the callback.
pub struct Control {
    commands: Producer<Command>,
    retired: Consumer<Box<StemChunk>>,
    pending: VecDeque<Command>,
    latest: StemMixerSettings,
    media_gain: f32,
    fault: Arc<AtomicBool>,
}

impl Control {
    pub fn pair(rate: u32) -> (Self, Processor) {
        let (commands, command_input) = RingBuffer::new(COMMANDS);
        let (retired, retired_output) = RingBuffer::new(RETIRED);
        let fault = Arc::new(AtomicBool::new(false));
        (
            Self {
                commands,
                retired: retired_output,
                pending: VecDeque::new(),
                latest: StemMixerSettings::default(),
                media_gain: 1.0,
                fault: fault.clone(),
            },
            Processor::new(rate, command_input, retired, fault),
        )
    }

    fn queue(&mut self, command: Command) {
        self.pending.push_back(command);
        self.collect();
    }

    /// Drops retired chunk storage on the control thread and retries commands that did not fit yet.
    pub fn collect(&mut self) {
        while let Ok(chunk) = self.retired.pop() {
            drop(chunk);
        }
        while let Some(command) = self.pending.pop_front() {
            if let Err(PushError::Full(command)) = self.commands.push(command) {
                self.pending.push_front(command);
                break;
            }
        }
    }

    pub fn configure(&mut self, settings: StemMixerSettings, media_gain: f32) {
        let settings = settings.normalized();
        let media_gain = if media_gain.is_finite() { media_gain.max(0.0) } else { 1.0 };
        if settings == self.latest && (media_gain - self.media_gain).abs() <= f32::EPSILON {
            return;
        }
        self.latest = settings;
        self.media_gain = media_gain;
        self.queue(Command::Configure { settings, media_gain });
    }

    pub fn load(&mut self, generation: u64) {
        self.queue(Command::Load { generation });
    }

    /// Queues one validated chunk. Returns false for malformed chunks; a full ring remains pending instead.
    pub fn add_chunk(&mut self, chunk: StemChunk) -> bool {
        if chunk.channel(StemChunk::CHANNELS - 1).is_none() {
            return false;
        }
        self.queue(Command::Chunk(Box::new(chunk)));
        true
    }

    pub fn keep(&mut self, from: usize, to: usize) {
        self.queue(Command::Keep { from, to });
    }

    pub fn stop(&mut self) {
        self.queue(Command::Stop);
    }

    pub fn latest(&self) -> StemMixerSettings {
        self.latest
    }

    pub fn media_gain(&self) -> f32 {
        self.media_gain
    }

    pub fn faulted(&self) -> bool {
        self.fault.load(Ordering::Acquire)
    }
}

/// The real-time half. Chunk slots are fixed; when a chunk leaves the callback it is sent back to
/// the control thread, and if even that ring is full the box is leaked rather than freed in real time.
pub struct Processor {
    commands: Consumer<Command>,
    retired: Producer<Box<StemChunk>>,
    fault: Arc<AtomicBool>,
    chunks: [Option<Box<StemChunk>>; SLOTS],
    chunk_len: usize,
    last_chunk: Option<usize>,
    generation: u64,
    play_generation: u64,
    settings: StemMixerSettings,
    target: [f32; 4],
    gains: [f32; 4],
    from: [f32; 4],
    media_target: f32,
    media_gain: f32,
    media_from: f32,
    unity: bool,
    limit: bool,
    frames: usize,
    frame_index: usize,
    rate: f32,
    position: f64,
    speed: f64,
    playing: bool,
    pending_position: Option<f64>,
    blend: f32,
    want: bool,
    values: [f32; StemChunk::CHANNELS],
    jump_from: Option<f64>,
    jump_mix: f32,
    keep_later: Option<(usize, usize)>,
}

impl Processor {
    fn new(rate: u32, commands: Consumer<Command>, retired: Producer<Box<StemChunk>>, fault: Arc<AtomicBool>) -> Self {
        let rate = rate.max(1) as f32;
        Self {
            commands,
            retired,
            fault,
            chunks: std::array::from_fn(|_| None),
            chunk_len: 0,
            last_chunk: None,
            generation: 0,
            play_generation: 0,
            settings: StemMixerSettings::default(),
            target: [1.0; 4],
            gains: [1.0; 4],
            from: [1.0; 4],
            media_target: 1.0,
            media_gain: 1.0,
            media_from: 1.0,
            unity: true,
            limit: false,
            frames: 0,
            frame_index: 0,
            rate,
            position: 0.0,
            speed: STEM_RATE / f64::from(rate),
            playing: false,
            pending_position: None,
            blend: 0.0,
            want: false,
            values: [0.0; StemChunk::CHANNELS],
            jump_from: None,
            jump_mix: 0.0,
            keep_later: None,
        }
    }

    /// Takes control messages. Called once per output batch before audio rendering.
    pub fn drain(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::Configure { settings, media_gain } => {
                    self.settings = settings.normalized();
                    self.target = self.settings.gains;
                    self.media_target = media_gain.max(0.0);
                }
                Command::Load { generation } => {
                    self.generation = generation;
                    self.playing = false;
                    self.pending_position = None;
                    self.jump_from = None;
                }
                Command::Chunk(chunk) => self.insert(chunk),
                Command::Keep { from, to } => self.keep(from, to),
                Command::Stop => self.stop(),
            }
        }
    }

    /// Prepares batch-rate gain interpolation exactly as the upstream worklet does per quantum.
    pub fn begin(&mut self, frames: usize) {
        self.frames = frames.max(1);
        self.frame_index = 0;
        let k = 1.0 - (-(self.frames as f32) / (GAIN_TAU_SECONDS * self.rate)).exp();
        let mut unity = true;
        let mut limit = false;
        for index in 0..4 {
            self.from[index] = self.gains[index];
            self.gains[index] += (self.target[index] - self.gains[index]) * k;
            if (self.target[index] - self.gains[index]).abs() < 1e-4 {
                self.gains[index] = self.target[index];
            }
            if self.from[index] != 1.0 || self.gains[index] != 1.0 || self.target[index] != 1.0 {
                unity = false;
            }
            if self.from[index] > 1.0 || self.gains[index] > 1.0 {
                limit = true;
            }
        }
        let media_k = 1.0 - (-(self.frames as f32) / (MEDIA_GAIN_TAU_SECONDS * self.rate)).exp();
        self.media_from = self.media_gain;
        self.media_gain += (self.media_target - self.media_gain) * media_k;
        if (self.media_target - self.media_gain).abs() < 1e-5 {
            self.media_gain = self.media_target;
        }
        self.unity = unity || !self.settings.enabled;
        self.limit = limit;
        let blend_span = BLEND_SECONDS * self.rate;
        let ahead = (self.position + (f64::from(frames as u32) + f64::from(blend_span)) * self.speed).ceil() as i64 + 2;
        self.want = self.playing
            && self.play_generation == self.generation
            && !self.unity
            && self.covered((self.position.floor() as i64) - 1, ahead);
    }

    /// Resets media-clock state after an output flush; chunks stay available for the new position.
    pub fn reset_position(&mut self) {
        self.playing = false;
        self.pending_position = None;
        self.jump_from = None;
    }

    /// Applies an exact output-frame position event. Non-unit speed leaves the mixer dry; when unit
    /// speed returns the next event rebases the stem cursor without polling wall-clock playback state.
    pub fn position_event(&mut self, event: PositionEvent) {
        if event.scale != 1.0 || !event.base.is_finite() {
            self.playing = false;
            self.pending_position = None;
            self.jump_from = None;
            return;
        }
        let target = (event.base * STEM_RATE).max(0.0);
        let blend_span = f64::from(BLEND_SECONDS * self.rate);
        let jumpable = self.playing
            && self.blend > 0.0
            && self.jump_from.is_none()
            && self.covered((target.floor() as i64) - 1, (target + blend_span * self.speed).ceil() as i64 + 2);
        if jumpable {
            self.jump_from = Some(self.position);
            self.jump_mix = 0.0;
            self.position = target;
            self.playing = true;
            self.pending_position = None;
        } else if self.blend == 0.0 {
            self.position = target;
            self.playing = true;
            self.pending_position = None;
        } else {
            self.pending_position = Some(target);
        }
    }

    /// Stops following the current track. The existing stem voice still fades to dry over 5 ms.
    pub fn stop(&mut self) {
        self.playing = false;
        self.pending_position = None;
        self.jump_from = None;
    }

    /// Processes one stereo frame in place before EQ and all other user-facing DSP.
    #[inline]
    pub fn process(&mut self, left: &mut f32, right: &mut f32) {
        let step = 1.0 / (BLEND_SECONDS * self.rate).max(1.0);
        self.blend = if self.want { (self.blend + step).min(1.0) } else { (self.blend - step).max(0.0) };
        let dry_l = *left;
        let dry_r = *right;
        if self.blend == 0.0 {
            *left = dry_l;
            *right = dry_r;
            self.jump_from = None;
            if let Some(position) = self.pending_position.take() {
                self.position = position;
                self.playing = true;
            }
            if self.play_generation != self.generation {
                self.play_generation = self.generation;
                self.retain_generation();
            }
            if let Some((from, to)) = self.keep_later.take() {
                self.keep(from, to);
            }
        } else {
            let t = (self.frame_index as f32 / self.frames.max(1) as f32).clamp(0.0, 1.0);
            let gd = self.from[0] + (self.gains[0] - self.from[0]) * t;
            let gb = self.from[1] + (self.gains[1] - self.from[1]) * t;
            let go = self.from[2] + (self.gains[2] - self.from[2]) * t;
            let gv = self.from[3] + (self.gains[3] - self.from[3]) * t;
            let media = self.media_from + (self.media_gain - self.media_from) * t;
            let (mut l, mut r) = self.own(self.position, gd, gb, go, gv, media);
            if let Some(from) = self.jump_from {
                let (old_l, old_r) = self.own(from, gd, gb, go, gv, media);
                l = old_l + (l - old_l) * self.jump_mix;
                r = old_r + (r - old_r) * self.jump_mix;
                self.jump_from = Some(from + self.speed);
                self.jump_mix += step;
                if self.jump_mix >= 1.0 {
                    self.jump_from = None;
                }
            }
            if self.limit {
                l = soft_limit(l);
                r = soft_limit(r);
            }
            *left = dry_l + (l - dry_l) * self.blend;
            *right = dry_r + (r - dry_r) * self.blend;
        }
        if self.playing || self.blend > 0.0 {
            self.position += self.speed;
        }
        self.frame_index = self.frame_index.saturating_add(1);
    }

    fn insert(&mut self, chunk: Box<StemChunk>) {
        if chunk.generation != self.generation || chunk.channel(StemChunk::CHANNELS - 1).is_none() {
            self.retire_box(chunk);
            return;
        }
        if self.chunk_len >= SLOTS {
            // Keep the window moving by surrendering the earliest chunk. If the release ring is full,
            // the box is intentionally leaked inside `retire_slot` rather than deallocated here.
            if !self.retire_slot(0) {
                self.retire_box(chunk);
                return;
            }
        }
        let mut at = 0usize;
        while at < self.chunk_len {
            let Some(existing) = &self.chunks[at] else { break };
            if existing.from >= chunk.from {
                break;
            }
            at += 1;
        }
        // Overlapping chunks are normally a restarted scheduler generation. Never mix two versions of
        // one interval: the newer complete chunk replaces overlapping old slots around it.
        let mut index = 0usize;
        while index < self.chunk_len {
            let overlaps = self.chunks[index].as_ref().is_some_and(|old| old.to > chunk.from && old.from < chunk.to);
            if overlaps {
                if !self.retire_slot(index) {
                    self.retire_box(chunk);
                    return;
                }
            } else {
                index += 1;
            }
        }
        if self.chunk_len >= SLOTS {
            self.retire_box(chunk);
            return;
        }
        let mut at = 0usize;
        while at < self.chunk_len {
            let Some(existing) = &self.chunks[at] else { break };
            if existing.from > chunk.from {
                break;
            }
            at += 1;
        }
        for index in (at..self.chunk_len).rev() {
            self.chunks[index + 1] = self.chunks[index].take();
        }
        self.chunks[at] = Some(chunk);
        self.chunk_len += 1;
        self.last_chunk = None;
    }

    fn keep(&mut self, from: usize, to: usize) {
        let span = 2.0 * f64::from(BLEND_SECONDS * self.rate) * self.speed;
        let mut near = [(0usize, 0usize); 2];
        let mut near_len = 0usize;
        if self.blend > 0.0 {
            for position in [self.position, self.jump_from.unwrap_or(self.position)] {
                let a = (position.floor() as i64 - 2).max(0) as usize;
                let b = (position + span).ceil() as usize + 2;
                if near_len < near.len() {
                    near[near_len] = (a, b);
                    near_len += 1;
                }
            }
        }
        let mut index = 0usize;
        while index < self.chunk_len {
            let Some(chunk) = &self.chunks[index] else { break };
            let inside = chunk.to > from && chunk.from < to;
            let fading = near[..near_len].iter().any(|(a, b)| chunk.to > *a && chunk.from < *b);
            if !inside && !fading {
                if !self.retire_slot(index) {
                    break;
                }
            } else {
                index += 1;
            }
        }
        self.keep_later = (self.blend > 0.0).then_some((from, to));
    }

    fn retain_generation(&mut self) {
        let mut index = 0usize;
        while index < self.chunk_len {
            let stale = self.chunks[index].as_ref().is_some_and(|chunk| chunk.generation != self.play_generation);
            if stale {
                if !self.retire_slot(index) {
                    break;
                }
            } else {
                index += 1;
            }
        }
    }

    fn retire_slot(&mut self, index: usize) -> bool {
        if index >= self.chunk_len {
            return false;
        }
        let Some(chunk) = self.chunks[index].take() else { return false };
        for at in index..self.chunk_len - 1 {
            self.chunks[at] = self.chunks[at + 1].take();
        }
        self.chunks[self.chunk_len - 1] = None;
        self.chunk_len -= 1;
        self.last_chunk = None;
        self.retire_box(chunk)
    }

    fn retire_box(&mut self, chunk: Box<StemChunk>) -> bool {
        match self.retired.push(chunk) {
            Ok(()) => true,
            Err(PushError::Full(chunk)) => {
                std::mem::forget(chunk);
                self.fault.store(true, Ordering::Release);
                false
            }
        }
    }

    fn chunk_index_at(&self, at: usize) -> Option<usize> {
        if let Some(last) = self.last_chunk
            && last < self.chunk_len
            && self.chunks[last].as_ref().is_some_and(|chunk| chunk.from <= at && at < chunk.to)
        {
            return Some(last);
        }
        let mut index = 0usize;
        while index < self.chunk_len {
            let chunk = self.chunks[index].as_ref()?;
            if chunk.generation == self.play_generation && chunk.from <= at && at < chunk.to {
                return Some(index);
            }
            index += 1;
        }
        None
    }

    fn covered(&self, from: i64, to: i64) -> bool {
        if self.chunk_len == 0 || to < 0 {
            return false;
        }
        let mut at = from.max(0) as usize;
        for _ in 0..SLOTS + 1 {
            if at as i64 >= to {
                return true;
            }
            let Some(index) = self.chunk_index_at(at) else { return false };
            let Some(chunk) = self.chunks[index].as_ref() else { return false };
            at = chunk.to;
        }
        at as i64 >= to
    }

    fn sample(&self, channel: usize, at: i64) -> f32 {
        if at < 0 {
            return 0.0;
        }
        let Some(index) = self.chunk_index_at(at as usize) else { return 0.0 };
        let Some(chunk) = self.chunks[index].as_ref() else { return 0.0 };
        chunk.channel(channel).and_then(|data| data.get(at as usize - chunk.from)).copied().unwrap_or(0) as f32
    }

    fn read(&mut self, position: f64) {
        let i = position.floor() as i64;
        let t = (position - i as f64) as f32;
        if t == 0.0 {
            for channel in 0..StemChunk::CHANNELS {
                self.values[channel] = self.sample(channel, i);
            }
            return;
        }
        for channel in 0..StemChunk::CHANNELS {
            let y0 = self.sample(channel, i - 1);
            let y1 = self.sample(channel, i);
            let y2 = self.sample(channel, i + 1);
            let y3 = self.sample(channel, i + 2);
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            self.values[channel] = ((c3 * t + c2) * t + c1) * t + y1;
        }
    }

    fn own(&mut self, position: f64, gd: f32, gb: f32, go: f32, gv: f32, media: f32) -> (f32, f32) {
        self.read(position);
        let v = self.values;
        (
            (go * v[0] + (gd - go) * v[2] + (gb - go) * v[4] + (gv - go) * v[6]) * SCALE * media,
            (go * v[1] + (gd - go) * v[3] + (gb - go) * v[5] + (gv - go) * v[7]) * SCALE * media,
        )
    }
}

fn soft_limit(x: f32) -> f32 {
    let level = x.abs();
    if level <= LIMIT_KNEE {
        return x;
    }
    let room = 1.0 - LIMIT_KNEE;
    let held = LIMIT_KNEE + room * ((level - LIMIT_KNEE) / room).tanh();
    x.copysign(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(generation: u64, from: usize, len: usize, voice: i16) -> StemChunk {
        let mut data = vec![0i16; len * StemChunk::CHANNELS];
        for at in 0..len {
            // Original is all four stems summed. For this fixture the three read stems are zero and
            // the voice carries the whole signal, making karaoke/vocals arithmetic easy to inspect.
            data[at] = voice;
            data[6 * len + at] = voice;
            data[len + at] = voice;
            data[7 * len + at] = voice;
        }
        StemChunk::new(generation, from, from + len, data).expect("valid stem chunk")
    }

    fn processor(rate: u32) -> (Control, Processor) {
        Control::pair(rate)
    }

    fn run(processor: &mut Processor, frames: usize, input: f32) -> Vec<(f32, f32)> {
        processor.drain();
        processor.begin(frames);
        let mut out = Vec::new();
        for _ in 0..frames {
            let (mut left, mut right) = (input, input);
            processor.process(&mut left, &mut right);
            out.push((left, right));
        }
        out
    }

    #[test]
    fn unity_gain_is_bit_exact_even_with_coverage() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [1.0; 4] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 2048, 8192)));
        control.collect();
        let out = run(&mut processor, 256, 0.25);
        assert!(out.iter().all(|(left, right)| *left == 0.25 && *right == 0.25));
    }

    #[test]
    fn karaoke_removes_the_voice_after_the_fade_in() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [1.0, 1.0, 1.0, 0.0] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 4096, 8192)));
        control.collect();
        processor.drain();
        processor.position_event(PositionEvent { frame: 0, base: 0.0, scale: 1.0 });
        for _ in 0..5 {
            let _ = run(&mut processor, 512, 0.5);
        }
        let out = run(&mut processor, 512, 0.5);
        let last = out.last().copied().unwrap_or((0.0, 0.0));
        assert!(last.0.abs() < 0.02, "{last:?}");
    }

    #[test]
    fn vocals_only_replaces_dry_input_after_the_fade_in() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [0.0, 0.0, 0.0, 1.0] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 4096, 8192)));
        control.collect();
        processor.drain();
        processor.position_event(PositionEvent { frame: 0, base: 0.0, scale: 1.0 });
        let out = run(&mut processor, 512, 0.5);
        let last = out.last().copied().unwrap_or((0.0, 0.0));
        // 8192 int16 at ±2 full scale is exactly 0.500015; the dry input is 0.5.
        assert!((last.0 - 0.5).abs() < 0.002, "{last:?}");
    }

    #[test]
    fn uncovered_output_returns_to_dry() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [1.0, 1.0, 1.0, 0.0] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 256, 8192)));
        control.collect();
        processor.drain();
        processor.position_event(PositionEvent { frame: 0, base: 0.0, scale: 1.0 });
        let _ = run(&mut processor, 256, 0.5);
        let _ = run(&mut processor, 256, 0.5);
        let out = run(&mut processor, 256, 0.5);
        assert!(out.iter().last().is_some_and(|(left, _)| (*left - 0.5).abs() < 0.02), "{:?}", out.last());
    }

    #[test]
    fn non_unit_speed_bypasses_until_a_unit_position_event() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [1.0, 1.0, 1.0, 0.0] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 4096, 8192)));
        control.collect();
        processor.drain();
        processor.position_event(PositionEvent { frame: 0, base: 0.0, scale: 1.5 });
        let out = run(&mut processor, 256, 0.5);
        assert!(out.iter().all(|(left, _)| *left == 0.5));
    }

    #[test]
    fn boosted_gain_is_soft_limited() {
        let (mut control, mut processor) = processor(44_100);
        control.configure(StemMixerSettings { enabled: true, gains: [2.0, 2.0, 2.0, 2.0] }, 1.0);
        control.load(7);
        assert!(control.add_chunk(chunk(7, 0, 4096, 16_000)));
        control.collect();
        processor.drain();
        processor.position_event(PositionEvent { frame: 0, base: 0.0, scale: 1.0 });
        let out = run(&mut processor, 512, 0.0);
        assert!(out.iter().all(|(left, right)| left.abs() < 1.0 && right.abs() < 1.0), "{:?}", out.last());
    }
}
