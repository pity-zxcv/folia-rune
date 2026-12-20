use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::automix::LeadSkipper;
use crate::convert::Converter;
use crate::gain::{self, NormalizationMode};
use crate::shared::AtomicF64;
use crate::source::Source;

const LANE_BUFFER_SECONDS: f64 = 2.0;
const FULL_WAIT: Duration = Duration::from_millis(2);
const LOOP_OFF: u64 = u64::MAX;

#[derive(Default)]
pub struct LaneFlags {
    pub cancelled: Arc<AtomicBool>,
    pub waiting: Arc<AtomicBool>,
    pub preparing: Arc<AtomicBool>,
}

pub struct LaneShared {
    opened: AtomicBool,
    failed: AtomicBool,
    decoder_done: AtomicBool,
    duration: AtomicF64,
    source_rate: AtomicU32,
    first_position: AtomicF64,
    loop_start: AtomicU64,
    loop_end: AtomicU64,
}

impl LaneShared {
    fn new(_position: f64) -> Self {
        Self {
            opened: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            decoder_done: AtomicBool::new(false),
            duration: AtomicF64::default(),
            source_rate: AtomicU32::new(0),
            first_position: AtomicF64::default(),
            loop_start: AtomicU64::new(LOOP_OFF),
            loop_end: AtomicU64::new(LOOP_OFF),
        }
    }

    fn loop_region(&self) -> Option<(u64, u64)> {
        let start = self.loop_start.load(Ordering::Acquire);
        let end = self.loop_end.load(Ordering::Acquire);
        (start != LOOP_OFF && end != LOOP_OFF && end > start).then_some((start, end))
    }
}

pub struct Lane {
    pub shared: Arc<LaneShared>,
    consumer: Consumer<f32>,
    cancelled: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    capacity_frames: usize,
    replay_gain: Option<folia_core::ReplayGain>,
    gain: f32,
    gain_initialized: bool,
}

impl Lane {
    pub fn start(
        input: folia_core::AudioInput,
        position: f64,
        skip_leading_silence: bool,
        channels: usize,
        rate: u32,
        flags: LaneFlags,
        replay_gain: Option<folia_core::ReplayGain>,
    ) -> Self {
        Self::start_with_loop(input, position, skip_leading_silence, channels, rate, flags, replay_gain, None)
    }

