// The stem mixer's incremental separation scheduler: one background thread decodes the playing track
// at 44.1 kHz, walks the shared htdemucs segment grid from just behind the playhead, and emits the
// original/drums/bass/vocals Int16 chunks the player's realtime mixer consumes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use folia_core::{AudioInput, StemChunk, StemSource};

use crate::audio::AudioReader;
use crate::gpu::Gpu;
use crate::htdemucs::{Htdemucs, Stems};
use crate::models::{ModelKind, Weights};
use crate::stem_range::{STEM_SEGMENT, STEM_STRIDE, segment_window, to_int16, weight_at};
use crate::{AnalysisError, stem_range};

const STEM_RATE: usize = 44_100;
/// Separation may run this far ahead of the playhead before the pass holds.
pub const AHEAD: usize = 30 * STEM_RATE;
/// The controller keeps chunks this far behind the playhead.
pub const BEHIND: usize = 15 * STEM_RATE;
/// The controller keeps chunks this far ahead of the playhead.
pub const KEEP_AHEAD: usize = 40 * STEM_RATE;
/// A jump further than this beyond the running pass restarts it instead of waiting.
pub const JUMP_AHEAD: usize = 10 * STEM_RATE;
/// Longest separable track, as upstream: the whole decode stays in memory while mixing.
pub const MAX_SECONDS: usize = stem_range::STEM_MIXER_MAX_SECONDS;
const HELD_POLL: Duration = Duration::from_millis(200);
const DECODE_FRAMES: usize = STEM_RATE / 2;
const MODEL_IDLE_RELEASE: Duration = Duration::from_secs(30);

pub enum Command {
    /// Starts or restarts a pass over `input` from sample `from` (44.1 kHz). Same key reuses the decode.
    Start {
        generation: u64,
        key: String,
        input: AudioInput,
        from: usize,
    },
    /// Separates one automix head/tail window for `key` and answers on `reply`. Window jobs run on
    /// the same thread and model as the mixer passes — one htdemucs execution path, as upstream —
    /// and interrupt a running pass at the next segment edge, because a transition's deadline is
    /// harder than a mix chunk's.
    Window {
        key: String,
        input: AudioInput,
        role: folia_core::StemWindowRole,
        reply: tokio::sync::oneshot::Sender<Option<folia_core::StemWindow>>,
    },
    /// Invalidates the running pass without starting another (track change, disable).
    Invalidate,
    Stop,
}

#[derive(Debug)]
pub enum Event {
    /// One contiguous mixed interval, channels ordered as `StemChunk` documents.
    Chunk { generation: u64, chunk: StemChunk },
    /// The pass ended; `reached == total` means it separated through the end of the track.
    PassEnd { generation: u64, reached: usize, total: usize },
    /// Longer than the 20 minute mixer cap; never separated.
    TooLong { generation: u64 },
    /// The GPU or model is unavailable on this device; retrying is pointless this session.
    Unavailable,
    /// Decode or inference failed; the controller may retry later or after a seek.
    Failed { generation: u64 },
}

/// Owns the scheduler thread. The playhead atomic is written by the controller at tick rate and read
/// by the pass between segments for held decisions; it never blocks either side. Cloning shares the
/// one thread — the mixer's controller and the automix window preparer both talk to it — and the
/// thread is asked to stop only when the last clone drops.
#[derive(Clone)]
pub struct StemScheduler {
    inner: Arc<SchedulerInner>,
}

pub struct SchedulerInner {
    sender: mpsc::Sender<Command>,
    playhead: Arc<AtomicU64>,
}

impl StemScheduler {
    pub fn spawn(models: PathBuf) -> Result<(Self, mpsc::Receiver<Event>), AnalysisError> {
        let (sender, commands) = mpsc::channel();
        let (events, receiver) = mpsc::channel();
        let playhead = Arc::new(AtomicU64::new(0));
        let thread_playhead = playhead.clone();
        std::thread::Builder::new().name("folia-stem-mixer".to_owned()).spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::error!(error = &error as &dyn std::error::Error, "stem mixer runtime failed");
                    return;
                }
            };
            let mut thread = Thread { models, gpu: None, model: None, decode: None };
            thread.run(runtime, commands, events, thread_playhead);
        })?;
        Ok((Self { inner: Arc::new(SchedulerInner { sender, playhead }) }, receiver))
    }

    pub fn send(&self, command: Command) -> bool {
        self.inner.sender.send(command).is_ok()
    }

    /// The current playhead in 44.1 kHz samples; negative or non-finite values mean unknown.
    pub fn set_playhead(&self, samples: f64) {
        self.inner.playhead.store(samples.max(0.0).to_bits(), Ordering::Release);
    }
}

