// Low-frequency-centred headphone crossfeed: a small amount of the opposite ear is mixed in,
// with much more low-frequency than high-frequency content, as in the classic Bauer/bs2b idea.

use rtrb::{Consumer, Producer, RingBuffer};

const LOWPASS_HZ: f32 = 700.0;
const RAMP_SECONDS: f32 = 0.015;
const LIGHT_LOW_CROSS: f32 = 0.16;
const LIGHT_HIGH_CROSS: f32 = 0.035;
const STRONG_LOW_CROSS: f32 = 0.32;
const STRONG_HIGH_CROSS: f32 = 0.07;

/// How much headphone crossfeed the output applies. `Off` is the default and is bit-exact bypass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CrossfeedStrength {
    #[default]
    Off,
    Light,
    Strong,
}

impl CrossfeedStrength {
    fn mix(self) -> (f32, f32) {
        match self {
            Self::Off => (0.0, 0.0),
            Self::Light => (LIGHT_LOW_CROSS, LIGHT_HIGH_CROSS),
            Self::Strong => (STRONG_LOW_CROSS, STRONG_HIGH_CROSS),
        }
    }
}

/// The control side: newest strength wins and no lock is shared with the audio callback.
pub struct Control {
    producer: Producer<CrossfeedStrength>,
    latest: CrossfeedStrength,
}

impl Control {
    pub fn pair() -> (Self, Consumer<CrossfeedStrength>) {
        let (producer, consumer) = RingBuffer::new(8);
        (Self { producer, latest: CrossfeedStrength::Off }, consumer)
    }

    pub fn set(&mut self, strength: CrossfeedStrength) {
        if strength == self.latest {
            return;
        }
        if self.producer.push(strength).is_ok() {
            self.latest = strength;
        }
    }

    pub(crate) fn latest(&self) -> CrossfeedStrength {
        self.latest
    }
}

#[derive(Clone, Copy)]
struct OnePole {
    alpha: f32,
    state: f32,
}

impl OnePole {
    fn new(cutoff: f32, rate: f32) -> Self {
        let alpha = 1.0 - (-2.0 * std::f32::consts::PI * cutoff.max(1.0) / rate.max(1.0)).exp();
        Self { alpha, state: 0.0 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        self.state += self.alpha * (input - self.state);
        if self.state.abs() < 1e-20 {
            self.state = 0.0;
        }
        self.state
    }
}

/// Real-time stereo crossfeed processor. The matrix is mono-preserving: at every frequency the
/// direct and crossed coefficients sum to one, so centred content does not change level.
pub struct Processor {
    rate: f32,
    lowpass: [OnePole; 2],
    low_cross: f32,
    high_cross: f32,
    target_low_cross: f32,
    target_high_cross: f32,
    low_step: f32,
    high_step: f32,
    ramp_left: usize,
}

impl Processor {
    pub fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        Self {
            rate,
            lowpass: [OnePole::new(LOWPASS_HZ, rate), OnePole::new(LOWPASS_HZ, rate)],
            low_cross: 0.0,
            high_cross: 0.0,
            target_low_cross: 0.0,
            target_high_cross: 0.0,
            low_step: 0.0,
            high_step: 0.0,
            ramp_left: 0,
        }
    }

    pub fn drain(&mut self, consumer: &mut Consumer<CrossfeedStrength>) {
        while let Ok(strength) = consumer.pop() {
            self.apply(strength);
        }
    }

    pub fn reset(&mut self) {
        self.lowpass.iter_mut().for_each(|lowpass| lowpass.state = 0.0);
    }

    fn apply(&mut self, strength: CrossfeedStrength) {
        let (low, high) = strength.mix();
        if (low, high) == (self.target_low_cross, self.target_high_cross) {
            return;
        }
        self.target_low_cross = low;
        self.target_high_cross = high;
        self.ramp_left = (self.rate * RAMP_SECONDS).round().max(1.0) as usize;
        self.low_step = (low - self.low_cross) / self.ramp_left as f32;
        self.high_step = (high - self.high_cross) / self.ramp_left as f32;
    }

