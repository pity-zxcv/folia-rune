//! The decisions of 智能平衡 (ReplayGain mode 'auto'), ported verbatim from
//! upstream `volumeBalance/balanceRules.ts`: which reading of a song's
//! loudness to trust, what gain it gives, the typical guess, when a better
//! reading may still move a playing song, and whether a play heard the song
//! whole. Pure — no I/O, exactly as upstream keeps it.

/// `SILENCE_DB` of signalAnalysis — no block passed BS.1770's -70 LUFS gate.
pub const SILENCE_DB: f64 = -90.0;
/// `VOLUME_BALANCE_TARGET_DB` — the level the big streaming services play at.
pub const TARGET_DB: f64 = -14.0;
/// `VOLUME_BALANCE_MAX_BOOST_DB` — past it a near-silent track's noise lifts too.
pub const MAX_BOOST_DB: f64 = 6.0;
/// `VOLUME_BALANCE_PEAK_CEILING_DB` — keeps 1.5 dB under full scale.
pub const PEAK_CEILING_DB: f64 = -1.5;
/// `TAG_TARGET_OFFSET_DB` — ReplayGain 2 tags aim at -18 LUFS, 4 dB under target.
pub const TAG_TARGET_OFFSET_DB: f64 = 4.0;
/// `LIVE_MIN_SOUND_SEC` — seconds of sound the deck's own meter must have heard.
pub const LIVE_MIN_SOUND_SEC: f64 = 10.0;
/// `TYPICAL_SIZE` — how many whole-track readings the typical guess is taken over.
pub const TYPICAL_SIZE: usize = 20;
/// `TYPICAL_FALLBACK_DB` — the typical guess before any song has been read whole.
pub const TYPICAL_FALLBACK_DB: f64 = -5.0;

pub const EARLY_MOVE_SEC: f64 = 10.0;
pub const EARLY_RAMP_SEC: f64 = 2.0;
pub const LATE_MOVE_SEC: f64 = 30.0;
pub const LATE_RAMP_SEC: f64 = 5.0;
pub const LATE_MIN_CUT_DB: f64 = 3.0;
/// `SET_RAMP_SEC` — a gain set before the song sounds lands before the first note.
pub const SET_RAMP_SEC: f64 = 0.1;
/// `SAME_GAIN_DB` — smaller differences are not a move.
const SAME_GAIN_DB: f64 = 0.05;

/// A song's loudness (BS.1770, LUFS) and its loudest sample, linear.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasuredLoudness {
    pub loudness: f64,
    pub peak: Option<f64>,
}

/// `isAudible` — false at SILENCE_DB, where no block passed the -70 LUFS gate.
pub fn is_audible(measured: MeasuredLoudness) -> bool {
    measured.loudness > SILENCE_DB
}

/// `BalanceReading` — most trusted first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    File,
    Played,
    Profile,
    Tag,
    Head,
    Platform,
    Live,
    Typical,
}

impl Reading {
    pub fn name(self) -> &'static str {
        match self {
            Reading::File => "file",
            Reading::Played => "played",
            Reading::Profile => "profile",
            Reading::Tag => "tag",
            Reading::Head => "head",
            Reading::Platform => "platform",
            Reading::Live => "live",
            Reading::Typical => "typical",
        }
    }
}

/// `BalanceInputs` — every loudness fact a song can carry, best first.
#[derive(Debug, Clone, Copy, Default)]
pub struct Inputs {
    pub file: Option<MeasuredLoudness>,
    pub played: Option<MeasuredLoudness>,
    pub profile: Option<MeasuredLoudness>,
    /// A local file's ReplayGain track gain (dB, as tagged) and peak (linear).
    pub tag: Option<(f64, Option<f64>)>,
    /// BS.1770 loudness of the head only.
    pub head: Option<f64>,
    /// An online platform's own gain for the song, already relative to the target.
    pub platform_db: Option<f64>,
    /// The playing deck's own meter, once it has heard LIVE_MIN_SOUND_SEC.
    pub live: Option<f64>,
    pub typical_db: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub reading: Reading,
    pub gain_db: f64,
    pub effective_gain_db: f64,
    pub estimated: bool,
}

/// `liftWithinPeak` — a gain that may lift: no more than the cap, and only
/// while the peak stays under the ceiling.
pub fn lift_within_peak(gain_db: f64, peak: Option<f64>) -> f64 {
    if gain_db <= 0.0 {
        return gain_db;
    }
    let Some(peak) = peak.filter(|peak| *peak > 0.0) else { return 0.0 };
    let headroom_db = PEAK_CEILING_DB - 20.0 * peak.log10();
    gain_db.min(MAX_BOOST_DB).min(headroom_db.max(0.0))
}

