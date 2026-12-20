// Sample-accurate automix transition rendering on the decoder thread.

use folia_core::BandShape;

use crate::automix::chooser::KeyRelation;
use crate::automix::chooser::{StyledBlend, TransitionStyle};
use crate::automix::curves::{
    THROW_FEEDBACK, THROW_OPEN_SEC, THROW_SEND, TONE_MID_HZ, TONE_RESET_SEC, build_band_curves, build_crossfade_curves,
    trim_for_balance,
};
use crate::automix::planner::TransitionPlan;
use crate::automix::soft_limit::soft_limit;
use crate::automix::stem_voice::StemVoices;
use crate::equalizer::{Biquad, Coefficients};
use crate::gain::NormalizationMode;
use crate::lane::Lane;
use crate::stretch::TimeStretch;

const CURVE_POINTS: usize = 64; // upstream default: both buildCrossfadeCurves and buildBandCurves run at 64 points
const BLOCK_FRAMES: usize = 32;
const ECHO_TAIL_SEC: f64 = 2.0;

fn db_gain(db: f64) -> f32 {
    10f32.powf((db / 20.0) as f32)
}

fn sample_curve(curve: &[f32], progress: f64) -> f32 {
    if curve.is_empty() {
        return 1.0;
    }
    if curve.len() == 1 {
        return curve[0];
    }
    let at = progress.clamp(0.0, 1.0) * (curve.len() - 1) as f64;
    let index = at.floor() as usize;
    let frac = (at - index as f64) as f32;
    let a = curve[index];
    let b = curve[(index + 1).min(curve.len() - 1)];
    a + (b - a) * frac
}

/// The three-filter tone chain of one deck, with block-wise coefficient interpolation.
struct ToneStack {
    low: Vec<Biquad>,
    mid: Vec<Biquad>,
    high: Vec<Biquad>,
    db: [f32; 3],
    rate: f32,
}

impl ToneStack {
    fn new(rate: u32, channels: usize) -> Self {
        let make = || (0..channels).map(|_| Biquad::default()).collect();
        Self { low: make(), mid: make(), high: make(), db: [0.0; 3], rate: rate as f32 }
    }

    fn set_db(&mut self, db: [f32; 3], ramp_frames: usize) {
        if db == self.db {
            return;
        }
        self.db = db;
        for channel in 0..self.low.len() {
            self.low[channel]
                .ramp_to(Coefficients::new(BandShape::LowShelf, 250.0, 0.8, db[0], self.rate), ramp_frames);
            self.mid[channel]
                .ramp_to(Coefficients::new(BandShape::Peaking, TONE_MID_HZ as f32, 0.8, db[1], self.rate), ramp_frames);
            self.high[channel]
                .ramp_to(Coefficients::new(BandShape::HighShelf, 4000.0, 0.8, db[2], self.rate), ramp_frames);
        }
    }

    fn process(&mut self, channel: usize, sample: f32) -> f32 {
        let Some(low) = self.low.get_mut(channel) else { return sample };
        let sample = low.process(sample);
        let Some(mid) = self.mid.get_mut(channel) else { return sample };
        let sample = mid.process(sample);
        let Some(high) = self.high.get_mut(channel) else { return sample };
        high.process(sample)
    }
}

/// Feedback delay used by the echo throw. It keeps ringing after the outgoing lane is gone.
struct EchoThrow {
    lines: Vec<Vec<f32>>,
    index: usize,
    repeat_frames: usize,
    open_frame: u64,
    peak_frame: u64,
    close_frame: u64,
}

impl EchoThrow {
    fn new(rate: u32, channels: usize, period_sec: Option<f64>, handoff_frames: u64) -> Self {
        let repeat = period_sec.map_or(0.25, |period| (period / 2.0).clamp(0.08, 1.0));
        let repeat_frames = (repeat * f64::from(rate)).round().max(1.0) as usize;
        let open_frame = handoff_frames.saturating_sub((THROW_OPEN_SEC * f64::from(rate)).round() as u64);
        let peak_frame = handoff_frames;
        let close_frame = handoff_frames + (0.03 * f64::from(rate)).round() as u64;
        Self {
            lines: vec![vec![0.0; repeat_frames]; channels],
            index: 0,
            repeat_frames,
            open_frame,
            peak_frame,
            close_frame,
        }
    }

