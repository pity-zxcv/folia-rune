// The ten-band equalizer and effect chain in the audio callback: parameters arrive over a ring buffer, every
// filter and delay line is allocated when the stream opens, and a frame allocates nothing and takes no lock.

use std::f32::consts::PI;

use folia_core::{
    AudioEffects, BandShape, EQUALIZER_FREQUENCIES, EQUALIZER_MAX_GAIN_DB, EQUALIZER_MIN_GAIN_DB, EQUALIZER_Q,
    EqualizerSettings,
};
use rtrb::{Consumer, Producer, RingBuffer};

/// What the callback is told to play; the newest one wins.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameters {
    pub enabled: bool,
    pub gains: [f32; 10],
    pub effects: AudioEffects,
}

impl Default for Parameters {
    fn default() -> Self {
        Self { enabled: false, gains: [0.0; 10], effects: AudioEffects::default() }
    }
}

impl Parameters {
    /// The parameters of saved settings: the switch turned off means a flat curve and neutral effects.
    pub fn of(settings: &EqualizerSettings) -> Self {
        if settings.enabled {
            Self { enabled: true, gains: settings.heard_gains(), effects: settings.effects.clamped() }
        } else {
            Self::default()
        }
    }
}

/// Normalised biquad coefficients, as the RBJ cookbook writes them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Default for Coefficients {
    fn default() -> Self {
        Coefficients::PASSTHROUGH
    }
}

impl Coefficients {
    pub const PASSTHROUGH: Coefficients = Coefficients { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
    const ZERO: Coefficients = Coefficients { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    /// One band's coefficients; `sample_rate` must be positive.
    pub fn new(shape: BandShape, frequency: f32, q: f32, gain_db: f32, sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate.max(1.0));
        let frequency = f64::from(frequency).clamp(1.0, rate * 0.475);
        let omega = 2.0 * std::f64::consts::PI * frequency / rate;
        let (sin, cos) = omega.sin_cos();
        let a = 10f64.powf(f64::from(gain_db) / 40.0);
        let alpha = match shape {
            BandShape::Peaking => sin / (2.0 * f64::from(q.max(0.01))),
            // Web Audio's shelves take no Q: the cookbook's S = 1.
            BandShape::LowShelf | BandShape::HighShelf => sin / 2.0 * 2f64.sqrt(),
        };
        let (b0, b1, b2, a0, a1, a2) = match shape {
            BandShape::Peaking => {
                (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a)
            }
            BandShape::LowShelf => {
                let two = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + two),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - two),
                    (a + 1.0) + (a - 1.0) * cos + two,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - two,
                )
            }
            BandShape::HighShelf => {
                let two = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + two),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - two),
                    (a + 1.0) - (a - 1.0) * cos + two,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - two,
                )
            }
        };
        Coefficients { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    /// The effect chain's cutoffs: highpass and lowpass with the given Q.
    pub fn cutoff(highpass: bool, frequency: f32, q: f32, sample_rate: f32) -> Self {
        let rate = f64::from(sample_rate.max(1.0));
        let frequency = f64::from(frequency).clamp(1.0, rate * 0.475);
        let omega = 2.0 * std::f64::consts::PI * frequency / rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * f64::from(q.max(0.01)));
        let a0 = 1.0 + alpha;
        if highpass {
            Coefficients {
                b0: (1.0 + cos) / 2.0 / a0,
                b1: -(1.0 + cos) / a0,
                b2: (1.0 + cos) / 2.0 / a0,
                a1: -2.0 * cos / a0,
                a2: (1.0 - alpha) / a0,
            }
        } else {
            Coefficients {
                b0: (1.0 - cos) / 2.0 / a0,
                b1: (1.0 - cos) / a0,
                b2: (1.0 - cos) / 2.0 / a0,
                a1: -2.0 * cos / a0,
                a2: (1.0 - alpha) / a0,
            }
        }
    }
}

/// A transposed direct-form II biquad; the state is carried between frames.
#[derive(Debug, Clone, Copy, Default)]
pub struct Biquad {
    coefficients: Coefficients,
    target: Coefficients,
    step: Coefficients,
    ramp_left: usize,
    z1: f64,
    z2: f64,
}

impl Biquad {
    pub fn set(&mut self, coefficients: Coefficients) {
        self.coefficients = coefficients;
        self.target = coefficients;
        self.step = Coefficients::ZERO;
        self.ramp_left = 0;
    }

    /// Moves coefficients linearly over `frames`, starting from wherever an interrupted ramp reached.
    /// The stable second-order denominator region is convex, so the intermediate filters stay stable.
    pub fn ramp_to(&mut self, coefficients: Coefficients, frames: usize) {
        if frames == 0 || coefficients == self.coefficients {
            self.set(coefficients);
            return;
        }
        // A sibling band's change re-applies every band; an identical target keeps its ramp in flight.
        if self.ramp_left > 0 && coefficients == self.target {
            return;
        }
        self.target = coefficients;
        let frames = frames as f64;
        self.step = Coefficients {
            b0: (coefficients.b0 - self.coefficients.b0) / frames,
            b1: (coefficients.b1 - self.coefficients.b1) / frames,
            b2: (coefficients.b2 - self.coefficients.b2) / frames,
            a1: (coefficients.a1 - self.coefficients.a1) / frames,
            a2: (coefficients.a2 - self.coefficients.a2) / frames,
        };
        self.ramp_left = frames as usize;
    }

