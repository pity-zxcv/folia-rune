// Pitch-preserving tempo change: a WSOLA stretcher after ShadeTube's TimeStretch.
//
// Output is built from input sequences. Each sequence starts where the previous sequence's tail best
// continues (the highest cross-correlation in a short seek window), crossfades that tail into it, copies
// the middle and keeps its own tail. Input advances by `(sequence - overlap) * tempo` per sequence, so
// waveform periods survive while the output length scales by `1 / tempo`.

const MIN_TEMPO: f64 = 0.5;
/// Compensation for an octave up at the slowest practice speed may need slower-than-user tempo.
const MIN_PRACTICE_TEMPO: f64 = 0.25;
const MAX_TEMPO: f64 = 2.0;
const TEMPO_LOW: f64 = 0.5;
const TEMPO_TOP: f64 = 2.0;
const SEQ_AT_LOW_MS: f64 = 90.0;
const SEQ_AT_TOP_MS: f64 = 40.0;
const SEEK_AT_LOW_MS: f64 = 20.0;
const SEEK_AT_TOP_MS: f64 = 15.0;
const OVERLAP_MS: f64 = 8.0;

fn interpolate(tempo: f64, at_low: f64, at_top: f64) -> f64 {
    let t = ((tempo - TEMPO_LOW) / (TEMPO_TOP - TEMPO_LOW)).clamp(0.0, 1.0);
    at_low + (at_top - at_low) * t
}

pub struct TimeStretch {
    rate: u32,
    channels: usize,
    tempo: f64,
    sequence: usize,
    overlap: usize,
    seek: usize,
    input: Vec<f32>,
    input_position: i64,
    skip_fraction: f64,
    skip_debt: u64,
    tail: Vec<f32>,
    have_tail: bool,
    pending: Vec<f32>,
    pending_offset: usize,
    pending_position: f64,
    scratch: Vec<f32>,
    correlation_input: Vec<f32>,
    correlation_tail: Vec<f32>,
    correlation_energy: Vec<f64>,
}

impl TimeStretch {
    pub fn new(rate: u32, channels: usize) -> Self {
        let mut stretcher = Self {
            rate,
            channels,
            tempo: 1.0,
            sequence: 0,
            overlap: 0,
            seek: 0,
            input: Vec::new(),
            input_position: -1,
            skip_fraction: 0.0,
            skip_debt: 0,
            tail: Vec::new(),
            have_tail: false,
            pending: Vec::new(),
            pending_offset: 0,
            pending_position: -1.0,
            scratch: Vec::new(),
            correlation_input: Vec::new(),
            correlation_tail: Vec::new(),
            correlation_energy: Vec::new(),
        };
        stretcher.update_lengths();
        stretcher
    }

    pub fn set_tempo(&mut self, tempo: f64) {
        self.set_tempo_range(tempo, MIN_TEMPO, MAX_TEMPO);
    }

    /// Tempo compensation inside the transpose composition. The user still chooses only 0.5x..2x,
    /// but octave-up transposition at 0.5x needs a 0.25x pitch-preserving stage before resampling.
    pub fn set_practice_tempo(&mut self, tempo: f64) {
        self.set_tempo_range(tempo, MIN_PRACTICE_TEMPO, MAX_TEMPO);
    }

    fn set_tempo_range(&mut self, tempo: f64, min: f64, max: f64) {
        if !tempo.is_finite() {
            return;
        }
        let tempo = tempo.clamp(min, max);
        if tempo == self.tempo {
            return;
        }
        self.tempo = tempo;
        self.update_lengths();
    }

    /// Drops buffered input and output for a new track or seek.
    pub fn clear(&mut self) {
        self.input.clear();
        self.input_position = -1;
        self.skip_fraction = 0.0;
        self.skip_debt = 0;
        self.tail.fill(0.0);
        self.have_tail = false;
        self.pending.clear();
        self.pending_offset = 0;
        self.pending_position = -1.0;
    }

