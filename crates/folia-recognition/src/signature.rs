// Shazam-format spectral-peak fingerprints. This is a Rust reimplementation of the format and
// pipeline ShadeTube documents in recognize/Signature.cpp; no reference code is shared.

use base64::Engine;

pub const SAMPLE_RATE: u32 = 16_000;
const HOP: usize = 128;
const FFT: usize = 2048;
const BINS: usize = 1025;
const HISTORY: usize = 256;
const MIN_POWER: f32 = 1.0 / 64.0;

const HEADER_SIZE: usize = 48;
const MAGIC: u32 = 0xcafe2580;
const FIXED_MAGIC: u32 = 0x94119c00;
const FIXED: u32 = (15 << 19) + 0x40000;
const CONTENTS: u32 = 0x40000000;
const BAND0: u32 = 0x60030040;

const SPREAD: [usize; 3] = [1, 3, 6];
const NEIGHBOURS: [isize; 8] = [-10, -7, -4, -3, 1, 2, 5, 8];
const OTHER_HOPS: [isize; 14] = [-53, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249];
const BANDS: [(f32, f32); 4] = [(250.0, 520.0), (520.0, 1450.0), (1450.0, 3500.0), (3500.0, 5500.0)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peak {
    /// 8 ms FFT passes since the beginning of the audio.
    pub pass: u32,
    /// `ln(power) * 1477.3 + 6144`, quantised to an integer.
    pub magnitude: u16,
    /// Frequency in 1/64th FFT bins.
    pub bin: u16,
}

impl Peak {
    pub fn hz(&self) -> f64 {
        f64::from(self.bin) * (f64::from(SAMPLE_RATE) / 2.0 / 1024.0 / 64.0)
    }
}

/// A decoded or generated fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub sample_rate: u32,
    /// Samples in the source audio, without the 0.24 s lead the binary header carries.
    pub samples: u32,
    /// 250-520, 520-1450, 1450-3500 and 3500-5500 Hz, ordered by pass.
    pub bands: [Vec<Peak>; 4],
}

impl Default for Signature {
    fn default() -> Self {
        Self { sample_rate: SAMPLE_RATE, samples: 0, bands: [Vec::new(), Vec::new(), Vec::new(), Vec::new()] }
    }
}

impl Signature {
    pub fn peak_count(&self) -> usize {
        self.bands.iter().map(Vec::len).sum()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; HEADER_SIZE];
        out.extend_from_slice(&CONTENTS.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for (band, peaks) in self.bands.iter().enumerate() {
            if peaks.is_empty() {
                continue;
            }
            let mut body = Vec::new();
            let mut offset = 0u32;
            for peak in peaks {
                let pass = peak.pass.max(offset);
                if pass - offset >= 255 {
                    body.push(0xff);
                    body.extend_from_slice(&pass.to_le_bytes());
                    offset = pass;
                }
                body.push((pass - offset) as u8);
                body.extend_from_slice(&peak.magnitude.to_le_bytes());
                body.extend_from_slice(&peak.bin.to_le_bytes());
                offset = pass;
            }
            out.extend_from_slice(&(BAND0 + band as u32).to_le_bytes());
            out.extend_from_slice(&(body.len() as u32).to_le_bytes());
            let unpadded = body.len();
            out.extend_from_slice(&body);
            out.resize(out.len() + ((4 - unpadded % 4) % 4), 0);
        }

        let size = (out.len() - HEADER_SIZE) as u32;
        set32(&mut out, HEADER_SIZE + 4, size);
        set32(&mut out, 0, MAGIC);
        set32(&mut out, 8, size);
        set32(&mut out, 12, FIXED_MAGIC);
        set32(&mut out, 28, sample_rate_id(self.sample_rate) << 27);
        set32(&mut out, 40, self.samples + self.sample_rate / 4 - self.sample_rate / 100);
        set32(&mut out, 44, FIXED);
        let checksum = crc32(&out[8..]);
        set32(&mut out, 4, checksum);
        out
    }