    #[cfg(test)]
    fn coefficients(&self) -> Coefficients {
        self.coefficients
    }

    fn advance(&mut self) {
        if self.ramp_left == 0 {
            return;
        }
        self.ramp_left -= 1;
        if self.ramp_left == 0 {
            self.coefficients = self.target;
            self.step = Coefficients::ZERO;
        } else {
            self.coefficients.b0 += self.step.b0;
            self.coefficients.b1 += self.step.b1;
            self.coefficients.b2 += self.step.b2;
            self.coefficients.a1 += self.step.a1;
            self.coefficients.a2 += self.step.a2;
        }
    }

    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let input = f64::from(input);
        let c = self.coefficients;
        let output = c.b0 * input + self.z1;
        self.z1 = c.b1 * input - c.a1 * output + self.z2;
        self.z2 = c.b2 * input - c.a2 * output;
        if self.z1.abs() < 1e-20 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-20 {
            self.z2 = 0.0;
        }
        self.advance();
        output as f32
    }
}

fn band_coefficients(index: usize, gain: f32, rate: f32) -> Coefficients {
    Coefficients::new(
        BandShape::of(index),
        EQUALIZER_FREQUENCIES[index],
        EQUALIZER_Q,
        gain.clamp(EQUALIZER_MIN_GAIN_DB, EQUALIZER_MAX_GAIN_DB),
        rate,
    )
}

/// Magnitude response of one normalised biquad at `frequency`, in dB.
fn magnitude_db(coefficients: &Coefficients, frequency: f64, rate: f64) -> f64 {
    let omega = 2.0 * std::f64::consts::PI * frequency / rate;
    let (sin1, cos1) = omega.sin_cos();
    let (sin2, cos2) = (2.0 * omega).sin_cos();
    let b0 = coefficients.b0;
    let b1 = coefficients.b1;
    let b2 = coefficients.b2;
    let a1 = coefficients.a1;
    let a2 = coefficients.a2;
    let numerator_re = b0 + b1 * cos1 + b2 * cos2;
    let numerator_im = -b1 * sin1 - b2 * sin2;
    let denominator_re = 1.0 + a1 * cos1 + a2 * cos2;
    let denominator_im = -a1 * sin1 - a2 * sin2;
    let numerator = numerator_re * numerator_re + numerator_im * numerator_im;
    let denominator = (denominator_re * denominator_re + denominator_im * denominator_im).max(1e-24);
    10.0 * (numerator / denominator).max(1e-18).log10()
}

/// Combined magnitude response of the enabled bands at `frequency`, without the automatic headroom.
fn response_db(gains: &[f32; 10], frequency: f64, rate: f32) -> f64 {
    let rate64 = f64::from(rate.max(1.0));
    let mut db = 0.0;
    for (index, gain) in gains.iter().enumerate() {
        if gain.abs() >= f32::EPSILON {
            db += magnitude_db(&band_coefficients(index, *gain, rate), frequency, rate64);
        }
    }
    db
}

/// ShadeTube's automatic headroom: the largest boost of the combined response over the audible range.
fn headroom_db(gains: &[f32; 10], rate: f32) -> f64 {
    let rate64 = f64::from(rate.max(1.0));
    let top = 20000.0f64.min(rate64 * 0.49);
    let mut peak = 0.0f64;
    let mut frequency = 20.0f64;
    while frequency <= top {
        peak = peak.max(response_db(gains, frequency, rate));
        frequency *= 1.059_463_094_359_295_3;
    }
    peak
}

/// The control side: the newest parameters go to the audio callback through a small ring buffer.
pub struct Control {
    producer: Producer<Parameters>,
    latest: Parameters,
}

impl Control {
    /// Returns the control side and the audio callback's half.
    pub fn pair() -> (Control, Consumer<Parameters>) {
        let (producer, consumer) = RingBuffer::new(8);
        (Control { producer, latest: Parameters::default() }, consumer)
    }

    /// Queues settings for the callback. A full queue keeps the old `latest`, so the same settings are retried next time.
    pub fn set(&mut self, parameters: Parameters) {
        if parameters == self.latest {
            return;
        }
        if self.producer.push(parameters).is_ok() {
            self.latest = parameters;
        }
    }

    pub(crate) fn latest(&self) -> Parameters {
        self.latest
    }
}