/// `chooseBalance` — the most trusted reading there is, and the gain it
/// gives. Every estimate only turns a song down.
pub fn choose_balance(inputs: &Inputs) -> Choice {
    for (reading, measured) in [(Reading::File, inputs.file), (Reading::Played, inputs.played), (Reading::Profile, inputs.profile)] {
        let Some(measured) = measured else { continue };
        if !is_audible(measured) {
            continue;
        }
        let gain_db = TARGET_DB - measured.loudness;
        return Choice { reading, gain_db, effective_gain_db: lift_within_peak(gain_db, measured.peak), estimated: false };
    }
    if let Some((tag_gain_db, tag_peak)) = inputs.tag {
        let gain_db = tag_gain_db + TAG_TARGET_OFFSET_DB;
        return Choice { reading: Reading::Tag, gain_db, effective_gain_db: lift_within_peak(gain_db, tag_peak), estimated: false };
    }
    for (reading, gain_db) in [
        (Reading::Head, inputs.head.map(|head| TARGET_DB - head)),
        (Reading::Platform, inputs.platform_db),
        (Reading::Live, inputs.live.map(|live| TARGET_DB - live)),
        (Reading::Typical, Some(inputs.typical_db)),
    ] {
        if let Some(gain_db) = gain_db.filter(|gain| gain.is_finite()) {
            return Choice { reading, gain_db, effective_gain_db: gain_db.min(0.0), estimated: true };
        }
    }
    Choice { reading: Reading::Typical, gain_db: TYPICAL_FALLBACK_DB, effective_gain_db: TYPICAL_FALLBACK_DB, estimated: true }
}

/// `typicalGainDb` — the median gain of the last TYPICAL_SIZE whole-track
/// readings, never a lift; TYPICAL_FALLBACK_DB before any.
pub fn typical_gain_db(gains: &[f64]) -> f64 {
    let start = gains.len().saturating_sub(TYPICAL_SIZE);
    let mut recent: Vec<f64> = gains[start..].iter().copied().filter(|gain| gain.is_finite()).collect();
    if recent.is_empty() {
        return TYPICAL_FALLBACK_DB;
    }
    recent.sort_by(f64::total_cmp);
    let middle = recent.len() / 2;
    let median = if recent.len() % 2 == 1 {
        recent[middle]
    } else {
        (recent[middle - 1] + recent[middle]) / 2.0
    };
    median.min(0.0)
}

/// `MoveQuestion` — what a better reading asks about a song already playing.
pub struct MoveQuestion {
    pub play_sec: f64,
    pub moved: bool,
    pub current_db: f64,
    pub next_db: f64,
    pub blend_audible: bool,
}

/// `planBalanceMove`'s answer: 'set' before it sounds, ease in over rampSec,
/// 'hold' until the blend ends, or nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Move {
    Set,
    Hold,
    Ramp(f64),
}

pub fn plan_balance_move(question: &MoveQuestion) -> Option<Move> {
    if (question.next_db - question.current_db).abs() < SAME_GAIN_DB {
        return None;
    }
    if question.play_sec <= 0.0 {
        return Some(Move::Set);
    }
    if question.moved {
        return None;
    }
    let ramp_sec = if question.play_sec < EARLY_MOVE_SEC {
        Some(EARLY_RAMP_SEC)
    } else if question.play_sec < LATE_MOVE_SEC && question.next_db <= question.current_db - LATE_MIN_CUT_DB {
        Some(LATE_RAMP_SEC)
    } else {
        None
    };
    ramp_sec.map(|ramp| if question.blend_audible { Move::Hold } else { Move::Ramp(ramp) })
}

/// `BrokenPlay` — what stopped a play from counting as a whole one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokenPlay {
    Seek,
    Gap,
}

impl BrokenPlay {
    pub fn name(self) -> &'static str {
        match self {
            BrokenPlay::Seek => "seek",
            BrokenPlay::Gap => "gap",
        }
    }
}

/// `MeteredPlay` — one play as a deck's meter heard it.
#[derive(Debug, Clone, Copy)]
pub struct MeteredPlay {
    pub loudness: f64,
    pub peak: f64,
    /// Media seconds it went through: a stall or a pause adds none, a bent
    /// tempo what the song moved.
    pub heard_sec: f64,
    pub from_sec: f64,
    pub to_sec: f64,
    pub broken: Option<BrokenPlay>,
}

/// `PLAY_MISS_TOLERANCE_SEC` — a blended song stops a little before its media runs out.
pub const PLAY_MISS_TOLERANCE_SEC: f64 = 2.0;
/// `PLAY_LATE_START_SEC` — how far past its leading silence a whole play may start.
pub const PLAY_LATE_START_SEC: f64 = 2.0;

pub struct WholePlayQuestion {
    pub duration: f64,
    pub lead_in_sec: Option<f64>,
    pub clip: Option<String>,
}