    pub fn empty(&self) -> bool {
        self.input.is_empty() && self.pending_offset * self.channels >= self.pending.len() && !self.have_tail
    }

    /// Produces up to `frames` output frames. The pull callback returns how many frames it read and the
    /// input position of their first frame. The returned position is the input position of the first
    /// produced output frame, or -1 when nothing was produced.
    pub fn process(
        &mut self,
        out: &mut [f32],
        frames: usize,
        mut pull: Option<&mut dyn FnMut(&mut [f32], usize) -> (usize, i64)>,
        input_ended: impl Fn() -> bool,
    ) -> (usize, i64) {
        let mut first_position = -1i64;
        if self.channels == 0 || frames == 0 {
            return (0, first_position);
        }
        let channels = self.channels;
        let mut produced = 0usize;
        let mut flushed = false;
        while produced < frames {
            let available = self.pending.len() / channels - self.pending_offset;
            if available > 0 {
                let count = (frames - produced).min(available);
                let from = self.pending_offset * channels;
                let to = (self.pending_offset + count) * channels;
                out[produced * channels..(produced + count) * channels].copy_from_slice(&self.pending[from..to]);
                if produced == 0 {
                    first_position = self.pending_position.round() as i64;
                }
                self.pending_offset += count;
                self.pending_position += count as f64 * self.tempo;
                produced += count;
                continue;
            }
            if self.have_sequence_input() {
                self.run_sequence();
                continue;
            }
            let want = self.seek + 2 * self.sequence;
            self.scratch.resize(want * channels, 0.0);
            let (got, position) = match pull.as_mut() {
                Some(pull) => pull(&mut self.scratch, want),
                None => (0, -1),
            };
            if got > 0 {
                let mut from = 0usize;
                if self.skip_debt > 0 {
                    from = (self.skip_debt as usize).min(got);
                    self.skip_debt -= from as u64;
                }
                if self.input.is_empty() {
                    self.input_position = position + from as i64;
                }
                self.input.extend_from_slice(&self.scratch[from * channels..got * channels]);
                continue;
            }
            if !flushed && (!self.input.is_empty() || self.have_tail) && input_ended() {
                self.flush_remainder();
                flushed = true;
                continue;
            }
            break;
        }
        (produced, first_position)
    }

    fn update_lengths(&mut self) {
        let ms = f64::from(self.rate) / 1000.0;
        self.sequence = (interpolate(self.tempo, SEQ_AT_LOW_MS, SEQ_AT_TOP_MS) * ms).max(8.0) as usize;
        self.seek = (interpolate(self.tempo, SEEK_AT_LOW_MS, SEEK_AT_TOP_MS) * ms).max(1.0) as usize;
        self.overlap = ((OVERLAP_MS * ms) as usize).clamp(1, self.sequence / 3);
        if self.tail.len() != self.overlap * self.channels {
            self.tail.clear();
            self.tail.resize(self.overlap * self.channels, 0.0);
            self.have_tail = false;
        }
    }

    fn have_sequence_input(&self) -> bool {
        self.channels > 0 && self.input.len() / self.channels >= self.seek + self.sequence
    }