/// `WOW_BASE_DELAY_SECONDS`.
const WOW_BASE_SECONDS: f32 = 0.012;
/// Seconds of wow delay the callback can address.
const WOW_DELAY_SECONDS: f32 = 0.05;
/// The vinyl noise buffer is three seconds long in the original.
const NOISE_SECONDS: f32 = 3.0;

/// folia-major smooths Web Audio parameters over roughly 15 ms; coefficient ramps serve the same purpose here.
const RAMP_SECONDS: f32 = 0.015;

/// The audio side; created once when the output stream opens.
pub struct Processor {
    rate: f32,
    parameters: Parameters,
    bands: [[Biquad; 2]; 10],
    highpass: [Biquad; 2],
    lowpass: [Biquad; 2],
    filters_active: bool,
    headroom: f32,
    headroom_target: f32,
    headroom_step: f32,
    headroom_left: usize,
    drive: f32,
    drive_shape: f32,
    drive_scale: f32,
    drive_compensation: f32,
    crush_steps: f32,
    wow_base: f32,
    wow_depth: f32,
    flutter_depth: f32,
    wow_phase: f32,
    delay: Vec<f32>,
    delay_position: usize,
    noise: Vec<f32>,
    noise_position: usize,
    noise_level: f32,
    noise_filter: Biquad,
    width: f32,
    reverb: Reverb,
    compress: bool,
    threshold_db: f32,
    ratio: f32,
    makeup: f32,
    envelope: f32,
}

impl Processor {
    /// Allocates every filter and delay line for `sample_rate`; effects start neutral.
    pub fn new(sample_rate: f32) -> Self {
        let rate = sample_rate.max(8000.0);
        let delay_len = (rate * WOW_DELAY_SECONDS) as usize + 2;
        let mut noise = vec![0.0; (rate * NOISE_SECONDS) as usize * 2];
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for sample in &mut noise {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let white = (state >> 40) as f32 / 8_388_608.0 - 1.0;
            let crackle = if (state & 0xffff) < 46 { white } else { 0.0 };
            *sample = white * 0.12 + crackle * 0.9;
        }
        let mut processor = Self {
            rate,
            parameters: Parameters::default(),
            bands: [[Biquad::default(); 2]; 10],
            highpass: [Biquad::default(); 2],
            lowpass: [Biquad::default(); 2],
            filters_active: false,
            headroom: 1.0,
            headroom_target: 1.0,
            headroom_step: 0.0,
            headroom_left: 0,
            drive: 0.0,
            drive_shape: 1.0,
            drive_scale: 1.0,
            drive_compensation: 1.0,
            crush_steps: 0.0,
            wow_base: 0.0,
            wow_depth: 0.0,
            flutter_depth: 0.0,
            wow_phase: 0.0,
            delay: vec![0.0; delay_len * 2],
            delay_position: 0,
            noise,
            noise_position: 0,
            noise_level: 0.0,
            noise_filter: Biquad::default(),
            width: 1.0,
            reverb: Reverb::new(rate),
            compress: false,
            threshold_db: 0.0,
            ratio: 1.0,
            makeup: 1.0,
            envelope: 0.0,
        };
        processor.apply(Parameters::default());
        processor
    }

    /// Takes every queued update, keeping the newest.
    pub fn drain(&mut self, consumer: &mut Consumer<Parameters>) {
        while let Ok(parameters) = consumer.pop() {
            self.apply(parameters);
        }
    }

