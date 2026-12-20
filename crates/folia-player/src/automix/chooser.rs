// Which kind of transition two songs should get, and the musical evidence behind that choice.

use super::curves::tone_tilt;
use super::musical_time::{TempoMatch, TempoRelation, settled_bpm, tempo_match};
use super::profile::{KeyEstimate, TrackProfile};

pub const BEAT_CUT_SEC: f64 = 0.04;
pub const CUT_LEAD_SEC: f64 = 1.5;
pub const HEAD_BUDGET_SEC: f64 = 0.05;
const MIN_KEY_CONFIDENCE: f64 = 0.25;
const FADE_OUT_SLOPE_DB_PER_SEC: f64 = -1.5;
const INTRO_SILENCE_SEC: f64 = 0.3;
const ENERGY_STEP_CEILING_DB: f64 = 12.0;
const ENERGY_STEP_SCALE: f64 = 0.4;
const HOT_START_SCALE: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionStyle {
    BeatCut,
    BassSwap,
    TailRide,
    PlainBlend,
}

impl TransitionStyle {
    fn scale(self) -> f64 {
        match self {
            Self::BeatCut | Self::BassSwap | Self::PlainBlend => 1.0,
            Self::TailRide => 1.4,
        }
    }

    fn together(self) -> f64 {
        match self {
            Self::BeatCut | Self::PlainBlend => 0.0,
            Self::BassSwap => 0.55,
            Self::TailRide => 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRelation {
    Compatible,
    Adjacent,
    Neutral,
    Clashing,
    Unknown,
}

impl KeyRelation {
    fn scale(self) -> f64 {
        match self {
            Self::Compatible | Self::Unknown => 1.0,
            Self::Adjacent => 0.85,
            Self::Neutral => 0.7,
            Self::Clashing => 0.4,
        }
    }
}

fn usable_key(estimate: Option<KeyEstimate>) -> Option<KeyEstimate> {
    estimate.filter(|estimate| estimate.key >= 0 && estimate.confidence >= MIN_KEY_CONFIDENCE)
}

fn end_key(profile: Option<&TrackProfile>, outro: bool) -> Option<KeyEstimate> {
    let profile = profile?;
    let endpoint = if outro { profile.outro_key } else { Some(profile.intro_key) };
    usable_key(endpoint).or_else(|| {
        usable_key(Some(KeyEstimate { key: profile.key, major: profile.major, confidence: profile.key_confidence }))
    })
}

/// Harmonic relation of the outgoing ending against the incoming opening.
pub fn key_relation(from: Option<&TrackProfile>, to: Option<&TrackProfile>) -> KeyRelation {
    let (Some(a), Some(b)) = (end_key(from, true), end_key(to, false)) else { return KeyRelation::Unknown };
    let interval = (b.key - a.key).rem_euclid(12);
    if a.major == b.major {
        if interval == 0 || interval == 7 || interval == 5 {
            return KeyRelation::Compatible;
        }
        if interval == 2 || interval == 10 {
            return KeyRelation::Adjacent;
        }
    } else if (a.major && interval == 9) || (!a.major && interval == 3) {
        return KeyRelation::Compatible;
    } else if interval == 0 {
        return KeyRelation::Adjacent;
    }
    if interval == 1 || interval == 11 || interval == 6 { KeyRelation::Clashing } else { KeyRelation::Neutral }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StyleChoice {
    pub style: TransitionStyle,
    pub relation: KeyRelation,
    pub tempo: TempoMatch,
    pub length_scale: f64,
    pub tilt_db: [f64; 2],
    pub echo_throw: bool,
    pub reason: String,
}

fn tail_db(profile: Option<&TrackProfile>) -> Option<f64> {
    profile.and_then(|profile| profile.tail_db)
}

/// Ordered musical rules: the first clearly-right join wins, with a plain blend as the fallback.
pub fn choose_transition_style(from: Option<&TrackProfile>, to: Option<&TrackProfile>) -> StyleChoice {
    let relation = key_relation(from, to);
    let tempo = tempo_match(
        settled_bpm(from.and_then(|profile| profile.bpm), from.and_then(|profile| profile.outro_bpm)),
        to.and_then(|profile| profile.bpm),
    );
    let tilt = tone_tilt(from.and_then(|profile| profile.outro_tone).as_ref(), to.map(|profile| &profile.intro_tone));
    let step = match (tail_db(from), to) {
        (Some(tail), Some(incoming)) => (tail - incoming.head_db).abs().min(ENERGY_STEP_CEILING_DB),
        _ => 0.0,
    };
    let energy_scale = 1.0 + (step / ENERGY_STEP_CEILING_DB) * ENERGY_STEP_SCALE;
    let decide = |style: TransitionStyle, reason: &str, extra_scale: f64| StyleChoice {
        style,
        relation,
        tempo,
        length_scale: (relation.scale()
            * style.scale()
            * extra_scale
            * tempo.relation.length_scale()
            * if style == TransitionStyle::BeatCut { 1.0 } else { energy_scale })
        .max(0.25),
        tilt_db: if matches!(style, TransitionStyle::BeatCut | TransitionStyle::PlainBlend) {
            [0.0, 0.0]
        } else {
            tilt
        },
        echo_throw: style == TransitionStyle::BeatCut || from.is_some_and(|profile| profile.ends_hot == Some(true)),
        reason: reason.to_owned(),
    };

    if to.is_some_and(|profile| profile.starts_hot) && from.is_some_and(|profile| profile.bpm.is_some()) {
        let incoming = to.map_or(0.0, |profile| profile.lead_in);
        let bpm = from.and_then(|profile| profile.bpm).unwrap_or(120.0);
        if incoming >= 60.0 / bpm {
            return decide(TransitionStyle::BeatCut, "the next track starts at full level, so this one is cut", 1.0);
        }
        return decide(
            TransitionStyle::BassSwap,
            "the next track starts at full level, so the overlap is kept short",
            HOT_START_SCALE,
        );
    }
    if tempo.relation == TempoRelation::Far
        && from.is_some_and(|profile| profile.bpm.is_some())
        && to.is_some_and(|incoming| incoming.lead_in >= 60.0 / from.and_then(|profile| profile.bpm).unwrap_or(120.0))
    {
        let apart = ((tempo.ratio - 1.0).abs() * 100.0).round() as i64;
        return decide(
            TransitionStyle::BeatCut,
            &format!("the two tempos are {apart}% apart, so this one is cut"),
            1.0,
        );
    }
    if from.is_some_and(|profile| profile.outro_slope.is_some_and(|slope| slope <= FADE_OUT_SLOPE_DB_PER_SEC)) {
        return decide(TransitionStyle::BassSwap, "this track fades out on its own", 1.0);
    }
    if from.is_some_and(|profile| profile.ends_hot == Some(false))
        && to.is_some_and(|profile| profile.lead_in > INTRO_SILENCE_SEC || !profile.starts_hot)
    {
        return decide(TransitionStyle::TailRide, "a decaying tail with an intro to come up underneath it", 1.0);
    }
    if from.is_some() || to.is_some() {
        decide(TransitionStyle::BassSwap, "overlapped, with the low end handed over", 1.0)
    } else {
        decide(TransitionStyle::PlainBlend, "nothing measured about either track", 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendShapeRequest {
    pub style: TransitionStyle,
    pub room: f64,
    pub overlap: f64,
    pub crossover: f64,
    pub next_beat_in: Option<f64>,
    pub period_sec: Option<f64>,
    pub incoming_lead_in: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyledBlend {
    pub style: TransitionStyle,
    pub hold: f64,
    pub overlap: f64,
    pub crossover: f64,
    pub shape_bands: bool,
    pub sweep_out: bool,
    pub together: f64,
}

/// Turns a chosen style into hold/length/crossover, the schedule the renderer realises.
pub fn shape_blend(request: BlendShapeRequest) -> StyledBlend {
    if request.style == TransitionStyle::BeatCut {
        let head_budget = request.incoming_lead_in.unwrap_or(0.0) + HEAD_BUDGET_SEC;
        let max_hold = (request.room - BEAT_CUT_SEC).min(head_budget);
        let steps = match (request.period_sec, request.next_beat_in) {
            (Some(period), Some(next)) if period > 0.0 => ((max_hold - next) / period).floor(),
            _ => -1.0,
        };
        let hold = if steps >= 0.0 {
            request.next_beat_in.unwrap_or(0.0) + steps * request.period_sec.unwrap_or(1.0)
        } else {
            0.0
        };
        return StyledBlend {
            style: request.style,
            hold: hold.max(0.0),
            overlap: BEAT_CUT_SEC,
            crossover: 0.5,
            shape_bands: false,
            sweep_out: false,
            together: 0.0,
        };
    }
    StyledBlend {
        style: request.style,
        hold: 0.0,
        overlap: request.overlap,
        crossover: request.crossover,
        together: request.style.together(),
        shape_bands: request.style != TransitionStyle::PlainBlend,
        sweep_out: request.style == TransitionStyle::BassSwap,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> TrackProfile {
        let mut profile = TrackProfile::unknown(200.0);
        profile.partial = false;
        profile.bpm = Some(120.0);
        profile.outro_bpm = Some(120.0);
        profile.key = 0;
        profile.major = true;
        profile.key_confidence = 0.8;
        profile.intro_key = KeyEstimate { key: 0, major: true, confidence: 0.8 };
        profile.outro_key = Some(KeyEstimate { key: 0, major: true, confidence: 0.8 });
        profile
    }

    #[test]
    fn fifths_relatives_and_clashes_match_the_wheel_rules() {
        let mut a = profile();
        let mut b = profile();
        assert_eq!(key_relation(Some(&a), Some(&b)), KeyRelation::Compatible);
        b.intro_key.key = 7;
        assert_eq!(key_relation(Some(&a), Some(&b)), KeyRelation::Compatible);
        b.intro_key.key = 9;
        b.intro_key.major = false;
        assert_eq!(key_relation(Some(&a), Some(&b)), KeyRelation::Compatible);
        b.intro_key.key = 0;
        assert_eq!(key_relation(Some(&a), Some(&b)), KeyRelation::Adjacent);
        b.intro_key.key = 1;
        b.intro_key.major = true;
        assert_eq!(key_relation(Some(&a), Some(&b)), KeyRelation::Clashing);
        a.outro_key = None;
    }

    #[test]
    fn a_hot_start_without_silence_gets_a_short_bass_swap() {
        let out = profile();
        let mut incoming = profile();
        incoming.starts_hot = true;
        incoming.lead_in = 0.1;
        let choice = choose_transition_style(Some(&out), Some(&incoming));
        assert_eq!(choice.style, TransitionStyle::BassSwap);
        incoming.lead_in = 1.0;
        let choice = choose_transition_style(Some(&out), Some(&incoming));
        assert_eq!(choice.style, TransitionStyle::BeatCut);
    }

    #[test]
    fn beat_cut_waits_only_within_the_incoming_silence_budget() {
        let shaped = shape_blend(BlendShapeRequest {
            style: TransitionStyle::BeatCut,
            room: 1.5,
            overlap: 1.5,
            crossover: 0.5,
            next_beat_in: Some(0.2),
            period_sec: Some(0.5),
            incoming_lead_in: Some(0.7),
        });
        assert!((shaped.hold - 0.7).abs() < 1e-9);
        assert_eq!(shaped.overlap, BEAT_CUT_SEC);
    }
}