impl Drop for SchedulerInner {
    fn drop(&mut self) {
        if self.sender.send(Command::Stop).is_err() {
            tracing::debug!("stem mixer scheduler already stopped");
        }
    }
}

struct Thread {
    models: PathBuf,
    gpu: Option<Gpu>,
    model: Option<(Htdemucs, Instant)>,
    /// The decoded PCM of the current key, kept while the mixer works on one track.
    decode: Option<Arc<Decode>>,
}

struct Decode {
    key: String,
    left: Vec<f32>,
    right: Vec<f32>,
}

enum PassFlow {
    /// The pass finished or failed; the event is already sent.
    Ended,
    /// A newer command arrived; the outer loop handles it.
    Interrupted(Command),
}

impl Thread {
    fn run(
        &mut self,
        runtime: tokio::runtime::Runtime,
        commands: mpsc::Receiver<Command>,
        events: mpsc::Sender<Event>,
        playhead: Arc<AtomicU64>,
    ) {
        // Idle waits carry the model release deadline, as upstream's 30 second trim does.
        fn wait(commands: &mpsc::Receiver<Command>) -> Option<Command> {
            match commands.recv_timeout(MODEL_IDLE_RELEASE) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => Some(Command::Stop),
            }
        }
        let mut command = match wait(&commands) {
            Some(command) => command,
            None => return,
        };
        loop {
            match command {
                Command::Stop => return,
                Command::Window { key, input, role, reply } => {
                    let window = runtime.block_on(self.window_job(&key, &input, role));
                    if reply.send(window).is_err() {
                        tracing::debug!("stem window caller is gone");
                    }
                    command = match wait(&commands) {
                        Some(command) => command,
                        None => return,
                    };
                }
                Command::Invalidate => {
                    self.trim();
                    command = match wait(&commands) {
                        Some(command) => command,
                        None => return,
                    };
                }
                Command::Start { generation, key, input, from } => {
                    let flow = runtime.block_on(self.pass(generation, key, input, from, &commands, &events, &playhead));
                    command = match flow {
                        PassFlow::Interrupted(next) => next,
                        PassFlow::Ended => loop {
                            match wait(&commands) {
                                Some(next) => break next,
                                None => {
                                    self.trim();
                                    if self.model.is_none() {
                                        // Fully released: park without a timeout until work arrives.
                                        match commands.recv() {
                                            Ok(next) => break next,
                                            Err(_) => return,
                                        }
                                    }
                                }
                            }
                        },
                    };
                }
            }
        }
    }

    fn trim(&mut self) {
        if self.model.as_ref().is_some_and(|(_, used)| used.elapsed() >= MODEL_IDLE_RELEASE) {
            tracing::info!("stem mixer model released after idle");
            self.model = None;
            self.gpu = None;
        }
    }

    async fn ensure_model(&mut self) -> Result<(), AnalysisError> {
        if self.model.is_some() {
            return Ok(());
        }
        let weights = Weights::load(&self.models.join(ModelKind::Htdemucs.file()), ModelKind::Htdemucs)?;
        if self.gpu.is_none() {
            self.gpu = Some(Gpu::from_runtime(&self.models.with_file_name("analysis")).await?);
        }
        let Some(gpu) = &self.gpu else {
            return Err(AnalysisError::Gpu("stem mixer device was released".to_owned()));
        };
        let model = Htdemucs::new_with_sources(gpu, &weights, &StemSource::ALL).await?;
        tracing::info!(bytes = model.allocated_bytes(), "stem mixer htdemucs ready");
        self.model = Some((model, Instant::now()));
        Ok(())
    }

    /// Separates one automix window. The full decode is cut down to the grid-aligned span covering
    /// the window and dropped BEFORE inference, exactly as upstream's cutWindow: a whole track is a
    /// hundred megabytes the renderer would otherwise sit on across the model's own peak.
    async fn window_job(
        &mut self,
        key: &str,
        input: &AudioInput,
        role: folia_core::StemWindowRole,
    ) -> Option<folia_core::StemWindow> {
        if let Err(error) = self.ensure_model().await {
            tracing::warn!(error = &error as &dyn std::error::Error, "stem window model unavailable");
            return None;
        }
        let (left, right) = match decode_track(input) {
            Ok(decode) => decode,
            Err(error) => {
                tracing::warn!(error = &error as &dyn std::error::Error, key, "stem window decode failed");
                return None;
            }
        };
        let total = left.len();
        if total == 0 || right.len() != total {
            return None;
        }
        let (start, length) = crate::stem_window::window_extent(total, role);
        if length == 0 {
            return None;
        }
        // The span's first sample is a grid segment start, so the span treated as a mini-track
        // reproduces the absolute grid exactly.
        let (span_start, span_end) = stem_range::range_span(total, start, start + length);
        let span_left: Vec<f32> = left[span_start..span_end].to_vec();
        let span_right: Vec<f32> = right[span_start..span_end].to_vec();
        drop(left);
        drop(right);
        let rel_from = start - span_start;
        let rel_to = rel_from + length;
        let (model, used) = self.model.as_mut()?;
        let stems = crate::stem_window::separate_range(
            &span_left,
            &span_right,
            rel_from,
            rel_to,
            crate::stem_window::model_runner(model),
        )?;
        *used = Instant::now();
        drop(span_left);
        drop(span_right);
        let vocal_end =
            if role == folia_core::StemWindowRole::Tail { crate::stem_window::measure_vocal_end(&stems) } else { None };
        let from = start as f64 / STEM_RATE as f64;
        tracing::info!(key, role = role.as_str(), seconds = length as f64 / STEM_RATE as f64, "stem window separated");
        Some(crate::stem_window::quantize_window(&stems, from, role, vocal_end))
    }

    /// One pass over a track: decode once per key, then separate segment by segment emitting chunks.
    /// Between segments it answers newer commands and holds when far enough ahead of the playhead.
    #[allow(clippy::too_many_arguments)]
    async fn pass(
        &mut self,
        generation: u64,
        key: String,
        input: AudioInput,
        from: usize,
        commands: &mpsc::Receiver<Command>,
        events: &mpsc::Sender<Event>,
        playhead: &Arc<AtomicU64>,
    ) -> PassFlow {
        if let Err(error) = self.ensure_model().await {
            tracing::warn!(error = &error as &dyn std::error::Error, "stem mixer model unavailable");
            send(events, Event::Unavailable);
            return PassFlow::Ended;
        }
        // The decode cache is per key: restarting inside one track (seeks) does not decode again.
        if self.decode.as_ref().is_none_or(|decode| decode.key != key) {
            self.decode = None;
            match decode_track(&input) {
                Ok((left, right)) => {
                    if left.len() > MAX_SECONDS * STEM_RATE {
                        send(events, Event::TooLong { generation });
                        return PassFlow::Ended;
                    }
                    self.decode = Some(Arc::new(Decode { key: key.clone(), left, right }));
                }
                Err(error) => {
                    tracing::warn!(error = &error as &dyn std::error::Error, "stem mixer decode failed");
                    send(events, Event::Failed { generation });
                    return PassFlow::Ended;
                }
            }
        }
        let Some(decode) = self.decode.clone() else { return PassFlow::Ended };
        let total = decode.left.len();
        if total == 0 {
            send(events, Event::Failed { generation });
            return PassFlow::Ended;
        }
        let Some((model, used)) = self.model.as_mut() else { return PassFlow::Ended };
        let flow = run_pass(model, &decode, generation, from, total, commands, events, playhead);
        *used = Instant::now();
        flow
    }
}