    /// Recomputes coefficients and stage settings from `parameters`.
    pub fn apply(&mut self, parameters: Parameters) {
        if parameters == self.parameters {
            return;
        }
        self.parameters = parameters;
        let active = parameters.enabled;
        for (index, band) in self.bands.iter_mut().enumerate() {
            let gain =
                if active { parameters.gains[index].clamp(EQUALIZER_MIN_GAIN_DB, EQUALIZER_MAX_GAIN_DB) } else { 0.0 };
            let on = gain.abs() >= f32::EPSILON;
            // Unlike ShadeTube the bands here keep processing while off (as passthrough), so their memory
            // converges to exact zero within two frames on its own. Zeroing it mid-ramp would itself click.
            let coefficients = if on { band_coefficients(index, gain, self.rate) } else { Coefficients::PASSTHROUGH };
            let ramp = (self.rate * RAMP_SECONDS).round().max(1.0) as usize;
            for state in band.iter_mut() {
                state.ramp_to(coefficients, ramp);
            }
        }
        let target = if active { 10f64.powf(-headroom_db(&parameters.gains, self.rate) / 20.0) as f32 } else { 1.0 };
        if self.headroom_left == 0 || target != self.headroom_target {
            self.headroom_left = (self.rate * RAMP_SECONDS).round().max(1.0) as usize;
            self.headroom_target = target;
            self.headroom_step = (target - self.headroom) / self.headroom_left as f32;
        }
        let effects = if active { parameters.effects.clamped() } else { AudioEffects::default() };
        let highpass = Coefficients::cutoff(true, effects.highpass, 0.7, self.rate);
        let lowpass = Coefficients::cutoff(false, effects.lowpass, 0.7, self.rate);
        let ramp = (self.rate * RAMP_SECONDS).round().max(1.0) as usize;
        for channel in 0..2 {
            self.highpass[channel].ramp_to(highpass, ramp);
            self.lowpass[channel].ramp_to(lowpass, ramp);
        }
        // The original Web Audio graph bypasses the cutoff branch at both neutral ends: even a
        // 20 Hz / 20 kHz biquad changes phase and therefore true peak level.
        self.filters_active =
            effects.highpass > AudioEffects::default().highpass || effects.lowpass < AudioEffects::default().lowpass;
        self.drive = effects.drive;
        if self.drive > 0.0 {
            self.drive_shape = 1.0 + self.drive * 4.0;
            self.drive_scale = self.drive_shape.tanh();
            self.drive_compensation = saturation_compensation(self.drive_shape, self.drive_scale);
        } else {
            self.drive_shape = 1.0;
            self.drive_scale = 1.0;
            self.drive_compensation = 1.0;
        }
        self.crush_steps = if effects.crush > 0.0 {
            let bits = 16.0 - effects.crush.sqrt() * 12.0;
            (2f32.powf(bits - 1.0)).max(2.0)
        } else {
            0.0
        };
        self.wow_base = if effects.wow > 0.0 { WOW_BASE_SECONDS } else { 0.0 };
        self.wow_depth = effects.wow * 0.0045;
        self.flutter_depth = effects.wow * 0.0006;
        self.noise_filter.set(Coefficients::cutoff(true, 2600.0, 0.5, self.rate));
        self.width = effects.width;
        self.reverb.set_amount(effects.space);
        self.compress = effects.punch > 0.0;
        self.threshold_db = -6.0 - effects.punch * 26.0;
        self.ratio = 1.0 + effects.punch * 7.0;
        self.makeup = 10f32.powf(effects.punch * 3.0 / 20.0);
        self.noise_level = if effects.noise > 0.0 { effects.noise.powf(1.4) * 0.55 } else { 0.0 };
    }

    /// Processes one stereo frame in place. Allocates nothing and takes no lock.
    #[inline]
    pub fn process(&mut self, left: &mut f32, right: &mut f32) {
        let mut l = *left;
        let mut r = *right;
        for band in &mut self.bands {
            l = band[0].process(l);
            r = band[1].process(r);
        }
        if self.headroom != 1.0 {
            l *= self.headroom;
            r *= self.headroom;
        }
        if self.headroom_left > 0 {
            self.headroom_left -= 1;
            if self.headroom_left == 0 {
                self.headroom = self.headroom_target;
                self.headroom_step = 0.0;
            } else {
                self.headroom += self.headroom_step;
            }
        }
        if self.filters_active {
            l = self.highpass[0].process(l);
            r = self.highpass[1].process(r);
            l = self.lowpass[0].process(l);
            r = self.lowpass[1].process(r);
        }
        if self.drive > 0.0 {
            l = (self.drive_shape * l).tanh() / self.drive_scale * self.drive_compensation;
            r = (self.drive_shape * r).tanh() / self.drive_scale * self.drive_compensation;
        }
        if self.crush_steps > 0.0 {
            l = (l * self.crush_steps).round() / self.crush_steps;
            r = (r * self.crush_steps).round() / self.crush_steps;
        }
        if self.wow_base > 0.0 {
            (l, r) = self.wow(l, r);
        }
        self.delay_write(l, r);
        if self.noise_level > 0.0 {
            (l, r) = self.add_noise(l, r);
        }
        let direct = (1.0 + self.width) / 2.0;
        let cross = (1.0 - self.width) / 2.0;
        let (out_l, out_r) = (l * direct + r * cross, r * direct + l * cross);
        l = out_l;
        r = out_r;
        if self.compress {
            let gain = self.compressor(l.abs().max(r.abs()));
            l *= gain * self.makeup;
            r *= gain * self.makeup;
        }
        let (wet_l, wet_r) = self.reverb.process(l, r);
        *left = l * self.reverb.dry() + wet_l;
        *right = r * self.reverb.dry() + wet_r;
    }

    fn wow(&mut self, l: f32, r: f32) -> (f32, f32) {
        let frames = self.delay.len() / 2;
        if frames < 4 {
            return (l, r);
        }
        self.wow_phase = (self.wow_phase + 2.0 * PI * 0.7 / self.rate) % (2.0 * PI);
        let flutter_phase = (self.wow_phase * 9.714) % (2.0 * PI);
        let modulation = self.wow_phase.sin() * self.wow_depth + flutter_phase.sin() * self.flutter_depth;
        let samples = ((self.wow_base + modulation) * self.rate).max(1.0);
        let mut at = self.delay_position as f32 - samples;
        while at < 0.0 {
            at += frames as f32;
        }
        let first = at.floor() as usize % frames;
        let second = (first + 1) % frames;
        let fraction = at - at.floor();
        let read = |channel: usize| {
            self.delay[first * 2 + channel] * (1.0 - fraction) + self.delay[second * 2 + channel] * fraction
        };
        (read(0), read(1))
    }