    /// Processes one stereo frame in place. Allocates nothing and takes no lock.
    #[inline]
    pub fn process(&mut self, left: &mut f32, right: &mut f32) {
        if self.low_cross == 0.0 && self.high_cross == 0.0 && self.ramp_left == 0 {
            return;
        }
        let input_l = *left;
        let input_r = *right;
        let low_l = self.lowpass[0].process(input_l);
        let low_r = self.lowpass[1].process(input_r);
        let high_l = input_l - low_l;
        let high_r = input_r - low_r;
        *left = input_l + self.low_cross * (low_r - low_l) + self.high_cross * (high_r - high_l);
        *right = input_r + self.low_cross * (low_l - low_r) + self.high_cross * (high_l - high_r);
        if self.ramp_left > 0 {
            self.ramp_left -= 1;
            if self.ramp_left == 0 {
                self.low_cross = self.target_low_cross;
                self.high_cross = self.target_high_cross;
                self.low_step = 0.0;
                self.high_step = 0.0;
            } else {
                self.low_cross += self.low_step;
                self.high_cross += self.high_step;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_is_bit_exact_bypass() {
        let (mut control, mut consumer) = Control::pair();
        let mut processor = Processor::new(48_000.0);
        control.set(CrossfeedStrength::Off);
        processor.drain(&mut consumer);
        for index in 0..1_000 {
            let mut left = index as f32 * 0.001 - 0.4;
            let mut right = 0.3 - index as f32 * 0.0007;
            let (before_l, before_r) = (left, right);
            processor.process(&mut left, &mut right);
            assert_eq!((left, right), (before_l, before_r));
        }
    }

    #[test]
    fn strong_crossfeed_mixes_low_frequency_at_the_preset_ratio() {
        let (mut control, mut consumer) = Control::pair();
        let mut processor = Processor::new(48_000.0);
        control.set(CrossfeedStrength::Strong);
        processor.drain(&mut consumer);
        let mut left = 0.0;
        let mut right = 0.0;
        for _ in 0..24_000 {
            left = 1.0;
            right = 0.0;
            processor.process(&mut left, &mut right);
        }
        assert!((left - (1.0 - STRONG_LOW_CROSS)).abs() < 0.002, "left {left}");
        assert!((right - STRONG_LOW_CROSS).abs() < 0.002, "right {right}");
        assert!(left.is_finite() && right.is_finite());
    }

    #[test]
    fn high_frequency_mix_is_much_smaller_than_low_frequency_mix() {
        fn power(processor: &mut Processor, frequency: f32) -> f64 {
            let mut left_power = 0.0f64;
            let mut right_power = 0.0f64;
            for frame in 0..48_000 {
                let input = (2.0 * std::f32::consts::PI * frequency * frame as f32 / 48_000.0).sin();
                let mut left = input;
                let mut right = 0.0;
                processor.process(&mut left, &mut right);
                if frame >= 24_000 {
                    left_power += f64::from(left * left);
                    right_power += f64::from(right * right);
                }
            }
            right_power / left_power.max(1e-12)
        }

        let mut low_control = Control::pair();
        let mut low_processor = Processor::new(48_000.0);
        low_control.0.set(CrossfeedStrength::Strong);
        low_processor.drain(&mut low_control.1);
        let low_ratio = power(&mut low_processor, 100.0);

        let mut high_control = Control::pair();
        let mut high_processor = Processor::new(48_000.0);
        high_control.0.set(CrossfeedStrength::Strong);
        high_processor.drain(&mut high_control.1);
        let high_ratio = power(&mut high_processor, 10_000.0);
        assert!(low_ratio > 0.1, "low ratio {low_ratio}");
        assert!(high_ratio < 0.02, "high ratio {high_ratio}");
        assert!(high_ratio < low_ratio * 0.2, "low {low_ratio}, high {high_ratio}");
    }

    #[test]
    fn mono_stays_exactly_mono_and_centre_level_is_unchanged() {
        let (mut control, mut consumer) = Control::pair();
        let mut processor = Processor::new(48_000.0);
        control.set(CrossfeedStrength::Strong);
        processor.drain(&mut consumer);
        for frame in 0..4_000 {
            let input = (2.0 * std::f32::consts::PI * 440.0 * frame as f32 / 48_000.0).sin() * 0.5;
            let mut left = input;
            let mut right = input;
            processor.process(&mut left, &mut right);
            assert_eq!(left, right);
            assert_eq!(left, input);
        }
    }

    #[test]
    fn noise_remains_stable_and_neither_channel_is_silent() {
        let (mut control, mut consumer) = Control::pair();
        let mut processor = Processor::new(48_000.0);
        control.set(CrossfeedStrength::Strong);
        processor.drain(&mut consumer);
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut peak = 0.0f32;
        let mut right_peak = 0.0f32;
        for _ in 0..48_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let noise = (state >> 40) as f32 / 8_388_608.0 - 1.0;
            let mut left = noise;
            let mut right = 0.0;
            processor.process(&mut left, &mut right);
            assert!(left.is_finite() && right.is_finite());
            peak = peak.max(left.abs()).max(right.abs());
            right_peak = right_peak.max(right.abs());
        }
        assert!(peak < 2.0, "peak {peak}");
        assert!(right_peak > 0.01, "right channel stayed silent: {right_peak}");
    }
}