    pub fn encode_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(self.encode())
    }

    pub fn data_uri(&self) -> String {
        format!("data:audio/vnd.shazam.sig;base64,{}", self.encode_base64())
    }

    /// Strict decoder used by tests and diagnostic tooling; malformed or truncated input is `None`.
    pub fn decode(input: &[u8]) -> Option<Self> {
        if input.len() < HEADER_SIZE + 8
            || get32(input, 0)? != MAGIC
            || get32(input, 12)? != FIXED_MAGIC
            || get32(input, 4)? != crc32(&input[8..])
        {
            return None;
        }
        let size = get32(input, 8)? as usize;
        if size != input.len() - HEADER_SIZE
            || get32(input, HEADER_SIZE)? != CONTENTS
            || get32(input, HEADER_SIZE + 4)? as usize != size
        {
            return None;
        }
        let sample_rate = rate_of_id(get32(input, 28)? >> 27);
        if sample_rate == 0 {
            return None;
        }
        let with_lead = get32(input, 40)?;
        let lead = sample_rate / 4 - sample_rate / 100;
        let samples = with_lead.saturating_sub(lead);
        let mut bands: [Vec<Peak>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        let mut at = HEADER_SIZE + 8;
        while at + 8 <= input.len() {
            let tag = get32(input, at)?;
            let len = get32(input, at + 4)? as usize;
            at += 8;
            if !(BAND0..BAND0 + 4).contains(&tag) || at.checked_add(len)? > input.len() {
                return None;
            }
            let end = at + len;
            let mut offset = 0u32;
            while at < end {
                let mut delta = *input.get(at)?;
                at += 1;
                if delta == 0xff {
                    if at + 5 > end {
                        return None;
                    }
                    offset = get32(input, at)?;
                    at += 4;
                    delta = *input.get(at)?;
                    at += 1;
                }
                if at + 4 > end {
                    return None;
                }
                let pass = offset.checked_add(u32::from(delta))?;
                let magnitude = u16::from_le_bytes([input[at], input[at + 1]]);
                let bin = u16::from_le_bytes([input[at + 2], input[at + 3]]);
                at += 4;
                offset = pass;
                bands[(tag - BAND0) as usize].push(Peak { pass, magnitude, bin });
            }
            let padding = (4 - len % 4) % 4;
            let padded_end = end.checked_add(padding)?;
            if padded_end > input.len() || input[end..padded_end].iter().any(|byte| *byte != 0) {
                return None;
            }
            at = padded_end;
        }
        Some(Self { sample_rate, samples, bands })
    }
}

fn set32(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn get32(input: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*input.get(at)?, *input.get(at + 1)?, *input.get(at + 2)?, *input.get(at + 3)?]))
}

fn sample_rate_id(rate: u32) -> u32 {
    match rate {
        8_000 => 1,
        11_025 => 2,
        16_000 => 3,
        32_000 => 4,
        44_100 => 5,
        48_000 => 6,
        _ => 3,
    }
}

fn rate_of_id(id: u32) -> u32 {
    match id {
        1 => 8_000,
        2 => 11_025,
        3 => 16_000,
        4 => 32_000,
        5 => 44_100,
        6 => 48_000,
        _ => 0,
    }
}

/// Incremental 16 kHz mono fingerprint generator. Not thread-safe; keep it on the capture worker.
pub struct SignatureGenerator {
    ring: [f32; FFT],
    ring_pos: usize,
    pending: Vec<f32>,
    fed: u32,
    window: [f32; FFT],
    bitrev: [u16; FFT],
    re: [f32; FFT],
    im: [f32; FFT],
    cos_t: [f32; FFT / 2],
    sin_t: [f32; FFT / 2],
    spectra: Vec<[f32; BINS]>,
    spread: Vec<[f32; BINS]>,
    written: usize,
    peaks: [Vec<Peak>; 4],
}

impl Default for SignatureGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl SignatureGenerator {
    pub fn new() -> Self {
        let mut window = [0.0f32; FFT];
        for (index, value) in window.iter_mut().enumerate() {
            *value = (0.5 - 0.5 * (2.0 * std::f64::consts::PI * (index + 1) as f64 / (FFT + 1) as f64).cos()) as f32;
        }
        let mut bitrev = [0u16; FFT];
        for (index, slot) in bitrev.iter_mut().enumerate() {
            let mut reversed = 0u16;
            let mut value = index as u16;
            for _ in 0..11 {
                reversed = (reversed << 1) | (value & 1);
                value >>= 1;
            }
            *slot = reversed;
        }
        let mut cos_t = [0.0f32; FFT / 2];
        let mut sin_t = [0.0f32; FFT / 2];
        for index in 0..FFT / 2 {
            let angle = 2.0 * std::f64::consts::PI * index as f64 / FFT as f64;
            cos_t[index] = angle.cos() as f32;
            sin_t[index] = (-angle.sin()) as f32;
        }
        Self {
            ring: [0.0; FFT],
            ring_pos: 0,
            pending: Vec::with_capacity(HOP),
            fed: 0,
            window,
            bitrev,
            re: [0.0; FFT],
            im: [0.0; FFT],
            cos_t,
            sin_t,
            spectra: vec![[0.0; BINS]; HISTORY],
            spread: vec![[0.0; BINS]; HISTORY],
            written: 0,
            peaks: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        }
    }