    fn delay_write(&mut self, l: f32, r: f32) {
        let frames = self.delay.len() / 2;
        if frames == 0 {
            return;
        }
        self.delay[self.delay_position * 2] = l;
        self.delay[self.delay_position * 2 + 1] = r;
        self.delay_position = (self.delay_position + 1) % frames;
    }

    fn add_noise(&mut self, l: f32, r: f32) -> (f32, f32) {
        let frames = self.noise.len() / 2;
        if frames == 0 {
            return (l, r);
        }
        let at = self.noise_position % frames;
        let left = self.noise[at * 2];
        let right = self.noise[at * 2 + 1];
        self.noise_position = (at + 1) % frames;
        let filtered = self.noise_filter.process((left + right) * 0.5);
        let gain = self.noise_level;
        (l + (left + filtered * 0.35) * gain, r + (right + filtered * 0.35) * gain)
    }

    fn compressor(&mut self, peak: f32) -> f32 {
        let attack = 1.0 - (-1.0 / (self.rate * 0.008)).exp();
        let release = 1.0 - (-1.0 / (self.rate * 0.18)).exp();
        let target = peak.max(1e-6);
        let coefficient = if target > self.envelope { attack } else { release };
        self.envelope += (target - self.envelope) * coefficient;
        let level_db = 20.0 * self.envelope.log10();
        if level_db <= self.threshold_db {
            return 1.0;
        }
        let over = level_db - self.threshold_db;
        let gain_db = self.threshold_db + over / self.ratio - level_db;
        10f32.powf(gain_db / 20.0)
    }
}

/// The saturation curve is loudness matched; measured once per parameter change, never per frame.
fn saturation_compensation(shape: f32, scale: f32) -> f32 {
    let samples = 256;
    let mut energy = 0.0;
    for index in 0..samples {
        let input = 0.5 * (2.0 * PI * index as f32 / samples as f32).sin();
        let shaped = (shape * input).tanh() / scale;
        energy += shaped * shaped;
    }
    let rms = (energy / samples as f32).sqrt();
    if rms > 0.0 { (0.5 / 2f32.sqrt()) / rms } else { 1.0 }
}

/// Upstream reverbBranch.ts: a parallel convolution reverb. The impulse is
/// generated exactly as upstream's createReverbImpulse — stereo noise under a
/// (1−t)^2.8 envelope over 2.2 seconds, the channels decorrelated (upstream
/// uses unseeded Math.random, so any noise realization is the truth; the
/// port's xorshift stream is one). The convolution itself is the same
/// zero-latency partitioned FFT engine the cinema room uses. Upstream's
/// convolver.normalize is approximated with unit-energy scaling (documented:
/// the spec's exact normalization gain is unverified, but energy-normalizing
/// the noise impulse lands the wet level in the same place perceptually —
/// and upstream's impulse is random anyway).
struct Reverb {
    convolver: Option<crate::room::RoomConvolver>,
    rate: f32,
    amount: f32,
    /// The wet/dry ramp — upstream rampParam over 0.08 s on every change.
    wet: f32,
    wet_step: f32,
    wet_target: f32,
    dry_gain: f32,
    dry_step: f32,
    dry_target: f32,
}

impl Reverb {
    fn new(rate: f32) -> Self {
        Self {
            convolver: None,
            rate,
            amount: 0.0,
            wet: 0.0,
            wet_step: 0.0,
            wet_target: 0.0,
            dry_gain: 1.0,
            dry_step: 0.0,
            dry_target: 1.0,
        }
    }