    /// Offset in `[0, seek)` where the input continues the previous tail best: normalized cross-correlation
    /// on a mono mix, a coarse pass every four frames, then the neighbours of the winner.
    fn seek_best(&mut self) -> usize {
        let channels = self.channels;
        let width = self.seek + self.overlap;
        self.correlation_input.clear();
        self.correlation_input.reserve(width);
        for frame in 0..width {
            let mut mono = 0.0f32;
            for channel in 0..channels {
                mono += self.input[frame * channels + channel];
            }
            self.correlation_input.push(mono);
        }
        self.correlation_tail.clear();
        self.correlation_tail.reserve(self.overlap);
        for i in 0..self.overlap {
            let mut mono = 0.0f32;
            for channel in 0..channels {
                mono += self.tail[i * channels + channel];
            }
            // Weight towards the middle of the overlap, where the crossfade is most audible.
            let weight = 1.0 - (2.0 * i as f64 / self.overlap as f64 - 1.0).abs();
            self.correlation_tail.push(mono * weight as f32);
        }

        self.correlation_energy.clear();
        self.correlation_energy.reserve(self.seek);
        let mut energy = 1e-12f64;
        for sample in &self.correlation_input[..self.overlap] {
            energy += f64::from(sample * sample);
        }
        self.correlation_energy.push(energy);
        for offset in 1..self.seek {
            let leaving = self.correlation_input[offset - 1];
            let entering = self.correlation_input[offset + self.overlap - 1];
            energy += f64::from(entering * entering) - f64::from(leaving * leaving);
            self.correlation_energy.push(energy.max(1e-12));
        }

        let correlation = |offset: usize| {
            let input = &self.correlation_input[offset..offset + self.overlap];
            let dot = weighted_dot(&self.correlation_tail, input);
            f64::from(dot) / self.correlation_energy[offset].sqrt()
        };
        let mut best = 0usize;
        let mut best_correlation = -1e300f64;
        for offset in (0..self.seek).step_by(4) {
            let value = correlation(offset);
            if value > best_correlation {
                best_correlation = value;
                best = offset;
            }
        }
        let from = best.saturating_sub(3);
        let to = (self.seek - 1).min(best + 3);
        for offset in from..=to {
            let value = correlation(offset);
            if value > best_correlation {
                best_correlation = value;
                best = offset;
            }
        }
        best
    }

    fn run_sequence(&mut self) {
        let channels = self.channels;
        let best = if self.have_tail { self.seek_best() } else { 0 };
        // Nothing left to hand out: start a fresh block at this sequence's input position.
        if self.pending_offset * channels >= self.pending.len() {
            self.pending.clear();
            self.pending_offset = 0;
            self.pending_position = (self.input_position + best as i64) as f64;
        }
        let start = self.pending.len();
        self.pending.resize(start + (self.sequence - self.overlap) * channels, 0.0);
        // The previous tail fades into the start of this sequence, then the middle of the sequence as it is.
        for i in 0..self.overlap {
            let weight = (i + 1) as f32 / (self.overlap + 1) as f32;
            for channel in 0..channels {
                let incoming = self.input[(best + i) * channels + channel];
                self.pending[start + i * channels + channel] = if self.have_tail {
                    self.tail[i * channels + channel] * (1.0 - weight) + incoming * weight
                } else {
                    incoming
                };
            }
        }
        let middle = self.sequence - 2 * self.overlap;
        let from = (best + self.overlap) * channels;
        self.pending[start + self.overlap * channels..start + (self.sequence - self.overlap) * channels]
            .copy_from_slice(&self.input[from..from + middle * channels]);
        let tail_from = (best + self.sequence - self.overlap) * channels;
        self.tail.copy_from_slice(&self.input[tail_from..tail_from + self.overlap * channels]);
        self.have_tail = true;

        // Advance input by the nominal hop. The best offset is local to this sequence and never accumulates.
        let skip = (self.sequence - self.overlap) as f64 * self.tempo + self.skip_fraction;
        let whole = skip as usize;
        self.skip_fraction = skip - whole as f64;
        let have = self.input.len() / channels;
        let drop = whole.min(have);
        self.input.drain(..drop * channels);
        self.input_position += whole as i64;
        self.skip_debt += (whole - drop) as u64;
    }

    /// At end of input the tail fades into what input is left, if any, and everything goes out.
    fn flush_remainder(&mut self) {
        let channels = self.channels;
        if self.pending_offset * channels >= self.pending.len() {
            self.pending.clear();
            self.pending_offset = 0;
            self.pending_position = self.input_position.max(0) as f64;
        }
        let rest = self.input.len() / channels;
        if self.have_tail {
            let fade = self.overlap.min(rest);
            let start = self.pending.len();
            self.pending.resize(start + self.overlap * channels, 0.0);
            for i in 0..self.overlap {
                let weight = if i < fade { (i + 1) as f32 / (fade + 1) as f32 } else { 0.0 };
                for channel in 0..channels {
                    let incoming = if i < fade { self.input[i * channels + channel] } else { 0.0 };
                    self.pending[start + i * channels + channel] =
                        self.tail[i * channels + channel] * (1.0 - weight) + incoming * weight;
                }
            }
            if rest > fade {
                let from = fade * channels;
                self.pending.extend_from_slice(&self.input[from..]);
            }
        } else {
            self.pending.extend_from_slice(&self.input);
        }
        self.input.clear();
        self.have_tail = false;
    }
}

