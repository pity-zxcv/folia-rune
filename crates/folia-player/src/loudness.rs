// Output-side loudness gain: track gain arrives as a dB target and is ramped in dB so
// normalization changes never become a step discontinuity. The final limiter remains after it.

const RAMP_SECONDS: f32 = 0.020;
pub const MIN_GAIN_DB: f32 = -60.0;
pub const MAX_GAIN_DB: f32 = 12.0;

pub fn sanitize_gain_db(gain_db: f32) -> f32 {
    if gain_db.is_finite() { gain_db.clamp(MIN_GAIN_DB, MAX_GAIN_DB) } else { 0.0 }
}

pub fn linear_gain(gain_db: f32) -> f32 {
    10f32.powf(sanitize_gain_db(gain_db) / 20.0)
}

/// Multi-channel gain applicator owned by the output callback. Allocates nothing and takes no lock.
pub struct Processor {
    rate: f32,
    current_db: f32,
    target_db: f32,
    step_db: f32,
    ramp_left: usize,
}

impl Processor {
    /// A newly opened output starts directly at the current target; only live changes are ramped.
    pub fn new(rate: f32, target_db: f32) -> Self {
        let target_db = sanitize_gain_db(target_db);
        Self { rate: rate.max(8_000.0), current_db: target_db, target_db, step_db: 0.0, ramp_left: 0 }
    }

    fn retarget(&mut self, target_db: f32) {
        let target_db = sanitize_gain_db(target_db);
        if target_db == self.target_db {
            return;
        }
        self.target_db = target_db;
        self.ramp_left = (self.rate * RAMP_SECONDS).round().max(1.0) as usize;
        self.step_db = (target_db - self.current_db) / self.ramp_left as f32;
    }

    #[inline]
    fn advance(&mut self) {
        if self.ramp_left == 0 {
            return;
        }
        self.ramp_left -= 1;
        if self.ramp_left == 0 {
            self.current_db = self.target_db;
            self.step_db = 0.0;
        } else {
            self.current_db += self.step_db;
        }
    }

    /// Applies the current ramp step to one interleaved frame.
    #[inline]
    pub fn process_frame(&mut self, samples: &mut [f32], target_db: f32) {
        self.retarget(target_db);
        if self.current_db != 0.0 {
            let gain = linear_gain(self.current_db);
            for sample in samples {
                *sample *= gain;
            }
        }
        self.advance();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_ramp_is_monotonic_smooth_and_reaches_the_target() {
        let rate = 48_000.0;
        let mut processor = Processor::new(rate, 0.0);
        let ramp_frames = (rate * RAMP_SECONDS).round() as usize;
        let mut previous = 0.0f32;
        let mut largest_step = 0.0f32;
        for frame in 0..ramp_frames + 10 {
            let mut sample = [1.0];
            processor.process_frame(&mut sample, -12.0);
            assert!(processor.current_db <= 0.0);
            largest_step = largest_step.max((processor.current_db - previous).abs());
            previous = processor.current_db;
            if frame < ramp_frames {
                assert!(processor.current_db >= -12.0);
            }
        }
        assert_eq!(processor.current_db, -12.0);
        assert!(largest_step <= 12.0 / ramp_frames as f32 + 0.001, "largest step {largest_step}");
        assert!((linear_gain(processor.current_db) - 10f32.powf(-12.0 / 20.0)).abs() < 1e-7);
    }

    #[test]
    fn interrupted_ramp_retargets_without_a_step() {
        let mut processor = Processor::new(48_000.0, 0.0);
        for _ in 0..120 {
            processor.process_frame(&mut [1.0], -12.0);
        }
        let before = processor.current_db;
        processor.process_frame(&mut [1.0], 3.0);
        assert_eq!(processor.current_db, before + processor.step_db);
        assert!(processor.current_db > before, "dB moves upward toward +3 without jumping");
    }

    #[test]
    fn neutral_gain_is_bit_exact() {
        let mut processor = Processor::new(48_000.0, 0.0);
        let mut frame = [0.25, -0.5];
        processor.process_frame(&mut frame, 0.0);
        assert_eq!(frame, [0.25, -0.5]);
    }

    #[test]
    fn positive_gain_into_the_final_limiter_does_not_clip() {
        let rate = 48_000.0;
        let mut gain = Processor::new(rate, 0.0);
        let mut limiter = crate::limiter::Limiter::new(rate, 2);
        let mut peak = 0.0f32;
        for frame in 0..4_800 {
            let value = 0.9 * (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / rate).sin();
            let mut samples = [value, value];
            gain.process_frame(&mut samples, 6.0);
            limiter.process_frame(&mut samples);
            peak = peak.max(samples[0].abs()).max(samples[1].abs());
        }
        assert!(peak <= 0.966 + 1e-6, "peak {peak}");
    }

    #[test]
    fn implausible_gain_targets_are_clamped() {
        assert_eq!(sanitize_gain_db(f32::NAN), 0.0);
        assert_eq!(sanitize_gain_db(f32::INFINITY), 0.0);
        assert_eq!(sanitize_gain_db(30.0), MAX_GAIN_DB);
        assert_eq!(sanitize_gain_db(-90.0), MIN_GAIN_DB);
    }
}