    /// createReverbImpulse, verbatim: (random × 2 − 1) · (1 − progress)^2.8
    /// per channel over 2.2 s, then unit-energy normalized across both.
    fn impulse(rate: f32) -> folia_core::RoomImpulseResponse {
        let length = (rate * 2.2).floor().max(1.0) as usize;
        let mut state = 0x9E3779B97F4A7C15u64;
        let mut noise = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            ((state >> 11) as f64 / (1u64 << 53) as f64) as f32 * 2.0 - 1.0
        };
        let mut channels = [vec![0.0f32; length], vec![0.0f32; length], vec![0.0f32; length], vec![0.0f32; length]];
        let mut energy = 0.0f64;
        for channel in [0usize, 3usize] {
            for index in 0..length {
                let progress = index as f32 / length as f32;
                let value = noise() * (1.0 - progress).powf(2.8);
                channels[channel][index] = value;
                energy += f64::from(value) * f64::from(value);
            }
        }
        let scale = 1.0 / energy.sqrt().max(1e-12) as f32;
        for channel in [0usize, 3usize] {
            for value in &mut channels[channel] {
                *value *= scale;
            }
        }
        folia_core::RoomImpulseResponse { sample_rate: rate as u32, channels, gain: 1.0 }
    }

    fn set_amount(&mut self, amount: f32) {
        self.amount = amount;
        // Upstream creates the convolver lazily when the effect first turns
        // on and releases it after the wet fade; the port keeps it for the
        // session once created (the cost is gated by amount in process).
        if amount > 0.0 && self.convolver.is_none() {
            self.convolver = crate::room::RoomConvolver::new(&Self::impulse(self.rate)).ok();
        }
        // rampParam over 0.08 s toward amount · 0.75 wet / 1 − amount · 0.2 dry.
        let wet_target = if amount > 0.0 { amount * 0.75 } else { 0.0 };
        let dry_target = if amount > 0.0 { 1.0 - amount * 0.2 } else { 1.0 };
        let ramp_samples = (0.08 * self.rate).max(1.0);
        self.wet_step = (wet_target - self.wet) / ramp_samples;
        self.dry_step = (dry_target - self.dry_gain) / ramp_samples;
        self.wet_target = wet_target;
        self.dry_target = dry_target;
    }

    fn dry(&self) -> f32 {
        self.dry_gain
    }

    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        // Advance the 0.08 s ramps, clamped at their targets.
        self.wet = if (self.wet_step > 0.0 && self.wet + self.wet_step > self.wet_target)
            || (self.wet_step < 0.0 && self.wet + self.wet_step < self.wet_target)
        {
            self.wet_step = 0.0;
            self.wet_target
        } else {
            self.wet + self.wet_step
        };
        self.dry_gain = if (self.dry_step > 0.0 && self.dry_gain + self.dry_step > self.dry_target)
            || (self.dry_step < 0.0 && self.dry_gain + self.dry_step < self.dry_target)
        {
            self.dry_step = 0.0;
            self.dry_target
        } else {
            self.dry_gain + self.dry_step
        };
        let Some(convolver) = &mut self.convolver else {
            return (0.0, 0.0);
        };
        if self.wet <= 0.0 && self.amount <= 0.0 {
            return (0.0, 0.0);
        }
        match convolver.process([l, r]) {
            Ok([wl, wr]) => (wl * self.wet, wr * self.wet),
            Err(_) => (0.0, 0.0),
        }
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn run_stereo(processor: &mut Processor, samples: &mut [f32]) {
        for frame in samples.chunks_exact_mut(2) {
            let (left, right) = frame.split_at_mut(1);
            processor.process(&mut left[0], &mut right[0]);
        }
    }

    fn sine(frequency: f32, rate: u32, frames: usize, amplitude: f32) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        for frame in 0..frames {
            let value = amplitude * (2.0 * PI * frequency * frame as f32 / rate as f32).sin();
            out[frame * 2] = value;
            out[frame * 2 + 1] = value;
        }
        out
    }

    fn rms_db(samples: &[f32], skip_frames: usize) -> f64 {
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for sample in samples.iter().skip(skip_frames * 2) {
            sum += f64::from(*sample) * f64::from(*sample);
            count += 1;
        }
        10.0 * (sum / count.max(1) as f64).log10()
    }

    fn enabled(gains: [f32; 10]) -> Parameters {
        Parameters { enabled: true, gains, effects: AudioEffects::default() }
    }

    #[test]
    fn rbj_coefficients_and_frequency_response_match_known_points() {
        let peaking = Coefficients::new(BandShape::Peaking, 1000.0, EQUALIZER_Q, 6.0, 48_000.0);
        assert!((peaking.b0 - 1.0317962611).abs() < 1e-5, "b0 {}", peaking.b0);
        assert!((peaking.b1 - -1.9195411176).abs() < 1e-5, "b1 {}", peaking.b1);
        assert!((peaking.b2 - 0.9043085011).abs() < 1e-5, "b2 {}", peaking.b2);
        assert!((peaking.a1 - -1.9195411176).abs() < 1e-5, "a1 {}", peaking.a1);
        assert!((peaking.a2 - 0.9361047622).abs() < 1e-5, "a2 {}", peaking.a2);
        assert!((magnitude_db(&peaking, 1000.0, 48_000.0) - 6.0).abs() < 0.02);
        assert!(magnitude_db(&peaking, 100.0, 48_000.0).abs() < 0.05);

        let low = Coefficients::new(BandShape::LowShelf, 31.0, EQUALIZER_Q, 6.0, 48_000.0);
        assert!((low.b0 - 1.0009964691).abs() < 1e-5, "low b0 {}", low.b0);
        assert!((magnitude_db(&low, 1.0, 48_000.0) - 6.0).abs() < 0.02);
        assert!((magnitude_db(&low, 31.0, 48_000.0) - 3.0).abs() < 0.02);
        assert!(magnitude_db(&low, 1000.0, 48_000.0).abs() < 0.02);

        let high = Coefficients::new(BandShape::HighShelf, 16_000.0, EQUALIZER_Q, 6.0, 48_000.0);
        assert!((high.b0 - 1.2695171859).abs() < 1e-5, "high b0 {}", high.b0);
        assert!(magnitude_db(&high, 1.0, 48_000.0).abs() < 0.02);
        assert!((magnitude_db(&high, 16_000.0, 48_000.0) - 3.0).abs() < 0.02);
        assert!((magnitude_db(&high, 23_999.0, 48_000.0) - 6.0).abs() < 0.02);
    }

    #[test]
    fn headroom_tracks_the_combined_boost() {
        let mut one = [0.0; 10];
        one[5] = 6.0;
        assert!((headroom_db(&one, 48_000.0) - 6.0).abs() < 0.1, "{}", headroom_db(&one, 48_000.0));
        let mut cut = [0.0; 10];
        cut[2] = -9.0;
        assert!(headroom_db(&cut, 44_100.0) < 0.1);
        let mut neighbours = [0.0; 10];
        neighbours[3] = 6.0;
        neighbours[4] = 6.0;
        assert!(headroom_db(&neighbours, 48_000.0) > 6.5);
    }

    #[test]
    fn flat_enabled_or_disabled_is_bit_exact_bypass() {
        for enabled_switch in [false, true] {
            let mut processor = Processor::new(48_000.0);
            processor.apply(Parameters { enabled: enabled_switch, gains: [0.0; 10], effects: AudioEffects::default() });
            let mut state = 0x1234_5678_9abc_def0u64;
            let mut input = vec![0.0; 4096 * 2];
            for sample in &mut input {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *sample = (state >> 40) as f32 / 8_388_608.0 - 1.0;
            }
            let original = input.clone();
            run_stereo(&mut processor, &mut input);
            assert_eq!(input, original, "enabled_switch {enabled_switch}");
        }
    }

    #[test]
    fn filter_memory_is_independent_per_channel() {
        let mut gains = [0.0; 10];
        gains[5] = 6.0;
        let mut processor = Processor::new(48_000.0);
        processor.apply(enabled(gains));
        // Let the coefficient ramp finish before the impulse, so the impulse meets the final filter.
        let mut silence = vec![0.0; 800 * 2];
        run_stereo(&mut processor, &mut silence);
        let mut input = vec![0.0; 128 * 2];
        input[0] = 1.0;
        run_stereo(&mut processor, &mut input);
        assert!(input.iter().skip(2).step_by(2).any(|sample| sample.abs() > 1e-7));
        assert!(input.iter().skip(1).step_by(2).all(|sample| *sample == 0.0));
    }

    #[test]
    fn automatic_headroom_keeps_a_boosted_band_level() {
        let rate = 48_000usize;
        let mut gains = [0.0; 10];
        gains[5] = 6.0;
        let mut processor = Processor::new(rate as f32);
        processor.apply(enabled(gains));

        let mut band = sine(1000.0, rate as u32, rate, 0.25);
        let before = rms_db(&band, rate / 10);
        run_stereo(&mut processor, &mut band);
        let delta = rms_db(&band, rate / 10) - before;
        assert!(delta.abs() < 0.35, "band delta {delta} dB");

        processor = Processor::new(rate as f32);
        processor.apply(enabled(gains));
        let mut far = sine(60.0, rate as u32, rate, 0.25);
        let before = rms_db(&far, rate / 5);
        run_stereo(&mut processor, &mut far);
        let delta = rms_db(&far, rate / 5) - before;
        assert!((delta + 6.0).abs() < 0.6, "far delta {delta} dB");
    }

    #[test]
    fn coefficient_ramp_reaches_the_target_exactly() {
        let mut biquad = Biquad::default();
        let target = Coefficients::new(BandShape::Peaking, 1000.0, EQUALIZER_Q, 12.0, 48_000.0);
        biquad.ramp_to(target, 720);
        assert_ne!(biquad.coefficients(), target, "ramp must not snap");
        for frame in 0..719 {
            biquad.process(0.0);
            assert_ne!(biquad.coefficients(), target, "frame {frame}: target reached early");
        }
        biquad.process(0.0);
        assert_eq!(biquad.coefficients(), target);
        // Further processing leaves the settled coefficients untouched.
        biquad.process(0.0);
        assert_eq!(biquad.coefficients(), target);
    }

    #[test]
    fn interrupted_ramp_restarts_from_where_it_reached() {
        let mut biquad = Biquad::default();
        let first = Coefficients::new(BandShape::Peaking, 1000.0, EQUALIZER_Q, 12.0, 48_000.0);
        biquad.ramp_to(first, 720);
        for _ in 0..360 {
            biquad.process(0.0);
        }
        let halfway = biquad.coefficients();
        assert_ne!(halfway, Coefficients::PASSTHROUGH);
        assert_ne!(halfway, first);
        // A new target starts from the reached position, not from the old target or passthrough.
        biquad.ramp_to(Coefficients::PASSTHROUGH, 720);
        let restart = biquad.coefficients();
        assert!((restart.b0 - halfway.b0).abs() < 1e-12, "restart {} halfway {}", restart.b0, halfway.b0);
    }

    #[test]
    fn coefficient_updates_preserve_filter_memory() {
        let mut gains = [0.0; 10];
        gains[5] = 6.0;
        let mut processor = Processor::new(48_000.0);
        processor.apply(enabled(gains));
        let mut silence = vec![0.0; 800 * 2];
        run_stereo(&mut processor, &mut silence);
        let mut input = vec![0.0; 64 * 2];
        input[0] = 1.0;
        run_stereo(&mut processor, &mut input);
        let z1 = processor.bands[5][0].z1;
        let z2 = processor.bands[5][0].z2;
        assert!(z1 != 0.0 || z2 != 0.0, "the impulse must leave the filter ringing");
        let mut changed = gains;
        changed[5] = 3.0;
        processor.apply(enabled(changed));
        assert_eq!(processor.bands[5][0].z1, z1, "z1 must survive a coefficient update");
        assert_eq!(processor.bands[5][0].z2, z2, "z2 must survive a coefficient update");
    }

    #[test]
    fn parameter_changes_do_not_step_the_output() {
        let rate = 48_000usize;
        let mut processor = Processor::new(rate as f32);
        processor.apply(enabled([0.0; 10]));
        // A continuous mid sine: its own steepest frame-to-frame move is about 0.065 at this amplitude.
        let frequency = 1000.0f32;
        let amplitude = 0.5f32;
        let natural = amplitude * 2.0 * std::f32::consts::PI * frequency / rate as f32;
        let mut gains = [0.0; 10];
        gains[5] = 12.0;
        let mut frame = 0usize;
        let mut previous = 0.0f32;
        let mut worst = 0.0f32;
        // Enable the boost after 50 ms, then measure the largest single-sample jump anywhere in the run.
        let total = rate / 5;
        let mut block = vec![0.0f32; 2];
        while frame < total {
            if frame == rate / 20 {
                processor.apply(enabled(gains));
            }
            let value = amplitude * (2.0 * std::f32::consts::PI * frequency * frame as f32 / rate as f32).sin();
            block[0] = value;
            block[1] = value;
            run_stereo(&mut processor, &mut block);
            if frame > 0 {
                worst = worst.max((block[0] - previous).abs());
            }
            previous = block[0];
            frame += 1;
        }
        assert!(worst < natural * 2.0, "worst step {worst}, natural {natural}");
    }

    #[test]
    fn extreme_settings_on_noise_stay_finite_and_bounded() {
        let rate = 48_000usize;
        let mut gains = [0.0; 10];
        for (index, gain) in gains.iter_mut().enumerate() {
            *gain = if index % 2 == 0 { 12.0 } else { -12.0 };
        }
        let mut processor = Processor::new(rate as f32);
        processor.apply(enabled(gains));
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut noise = vec![0.0; rate * 2];
        for sample in &mut noise {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *sample = (state >> 40) as f32 / 8_388_608.0 - 1.0;
        }
        run_stereo(&mut processor, &mut noise);
        let peak = noise.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(noise.iter().all(|sample| sample.is_finite()));
        assert!(peak < 4.0, "peak {peak}");
    }

    #[test]
    fn reverb_impulse_matches_upstream_structure() {
        // createReverbImpulse: 2.2 s stereo, (1−t)^2.8 envelope, decorrelated
        // channels, energy-normalized (the port's documented normalize=true approximation).
        let impulse = Reverb::impulse(48_000.0);
        assert_eq!(impulse.channels[0].len(), (48_000.0f32 * 2.2) as usize);
        assert_eq!(impulse.channels[3].len(), impulse.channels[0].len());
        assert!(impulse.channels[1].iter().all(|v| *v == 0.0) && impulse.channels[2].iter().all(|v| *v == 0.0));
        let half = impulse.channels[0].len() / 2;
        let early: f32 = impulse.channels[0][..half].iter().map(|v| v * v).sum();
        let late: f32 = impulse.channels[0][half..].iter().map(|v| v * v).sum();
        assert!(early > late * 20.0, "the (1−t)^2.8 envelope concentrates energy early: {early} vs {late}");
        let correlation: f32 = impulse.channels[0]
            .iter()
            .zip(&impulse.channels[3])
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs();
        let energy: f32 = impulse.channels[0].iter().chain(&impulse.channels[3]).map(|v| v * v).sum();
        assert!((energy - 1.0).abs() < 1e-3, "unit energy: {energy}");
        assert!(correlation < energy * 0.05, "channels decorrelated: {correlation}");
        // And the convolution itself runs without error.
        let mut convolver = crate::room::RoomConvolver::new(&impulse).expect("convolver");
        let mut acc = 0.0f32;
        for index in 0..4096usize {
            let x = if index == 0 { 1.0 } else { 0.0 };
            let [l, r] = convolver.process([x, x]).expect("process");
            acc += l.abs() + r.abs();
        }
        assert!(acc > 0.0, "the convolver produces a tail");
    }

}