fn weighted_dot(tail: &[f32], input: &[f32]) -> f32 {
    let len = tail.len().min(input.len());
    let vector = len / 4 * 4;
    let mut lanes = [0.0f32; 4];
    for index in (0..vector).step_by(4) {
        for lane in 0..4 {
            lanes[lane] += tail[index + lane] * input[index + lane];
        }
    }
    let mut rest = 0.0f32;
    for index in vector..len {
        rest += tail[index] * input[index];
    }
    (lanes[0] + lanes[1]) + (lanes[2] + lanes[3]) + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frames: usize, channels: usize, rate: u32) -> Vec<f32> {
        let mut out = vec![0.0; frames * channels];
        for frame in 0..frames {
            let value = (frame as f32 * 440.0 * 2.0 * std::f32::consts::PI / rate as f32).sin() * 0.4;
            for channel in 0..channels {
                out[frame * channels + channel] = value;
            }
        }
        out
    }

    fn stretch_all(input: &[f32], channels: usize, tempo: f64) -> Vec<f32> {
        let rate = 48_000;
        let mut stretcher = TimeStretch::new(rate, channels);
        stretcher.set_tempo(tempo);
        let at = std::cell::Cell::new(0usize);
        let mut output = Vec::new();
        let mut block = vec![0.0; 512 * channels];
        loop {
            let mut pull = |dst: &mut [f32], frames: usize| {
                let available = input.len() / channels - at.get() / channels;
                let count = available.min(frames).min(dst.len() / channels);
                if count == 0 {
                    return (0, -1);
                }
                let first = at.get() / channels;
                let start = at.get();
                let end = at.get() + count * channels;
                dst[..count * channels].copy_from_slice(&input[start..end]);
                at.set(end);
                (count, first as i64)
            };
            let (got, _) = stretcher.process(&mut block, 512, Some(&mut pull), || at.get() >= input.len());
            output.extend_from_slice(&block[..got * channels]);
            if got == 0 {
                break;
            }
            assert!(output.len() <= input.len() * 4 + rate as usize * channels, "stretcher did not finish");
        }
        output
    }

    #[test]
    fn faster_tempo_shortens_and_slower_tempo_extends() {
        let rate = 48_000usize;
        let input = sine(rate * 2, 2, rate as u32);
        let fast = stretch_all(&input, 2, 2.0);
        let slow = stretch_all(&input, 2, 0.5);
        let fast_frames = fast.len() / 2;
        let slow_frames = slow.len() / 2;
        assert!((fast_frames as f64 / rate as f64 - 1.0).abs() < 0.12, "fast frames: {fast_frames}");
        assert!((slow_frames as f64 / rate as f64 - 4.0).abs() < 0.2, "slow frames: {slow_frames}");
    }

    #[test]
    fn pitch_stays_near_the_input_frequency() {
        let rate = 48_000usize;
        let input = sine(rate, 1, rate as u32);
        let output = stretch_all(&input, 1, 1.5);
        let frames = output.len();
        let start = frames / 4;
        let end = frames * 3 / 4;
        let mut crossings = 0usize;
        for at in start + 1..end {
            if output[at - 1] <= 0.0 && output[at] > 0.0 {
                crossings += 1;
            }
        }
        let seconds = (end - start) as f64 / rate as f64;
        let frequency = crossings as f64 / seconds;
        assert!((frequency - 440.0).abs() < 35.0, "measured {frequency} Hz");
    }
}