    fn process(&mut self, frame: u64, channel: usize, input: f32) -> f32 {
        let Some(line) = self.lines.get_mut(channel) else { return 0.0 };
        let at = self.index % self.repeat_frames;
        let delayed = line[at];
        let send = if frame < self.open_frame || frame > self.close_frame {
            0.0
        } else if frame < self.peak_frame {
            THROW_SEND as f32 * (frame - self.open_frame) as f32
                / (self.peak_frame.saturating_sub(self.open_frame) as f32).max(1.0)
        } else {
            let left = self.close_frame.saturating_sub(frame) as f32
                / (self.close_frame.saturating_sub(self.peak_frame) as f32).max(1.0);
            THROW_SEND as f32 * left.clamp(0.0, 1.0)
        };
        line[at] = input * send + delayed * THROW_FEEDBACK as f32;
        if channel + 1 == self.lines.len() {
            self.index = (self.index + 1) % self.repeat_frames;
        }
        delayed
    }
}

/// The pitch-preserving rate the outgoing lane runs at. Upstream automixSession:
/// beat cuts never bend, an overlap shorter than AUTOMIX_MIN_OVERLAP_SEC is too
/// short to spend a bend on, and stem windows never bend (bending one window
/// without the other would slide them apart). The plan's stretch is already
/// bounded by tempoMatch (deviation ≤ STRETCH_LIMIT 0.12 or it is 1), so no
/// further clamp applies — upstream applies the rate as planned.
pub fn outgoing_tempo(plan: &TransitionPlan, overlap: f64) -> f64 {
    if plan.style == TransitionStyle::BeatCut
        || overlap < crate::automix::planner::AUTOMIX_MIN_OVERLAP_SEC
        || !plan.stretch.is_finite()
        || (plan.stretch - 1.0).abs() < 0.001
    {
        1.0
    } else {
        plan.stretch
    }
}

pub struct AutomixRenderer {
    handoff_frames: u64,
    hold_frames: u64,
    curve_frames: u64,
    total_frames: u64,
    done_frames: u64,
    gains: crate::automix::curves::GainCurves,
    bands: crate::automix::curves::BandBlendCurves,
    tone_out: ToneStack,
    tone_in: ToneStack,
    trim: f32,
    echo: Option<EchoThrow>,
    outgoing_tempo: f64,
    outgoing_stretch: TimeStretch,
    /// Media frames pulled from the outgoing lane since the blend started —
    /// the deck's true media clock advance, stretch-inclusive.
    pub outgoing_media_frames: u64,
    stems: Option<StemVoices>,
}