    fn start_with_loop(
        input: folia_core::AudioInput,
        position: f64,
        skip_leading_silence: bool,
        channels: usize,
        rate: u32,
        flags: LaneFlags,
        replay_gain: Option<folia_core::ReplayGain>,
        loop_frames: Option<(u64, u64)>,
    ) -> Self {
        let capacity_frames = (f64::from(rate) * LANE_BUFFER_SECONDS) as usize;
        let capacity = capacity_frames * channels;
        let (producer, consumer) = RingBuffer::new(capacity);
        let shared = Arc::new(LaneShared::new(position));
        shared.first_position.store(position);
        if let Some((start, end)) = loop_frames {
            shared.loop_start.store(start, Ordering::Release);
            shared.loop_end.store(end, Ordering::Release);
        }
        let cancelled = flags.cancelled.clone();
        let worker =
            Worker { input, position, skip_leading_silence, channels, rate, producer, shared: shared.clone(), flags };
        let thread = std::thread::Builder::new()
            .name("folia-track-decoder".into())
            .spawn(move || {
                let shared = worker.shared.clone();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker.run())).is_err() {
                    tracing::error!("track decoder panicked");
                    shared.failed.store(true, Ordering::Release);
                    shared.decoder_done.store(true, Ordering::Release);
                }
            })
            .map_err(|err| {
                tracing::error!(error = &err as &dyn std::error::Error, "cannot start track decoder");
                err
            });
        let thread = match thread {
            Ok(thread) => Some(thread),
            Err(_) => {
                shared.failed.store(true, Ordering::Release);
                None
            }
        };
        Self { shared, consumer, cancelled, thread, capacity_frames, replay_gain, gain: 1.0, gain_initialized: false }
    }

    pub fn opened(&self) -> bool {
        self.shared.opened.load(Ordering::Acquire)
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn decoder_done(&self) -> bool {
        self.shared.decoder_done.load(Ordering::Acquire)
    }

    pub fn duration(&self) -> f64 {
        self.shared.duration.load()
    }

    pub fn source_rate(&self) -> u32 {
        self.shared.source_rate.load(Ordering::Acquire)
    }

    pub fn first_position(&self) -> f64 {
        self.shared.first_position.load()
    }

    pub fn capacity_frames(&self) -> usize {
        self.capacity_frames
    }

    pub fn available_frames(&self, channels: usize) -> usize {
        self.consumer.slots() / channels.max(1)
    }

    pub fn ended(&self, _channels: usize) -> bool {
        self.decoder_done() && self.consumer.slots() == 0
    }

    /// Sets the lane's loop in output-sample frames. The decoder thread enforces it while writing,
    /// so audio after the end is never prefetch-decoded into the lane's ring.
    pub fn set_loop(&self, loop_frames: Option<(u64, u64)>) {
        let (start, end) = loop_frames.unwrap_or((LOOP_OFF, LOOP_OFF));
        self.shared.loop_start.store(start, Ordering::Release);
        self.shared.loop_end.store(end, Ordering::Release);
    }

    pub fn read(&mut self, dst: &mut [f32], frames: usize, channels: usize) -> usize {
        let wanted = frames.saturating_mul(channels).min(dst.len());
        let mut take = wanted.min(self.consumer.slots());
        take -= take % channels.max(1);
        if take == 0 {
            return 0;
        }
        let Ok(chunk) = self.consumer.read_chunk(take) else { return 0 };
        let (first, second) = chunk.as_slices();
        dst[..first.len()].copy_from_slice(first);
        dst[first.len()..first.len() + second.len()].copy_from_slice(second);
        chunk.commit_all();
        take / channels
    }

    /// The lane's ReplayGain target, smoothed over 0.1 s when the mode changes
    /// — upstream's rampGain(audioContext, chain.replayGain, linear, 0.1).
    pub fn gain(&mut self, mode: NormalizationMode, rate: u32) -> f32 {
        let target = gain::target_gain(mode, self.replay_gain);
        if !self.gain_initialized {
            self.gain = target;
            self.gain_initialized = true;
            return self.gain;
        }
        let step = 1.0 / (0.1 * rate as f32).max(1.0);
        if self.gain < target {
            self.gain = (self.gain + step).min(target);
        } else if self.gain > target {
            self.gain = (self.gain - step).max(target);
        }
        self.gain
    }

    pub fn stop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

struct Worker {
    input: folia_core::AudioInput,
    position: f64,
    skip_leading_silence: bool,
    channels: usize,
    rate: u32,
    producer: Producer<f32>,
    shared: Arc<LaneShared>,
    flags: LaneFlags,
}

impl Worker {
    fn run(mut self) {
        let cancelled = self.flags.cancelled.clone();
        let open = |input: &folia_core::AudioInput, position: f64| {
            Source::with_status(input, cancelled.clone(), self.flags.waiting.clone()).and_then(|mut source| {
                let reached = if position > 0.0 { source.seek(position)? } else { 0.0 };
                Ok((source, reached))
            })
        };
        // Upstream's transcode fallback boundary: when symphonia cannot open the source at
        // all, ffmpeg re-encodes it to flac once and the open retries against the cache entry.
        let opened = match open(&self.input, self.position) {
            Ok(opened) => Ok(opened),
            Err(err) => match crate::transcode::fallback_input(&self.input) {
                Some(fallback) => {
                    tracing::info!("[TranscodeFallback] retrying decode against transcoded cache entry");
                    open(&fallback, self.position).map_err(|_| err)
                }
                None => Err(err),
            },
        };
        let (mut source, reached) = match opened {
            Ok(opened) if !cancelled.load(Ordering::Acquire) => opened,
            Err(err) if !cancelled.load(Ordering::Acquire) => {
                tracing::error!(error = &err as &dyn std::error::Error, "track decoder failed");
                self.shared.failed.store(true, Ordering::Release);
                self.flags.preparing.store(false, Ordering::Release);
                return;
            }
            _ => {
                self.flags.preparing.store(false, Ordering::Release);
                return;
            }
        };
        self.shared.duration.store(source.duration);
        self.shared.source_rate.store(source.sample_rate, Ordering::Release);
        self.shared.opened.store(true, Ordering::Release);
        let mut converter = Converter::new(self.channels, self.rate);
        let mut pending = Vec::new();
        let mut pending_from = 0usize;
        let mut skipper = self.skip_leading_silence.then(|| LeadSkipper::new(self.rate));
        let mut position_frames = (reached * f64::from(self.rate)).round().max(0.0) as u64;
        let mut write_position = position_frames;
        let mut loop_drop_seconds = 0.0;
        let mut loop_drop_frames: Option<u64> = None;
        let mut published_position = false;
        let mut input_done = false;
        loop {
            if cancelled.load(Ordering::Acquire) {
                break;
            }
            if let Some(drop_seconds) = rewind_for_loop(
                &mut source,
                &mut converter,
                &self.shared,
                &mut write_position,
                &mut pending,
                &mut pending_from,
                self.rate,
                &self.input,
                cancelled.clone(),
                self.flags.waiting.clone(),
            ) {
                loop_drop_seconds = drop_seconds;
                loop_drop_frames = None;
                continue;
            }
            if pending_from >= pending.len() {
                if input_done {
                    self.shared.decoder_done.store(true, Ordering::Release);
                    break;
                }
                pending.clear();
                pending_from = 0;
                match source.next_packet() {
                    Ok(Some(block)) => {
                        if block.rate != 0 {
                            self.shared.source_rate.store(block.rate, Ordering::Release);
                        }
                        let mut samples = block.samples;
                        if loop_drop_seconds > 0.0 || loop_drop_frames.is_some_and(|frames| frames > 0) {
                            if loop_drop_frames.is_none() {
                                let frames = (loop_drop_seconds * f64::from(block.rate)).round().max(0.0) as u64;
                                loop_drop_frames = Some(frames);
                                loop_drop_seconds = 0.0;
                            }
                            let available = (samples.len() / block.channels.max(1)) as u64;
                            let drop = loop_drop_frames.unwrap_or(0).min(available);
                            samples = &samples[drop as usize * block.channels..];
                            loop_drop_frames = Some(loop_drop_frames.unwrap_or(0).saturating_sub(drop));
                        }
                        if samples.is_empty() {
                            continue;
                        }
                        let block = crate::source::Block { samples, channels: block.channels, rate: block.rate };
                        if let Err(err) = converter.push(&block, &mut pending) {
                            tracing::error!(error = &err as &dyn std::error::Error, "track conversion failed");
                            self.shared.failed.store(true, Ordering::Release);
                            break;
                        }
                    }
                    Ok(None) => {
                        if let Err(err) = converter.finish(&mut pending) {
                            tracing::error!(error = &err as &dyn std::error::Error, "track conversion failed");
                            self.shared.failed.store(true, Ordering::Release);
                            break;
                        }
                        input_done = true;
                    }
                    Err(err) => {
                        if !cancelled.load(Ordering::Acquire) {
                            tracing::error!(error = &err as &dyn std::error::Error, "track decoding failed");
                            self.shared.failed.store(true, Ordering::Release);
                        }
                        break;
                    }
                }
                if let Some(skipper) = &mut skipper {
                    let dropped = skipper.drop_samples(&pending, self.channels);
                    if dropped > 0 {
                        position_frames += (dropped / self.channels) as u64;
                        write_position += (dropped / self.channels) as u64;
                        pending_from = dropped;
                    }
                }
                if pending_from >= pending.len() {
                    continue;
                }
            }
            if !published_position {
                self.shared.first_position.store(position_frames as f64 / f64::from(self.rate));
                published_position = true;
            }
            let rest = &pending[pending_from..];
            let mut count = rest.len().min(self.producer.slots());
            count -= count % self.channels.max(1);
            if let Some((_, end)) = self.shared.loop_region()
                && write_position < end
            {
                let before_end = (end - write_position) as usize;
                count = count.min(before_end * self.channels);
            }
            if count == 0 {
                std::thread::sleep(FULL_WAIT);
                continue;
            }
            if let Ok(chunk) = self.producer.write_chunk_uninit(count) {
                let written = chunk.fill_from_iter(rest.iter().copied());
                pending_from += written;
                write_position += (written / self.channels) as u64;
                if written > 0 {
                    self.flags.preparing.store(false, Ordering::Release);
                }
            }
        }
        self.flags.preparing.store(false, Ordering::Release);
    }
}

/// Rewinds the source at a loop boundary and returns how much decoded audio must be trimmed.
/// Format readers commonly seek to an earlier packet boundary; trimming that pre-roll makes the
/// loop start sample-exact instead of audible only approximately at A.
fn rewind_for_loop(
    source: &mut Source,
    converter: &mut Converter,
    shared: &LaneShared,
    write_position: &mut u64,
    pending: &mut Vec<f32>,
    pending_from: &mut usize,
    rate: u32,
    input: &folia_core::AudioInput,
    cancelled: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
) -> Option<f64> {
    let (start, end) = shared.loop_region()?;
    if *write_position < end {
        return None;
    }
    let target = start as f64 / f64::from(rate);
    match source.seek(target) {
        Ok(reached) => {
            converter.reset();
            pending.clear();
            *pending_from = 0;
            *write_position = start;
            Some((target - reached).max(0.0))
        }
        Err(err) => {
            // Progressive FLAC input is deliberately reported as forward-only while it is
            // incomplete, because its binary search would otherwise block in an uncached middle.
            // That makes a backward loop rewind impossible for the demuxer even though A itself is
            // already cached. Reopening starts at zero, so the same linear scan only crosses bytes
            // playback has already downloaded; other formats take their normal seek first.
            if let Some((fresh, reached)) = reopen_for_loop(input, cancelled, waiting, target) {
                *source = fresh;
                converter.reset();
                pending.clear();
                *pending_from = 0;
                *write_position = start;
                return Some((target - reached).max(0.0));
            }
            tracing::warn!(error = &err as &dyn std::error::Error, "loop rewind failed");
            shared.loop_start.store(LOOP_OFF, Ordering::Release);
            shared.loop_end.store(LOOP_OFF, Ordering::Release);
            shared.failed.store(true, Ordering::Release);
            None
        }
    }
}

fn reopen_for_loop(
    input: &folia_core::AudioInput,
    cancelled: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
    target: f64,
) -> Option<(Source, f64)> {
    let mut fresh = Source::with_status(input, cancelled, waiting).ok()?;
    let reached = fresh.seek(target).ok()?;
    Some((fresh, reached))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Instant;

    fn write_ramp_wav(path: &std::path::Path, rate: u32, frames: usize) -> Vec<f32> {
        let data_len = (frames * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 2).to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        let mut expected = Vec::with_capacity(frames);
        for frame in 0..frames {
            let value = (frame as f32 / frames as f32) * 0.8 - 0.4;
            let pcm = (value * 32_000.0).round() as i16;
            bytes.extend_from_slice(&pcm.to_le_bytes());
            expected.push(f32::from(pcm) / 32_768.0);
        }
        fs::write(path, bytes).unwrap();
        expected
    }

    #[test]
    fn looped_lane_concatenates_a_after_b_without_a_gap() {
        let rate = 8_000u32;
        let frames = rate as usize;
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        let unique = format!("folia-lane-loop-{}-{nanos}", std::process::id());
        let dir = std::env::temp_dir().join(unique);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ramp.wav");
        let input = write_ramp_wav(&path, rate, frames);
        let start = 1_600u64;
        let end = 4_000u64;
        let mut lane = Lane::start_with_loop(
            path.clone().into(),
            0.0,
            false,
            1,
            rate,
            LaneFlags::default(),
            None,
            Some((start, end)),
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while lane.available_frames(1) < 5_000 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(lane.available_frames(1) >= 5_000, "lane did not fill its loop");
        let mut out = vec![0.0; 5_000];
        let got = lane.read(&mut out, 5_000, 1);
        lane.stop();
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
        assert_eq!(got, 5_000);
        let mut expected = input[..end as usize].to_vec();
        expected.extend_from_slice(&input[start as usize..start as usize + 1_000]);
        let first = out.iter().zip(expected.iter()).position(|(got, want)| (got - want).abs() >= 0.0002);
        if let Some(first) = first {
            let before = first.saturating_sub(3);
            let got: Vec<f32> = out[before..(first + 4).min(out.len())].to_vec();
            let want: Vec<f32> = expected[before..(first + 4).min(expected.len())].to_vec();
            panic!("first mismatch at {first}: got {got:?}, want {want:?}");
        }
    }
}
