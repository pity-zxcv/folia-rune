// Port of machi/engine/beatFx.ts — the town's three smart-beat effects, pure functions:
//   neon pulse    — sign neon splits into three groups, each beat lights the next group in
//                   turn (slow up, slow down) while the others dip a little by contrast, so
//                   the street breathes instead of jumping; near-white lightboxes follow a
//                   small share. Interior lamps and lit windows rise only on the downbeat.
//   drum ripples  — each separated kick spreads a ripple on wet ground under the lyric
//                   screen (at most four alive); dry ground instead thumps the light pools.
//   screen flash  — each loud enough snare slowly lights a spot on the lyric screen, the
//                   spots landing at golden-ratio steps; dense snares just keep it lit.
// Hits read by heard time — the picture is a function of time only, so seeks and pauses are
// always right. Without smart beats a steady clock drives neon and screen instead.

use folia_core::{BeatEvent, DrumHits};

pub const NEON_GROUPS: usize = 3;

/// A beat input: the Rust pipeline carries impact and rhythmic; tone (band shares) is not yet
/// analyzed and stays None — the original defaults it to 1 exactly the same way.
#[derive(Debug, Clone, Copy)]
pub struct BeatFxInput {
    pub time: f64,
    pub downbeat: bool,
    pub impact: Option<f64>,
    pub rhythmic: Option<bool>,
    pub tone: Option<[f64; 3]>,
}

impl BeatFxInput {
    pub fn from_event(event: &BeatEvent) -> Self {
        BeatFxInput {
            time: event.time,
            downbeat: event.downbeat,
            impact: event.impact.map(|i| i as f64),
            rhythmic: event.rhythmic,
            tone: None,
        }
    }
}

/// A weak beat still peaks this high, so it is seen, just less.
pub const WEAK_BEAT_FLOOR: f64 = 0.35;

/// How high a beat's envelopes peak: 1 without accents, else its impact over the floor, times
/// the track's dynamics scale; 0 in a bar with no rhythm.
pub fn accent_gain(impact: Option<f64>, rhythmic: Option<bool>, track_scale: f64) -> f64 {
    if rhythmic == Some(false) {
        return 0.0;
    }
    match impact {
        None => track_scale,
        Some(impact) => (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * impact) * track_scale,
    }
}

/// The tuned look (each effect at strength 1).
pub mod tune {
    /// Neon pulse: how long a group rises/falls, how much it lifts, how much the others dip
    /// by contrast; downbeats multiply by downbeat.
    pub const NEON_ATTACK: f64 = 0.4;
    pub const NEON_FALL: f64 = 1.5;
    pub const NEON_LIFT: f64 = 0.2;
    pub const NEON_CONTRAST: f64 = 0.2;
    pub const NEON_DOWNBEAT: f64 = 1.2;
    /// The lightboxes' share of the neon path.
    pub const LIGHTBOX: f64 = 0.3;
    /// Interior lamps: downbeat rise/fall and lift.
    pub const WARM_ATTACK: f64 = 0.6;
    pub const WARM_FALL: f64 = 2.2;
    pub const WARM_LIFT: f64 = 0.08;
    /// Bloom follows the groups' mean by this much.
    pub const BLOOM: f64 = 0.1;
    /// Ripples: ring speed (m/s), life (s), at most this many alive; weaker hits don't count,
    /// two rings stay at least gap seconds apart; wetness below/above the window fades rings
    /// in and the pool thump out.
    pub const RIPPLE_SPEED: f64 = 6.5;
    pub const RIPPLE_LIFE: f64 = 1.3;
    pub const RIPPLE_MAX: usize = 4;
    pub const RIPPLE_FLOOR: f64 = 0.3;
    pub const RIPPLE_GAP: f64 = 0.33;
    pub const RIPPLE_THUMP: f64 = 0.55;
    pub const RIPPLE_THUMP_DECAY: f64 = 0.14;
    pub const RIPPLE_WET: [f64; 2] = [0.1, 0.6];
    /// Screen flash: spot rise/fall, at most this many alive, floor and gap as the ripples.
    pub const SCREEN_ATTACK: f64 = 0.25;
    pub const SCREEN_FALL: f64 = 1.15;
    pub const SCREEN_MAX: usize = 4;
    pub const SCREEN_FLOOR: f64 = 0.4;
    pub const SCREEN_GAP: f64 = 0.35;
    /// The steady clock without smart beats: beat period, beats per bar, neon/screen strength.
    pub const STEADY_PERIOD: f64 = 0.75;
    pub const STEADY_BEATS_PER_BAR: u64 = 4;
    pub const STEADY_NEON: f64 = 0.8;
    pub const STEADY_SCREEN: f64 = 0.6;
}