/// `whyNotWholePlay` — why a play does not tell the song's loudness, or null
/// when it heard the song whole.
pub fn why_not_whole_play(play: &MeteredPlay, question: &WholePlayQuestion) -> Option<String> {
    if let Some(broken) = play.broken {
        return Some(broken.name().to_owned());
    }
    if let Some(clip) = &question.clip {
        return Some(format!("not the whole song ({clip})"));
    }
    if !(question.duration.is_finite() && question.duration > 0.0) {
        return Some("length unknown".to_owned());
    }
    if play.from_sec > question.lead_in_sec.unwrap_or(0.0).max(0.0) + PLAY_LATE_START_SEC {
        return Some(format!("started at {:.1}s", play.from_sec));
    }
    if question.duration - play.to_sec > PLAY_MISS_TOLERANCE_SEC {
        return Some(format!("stopped at {:.1}s", play.to_sec));
    }
    if play.loudness <= SILENCE_DB {
        return Some("silence".to_owned());
    }
    None
}


// ---------------------------------------------------------------------------
// The live meter — upstream `volumeBalance/balanceMeter.ts`. In upstream the
// tap is a Web Audio analyser chain read on a timer; the rust port feeds the
// meter straight from the output chain ahead of the balance gain, which is
// sample-exact where upstream is a render quantum off (its own comment says
// so). The DSP is the same: a 4th-order Butterworth low-pass at the analysis
// band, the BS.1770 K-weighting filter, 100 ms power steps, the same gates.

/// `ANALYSIS_BAND_HZ` — where the file measurement's band ends.
const ANALYSIS_BAND_HZ: f64 = 10_000.0;
/// `LUFS_OFFSET_DB` of BS.1770.
const LUFS_OFFSET_DB: f64 = -0.691;
/// `ABSOLUTE_GATE_LUFS` of BS.1770.
const ABSOLUTE_GATE_LUFS: f64 = -70.0;
/// `RELATIVE_GATE_LU` of BS.1770.
const RELATIVE_GATE_LU: f64 = 10.0;

/// `gatedLoudness` of signalAnalysis, over 100 ms power steps: 400 ms blocks
/// (four steps), absolute gate at -70 LUFS, relative gate 10 LU under that.
pub fn gated_loudness(steps: &[f64]) -> f64 {
    let mut blocks = Vec::new();
    for index in 3..steps.len() {
        blocks.push((steps[index - 3] + steps[index - 2] + steps[index - 1] + steps[index]) / 4.0);
    }
    let lufs = |power: f64| LUFS_OFFSET_DB + 10.0 * power.log10();
    let mean_above = |gate: f64| {
        let mut sum = 0.0;
        let mut count = 0usize;
        for &block in &blocks {
            if block > 0.0 && lufs(block) > gate {
                sum += block;
                count += 1;
            }
        }
        if count > 0 { sum / count as f64 } else { 0.0 }
    };
    let audible = mean_above(ABSOLUTE_GATE_LUFS);
    if !(audible > 0.0) {
        return SILENCE_DB;
    }
    lufs(mean_above((lufs(audible) - RELATIVE_GATE_LU).max(ABSOLUTE_GATE_LUFS)))
}

