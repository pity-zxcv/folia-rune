// Practice-grade pitch shifting: cubic resampling after the pitch-preserving WSOLA stage.

/// Streaming cubic resampler. `ratio` is input frames consumed per output frame, so a ratio of
/// 2^(n/12) transposes by `n` semitones. This is intentionally modest DSP: cubic interpolation
/// keeps transients coherent enough for practice, but it is not a studio-quality band-limited
/// or phase-vocoder pitch shifter.
pub struct PitchShift {
    channels: usize,
    ratio: f64,
    input: Vec<f32>,
    read: f64,
    scratch: Vec<f32>,
    pull_scratch: Vec<f32>,
}

impl PitchShift {
    pub fn new(channels: usize) -> Self {
        Self { channels, ratio: 1.0, input: Vec::new(), read: 0.0, scratch: Vec::new(), pull_scratch: Vec::new() }
    }

    pub fn set_ratio(&mut self, ratio: f64) {
        if ratio.is_finite() && ratio > 0.0 {
            self.ratio = ratio;
        }
    }

    pub fn clear(&mut self) {
        self.input.clear();
        self.read = 0.0;
    }

    /// Pulls pitch-preserving intermediate audio and writes pitch-shifted output. The pull callback
    /// returns frame counts; its position metadata is owned by the decoder's segment logic.
    pub fn process(
        &mut self,
        output: &mut [f32],
        frames: usize,
        pull: &mut dyn FnMut(&mut [f32], usize) -> (usize, i64),
        input_ended: impl Fn() -> bool,
    ) -> usize {
        let channels = self.channels.max(1);
        self.scratch.resize(frames * channels, 0.0);
        let mut produced = 0usize;
        while produced < frames {
            let needed = (self.read + 3.0).ceil() as usize;
            while self.input.len() / channels <= needed && !input_ended() {
                let want = 1024usize.max(needed + 2 - self.input.len() / channels);
                self.pull_scratch.resize(want * channels, 0.0);
                let (got, _) = pull(&mut self.pull_scratch, want);
                if got == 0 {
                    break;
                }
                self.input.extend_from_slice(&self.pull_scratch[..got * channels]);
            }
            let available = self.input.len() / channels;
            if available == 0 || self.read >= available.saturating_sub(1) as f64 {
                if input_ended() {
                    break;
                }
                if self.input.len() / channels <= needed {
                    break;
                }
            }
            for channel in 0..channels {
                self.scratch[produced * channels + channel] = self.sample(self.read, channel, available);
            }
            produced += 1;
            self.read += self.ratio;
            if self.read > 4096.0 {
                let drop_frames = self.read as usize - 2;
                let drop_samples = drop_frames * channels;
                self.input.drain(..drop_samples.min(self.input.len()));
                self.read -= drop_frames as f64;
            }
        }
        output[..produced * channels].copy_from_slice(&self.scratch[..produced * channels]);
        produced
    }

    fn sample(&self, position: f64, channel: usize, available: usize) -> f32 {
        let channels = self.channels.max(1);
        let base = position.floor() as isize;
        let fraction = position - base as f64;
        let at = |offset: isize| {
            let frame = (base + offset).clamp(0, available.saturating_sub(1) as isize) as usize;
            self.input[frame * channels + channel]
        };
        cubic(at(-1), at(0), at(1), at(2), fraction as f32)
    }
}