/// The per-frame output handed to scene, ground and screen.
#[derive(Debug, Clone, PartialEq)]
pub struct BeatFrame {
    /// Per-group neon brightness multipliers (1 is normal).
    pub neon_groups: [f64; NEON_GROUPS],
    /// The groups' mean multiplier — for neon light that can't be grouped.
    pub neon: f64,
    /// Interior lamps and lit windows (with their ground pools).
    pub warm: f64,
    /// Bloom strength multiplier.
    pub bloom: f64,
    /// Dry-ground pool thump (0 is normal).
    pub thump: f64,
    /// Screen flash spots: position 0..1 left to right, amplitude 0 means none.
    pub swell_at: [f64; 4],
    pub swell_amp: [f64; 4],
}

impl BeatFrame {
    pub fn normal() -> Self {
        BeatFrame {
            neon_groups: [1.0; NEON_GROUPS],
            neon: 1.0,
            warm: 1.0,
            bloom: 1.0,
            thump: 0.0,
            swell_at: [0.5; 4],
            swell_amp: [0.0; 4],
        }
    }
}

/// A group of sign neon's brightness multiplier.
pub fn neon_group(frame: &BeatFrame, group: usize) -> f64 {
    frame.neon_groups[group % NEON_GROUPS]
}

/// A near-white lightbox follows a small share of the neon path.
pub fn lightbox_group(frame: &BeatFrame, group: usize) -> f64 {
    1.0 + tune::LIGHTBOX * (neon_group(frame, group) - 1.0)
}

/// One slow rise and fall (0..1): up over attack, back down over fall, both ends eased.
pub fn swell(age: f64, attack: f64, fall: f64) -> f64 {
    if age < 0.0 || age >= attack + fall {
        return 0.0;
    }
    if age < attack {
        let u = age / attack;
        return u * u * (3.0 - 2.0 * u);
    }
    let u = (age - attack) / fall;
    1.0 - u * u * (3.0 - 2.0 * u)
}

