// Look-ahead peak limiter: the always-on final stage before the device, ported from ShadeTube's
// `src/audio/Limiter.cpp` so positive ReplayGain boosts and hot effects turn down smoothly instead of clipping.

use std::collections::VecDeque;

/// -0.3 dBFS, ShadeTube's `kCeiling`.
const CEILING: f32 = 0.966;
/// ShadeTube's `kLookaheadMs`: the audio is delayed by this long so the gain is already down when a peak arrives.
const LOOKAHEAD_SECONDS: f32 = 0.005;
/// ShadeTube's `kReleaseMs`: gain recovery time after a peak.
const RELEASE_SECONDS: f32 = 0.150;

/// Frames the limiter output lags its input at this sample rate, for end-of-track drain and position bookkeeping.
pub fn latency_frames(rate: u32) -> u64 {
    (rate as f32 * LOOKAHEAD_SECONDS).round().max(1.0) as u64
}

/// Sliding-minimum plus moving-average gain computer feeding a delay line, O(1) per frame.
/// Audio under the ceiling passes unchanged, 5 ms late; peaks never overshoot and the gain never jumps.
pub struct Limiter {
    channels: usize,
    lookahead: usize,
    release_step: f32,
    delay: Vec<f32>,
    box_ring: Vec<f32>,
    box_sum: f64,
    box_pos: usize,
    pos: usize,
    min_queue: VecDeque<(u64, f32)>,
    frame: u64,
    release: f32,
}

impl Limiter {
    pub fn new(rate: f32, channels: usize) -> Self {
        let channels = channels.max(1);
        let lookahead = latency_frames(rate as u32) as usize;
        let release_step = 1.0 / (RELEASE_SECONDS * rate.max(1.0));
        Self {
            channels,
            lookahead,
            release_step,
            delay: vec![0.0; lookahead * channels],
            box_ring: vec![1.0; lookahead],
            box_sum: lookahead as f64,
            box_pos: 0,
            pos: 0,
            min_queue: VecDeque::with_capacity(lookahead + 2),
            frame: 0,
            release: 1.0,
        }
    }

    /// Frames the output lags the input, for end-of-track drain and position bookkeeping.
    pub fn latency_frames(&self) -> usize {
        self.lookahead
    }