fn send(events: &mpsc::Sender<Event>, event: Event) {
    if events.send(event).is_err() {
        tracing::debug!("stem mixer controller is gone");
    }
}

/// Decodes the whole track at 44.1 kHz stereo, as upstream decodes the byte buffer before mixing.
/// Online progressive inputs pace with their download inside the reader; the decode is cached per
/// key so seeks never pay it twice.
fn decode_track(input: &AudioInput) -> Result<(Vec<f32>, Vec<f32>), AnalysisError> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut reader = AudioReader::open(input, STEM_RATE as u32, cancelled)?;
    let mut left = Vec::new();
    let mut right = Vec::new();
    loop {
        let before = left.len();
        reader.read(DECODE_FRAMES, &mut left, &mut right)?;
        if left.len() == before {
            break;
        }
    }
    Ok((left, right))
}

/// The overlap-add state of one lockstep reader group: three stems, two channels each, all sharing
/// the same base/divided positions because every reader of the mixer moves together.
struct Pass {
    windows: [[Vec<f32>; 2]; 3],
    base: usize,
    divided: usize,
    reached: usize,
}

impl Pass {
    fn new(total: usize, from_segment: usize) -> Self {
        let base = from_segment * STEM_STRIDE;
        let divided = stem_range::whole_from(total, from_segment);
        Self {
            windows: std::array::from_fn(|_| [vec![0.0; STEM_SEGMENT], vec![0.0; STEM_SEGMENT]]),
            base,
            divided,
            reached: divided,
        }
    }