/// `kWeightStep` — the BS.1770 K-weighting filter (high shelf + high pass),
/// as a running per-sample filter. Same constants as the track profile's copy.
pub fn k_weight_step(sample_rate: f64) -> impl FnMut(f64) -> f64 + Send {
    let shelf_hz = 1681.974450955533;
    let shelf_gain_db = 3.999843853973347;
    let shelf_q = 0.7071752369554196;
    let k1 = (std::f64::consts::PI * shelf_hz / sample_rate).tan();
    let vh = 10f64.powf(shelf_gain_db / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let d0 = 1.0 + k1 / shelf_q + k1 * k1;
    let b = [
        (vh + (vb * k1) / shelf_q + k1 * k1) / d0,
        (2.0 * (k1 * k1 - vh)) / d0,
        (vh - (vb * k1) / shelf_q + k1 * k1) / d0,
    ];
    let a = [(2.0 * (k1 * k1 - 1.0)) / d0, (1.0 - k1 / shelf_q + k1 * k1) / d0];
    let hp_hz = 38.13547087602444;
    let hp_q = 0.5003270373238773;
    let k2 = (std::f64::consts::PI * hp_hz / sample_rate).tan();
    let d1 = 1.0 + k2 / hp_q + k2 * k2;
    let c = [(2.0 * (k2 * k2 - 1.0)) / d1, (1.0 - k2 / hp_q + k2 * k2) / d1];
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    let (mut p1, mut p2, mut q1, mut q2) = (0.0, 0.0, 0.0, 0.0);
    move |x| {
        let y = b[0] * x + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = y;
        let z = y - 2.0 * p1 + p2 - c[0] * q1 - c[1] * q2;
        p2 = p1;
        p1 = y;
        q2 = q1;
        q1 = z;
        z
    }
}

/// `bandStep` — a 4th-order Butterworth low-pass at ANALYSIS_BAND_HZ, running.
/// At sample rates where the band is already cut (22.05 kHz and under) the
/// filter is the identity, as upstream's is.
fn band_step(sample_rate: f64) -> Box<dyn FnMut(f64) -> f64 + Send> {
    if ANALYSIS_BAND_HZ >= sample_rate * 0.45 {
        return Box::new(|x| x);
    }
    let mut stages: Vec<Box<dyn FnMut(f64) -> f64 + Send>> = Vec::new();
    for q in [0.5412f64, 1.3066] {
        let w = (2.0 * std::f64::consts::PI * ANALYSIS_BAND_HZ) / sample_rate;
        let cos = w.cos();
        let a0 = 1.0 + w.sin() / (2.0 * q);
        let b0 = (1.0 - cos) / 2.0 / a0;
        let a1 = (-2.0 * cos) / a0;
        let a2 = (1.0 - w.sin() / (2.0 * q)) / a0;
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        stages.push(Box::new(move |x: f64| {
            let y = b0 * (x + 2.0 * x1 + x2) - a1 * y1 - a2 * y2;
            x2 = x1;
            x1 = x;
            y2 = y1;
            y1 = y;
            y
        }));
    }
    let mut second = stages.pop().unwrap();
    let mut first = stages.pop().unwrap();
    Box::new(move |x| second(first(x)))
}

/// The sample-rate-dependent parts of one meter, reset per play exactly as
/// upstream resets its filters on a new source.
struct MeterDsp {
    weigh_left: Box<dyn FnMut(f64) -> f64 + Send>,
    weigh_right: Box<dyn FnMut(f64) -> f64 + Send>,
    band_left: Box<dyn FnMut(f64) -> f64 + Send>,
    band_right: Box<dyn FnMut(f64) -> f64 + Send>,
}

impl MeterDsp {
    fn new(sample_rate: f64) -> Self {
        Self {
            weigh_left: Box::new(k_weight_step(sample_rate)),
            weigh_right: Box::new(k_weight_step(sample_rate)),
            band_left: band_step(sample_rate),
            band_right: band_step(sample_rate),
        }
    }
}

/// One play's metering state — upstream's per-deck accumulation, minus the
/// media-clock bookkeeping the host drives in the rust port.
pub struct Meter {
    sample_rate: f64,
    dsp: MeterDsp,
    step_length: usize,
    audible_step: f64,
    steps: Vec<f64>,
    power: f64,
    filled: usize,
    peak: f64,
    audible_steps: usize,
}

impl Meter {
    pub fn new(sample_rate: f64) -> Self {
        Self {
            sample_rate,
            dsp: MeterDsp::new(sample_rate),
            step_length: (sample_rate / 10.0).round() as usize,
            audible_step: 10f64.powf((ABSOLUTE_GATE_LUFS - LUFS_OFFSET_DB) / 10.0),
            steps: Vec::new(),
            power: 0.0,
            filled: 0,
            peak: 0.0,
            audible_steps: 0,
        }
    }

    /// Upstream's `reset` on a new source: the old readings describe a play
    /// that is over — filters, steps and peak all start again.
    pub fn reset(&mut self) {
        *self = Self::new(self.sample_rate);
    }

    /// One stereo frame, ahead of the balance gain. The per-sample arithmetic
    /// is upstream's tick loop verbatim.
    pub fn feed(&mut self, left: f32, right: f32) {
        let l = f64::from(left);
        let r = f64::from(right);
        self.peak = self.peak.max(l.abs()).max(r.abs());
        let wl = (self.dsp.weigh_left)((self.dsp.band_left)(l));
        let wr = (self.dsp.weigh_right)((self.dsp.band_right)(r));
        self.power += wl * wl + wr * wr;
        self.filled += 1;
        if self.filled == self.step_length {
            let step = self.power / self.step_length as f64;
            self.steps.push(step);
            if step > self.audible_step {
                self.audible_steps += 1;
            }
            self.power = 0.0;
            self.filled = 0;
        }
    }

    /// `liveLoudness` — the loudness heard so far, once LIVE_MIN_SOUND_SEC of
    /// it was sound.
    pub fn live_loudness(&self) -> Option<f64> {
        (self.audible_steps as f64 / 10.0 >= LIVE_MIN_SOUND_SEC).then(|| gated_loudness(&self.steps))
    }

    /// The play so far as metered loudness and peak — the host adds the
    /// media-clock fields.
    pub fn loudness(&self) -> f64 {
        gated_loudness(&self.steps)
    }

    pub fn peak(&self) -> f64 {
        self.peak
    }
}