    /// Drops the delayed audio and restores full gain; used on seeks, loads, and stops.
    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.box_ring.fill(1.0);
        self.box_sum = self.lookahead as f64;
        self.box_pos = 0;
        self.pos = 0;
        self.min_queue.clear();
        self.frame = 0;
        self.release = 1.0;
    }

    /// Processes one interleaved frame in place. Allocates nothing and takes no lock.
    #[inline]
    pub fn process_frame(&mut self, samples: &mut [f32]) {
        debug_assert_eq!(samples.len(), self.channels);
        let mut peak = 0.0f32;
        for sample in samples.iter() {
            peak = peak.max(sample.abs());
        }
        // Gain this incoming frame needs to stay under the ceiling.
        let need = if peak > CEILING { CEILING / peak } else { 1.0 };
        // Sliding minimum over the last lookahead + 1 frames (monotonic queue).
        while self.min_queue.back().is_some_and(|back| back.1 >= need) {
            self.min_queue.pop_back();
        }
        self.min_queue.push_back((self.frame, need));
        // Mirrors ShadeTube's `front + lookahead < frame`: entries stay valid for lookahead + 1 frames,
        // and the just-pushed entry can never expire, so the queue never empties.
        while self.min_queue.front().is_some_and(|front| self.frame > front.0 + self.lookahead as u64) {
            self.min_queue.pop_front();
        }
        let min_gain = self.min_queue.front().map_or(1.0, |front| front.1);
        // Release: rise slowly, fall at once (the averaging below turns the fall into a ramp over the window).
        self.release = min_gain.min(self.release + self.release_step);
        // Moving average over the window.
        self.box_sum += f64::from(self.release - self.box_ring[self.box_pos]);
        self.box_ring[self.box_pos] = self.release;
        self.box_pos = (self.box_pos + 1) % self.lookahead;
        let gain = (self.box_sum / self.lookahead as f64) as f32;
        // Swap the frame with the delayed one and apply the gain.
        let base = self.pos * self.channels;
        for (index, sample) in samples.iter_mut().enumerate() {
            let incoming = *sample;
            *sample = (self.delay[base + index] * gain).clamp(-1.0, 1.0);
            self.delay[base + index] = incoming;
        }
        self.pos = (self.pos + 1) % self.lookahead;
        self.frame += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(limiter: &mut Limiter, samples: &mut [f32], channels: usize) {
        for frame in samples.chunks_exact_mut(channels) {
            limiter.process_frame(frame);
        }
    }

    #[test]
    fn quiet_audio_passes_unchanged_after_the_lookahead_delay() {
        let rate = 48_000.0;
        let channels = 2;
        let mut limiter = Limiter::new(rate, channels);
        let latency = limiter.latency_frames();
        let frames = 4800;
        let mut samples = vec![0.0f32; frames * channels];
        for frame in 0..frames {
            let value = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / rate).sin();
            samples[frame * 2] = value;
            samples[frame * 2 + 1] = value;
        }
        let original = samples.clone();
        run(&mut limiter, &mut samples, channels);
        // The first `latency` output frames are the zero-filled delay line.
        assert!(samples[..latency * channels].iter().all(|sample| *sample == 0.0));
        // After that the output is the input, exactly, delayed by the window.
        for frame in latency..frames {
            assert_eq!(samples[frame * 2], original[(frame - latency) * 2], "frame {frame}");
        }
    }

    #[test]
    fn hot_signal_never_exceeds_the_ceiling() {
        let rate = 48_000.0;
        let channels = 2;
        let mut limiter = Limiter::new(rate, channels);
        // A +12 dB normalisation boost on a full-scale sine peaks at 4.0.
        let frames = 4800;
        let mut samples = vec![0.0f32; frames * channels];
        for frame in 0..frames {
            let value = 4.0 * (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / rate).sin();
            samples[frame * 2] = value;
            samples[frame * 2 + 1] = -value;
        }
        run(&mut limiter, &mut samples, channels);
        let peak = samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak <= CEILING + 1e-6, "peak {peak}");
    }

    #[test]
    fn sudden_hot_step_does_not_overshoot() {
        let channels = 2;
        let mut limiter = Limiter::new(48_000.0, channels);
        let frames = 4800;
        let mut samples = vec![0.0f32; frames * channels];
        // Silence, then an instant jump to a hot level, then back to silence.
        for frame in 1000..3000 {
            samples[frame * 2] = 3.0;
            samples[frame * 2 + 1] = 3.0;
        }
        run(&mut limiter, &mut samples, channels);
        let peak = samples.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak <= CEILING + 1e-6, "peak {peak}");
        // The step is still audible: the limiter turns it down, not off.
        assert!(peak > CEILING * 0.9, "peak {peak}");
    }

    #[test]
    fn gain_recovers_after_the_peak_passes() {
        let rate = 48_000.0;
        let channels = 2;
        let mut limiter = Limiter::new(rate, channels);
        let frames = 24_000;
        let mut samples = vec![0.0f32; frames * channels];
        for frame in 0..2400 {
            samples[frame * 2] = 4.0;
            samples[frame * 2 + 1] = 4.0;
        }
        for frame in 2400..frames {
            let value = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / rate).sin();
            samples[frame * 2] = value;
            samples[frame * 2 + 1] = value;
        }
        let original = samples.clone();
        run(&mut limiter, &mut samples, channels);
        let latency = limiter.latency_frames();
        // Well past the 150 ms release, quiet audio is bit-exact again.
        let settle = 2400 + latency + (0.3 * rate) as usize;
        for frame in settle..frames {
            assert_eq!(samples[frame * 2], original[(frame - latency) * 2], "frame {frame}");
        }
    }

    #[test]
    fn reset_clears_the_delayed_audio() {
        let channels = 2;
        let mut limiter = Limiter::new(48_000.0, channels);
        let mut hot = vec![2.0f32; 480 * channels];
        run(&mut limiter, &mut hot, channels);
        limiter.reset();
        let mut quiet = vec![0.25f32; 480 * channels];
        let original = quiet.clone();
        run(&mut limiter, &mut quiet, channels);
        let latency = limiter.latency_frames();
        for frame in latency..480 {
            assert_eq!(quiet[frame * 2], original[(frame - latency) * 2], "frame {frame}");
        }
    }
}