    /// Lays segment `index`'s stems into the windows, divides what is final, and returns the chunk
    /// range `[begin, final)` now whole, following upstream `layInto` exactly.
    fn lay(
        &mut self,
        stems: &Stems,
        index: usize,
        n: usize,
        total: usize,
        window: &[f32],
        starts: &[usize],
    ) -> (usize, usize) {
        let start = starts[index];
        debug_assert_eq!(start, self.base, "mixer readers move in lockstep, one segment at a time");
        for (stem_index, source) in [StemSource::Drums, StemSource::Bass, StemSource::Vocals].into_iter().enumerate() {
            let Some((left, right)) = stems.stereo(source) else { continue };
            for (channel, samples) in [left, right].into_iter().enumerate() {
                let window_samples = &mut self.windows[stem_index][channel];
                for (at, value) in samples.iter().take(n).enumerate() {
                    window_samples[start - self.base + at] += value * window[at];
                }
            }
        }
        if self.divided > start {
            let wipe = (self.divided - self.base).min(STEM_SEGMENT);
            for channels in &mut self.windows {
                for samples in channels {
                    samples[..wipe].fill(0.0);
                }
            }
        }
        let final_at = if index + 1 < starts.len() { starts[index + 1] } else { total };
        for at in self.divided.max(start)..final_at {
            let weight = weight_at(at, index, starts, window).max(1e-8);
            let slot = at - self.base;
            for channels in &mut self.windows {
                for samples in channels {
                    samples[slot] /= weight;
                }
            }
        }
        self.divided = self.divided.max(final_at);
        let begin = self.reached.max(self.base);
        (begin, final_at)
    }

    /// Moves the windows on to `keep`: everything before it is let go.
    fn shift(&mut self, keep: usize) {
        let by = keep.saturating_sub(self.base);
        if by == 0 {
            return;
        }
        for channels in &mut self.windows {
            for samples in channels {
                if by >= samples.len() {
                    samples.fill(0.0);
                } else {
                    samples.copy_within(by.., 0);
                    let len = samples.len();
                    samples[len - by..].fill(0.0);
                }
            }
        }
        self.base = keep;
    }

    /// Reads one stem channel at an absolute sample; positions let go or not yet laid are zero.
    fn at(&self, stem: usize, channel: usize, at: usize) -> f32 {
        if at < self.base {
            return 0.0;
        }
        self.windows[stem][channel].get(at - self.base).copied().unwrap_or(0.0)
    }
}

