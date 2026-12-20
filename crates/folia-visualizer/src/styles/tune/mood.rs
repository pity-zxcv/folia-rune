// What the character does with the music and the lyrics, decided once per scene frame.

use folia_core::Line;
use icu_properties::{CodePointMapData, props::GeneralCategory};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arms {
    Down,
    Wave,
    Point,
    Up,
    Mouth,
    Eyes,
    Head,
    Hold,
    Chest,
    Out,
    Low,
}

impl Arms {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Wave => "wave",
            Self::Point => "point",
            Self::Up => "up",
            Self::Mouth => "mouth",
            Self::Eyes => "eyes",
            Self::Head => "head",
            Self::Hold => "hold",
            Self::Chest => "chest",
            Self::Out => "out",
            Self::Low => "low",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyes {
    Auto,
    Closed,
    Down,
}

impl Eyes {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Closed => "closed",
            Self::Down => "down",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub air: i32,
    pub dip: i32,
    pub low: i32,
    pub step: i32,
    pub arms: Arms,
    pub side: i32,
    pub up: bool,
    pub halt: bool,
    pub eyes: Eyes,
    pub gaze: Option<f64>,
    pub mouth: bool,
    pub kick: i32,
    pub flip: bool,
}

pub const REST: Pose = Pose {
    air: 0,
    dip: 0,
    low: 0,
    step: 0,
    arms: Arms::Down,
    side: 0,
    up: false,
    halt: false,
    eyes: Eyes::Auto,
    gaze: None,
    mouth: false,
    kick: 0,
    flip: false,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub hook: bool,
}

fn cue_key(text: &str) -> String {
    use GeneralCategory as G;
    let categories = CodePointMapData::<G>::new();
    text.chars()
        .filter(|ch| {
            !ch.is_whitespace()
                && !matches!(
                    categories.get(*ch),
                    G::DashPunctuation
                        | G::OpenPunctuation
                        | G::ClosePunctuation
                        | G::ConnectorPunctuation
                        | G::OtherPunctuation
                        | G::InitialPunctuation
                        | G::FinalPunctuation
                        | G::MathSymbol
                        | G::CurrencySymbol
                        | G::ModifierSymbol
                        | G::OtherSymbol
                )
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// The sung lines, each marked `hook` when its words come back elsewhere in the song.
pub fn lyric_cues(lines: &[Line]) -> Vec<Cue> {
    let mut counts = std::collections::HashMap::new();
    for line in lines {
        let key = cue_key(&line.text);
        if key.chars().count() >= 2 {
            *counts.entry(key).or_insert(0usize) += 1;
        }
    }
    let mut cues: Vec<_> = lines
        .iter()
        .filter(|line| !cue_key(&line.text).is_empty() && line.end > line.start)
        .map(|line| Cue {
            start: line.start,
            end: line.end,
            hook: counts.get(&cue_key(&line.text)).copied().unwrap_or(0) >= 2,
        })
        .collect();
    cues.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    cues
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeatKind {
    Beat,
    Downbeat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatMark {
    pub t: f64,
    pub kind: BeatKind,
}

#[derive(Clone, Copy, Debug)]
pub struct Hearing<'a> {
    pub now: f64,
    pub dt: f64,
    pub power: f64,
    pub bass: f64,
    pub signal: bool,
    pub beats: Option<&'a [BeatMark]>,
    pub heard: f64,
    pub lift: f64,
    pub calm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoodKind {
    Idle,
    Nod,
    Step,
    Jump,
    Wave,
    Sit,
}

impl MoodKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Nod => "nod",
            Self::Step => "step",
            Self::Jump => "jump",
            Self::Wave => "wave",
            Self::Sit => "sit",
        }
    }
}

const MIN_HOLD: f64 = 1.5;
const CROUCH: f64 = 0.16;
const LOOK_UP: f64 = 1.2;
const POINT: f64 = 1.6;
const BREAK: f64 = 4.5;
const MAX_HOLD: f64 = 12.0;

fn ease(value: f64, target: f64, dt: f64, tau: f64) -> f64 {
    value + (target - value) * (1.0 - (-dt / tau).exp())
}

fn last_at_or_before_cues(list: &[Cue], time: f64) -> isize {
    let mut lo = 0usize;
    let mut hi = list.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if list[mid].start <= time { lo = mid + 1 } else { hi = mid }
    }
    lo as isize - 1
}

fn last_at_or_before_beats(list: &[BeatMark], time: f64) -> isize {
    let mut lo = 0usize;
    let mut hi = list.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if list[mid].t <= time { lo = mid + 1 } else { hi = mid }
    }
    lo as isize - 1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodFrame {
    pub pose: Pose,
    pub beat: f64,
    pub hold: bool,
    pub kind: MoodKind,
}

pub struct Mood {
    fast: f64,
    mean: f64,
    heard_for: f64,
    bass_last: f64,
    bass_rise: f64,
    bass_slow: f64,
    quiet_for: f64,
    quiet: bool,
    loud_for: f64,
    soft_for: f64,
    hype: bool,
    beat_index: i32,
    beat_at: f64,
    period: f64,
    down: bool,
    onsets: Vec<f64>,
    last_now: f64,
    mood: MoodKind,
    since: f64,
    low: i32,
    low_since: f64,
    jump_at: f64,
    jump_for: f64,
    hold_for: f64,
}

impl Default for Mood {
    fn default() -> Self {
        Self {
            fast: 0.0,
            mean: 0.0,
            heard_for: 0.0,
            bass_last: 0.0,
            bass_rise: 0.0,
            bass_slow: 0.0,
            quiet_for: 0.0,
            quiet: false,
            loud_for: 0.0,
            soft_for: 0.0,
            hype: false,
            beat_index: -1,
            beat_at: f64::NEG_INFINITY,
            period: 0.5,
            down: false,
            onsets: Vec::new(),
            last_now: f64::NEG_INFINITY,
            mood: MoodKind::Idle,
            since: 0.0,
            low: 0,
            low_since: 0.0,
            jump_at: f64::NEG_INFINITY,
            jump_for: 0.4,
            hold_for: 0.0,
        }
    }
}

impl Mood {
    pub fn new() -> Self {
        Self::default()
    }

    fn restart(&mut self) {
        self.down = false;
        self.beat_index = -1;
        self.beat_at = f64::NEG_INFINITY;
        self.period = 0.5;
        self.onsets.clear();
        self.mood = MoodKind::Idle;
        self.since = 0.0;
        self.hold_for = 0.0;
        self.jump_at = f64::NEG_INFINITY;
    }

    pub fn reset(&mut self) {
        self.low = 0;
        self.low_since = 0.0;
        self.fast = 0.0;
        self.mean = 0.0;
        self.heard_for = 0.0;
        self.bass_last = 0.0;
        self.bass_rise = 0.0;
        self.bass_slow = 0.0;
        self.quiet_for = 0.0;
        self.loud_for = 0.0;
        self.soft_for = 0.0;
        self.quiet = false;
        self.hype = false;
        self.restart();
        self.last_now = f64::NEG_INFINITY;
    }

    fn hear_beat(&mut self, h: Hearing<'_>) -> bool {
        if let Some(beats) = h.beats.filter(|beats| beats.len() > 1) {
            let i = last_at_or_before_beats(beats, h.heard);
            if i < 0 {
                return false;
            }
            let i = i as usize;
            let next = beats[(i + 1).min(beats.len() - 1)];
            self.period = (if next.t > beats[i].t { next.t - beats[i].t } else { self.period }).clamp(0.25, 1.2);
            let fresh = i as i32 != self.beat_index;
            self.beat_index = i as i32;
            self.beat_at = beats[i].t;
            self.down = beats[i].kind == BeatKind::Downbeat;
            return fresh;
        }
        if self.bass_rise > 24.0_f64.max(self.bass_slow * 0.25) && h.now - self.beat_at > 0.28 && h.power > 8.0 {
            if self.beat_at.is_finite() && h.now - self.beat_at < 1.5 {
                self.onsets.push(h.now - self.beat_at);
                if self.onsets.len() > 8 {
                    let excess = self.onsets.len() - 8;
                    self.onsets.drain(0..excess);
                }
            }
            let mut sorted = self.onsets.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            if sorted.len() >= 3 {
                self.period = sorted[sorted.len() / 2].clamp(0.3, 1.2);
            }
            self.beat_index += 1;
            self.beat_at = h.now;
            self.down = self.beat_index % 2 == 0;
            return true;
        }
        false
    }

    fn choose(&self, h: Hearing<'_>, cues: &[Cue], line: Option<Cue>) -> MoodKind {
        let before = last_at_or_before_cues(cues, h.now);
        let next = if before + 1 < cues.len() as isize { Some(cues[(before + 1) as usize]) } else { None };
        let at = if line.is_some() { before - 1 } else { before };
        let previous = if at >= 0 { Some(cues[at as usize]) } else { None };
        let gap = !cues.is_empty()
            && line.is_none()
            && next.is_none_or(|next| next.start - h.now > BREAK)
            && previous.is_none_or(|previous| h.now - previous.end > 1.0);
        if self.quiet || (gap && !self.hype) {
            return MoodKind::Sit;
        }
        if self.hype {
            return if h.calm || h.lift <= 0.0 { MoodKind::Step } else { MoodKind::Jump };
        }
        if line.is_some_and(|line| line.hook) {
            return if h.calm { MoodKind::Nod } else { MoodKind::Wave };
        }
        if self.fast > 20.0 {
            return if self.fast > self.mean * 0.9 { MoodKind::Step } else { MoodKind::Nod };
        }
        MoodKind::Idle
    }

    pub fn step(&mut self, h: Hearing<'_>, cues: &[Cue], act: &str) -> MoodFrame {
        let dt = h.dt.clamp(0.0, 0.25);
        if h.now < self.last_now - 0.5 || h.now > self.last_now + 3.0 {
            self.restart();
        }
        self.last_now = h.now;
        let power = if h.signal { h.power } else { 0.0 };
        let bass = if h.signal { h.bass } else { 0.0 };
        self.fast = ease(self.fast, power, dt, 0.3);
        if h.signal {
            self.heard_for += dt;
        }
        if h.signal {
            self.mean = ease(self.mean, power, dt, self.heard_for.clamp(0.5, 20.0));
        }
        self.bass_slow = ease(self.bass_slow, bass, dt, 0.45);
        self.bass_rise = if dt > 0.0 { bass - self.bass_last } else { 0.0 };
        self.bass_last = bass;
        self.quiet_for = if h.signal && self.fast < 6.0_f64.max(self.mean * 0.3) { self.quiet_for + dt } else { 0.0 };
        if self.quiet_for > 1.2 {
            self.quiet = true;
        } else if !h.signal || self.fast > 10.0_f64.max(self.mean * 0.45) {
            self.quiet = false;
        }
        self.loud_for = if self.fast > 60.0_f64.max(self.mean * 1.18) { self.loud_for + dt } else { 0.0 };
        self.soft_for = if self.fast < self.mean * 1.02 { self.soft_for + dt } else { 0.0 };
        if self.loud_for > 1.0 {
            self.hype = true;
        } else if self.soft_for > 1.5 {
            self.hype = false;
        }
        let fresh = self.hear_beat(h);
        let clock = if h.beats.is_some_and(|beats| beats.len() > 1) { h.heard } else { h.now };
        let phase = if self.beat_at.is_finite() { ((clock - self.beat_at) / self.period).clamp(0.0, 1.0) } else { 0.0 };
        let beat = self.beat_index.max(0) as f64 + phase;
        let i = last_at_or_before_cues(cues, h.now);
        let line = if i >= 0 && h.now < cues[i as usize].end { Some(cues[i as usize]) } else { None };
        let age = line.map_or(f64::INFINITY, |line| h.now - line.start);
        let up = age < LOOK_UP;

        self.since += dt;
        let want = self.choose(h, cues, line);
        let on_beat = fresh || !self.beat_at.is_finite() || clock - self.beat_at > 1.2;
        let airborne = clock - self.jump_at >= 0.0 && clock - self.jump_at < self.jump_for;
        if want != self.mood && self.since >= MIN_HOLD && on_beat && !airborne {
            self.mood = want;
            self.since = 0.0;
        }
        let target = if self.mood == MoodKind::Sit { 2 } else { 0 };
        self.low_since += dt;
        if self.low != target && self.low_since >= CROUCH {
            self.low += (target - self.low).signum() as i32;
            self.low_since = 0.0;
        }
        if self.mood == MoodKind::Jump && fresh && (self.down || h.beats.is_none()) && self.low == 0 {
            self.jump_at = clock;
            self.jump_for = (self.period * 0.85).min(0.45);
        }
        let flight = (clock - self.jump_at) / self.jump_for;
        let height = (3.0 * h.lift).round().clamp(1.0, 5.0);
        let air = if flight >= 0.0 && flight < 1.0 { (height * 4.0 * flight * (1.0 - flight)).round() as i32 } else { 0 };
        let next_down = h.beats.is_some() && self.mood == MoodKind::Jump && phase > 0.8;
        let landing = flight >= 1.0 && flight < 1.0 + CROUCH / self.jump_for;
        let music = self.fast > 20.0 && !self.quiet;
        let dip = if music && self.mood != MoodKind::Sit && self.low == 0 && phase < 0.3 { 1 } else { 0 };

        let free = matches!(act, "listen" | "look");
        if act != "walk" || !self.quiet {
            self.hold_for = 0.0;
        }
        if !free {
            let jumping = act == "guitar" && self.mood == MoodKind::Jump;
            let hold = if act == "walk" && self.quiet {
                self.hold_for += dt;
                self.hold_for < MAX_HOLD
            } else {
                false
            };
            return MoodFrame {
                pose: Pose { up, dip: if act == "walk" || act == "type" { 0 } else { dip }, air: if jumping { air } else { 0 }, halt: hold, ..REST },
                beat,
                hold,
                kind: self.mood,
            };
        }
        let pointing = line.is_some()
            && age < POINT
            && (i == 0 || cues[(i - 1) as usize].end < line.unwrap().start - 3.0 || (line.unwrap().hook && !cues[(i - 1) as usize].hook));
        let pose = Pose {
            air: if self.mood == MoodKind::Jump { air } else { 0 },
            dip: if matches!(self.mood, MoodKind::Nod | MoodKind::Wave) { dip } else { 0 },
            low: if self.low > 0 { self.low } else if self.mood == MoodKind::Jump && (next_down || landing) { 1 } else { 0 },
            step: if self.mood == MoodKind::Step && self.low == 0 && phase < 0.5 {
                if (beat.floor() as i32) % 2 != 0 { 1 } else { 3 }
            } else {
                0
            },
            arms: if self.low == 2 {
                Arms::Down
            } else if pointing && self.mood != MoodKind::Jump {
                Arms::Point
            } else if self.mood == MoodKind::Wave {
                Arms::Wave
            } else {
                Arms::Down
            },
            side: (beat.floor() as i32) % 2,
            up: up || pointing,
            halt: false,
            eyes: Eyes::Auto,
            gaze: None,
            mouth: false,
            kick: 0,
            flip: false,
        };
        MoodFrame { pose, beat, hold: false, kind: self.mood }
    }
}