/// How wet the road is becomes how much ripple there is (same smoothstep as the ground
/// shader); the rest goes to the pool thump.
pub fn ripple_wetness(wetness: f64) -> f64 {
    let [from, to] = tune::RIPPLE_WET;
    let t = ((wetness - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Index of the last event at or before `time` in ascending order; -1 if none.
fn last_at_or_before(times: &[f64], time: f64) -> i64 {
    let mut low = 0i64;
    let mut high = times.len() as i64;
    while low < high {
        let middle = (low + high) >> 1;
        if times[middle as usize] <= time {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low - 1
}

fn neon_life() -> f64 {
    (tune::NEON_ATTACK + tune::NEON_FALL).max(tune::WARM_ATTACK + tune::WARM_FALL)
}

/// Fold one beat into the group swells; returns what it gives the interior warmth (0 unless
/// a downbeat). A group overlapped by its own previous beat takes the brighter.
fn add_neon_beat(
    groups: &mut [f64; NEON_GROUPS],
    index: u64,
    age: f64,
    gain: f64,
    tone: Option<[f64; 3]>,
    downbeat: bool,
) -> f64 {
    let neon_tone = tone.map(|t| (0.4 + 0.9 * (t[1] + t[2])).max(0.0)).unwrap_or(1.0);
    let group = (index % NEON_GROUPS as u64) as usize;
    let swell_value = gain
        * neon_tone
        * if downbeat { tune::NEON_DOWNBEAT } else { 1.0 }
        * swell(age, tune::NEON_ATTACK, tune::NEON_FALL);
    groups[group] = groups[group].max(swell_value);
    if !downbeat {
        return 0.0;
    }
    let warm_tone = tone.map(|t| (0.4 + 1.8 * t[0]).max(0.0)).unwrap_or(1.0);
    gain * warm_tone * swell(age, tune::WARM_ATTACK, tune::WARM_FALL)
}

/// Write the frame from group swells and the bar warmth: each group's multiplier is
/// 1 + strength × (lift × own + contrast × (own − mean)) — equal groups mean zero contrast,
/// so the rotation never darkens the street as a whole.
fn write_neon_frame(groups: &[f64; NEON_GROUPS], strength: f64, bar: f64, out: &mut BeatFrame) {
    let mean = groups.iter().sum::<f64>() / NEON_GROUPS as f64;
    for group in 0..NEON_GROUPS {
        out.neon_groups[group] = (1.0
            + strength * (tune::NEON_LIFT * groups[group] + tune::NEON_CONTRAST * (groups[group] - mean)))
            .max(0.0);
    }
    out.neon = 1.0 + strength * tune::NEON_LIFT * mean;
    out.warm = 1.0 + strength * tune::WARM_LIFT * bar;
    out.bloom = 1.0 + strength * tune::BLOOM * mean;
}

fn reset_neon(out: &mut BeatFrame) {
    out.neon_groups = [1.0; NEON_GROUPS];
    out.neon = 1.0;
    out.warm = 1.0;
    out.bloom = 1.0;
}

/// The neon pulse: events are the whole beat table ascending; the group a beat lights is its
/// index in the table modulo three — the same group after any seek. Beats in bars with no
/// rhythm don't fire.
pub fn resolve_neon_pulse(events: &[BeatFxInput], time: f64, strength: f64, track_scale: f64, out: &mut BeatFrame) {
    reset_neon(out);
    if events.is_empty() || strength <= 0.0 {
        return;
    }
    let life = neon_life();
    let mut groups = [0.0f64; NEON_GROUPS];
    let mut bar = 0.0f64;
    let times: Vec<f64> = events.iter().map(|e| e.time).collect();
    let mut index = last_at_or_before(&times, time);
    while index >= 0 {
        let event = &events[index as usize];
        let age = time - event.time;
        if age >= life {
            break;
        }
        let gain = accent_gain(event.impact, event.rhythmic, track_scale);
        if gain > 0.0 {
            bar = bar.max(add_neon_beat(&mut groups, index as u64, age, gain, event.tone, event.downbeat));
        }
        index -= 1;
    }
    write_neon_frame(&groups, strength, bar, out);
}

/// The steady neon pulse without smart beats: beat k at k × period, downbeat every
/// beats_per_bar. Uses the ambient clock.
pub fn resolve_steady_neon_pulse(time: f64, strength: f64, out: &mut BeatFrame) {
    reset_neon(out);
    if strength <= 0.0 || time < 0.0 {
        return;
    }
    let life = neon_life();
    let mut groups = [0.0f64; NEON_GROUPS];
    let mut bar = 0.0f64;
    let mut index = (time / tune::STEADY_PERIOD).floor() as i64;
    while index >= 0 {
        let age = time - index as f64 * tune::STEADY_PERIOD;
        if age >= life {
            break;
        }
        bar = bar.max(add_neon_beat(
            &mut groups,
            index as u64,
            age,
            1.0,
            None,
            index as u64 % tune::STEADY_BEATS_PER_BAR == 0,
        ));
        index -= 1;
    }
    write_neon_frame(&groups, strength * tune::STEADY_NEON, bar, out);
}

/// Which hits of a kind count: loud enough (≥ floor) and far enough from the last pick — the
/// earlier hit stays. Picked from the start regardless of the frame, so a hit never pops in
/// or out as the window slides.
pub fn picked_drum_hits(hits: &DrumHits, kind: u8, floor: f64, gap: f64) -> Vec<bool> {
    let mut picked = vec![false; hits.times.len()];
    let mut previous = f64::NEG_INFINITY;
    for index in 0..hits.times.len() {
        let at = hits.times[index];
        if hits.kinds[index] != kind || (hits.strengths[index] as f64) < floor || at - previous < gap {
            continue;
        }
        previous = at;
        picked[index] = true;
    }
    picked
}

/// The picked hits still alive at `time` (age < life), newest first, at most max.
fn live_hits(hits: &DrumHits, time: f64, kind: u8, floor: f64, gap: f64, life: f64, max: usize) -> Vec<usize> {
    let picked = picked_drum_hits(hits, kind, floor, gap);
    let last = last_at_or_before(&hits.times, time);
    let first = last_at_or_before(&hits.times, time - life) + 1;
    let mut out: Vec<usize> = Vec::new();
    let mut index = last;
    while index >= first && out.len() < max {
        if picked[index as usize] {
            out.push(index as usize);
        }
        index -= 1;
    }
    out
}

pub const DRUM_KICK: u8 = 0;
pub const DRUM_SNARE: u8 = 1;

/// Drum ripples: the alive rings as (age, amplitude) pairs newest first — empty rings are
/// (-1, 0). Returns the dry-ground pool thump.
pub fn resolve_drum_ripples(hits: Option<&DrumHits>, time: f64, strength: f64) -> ([(f64, f64); 4], f64) {
    let mut rings = [(-1.0, 0.0); 4];
    let mut pulse = 0.0;
    let Some(hits) = hits else { return (rings, pulse) };
    if strength <= 0.0 {
        return (rings, pulse);
    }
    let live =
        live_hits(hits, time, DRUM_KICK, tune::RIPPLE_FLOOR, tune::RIPPLE_GAP, tune::RIPPLE_LIFE, tune::RIPPLE_MAX);
    for (slot, hit) in live.iter().enumerate() {
        let age = time - hits.times[*hit];
        let amp = strength * hits.strengths[*hit] as f64;
        rings[slot] = (age, amp);
        pulse = pulse.max(tune::RIPPLE_THUMP * amp * (-age / tune::RIPPLE_THUMP_DECAY).exp());
    }
    (rings, pulse)
}

/// Where the index-th flash lands on the screen (0..1): golden-ratio steps so successive
/// spots spread left and right, the same spot after any seek.
pub fn swell_place(index: usize) -> f64 {
    0.15 + 0.7 * ((index as f64 * 0.618034) % 1.0)
}

/// Screen flash: the alive snare spots, positions and amplitudes newest first.
pub fn resolve_screen_flash(hits: Option<&DrumHits>, time: f64, strength: f64, out: &mut BeatFrame) {
    out.swell_at = [0.5; 4];
    out.swell_amp = [0.0; 4];
    let Some(hits) = hits else { return };
    if strength <= 0.0 {
        return;
    }
    let life = tune::SCREEN_ATTACK + tune::SCREEN_FALL;
    let live = live_hits(hits, time, DRUM_SNARE, tune::SCREEN_FLOOR, tune::SCREEN_GAP, life, tune::SCREEN_MAX);
    for (slot, hit) in live.iter().enumerate() {
        out.swell_at[slot] = swell_place(*hit);
        out.swell_amp[slot] = strength
            * hits.strengths[*hit] as f64
            * swell(time - hits.times[*hit], tune::SCREEN_ATTACK, tune::SCREEN_FALL);
    }
}

/// The steady screen flash without smart beats: spots on the second and fourth beat of each
/// bar (the snare's backbeat), each as loud as the steady scale.
pub fn resolve_steady_screen_flash(time: f64, strength: f64, out: &mut BeatFrame) {
    out.swell_at = [0.5; 4];
    out.swell_amp = [0.0; 4];
    if strength <= 0.0 {
        return;
    }
    let life = tune::SCREEN_ATTACK + tune::SCREEN_FALL;
    let every = tune::STEADY_PERIOD * 2.0;
    let mut slot = 0;
    let mut index = ((time - tune::STEADY_PERIOD) / every).floor() as i64;
    while index >= 0 && slot < tune::SCREEN_MAX {
        let age = time - (index as f64 * every + tune::STEADY_PERIOD);
        if age >= life {
            break;
        }
        out.swell_at[slot] = swell_place(index as usize);
        out.swell_amp[slot] = strength * tune::STEADY_SCREEN * swell(age, tune::SCREEN_ATTACK, tune::SCREEN_FALL);
        slot += 1;
        index -= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats(period: f64, count: usize) -> Vec<BeatFxInput> {
        (0..count)
            .map(|index| BeatFxInput {
                time: index as f64 * period,
                downbeat: index % 4 == 0,
                impact: None,
                rhythmic: None,
                tone: None,
            })
            .collect()
    }

    #[test]
    fn neon_rotates_through_groups() {
        let events = beats(0.5, 40);
        // Right after beat 0 (a downbeat, group 0): group 0 is up.
        let mut frame = BeatFrame::normal();
        resolve_neon_pulse(&events, 0.1, 1.0, 1.0, &mut frame);
        assert!(frame.neon_groups[0] > 1.0, "group 0 lit: {:?}", frame.neon_groups);
        // Group 1 lit by beat 1 while group 2 never fired — group 1 reads brighter even
        // though the downbeat's afterglow still dominates group 0 (faithful to the original).
        resolve_neon_pulse(&events, 0.6, 1.0, 1.0, &mut frame);
        assert!(frame.neon_groups[1] > frame.neon_groups[2], "the fresher group outshines the silent one");
        // And the downbeat at 0 multiplied by NEON_DOWNBEAT still dominates at 0.6s.
        assert!(frame.neon_groups[0] > frame.neon_groups[1], "downbeat afterglow dominates");
    }

    #[test]
    fn neon_is_seek_stable() {
        let events = beats(0.5, 40);
        let mut a = BeatFrame::normal();
        let mut b = BeatFrame::normal();
        resolve_neon_pulse(&events, 3.3, 1.0, 1.0, &mut a);
        resolve_neon_pulse(&events, 3.3, 1.0, 1.0, &mut b);
        assert_eq!(a, b, "pure in time");
    }

    #[test]
    fn rotation_never_darkens_the_street() {
        // Contrast is relative to the mean — equal groups mean zero net dip.
        let events = beats(0.5, 40);
        let mut frame = BeatFrame::normal();
        resolve_neon_pulse(&events, 100.0, 1.0, 1.0, &mut frame);
        assert_eq!(frame.neon, 1.0, "long after the last beat everything rests");
    }

    #[test]
    fn warmth_follows_only_downbeats() {
        // Sparse beats: downbeats at 0 and 8 — long after the first, warmth fully decays.
        let events = beats(2.0, 12);
        let mut frame = BeatFrame::normal();
        resolve_neon_pulse(&events, 0.5, 1.0, 1.0, &mut frame);
        let near_downbeat = frame.warm;
        resolve_neon_pulse(&events, 3.5, 1.0, 1.0, &mut frame);
        let far = frame.warm;
        assert!(near_downbeat > far, "warmth blooms on the downbeat: {near_downbeat} vs {far}");
        assert!((far - 1.0).abs() < 1e-9, "and fully decays past its life");
    }

    #[test]
    fn unrhythmic_bars_fire_nothing() {
        let mut events = beats(0.5, 8);
        for event in &mut events {
            event.rhythmic = Some(false);
        }
        let mut frame = BeatFrame::normal();
        resolve_neon_pulse(&events, 1.0, 1.0, 1.0, &mut frame);
        assert_eq!(frame.neon, 1.0);
        assert_eq!(frame.warm, 1.0);
    }

    #[test]
    fn steady_pulse_needs_no_events() {
        let mut frame = BeatFrame::normal();
        resolve_steady_neon_pulse(0.1, 1.0, &mut frame);
        assert!(frame.neon_groups[0] > 1.0, "the steady clock beats too");
    }

    #[test]
    fn picked_hits_respect_floor_and_gap() {
        let hits =
            DrumHits { times: vec![0.0, 0.1, 0.5, 1.0], strengths: vec![0.9, 0.9, 0.2, 0.8], kinds: vec![0, 0, 0, 0], until: None };
        let picked = picked_drum_hits(&hits, 0, 0.3, 0.33);
        assert_eq!(picked, vec![true, false, false, true], "0.1 too close to 0.0, 0.5 too weak");
    }

    #[test]
    fn ripples_are_newest_first_and_capped() {
        let hits = DrumHits { times: vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5], strengths: vec![0.9; 6], kinds: vec![0; 6], until: None };
        let (rings, thump) = resolve_drum_ripples(Some(&hits), 2.7, 1.0);
        assert!(rings[0].0 < rings[1].0, "newest first");
        assert!(thump > 0.0, "the thump follows");
    }

    #[test]
    fn screen_flash_spots_spread_by_golden_ratio() {
        let hits = DrumHits { times: vec![0.0, 0.5, 1.0], strengths: vec![0.9; 3], kinds: vec![1; 3], until: None };
        let mut frame = BeatFrame::normal();
        resolve_screen_flash(Some(&hits), 1.05, 1.0, &mut frame);
        assert!(frame.swell_amp[0] > 0.0, "the freshest snare glows");
        let places: Vec<f64> = frame.swell_at[..2].to_vec();
        assert!((places[0] - places[1]).abs() > 0.1, "spots spread");
    }

    #[test]
    fn swell_rises_and_falls_smoothly() {
        assert_eq!(swell(-0.1, 0.4, 1.5), 0.0);
        assert!(swell(0.2, 0.4, 1.5) > 0.0 && swell(0.2, 0.4, 1.5) < 1.0, "rising");
        assert!((swell(0.4, 0.4, 1.5) - 1.0).abs() < 1e-9, "peak");
        assert!(swell(1.0, 0.4, 1.5) < 1.0, "falling");
        assert_eq!(swell(2.0, 0.4, 1.5), 0.0, "done");
    }

    #[test]
    fn wetness_smoothsteps() {
        assert_eq!(ripple_wetness(0.0), 0.0);
        assert_eq!(ripple_wetness(1.0), 1.0);
        assert!((ripple_wetness(0.35) - 0.5).abs() < 1e-9, "midpoint");
    }
}