/// Runs the segment loop of one pass. Inference is cancellable only at segment edges, exactly as
/// upstream; a newer command or a channel close interrupts between two segments.
#[allow(clippy::too_many_arguments)]
fn run_pass(
    model: &mut Htdemucs,
    decode: &Decode,
    generation: u64,
    from: usize,
    total: usize,
    commands: &mpsc::Receiver<Command>,
    events: &mpsc::Sender<Event>,
    playhead: &Arc<AtomicU64>,
) -> PassFlow {
    let starts = stem_range::segment_starts(total);
    let window = segment_window();
    let first = stem_range::segment_whole_at(total, from);
    let mut pass = Pass::new(total, first);
    let mut index = first;
    let mut in_left = vec![0.0f32; STEM_SEGMENT];
    let mut in_right = vec![0.0f32; STEM_SEGMENT];
    let never_cancelled = AtomicBool::new(false);
    while index < starts.len() {
        // Newer control wins between any two segments, exactly as upstream stops at segment edges.
        match commands.try_recv() {
            Ok(command) => return PassFlow::Interrupted(command),
            Err(mpsc::TryRecvError::Disconnected) => return PassFlow::Ended,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        // Held: far enough ahead of the playhead. Poll cheaply until playback catches up.
        let head = f64::from_bits(playhead.load(Ordering::Acquire));
        if head > 0.0 && pass.reached as f64 > head + AHEAD as f64 {
            std::thread::sleep(HELD_POLL);
            continue;
        }
        let start = starts[index];
        let n = STEM_SEGMENT.min(total - start);
        in_left.fill(0.0);
        in_right.fill(0.0);
        in_left[..n].copy_from_slice(&decode.left[start..start + n]);
        in_right[..n].copy_from_slice(&decode.right[start..start + n]);
        let stems = match model.run(&in_left, &in_right, &never_cancelled) {
            Ok(stems) => stems,
            Err(error) => {
                tracing::warn!(error = &error as &dyn std::error::Error, "stem segment inference failed");
                send(events, Event::Failed { generation });
                return PassFlow::Ended;
            }
        };
        let (begin, final_at) = pass.lay(&stems, index, n, total, &window, &starts);
        if final_at > begin
            && let Some(chunk) = pack(generation, decode, &pass, begin, final_at)
        {
            send(events, Event::Chunk { generation, chunk });
            pass.reached = final_at;
        }
        pass.shift(final_at);
        index += 1;
    }
    send(events, Event::PassEnd { generation, reached: pass.reached, total });
    PassFlow::Ended
}

/// Packs one finalized interval in the worklet's channel order: original L/R, drums L/R, bass L/R,
/// vocals L/R. `other` stays derived in the render path.
fn pack(generation: u64, decode: &Decode, pass: &Pass, from: usize, to: usize) -> Option<StemChunk> {
    if to <= from || to > decode.left.len() {
        return None;
    }
    let len = to - from;
    let mut data = Vec::with_capacity(StemChunk::CHANNELS * len);
    data.extend(to_int16(&decode.left, from, to));
    data.extend(to_int16(&decode.right, from, to));
    for stem in 0..3 {
        for channel in 0..2 {
            let samples: Vec<f32> = (from..to).map(|at| pass.at(stem, channel, at)).collect();
            data.extend(to_int16(&samples, 0, len));
        }
    }
    StemChunk::new(generation, from, to, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stem_range::STEM_OVERLAP;

    #[test]
    fn weight_matches_accumulated_contributions() {
        // weight_at must equal the sum of window contributions of every covering segment, or the
        // divided output would carry residual gain modulation across the grid.
        let total = STEM_STRIDE * 4 + STEM_OVERLAP;
        let starts = stem_range::segment_starts(total);
        let window = segment_window();
        let mut weights = vec![0.0f32; total];
        for start in starts.iter().copied() {
            let n = STEM_SEGMENT.min(total - start);
            for at in 0..n {
                weights[start + at] += window[at];
            }
        }
        for (index, start) in starts.iter().copied().enumerate() {
            let final_at = if index + 1 < starts.len() { starts[index + 1] } else { total };
            for at in start..final_at {
                let moving = weight_at(at, index, &starts, &window);
                assert!((moving - weights[at]).abs() < 1e-4, "at {at}: {moving} vs {}", weights[at]);
            }
        }
    }

    #[test]
    fn pass_shift_drops_finalized_samples() {
        let total = STEM_STRIDE * 3;
        let mut pass = Pass::new(total, 0);
        pass.windows[0][0][0] = 1.0;
        pass.windows[0][0][STEM_STRIDE] = 2.0;
        pass.shift(STEM_STRIDE);
        assert_eq!(pass.base, STEM_STRIDE);
        assert_eq!(pass.at(0, 0, STEM_STRIDE), 2.0);
        assert_eq!(pass.at(0, 0, 0), 0.0);
    }

    /// The command flow end to end without a GPU: a missing model directory must surface the
    /// unavailable event rather than panic or hang, and the thread must stop cleanly after.
    #[test]
    fn missing_model_reports_unavailable() {
        let directory = std::env::temp_dir().join("folia-stem-mixer-test-no-models");
        let (scheduler, events) = StemScheduler::spawn(directory).expect("scheduler spawns");
        let input = AudioInput::from(std::path::PathBuf::from("no-such-file.flac"));
        assert!(scheduler.send(Command::Start { generation: 1, key: "key".to_owned(), input, from: 0 }));
        let event = events.recv_timeout(Duration::from_secs(15)).expect("unavailable event");
        assert!(matches!(event, Event::Unavailable), "got {event:?}");
        drop(scheduler);
    }

    #[test]
    fn whole_from_uses_segment_before() {
        assert_eq!(stem_range::whole_from(STEM_STRIDE * 4, 0), 0);
        assert_eq!(stem_range::whole_from(STEM_STRIDE * 4, 1), STEM_SEGMENT);
        assert_eq!(stem_range::whole_from(STEM_STRIDE + 100, 1), STEM_STRIDE + 100);
    }

    /// The moving-window pass over synthetic constant stems must reproduce the whole-track
    /// overlap-add reference sample for sample, chunk boundaries included.
    #[test]
    fn moving_windows_match_whole_track_overlap_add() {
        let total = STEM_STRIDE * 3 + STEM_OVERLAP / 2;
        let starts = stem_range::segment_starts(total);
        let window = segment_window();
        // Deterministic per-segment pseudo-content, distinct per stem and channel.
        let content = |index: usize, stem: usize, channel: usize, at: usize| {
            let value = (index * 89 + stem * 37 + channel * 11 + at % 613) as f32;
            (value / 613.0 - 0.5) * 0.25
        };
        // Whole-track reference for one stem channel, divided with the same weights.
        let mut reference = vec![0.0f32; total];
        let mut weights = vec![0.0f32; total];
        for (index, start) in starts.iter().copied().enumerate() {
            let n = STEM_SEGMENT.min(total - start);
            for at in 0..n {
                reference[start + at] += content(index, 0, 0, at) * window[at];
                weights[start + at] += window[at];
            }
        }
        // The reference region excludes the warm-up prefix of segment 0 and the positions a moving
        // pass would have zeroed at its own start, which for a pass from segment 0 is nothing.
        for at in 0..total {
            reference[at] /= weights[at].max(1e-8);
        }
        // Drive the real Pass with synthetic Stems values through the same lay/shift sequence.
        let mut pass = Pass::new(total, 0);
        let mut emitted: Vec<(usize, usize, Vec<f32>)> = Vec::new();
        for (index, start) in starts.iter().copied().enumerate() {
            let n = STEM_SEGMENT.min(total - start);
            // Fake the stereo() lookups by laying manually: replicate lay()'s contribution loop with
            // the synthetic content, then reuse the real division/shift through a minimal shim.
            // Instead of duplicating division logic, call the real lay() through a synthetic Stems.
            let mut samples = vec![0.0f32; 8 * STEM_SEGMENT];
            for (stem_index, offset) in [(0usize, 0usize), (1, 2), (2, 6)].into_iter() {
                // Layout: sources ordered Drums,Bass,Other,Vocals → stem blocks at source-index*2*SEGMENT.
                let base = offset * STEM_SEGMENT;
                for at in 0..STEM_SEGMENT {
                    samples[base + at] = content(index, stem_index, 0, at);
                    samples[base + STEM_SEGMENT + at] = content(index, stem_index, 1, at);
                }
            }
            let stems = Stems::from_parts(samples, StemSource::ALL.to_vec());
            let (begin, final_at) = pass.lay(&stems, index, n, total, &window, &starts);
            if final_at > begin {
                let data: Vec<f32> = (begin..final_at).map(|at| pass.at(0, 0, at)).collect();
                emitted.push((begin, final_at, data));
            }
            pass.shift(final_at);
        }
        // Chunks must be contiguous and cover [whole_from(0), total).
        let mut cursor = 0usize;
        let mut flat = vec![0.0f32; total];
        for (begin, end, data) in &emitted {
            assert_eq!(*begin, cursor.max(*begin), "chunks must not overlap");
            for (slot, value) in data.iter().enumerate() {
                flat[begin + slot] = *value;
            }
            cursor = *end;
        }
        assert_eq!(cursor, total, "pass must reach the end of the track");
        // The whole region after the first segment's warm-up must match the reference closely.
        // Upstream zeroes the positions before `divided`; compare only where both are meaningful.
        let first_whole = stem_range::whole_from(total, 0);
        for at in first_whole..total {
            let difference = (flat[at] - reference[at]).abs();
            assert!(difference < 2e-3, "at {at}: pass {} vs reference {}", flat[at], reference[at]);
        }
    }
}