    /// Feed mono samples in [-1, 1]. Samples are scaled to 16-bit levels as the format expects.
    pub fn process(&mut self, samples: &[f32]) {
        self.fed = self.fed.saturating_add(samples.len() as u32);
        let mut at = 0usize;
        if !self.pending.is_empty() {
            let take = (HOP - self.pending.len()).min(samples.len());
            self.pending.extend_from_slice(&samples[..take]);
            at = take;
            if self.pending.len() < HOP {
                return;
            }
            let hop = std::mem::take(&mut self.pending);
            self.step(&hop);
        }
        while at + HOP <= samples.len() {
            self.step(&samples[at..at + HOP]);
            at += HOP;
        }
        if at < samples.len() {
            self.pending.extend_from_slice(&samples[at..]);
        }
    }

    /// Every peak decided so far. The newest ~0.4 s is still pending by construction.
    pub fn signature(&self) -> Signature {
        Signature { sample_rate: SAMPLE_RATE, samples: self.fed, bands: self.peaks.clone() }
    }

    pub fn finish(self) -> Signature {
        self.signature()
    }

    pub fn samples_fed(&self) -> u32 {
        self.fed
    }

    fn step(&mut self, hop: &[f32]) {
        for (index, sample) in hop.iter().enumerate() {
            self.ring[self.ring_pos + index] = (sample * 32768.0).clamp(-32768.0, 32767.0);
        }
        self.ring_pos = (self.ring_pos + HOP) & (FFT - 1);
        self.fft();
        self.spread();
        self.written += 1;
        if self.written >= 46 {
            self.find_peaks();
        }
    }

    fn fft(&mut self) {
        for index in 0..FFT {
            let reversed = usize::from(self.bitrev[index]);
            self.re[reversed] = self.ring[(index + self.ring_pos) & (FFT - 1)] * self.window[index];
            self.im[reversed] = 0.0;
        }
        let mut len = 2usize;
        while len <= FFT {
            let half = len / 2;
            let step = FFT / len;
            for start in (0..FFT).step_by(len) {
                for index in 0..half {
                    let turn = index * step;
                    let even = start + index;
                    let odd = even + half;
                    let wr = self.cos_t[turn];
                    let wi = self.sin_t[turn];
                    let tr = self.re[odd] * wr - self.im[odd] * wi;
                    let ti = self.re[odd] * wi + self.im[odd] * wr;
                    self.re[odd] = self.re[even] - tr;
                    self.im[odd] = self.im[even] - ti;
                    self.re[even] += tr;
                    self.im[even] += ti;
                }
            }
            len <<= 1;
        }
        let out = &mut self.spectra[self.written & (HISTORY - 1)];
        for (index, value) in out.iter_mut().enumerate() {
            *value = ((self.re[index] * self.re[index] + self.im[index] * self.im[index]) / 131072.0).max(1e-10);
        }
    }

    fn spread(&mut self) {
        let at = self.written & (HISTORY - 1);
        let mut spectrum = self.spectra[at];
        for index in 0..BINS - 2 {
            spectrum[index] = spectrum[index].max(spectrum[index + 1]).max(spectrum[index + 2]);
        }
        for index in 0..BINS {
            let mut value = spectrum[index];
            for back in SPREAD {
                let older = self.written.wrapping_sub(back) & (HISTORY - 1);
                value = value.max(self.spread[older][index]);
                self.spread[older][index] = value;
            }
        }
        self.spread[at] = spectrum;
    }