impl AutomixRenderer {
    /// `out_media0` / `in_media0` are the media times of each deck at renderer frame zero, used to
    /// line the stem windows up with the lanes sample-accurately.
    pub fn new(
        plan: &TransitionPlan,
        blend: &StyledBlend,
        rate: u32,
        channels: usize,
        out_media0: f64,
        in_media0: f64,
    ) -> Self {
        let frames = |seconds: f64| (seconds.max(0.0) * f64::from(rate)).round().max(1.0) as u64;
        // The stem gesture is planned before anything else: it only runs when both windows cover
        // the overlap, and when it does no tempo bend runs, exactly as upstream — so the overlap
        // it is checked against is the unbent one.
        let hold_sec = if blend.style == TransitionStyle::BeatCut { blend.hold } else { 0.0 };
        let stems = plan.stems.as_ref().and_then(|pair| {
            StemVoices::prepare(
                pair.outgoing.clone(),
                pair.incoming.clone(),
                blend.overlap,
                hold_sec,
                out_media0,
                in_media0,
                rate,
                channels,
                plan.relation == KeyRelation::Clashing,
                plan.outgoing_bpm,
                None,
                plan.outgoing_beat_offset,
                plan.outgoing_downbeat_offset,
                plan.outgoing_beats_per_bar,
                plan.expansion,
            )
        });
        let outgoing_tempo = if stems.is_some() { 1.0 } else { outgoing_tempo(plan, blend.overlap) };
        let hold_frames =
            if blend.style == TransitionStyle::BeatCut { frames(blend.hold).saturating_sub(1) } else { 0 };
        // Planner lengths are outgoing-media spans; a bent deck covers them in fewer/more output frames.
        let curve_frames = frames(blend.overlap / outgoing_tempo);
        let handoff_frames = hold_frames + curve_frames;
        let period = plan.outgoing_bpm.filter(|bpm| *bpm > 0.0).map(|bpm| 60.0 / bpm);
        let echo = if plan.echo_throw { Some(EchoThrow::new(rate, channels, period, handoff_frames)) } else { None };
        let total_frames = handoff_frames + if echo.is_some() { frames(ECHO_TAIL_SEC) } else { 0 };
        // Upstream automixSession: no trim at all when either deck's loudness
        // was never measured (`if either is null return` — the trim stays 0),
        // not a default-level guess. The continuous live re-measurement of the
        // upstream interval is a live-analyser artifact; the offline profile
        // head/tail loudness is the same quantity measured ahead of time.
        let trim_db = match (plan.outgoing_tail_db, plan.incoming_head_db) {
            (Some(outgoing_db), Some(incoming_db)) => trim_for_balance(outgoing_db, incoming_db),
            _ => 0.0,
        };
        Self {
            handoff_frames,
            hold_frames,
            curve_frames,
            total_frames,
            done_frames: 0,
            gains: build_crossfade_curves(blend.crossover, blend.together, CURVE_POINTS),
            bands: build_band_curves(blend.crossover, blend.shape_bands, blend.sweep_out, plan.tilt_db, CURVE_POINTS),
            tone_out: ToneStack::new(rate, channels),
            tone_in: ToneStack::new(rate, channels),
            trim: db_gain(-trim_db),
            echo,
            outgoing_tempo,
            outgoing_stretch: TimeStretch::new(rate, channels),
            outgoing_media_frames: 0,
            stems,
        }
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn outgoing_tempo_pub(&self) -> f64 {
        self.outgoing_tempo
    }

    pub fn hold_frames_pub(&self) -> u64 {
        self.hold_frames
    }

    pub fn curve_frames_pub(&self) -> u64 {
        self.curve_frames
    }

    pub fn handoff_frames(&self) -> u64 {
        self.handoff_frames
    }

    pub fn handoff_done(&self) -> bool {
        self.done_frames >= self.handoff_frames
    }

    pub fn finished(&self) -> bool {
        self.done_frames >= self.total_frames
    }

    fn curve_progress(&self, frame: u64) -> Option<f64> {
        if frame < self.hold_frames || frame >= self.handoff_frames {
            return None;
        }
        Some(((frame - self.hold_frames) as f64 / self.curve_frames.saturating_sub(1).max(1) as f64).clamp(0.0, 1.0))
    }

    fn shape_at(&self, frame: u64) -> (f32, f32, [f32; 3], [f32; 3]) {
        let Some(progress) = self.curve_progress(frame) else {
            if frame < self.hold_frames {
                return (1.0, 0.0, [0.0; 3], [0.0; 3]);
            }
            return (0.0, 1.0, [0.0; 3], [0.0; 3]);
        };
        let out_gain = sample_curve(&self.gains.out, progress);
        let in_gain = sample_curve(&self.gains.incoming, progress);
        let db = |curves: &[Vec<f32>; 3]| {
            [sample_curve(&curves[0], progress), sample_curve(&curves[1], progress), sample_curve(&curves[2], progress)]
        };
        (out_gain, in_gain, db(&self.bands.out), db(&self.bands.incoming))
    }

    fn read_outgoing_stretched(
        &mut self,
        lane: &mut Lane,
        mix: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
    ) -> usize {
        self.outgoing_stretch.set_tempo(self.outgoing_tempo);
        let ended = std::rc::Rc::new(std::cell::Cell::new(lane.ended(channels)));
        let observed = ended.clone();
        let mut pulled = 0u64;
        let mut pull = |buf: &mut [f32], wanted: usize| {
            let got = lane.read(buf, wanted, channels);
            pulled += got as u64;
            observed.set(lane.ended(channels));
            (got, 0)
        };
        let mut stretch = std::mem::replace(&mut self.outgoing_stretch, TimeStretch::new(rate, channels));
        let (got, _) = stretch.process(mix, frames, Some(&mut pull), || ended.get());
        self.outgoing_stretch = stretch;
        self.outgoing_media_frames += pulled;
        got
    }

    /// Renders the overlap. Incoming samples are read into `dst`; outgoing samples use `mix` as scratch.
    pub fn render(
        &mut self,
        incoming: &mut Lane,
        mut outgoing: Option<&mut Lane>,
        dst: &mut [f32],
        mix: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
        mode: NormalizationMode,
    ) -> usize {
        let got_in = incoming.read(dst, frames, channels);
        if got_in == 0 {
            return 0;
        }
        mix.fill(0.0);
        let got_out = outgoing.as_mut().map_or(0, |lane| {
            if self.outgoing_tempo == 1.0 {
                let read = lane.read(mix, got_in, channels);
                self.outgoing_media_frames += read as u64;
                read
            } else {
                self.read_outgoing_stretched(lane, mix, got_in, channels, rate)
            }
        });
        let block_reset = (TONE_RESET_SEC * f64::from(rate)).round().max(1.0) as usize;
        // The stem voices are lifted out of self for the loop so the per-channel borrow of the
        // tone stacks and echo does not fight the borrow of the gesture. Put back before returning.
        let mut stem_voices = self.stems.take();
        let hold_sec = self.hold_frames as f64 / f64::from(rate);
        for frame in 0..got_in {
            let absolute = self.done_frames + frame as u64;
            let (out_curve, in_curve, out_db, in_db) = self.shape_at(absolute);
            if frame % BLOCK_FRAMES == 0 {
                let ramp = if absolute >= self.handoff_frames { block_reset } else { BLOCK_FRAMES };
                self.tone_out.set_db(out_db, ramp);
                self.tone_in.set_db(in_db, ramp);
            }
            let in_replay = incoming.gain(mode, rate);
            let out_replay = outgoing.as_mut().map_or(1.0, |lane| lane.gain(mode, rate));
            // Inside the overlap with stems armed, the per-stem curves REPLACE the master crossfade;
            // the decks hand over with 8ms splices and the sum passes through the soft limiter.
            let stem_overlap = stem_voices.is_some() && self.curve_progress(absolute).is_some();
            let window_t = (absolute - self.hold_frames) as f64 / f64::from(rate);
            for channel in 0..channels {
                let at = frame * channels + channel;
                let dry_in = self.tone_in.process(channel, dst[at]);
                let dry_out = if frame < got_out { self.tone_out.process(channel, mix[at]) * self.trim } else { 0.0 };
                if stem_overlap && let Some(voices) = stem_voices.as_mut() {
                    let (mut out_voice, mut in_voice) = voices.voices_at(window_t, hold_sec, channel);
                    out_voice *= self.trim;
                    let splice = voices.splice_frames();
                    // The outgoing element hands to the stems across the first 8ms of the overlap.
                    let into = absolute - self.hold_frames;
                    if into < splice {
                        let x = into as f32 / splice as f32;
                        out_voice = dry_out * (1.0 - x) + out_voice * x;
                    }
                    // The incoming stems hand back to its element across the last 8ms.
                    let remaining = self.handoff_frames.saturating_sub(absolute + 1);
                    if remaining < splice {
                        let x = 1.0 - remaining as f32 / splice as f32;
                        in_voice = in_voice * (1.0 - x) + dry_in * x;
                    }
                    let mut echo = 0.0;
                    if let Some(throw) = &mut self.echo {
                        echo = throw.process(absolute, channel, out_voice);
                    }
                    // Upstream the soft limiter sits inside the stem bus only: the echo throw
                    // returns to the shared mix point directly, never through the shaper.
                    dst[at] = soft_limit(out_voice * out_replay + in_voice * in_replay) + echo;
                    continue;
                }
                let mut echo = 0.0;
                if let Some(throw) = &mut self.echo {
                    echo = throw.process(absolute, channel, dry_out);
                }
                dst[at] = dry_in * in_curve * in_replay + dry_out * out_curve * out_replay + echo;
            }
        }
        self.stems = stem_voices;
        self.done_frames += got_in as u64;
        got_in
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_sampling_is_exact_at_both_ends() {
        let curve = vec![0.0, 0.5, 1.0];
        assert_eq!(sample_curve(&curve, 0.0), 0.0);
        assert_eq!(sample_curve(&curve, 0.5), 0.5);
        assert_eq!(sample_curve(&curve, 1.0), 1.0);
    }

    #[test]
    fn echo_send_opens_across_the_whole_throw_and_shuts_after_it() {
        let rate = 1_000;
        let handoff = 200u64;
        let mut throw = EchoThrow::new(rate, 1, Some(0.2), handoff);
        let open = throw.open_frame;
        let close = throw.close_frame;
        throw.process(open, 0, 1.0);
        let first = throw.lines[0][throw.index.saturating_sub(1)];
        assert!(first >= 0.0 && first < 0.05, "first send {first}");
        throw.process(handoff - 1, 0, 1.0);
        throw.process(handoff, 0, 1.0);
        let peak = throw.lines[0][throw.index.saturating_sub(1)];
        assert!((peak - THROW_SEND as f32).abs() < 0.03, "peak {peak}");
        throw.process(close, 0, 1.0);
        let closed = throw.lines[0][throw.index.saturating_sub(1)];
        assert!(closed.abs() < 0.05, "closed {closed}");
        assert!(close > handoff);
    }
    #[test]
    fn tempo_bend_converts_the_overlap_to_output_time() {
        let mut plan = crate::automix::planner::hard_cut("test");
        plan.stretch = 1.1;
        let blend = StyledBlend {
            style: TransitionStyle::BassSwap,
            hold: 0.0,
            overlap: 1.1,
            crossover: 0.5,
            shape_bands: true,
            sweep_out: true,
            together: 0.5,
        };
        let renderer = AutomixRenderer::new(&plan, &blend, 48_000, 2, 0.0, 0.0);
        assert!((renderer.curve_frames as f64 - 48_000.0).abs() < 2.0, "{}", renderer.curve_frames);
        assert_eq!(renderer.outgoing_tempo, 1.1);
    }

    fn write_constant_wav(path: &std::path::Path, rate: u32, seconds: f64, value: f32) {
        let frames = (seconds * f64::from(rate)) as u32;
        let data_len = frames * 2;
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
        let sample = (value.clamp(-1.0, 1.0) * 32767.0) as i16;
        for _ in 0..frames {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap_or_else(|err| assert!(false, "write wav: {err}"));
    }

    fn wav_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("folia-automix-{name}-{}.wav", std::process::id()))
    }

    #[test]
    fn renderer_mixes_constant_lanes_from_outgoing_to_incoming() {
        let rate = 22_050;
        let outgoing_path = wav_path("outgoing");
        let incoming_path = wav_path("incoming");
        write_constant_wav(&outgoing_path, rate, 1.0, 0.5);
        write_constant_wav(&incoming_path, rate, 1.0, 0.25);
        let mut outgoing = Lane::start(outgoing_path.clone().into(), 0.0, false, 1, rate, Default::default(), None);
        let mut incoming = Lane::start(incoming_path.clone().into(), 0.0, false, 1, rate, Default::default(), None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while (outgoing.available_frames(1) < 512 || incoming.available_frames(1) < 512)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut plan = crate::automix::planner::hard_cut("test");
        plan.kind = crate::automix::planner::TransitionKind::Fade;
        plan.stretch = 1.1;
        let blend = StyledBlend {
            style: TransitionStyle::PlainBlend,
            hold: 0.0,
            overlap: 0.05,
            crossover: 0.5,
            shape_bands: false,
            sweep_out: false,
            together: 0.0,
        };
        let mut renderer = AutomixRenderer::new(&plan, &blend, rate, 1, 0.0, 0.0);
        let mut dst = vec![0.0f32; 128];
        let mut mix = vec![0.0f32; 128];
        let got = renderer.render(
            &mut incoming,
            Some(&mut outgoing),
            &mut dst,
            &mut mix,
            128,
            1,
            rate,
            NormalizationMode::Off,
        );
        assert!(got > 0);
        assert!((dst[0] - 0.5).abs() < 0.03, "first {}", dst[0]);
        while !renderer.handoff_done() {
            let got = renderer.render(
                &mut incoming,
                Some(&mut outgoing),
                &mut dst,
                &mut mix,
                128,
                1,
                rate,
                NormalizationMode::Off,
            );
            if got == 0 {
                break;
            }
        }
        assert!(renderer.handoff_done());
        assert!((dst[0] - 0.25).abs() < 0.08, "late {}", dst[0]);
        outgoing.stop();
        incoming.stop();
        let _ = std::fs::remove_file(outgoing_path);
        let _ = std::fs::remove_file(incoming_path);
    }

    fn constant_window(
        role: folia_core::StemWindowRole,
        from: f64,
        seconds: f64,
        stem_values: [f32; 4],
    ) -> std::sync::Arc<folia_core::StemWindow> {
        let length = (seconds * f64::from(folia_core::STEM_WINDOW_RATE)).round() as usize;
        let pcm = std::array::from_fn(|stem| {
            let sample = (stem_values[stem].clamp(-1.0, 1.0) * 32767.0) as i16;
            vec![sample; length * 2]
        });
        std::sync::Arc::new(folia_core::StemWindow {
            from,
            duration: seconds,
            role,
            vocal_end: None,
            length,
            pcm,
            gain: [1.0; 4],
        })
    }

    #[test]
    fn stem_gesture_replaces_the_master_crossfade_and_forces_tempo_one() {
        let rate = 22_050;
        let outgoing_path = wav_path("stem-outgoing");
        let incoming_path = wav_path("stem-incoming");
        // The lanes play constants the stems deliberately do NOT match, so the output's level says
        // which path rendered it: lanes 0.5/0.25, stem sums 0.4/0.2.
        write_constant_wav(&outgoing_path, rate, 1.0, 0.5);
        write_constant_wav(&incoming_path, rate, 1.0, 0.25);
        let mut outgoing = Lane::start(outgoing_path.clone().into(), 0.0, false, 1, rate, Default::default(), None);
        let mut incoming = Lane::start(incoming_path.clone().into(), 0.0, false, 1, rate, Default::default(), None);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while (outgoing.available_frames(1) < 512 || incoming.available_frames(1) < 512)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut plan = crate::automix::planner::hard_cut("test");
        plan.kind = crate::automix::planner::TransitionKind::Fade;
        // A bend that must NOT run: the windows cover the overlap, so the gesture owns it.
        plan.stretch = 1.1;
        plan.stems = Some(crate::automix::stem_voice::StemWindowPair {
            outgoing: constant_window(folia_core::StemWindowRole::Tail, 0.0, 30.0, [0.1; 4]),
            incoming: constant_window(folia_core::StemWindowRole::Head, 0.0, 30.0, [0.05; 4]),
        });
        let blend = StyledBlend {
            style: TransitionStyle::PlainBlend,
            hold: 0.0,
            // Upstream useStems requires overlap >= AUTOMIX_MIN_OVERLAP_SEC (0.8):
            // a shorter window is master-crossfaded, so the gesture test needs a valid one.
            overlap: 1.0,
            crossover: 0.5,
            shape_bands: false,
            sweep_out: false,
            together: 0.0,
        };
        let mut renderer = AutomixRenderer::new(&plan, &blend, rate, 1, 0.0, 0.0);
        assert!(renderer.stems.is_some(), "covered windows arm the gesture");
        assert_eq!(renderer.outgoing_tempo, 1.0, "no bend during a stem gesture");
        let mut dst = vec![0.0f32; 128];
        let mut mix = vec![0.0f32; 128];
        let mut earliest = 0.0f32;
        let mut latest = 0.0f32;
        let mut first = true;
        while !renderer.handoff_done() {
            let got = renderer.render(
                &mut incoming,
                Some(&mut outgoing),
                &mut dst,
                &mut mix,
                128,
                1,
                rate,
                NormalizationMode::Off,
            );
            if got == 0 {
                break;
            }
            if first {
                earliest = dst[got.min(64) as usize - 1];
                first = false;
            }
            latest = dst[got as usize - 1];
        }
        assert!(renderer.handoff_done());
        // Early in the overlap the output is the outgoing stem sum 0.4 (not the lane's 0.5); late
        // it is the incoming stem sum 0.2 (not the lane's 0.25).
        assert!((earliest - 0.4).abs() < 0.08, "early {earliest} should be the stem sum, not the lane");
        assert!((latest - 0.2).abs() < 0.08, "late {latest} should be the incoming stem sum");
        outgoing.stop();
        incoming.stop();
        let _ = std::fs::remove_file(outgoing_path);
        let _ = std::fs::remove_file(incoming_path);
    }

    #[test]
    fn uncovered_windows_fall_back_to_the_master_crossfade() {
        let rate = 22_050;
        let mut plan = crate::automix::planner::hard_cut("test");
        plan.kind = crate::automix::planner::TransitionKind::Fade;
        plan.stretch = 1.1;
        // The tail window sits at media 170..200 but the renderer starts at media 0: no coverage.
        plan.stems = Some(crate::automix::stem_voice::StemWindowPair {
            outgoing: constant_window(folia_core::StemWindowRole::Tail, 170.0, 30.0, [0.1; 4]),
            incoming: constant_window(folia_core::StemWindowRole::Head, 0.0, 30.0, [0.05; 4]),
        });
        let blend = StyledBlend {
            style: TransitionStyle::PlainBlend,
            hold: 0.0,
            overlap: 1.1,
            crossover: 0.5,
            shape_bands: false,
            sweep_out: false,
            together: 0.0,
        };
        let renderer = AutomixRenderer::new(&plan, &blend, rate, 1, 0.0, 0.0);
        assert!(renderer.stems.is_none(), "uncovered windows are refused");
        assert_eq!(renderer.outgoing_tempo, 1.1, "the bend survives the fallback");
    }
}