fn cubic(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    // Catmull-Rom interpolation. Endpoint clamping above keeps the streaming form simple.
    p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

pub fn semitone_ratio(semitones: i32) -> f64 {
    2f64.powf(f64::from(semitones.clamp(-12, 12)) / 12.0)
}

/// The pitch-preserving stretch tempo and the following resample ratio for `speed` and a signed
/// semitone transpose. Their product is always the user's speed. As in the reference player, a
/// downward transpose at high speed is reduced rather than making WSOLA skip forward faster than
/// 2x; at 2x an octave down therefore has no audible transpose left.
pub fn transpose_stages(speed: f64, semitones: i32) -> (f64, f64) {
    let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
    let resample = semitone_ratio(semitones).max(speed / 2.0);
    (speed / resample, resample)
}

/// The lowest transpose fully audible at `speed`. Fast playback already uses the stretcher's 2x
/// top tempo, so downward transpose headroom disappears: none at 2x, five semitones at 1.5x.
pub fn lowest_semitones(speed: f64) -> i32 {
    let speed = if speed.is_finite() { speed.clamp(0.5, 2.0) } else { 1.0 };
    ((12.0 * (speed / 2.0).log2() - 0.05).ceil() as i32).clamp(-12, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semitone_ratio_is_twelve_tone() {
        assert!((semitone_ratio(12) - 2.0).abs() < 1e-12);
        assert!((semitone_ratio(-12) - 0.5).abs() < 1e-12);
        assert!((semitone_ratio(7) / semitone_ratio(-5) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn transpose_stages_compose_to_the_requested_speed() {
        for speed in [0.5, 0.75, 1.0, 1.5, 2.0] {
            for semitones in -12..=12 {
                let (tempo, resample) = transpose_stages(speed, semitones);
                assert!((tempo * resample - speed).abs() < 1e-12, "{speed}x {semitones:+}");
                assert!(tempo <= 2.0 + 1e-12, "{speed}x {semitones:+}: tempo {tempo}");
            }
        }
        assert_eq!(transpose_stages(2.0, -12), (2.0, 1.0));
        let (slow_octave_tempo, slow_octave_resample) = transpose_stages(0.5, 12);
        assert!((slow_octave_tempo - 0.25).abs() < 1e-12);
        assert!((slow_octave_resample - 2.0).abs() < 1e-12);
    }

    #[test]
    fn lowest_transpose_matches_the_fast_tempo_headroom() {
        assert_eq!(lowest_semitones(2.0), 0);
        assert_eq!(lowest_semitones(1.5), -5);
        assert_eq!(lowest_semitones(1.0), -12);
        assert_eq!(lowest_semitones(0.5), -12);
    }

    #[test]
    fn consumes_input_at_pitch_ratio() {
        let input: Vec<f32> = (0..4096).map(|frame| frame as f32).collect();
        let cursor = std::cell::Cell::new(0usize);
        let mut shift = PitchShift::new(1);
        shift.set_ratio(2.0);
        let mut output = vec![0.0; 256];
        let mut pull = |buf: &mut [f32], wanted: usize| {
            let at = cursor.get();
            let got = wanted.min(buf.len()).min(input.len() - at);
            buf[..got].copy_from_slice(&input[at..at + got]);
            cursor.set(at + got);
            (got, (at + got) as i64)
        };
        let got = shift.process(&mut output, 256, &mut pull, || cursor.get() >= input.len());
        assert_eq!(got, 256);
        assert!(cursor.get() >= 512, "2x pitch must consume about twice the input: {}", cursor.get());
        assert!((output[8] - 16.0).abs() < 0.01);
    }

    #[test]
    fn finite_input_stops_instead_of_recycling_or_stalling() {
        let input = vec![0.25f32; 32];
        let cursor = std::cell::Cell::new(0usize);
        let mut shift = PitchShift::new(1);
        shift.set_ratio(0.5);
        let mut output = vec![0.0; 256];
        let mut pull = |buf: &mut [f32], wanted: usize| {
            let at = cursor.get();
            let got = wanted.min(buf.len()).min(input.len() - at);
            buf[..got].copy_from_slice(&input[at..at + got]);
            cursor.set(at + got);
            (got, at as i64)
        };
        let got = shift.process(&mut output, 256, &mut pull, || cursor.get() >= input.len());
        assert!(got < 256, "finite input must terminate instead of padding forever");
        assert!(got >= 48, "clamped cubic edges should still emit most of the small input, got {got}");
    }
}