    fn find_peaks(&mut self) {
        let next = self.written;
        let candidate = self.spectra[next.wrapping_sub(46) & (HISTORY - 1)];
        let before = self.spread[next.wrapping_sub(49) & (HISTORY - 1)];
        let pass = (next - 46) as u32;
        for bin in 10..=1014 {
            let power = candidate[bin];
            if power < MIN_POWER || power < before[bin - 1] {
                continue;
            }
            let mut around = 0.0f32;
            for offset in NEIGHBOURS {
                around = around.max(before[(bin as isize + offset) as usize]);
            }
            if power <= around {
                continue;
            }
            let mut others = around;
            for offset in OTHER_HOPS {
                others = others.max(self.spread[(next as isize + offset) as usize & (HISTORY - 1)][bin - 1]);
            }
            if power <= others {
                continue;
            }
            let magnitude_at = |value: f32| value.max(MIN_POWER).ln() * 1477.3 + 6144.0;
            let magnitude = magnitude_at(power);
            let low = magnitude_at(candidate[bin - 1]);
            let high = magnitude_at(candidate[bin + 1]);
            let curve = magnitude * 2.0 - low - high;
            let shift = if curve > 0.0 { (high - low) * 32.0 / curve } else { 0.0 };
            let bin64 = bin as f32 * 64.0 + shift;
            if !(0.0..65535.0).contains(&bin64) {
                continue;
            }
            let peak = Peak { pass, magnitude: magnitude.clamp(0.0, 65535.0) as u16, bin: bin64 as u16 };
            let hz = peak.hz() as f32;
            if let Some(band) = BANDS
                .iter()
                .position(|(low, high)| hz >= *low && if *high == 5500.0 { hz <= *high } else { hz < *high })
            {
                self.peaks[band].push(peak);
            }
        }
    }
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ping_signal() -> Vec<f32> {
        // Seven 0.3 s Hann-envelope tone pings, 0.8 s apart, on silence.
        let pings =
            [(0.6, 400.0), (1.4, 1000.0), (2.2, 2000.0), (3.0, 4000.0), (3.8, 700.0), (4.6, 3000.0), (5.4, 1500.0)];
        let mut out = vec![0.0f32; (SAMPLE_RATE as f32 * 6.2) as usize];
        for (center, hz) in pings {
            let len = 0.3;
            let from = ((center - len / 2.0) * f64::from(SAMPLE_RATE)) as usize;
            let count = (len * f64::from(SAMPLE_RATE)) as usize;
            for index in 0..count {
                if from + index >= out.len() {
                    break;
                }
                let envelope = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * index as f64 / count as f64).cos();
                out[from + index] += (0.3
                    * envelope
                    * (2.0 * std::f64::consts::PI * f64::from(hz) * (from + index) as f64 / f64::from(SAMPLE_RATE))
                        .sin()) as f32;
            }
        }
        out
    }

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn encode_decode_roundtrip_including_delta_escape() {
        let signature = Signature {
            sample_rate: SAMPLE_RATE,
            samples: 12_000,
            bands: [
                vec![Peak { pass: 3, magnitude: 5_000, bin: 100 }, Peak { pass: 260, magnitude: 6_000, bin: 200 }],
                vec![Peak { pass: 1_000, magnitude: 7_000, bin: 400 }],
                vec![],
                vec![Peak { pass: 4, magnitude: 1_000, bin: 900 }],
            ],
        };
        assert_eq!(Signature::decode(&signature.encode()), Some(signature));
    }

    #[test]
    fn matches_reference_synthetic_fixture() {
        let mut generator = SignatureGenerator::new();
        generator.process(&ping_signal());
        let signature = generator.finish();
        assert_eq!(signature.data_uri(), include_str!("fixtures/synthetic.uri").trim());
    }

    #[test]
    fn decoder_rejects_missing_or_dirty_section_padding() {
        let signature = Signature {
            sample_rate: SAMPLE_RATE,
            samples: 128,
            bands: [vec![Peak { pass: 3, magnitude: 5_000, bin: 100 }], vec![], vec![], vec![]],
        };
        let mut encoded = signature.encode();
        assert!(Signature::decode(&encoded).is_some());
        let dirty = encoded.len() - 1;
        encoded[dirty] = 1;
        assert!(Signature::decode(&encoded).is_none());
        let mut encoded = signature.encode();
        encoded.pop();
        assert!(Signature::decode(&encoded).is_none());
    }

    #[test]
    fn silence_has_no_peaks() {
        let mut generator = SignatureGenerator::new();
        generator.process(&vec![0.0; SAMPLE_RATE as usize * 12]);
        assert!(generator.finish().bands.iter().all(Vec::is_empty));
    }

    #[test]
    fn seven_pings_land_in_the_right_bands() {
        let mut generator = SignatureGenerator::new();
        generator.process(&ping_signal());
        let signature = generator.finish();
        for (band, hz) in [(0, 400.0), (1, 1000.0), (2, 2000.0), (3, 4000.0), (1, 700.0), (2, 3000.0), (2, 1500.0)] {
            assert!(
                signature.bands[band].iter().any(|peak| (peak.hz() - hz).abs() < 4.0),
                "no {hz} Hz peak in band {band}: {:?}",
                signature.bands[band]
            );
        }
    }
}
