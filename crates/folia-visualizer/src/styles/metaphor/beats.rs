//! The smart-beat "annihilation" effect (`metaphorBeatFx.ts`): collisions follow the beat map.
//!
//! - Collision times snap onto beats: the bar's first beat when one is near, else the nearest
//!   beat, else unsnapped. The two ink balls set off early (COLLISION_APPROACH), so they hit
//!   exactly on the beat rather than reacting after it.
//! - On every ordinary beat the nearest collision site emits a small shock ring; harder beats
//!   ring wider, and beats in arrhythmic bars do not fire.
//!
//! Everything is a pure function of the beat map and playback time: seeking, pausing and
//! exporting all agree. With no beat map installed or the effect off, the caller skips this
//! path and the picture is pixel-identical to before.

use folia_core::BeatEvent;

use super::shapes::{COLLISION_APPROACH, COLLISION_LIFE, Collision, SHAPE_RING, put_shape};

/// How close to a bar's first beat a collision must be to move onto it (seconds).
const SNAP_DOWNBEAT: f64 = 0.9;
/// How close to an ordinary beat (seconds).
const SNAP_BEAT: f64 = 0.3;
/// Two snapped collisions stay at least this apart, else the later one does not move.
const SNAP_APART: f64 = 0.4;
/// A beat ring's lifetime. Deliberately slow: far longer than a beat, three or four rings
/// share the screen at once.
const RING_LIFE: f64 = 2.2;
/// The most the strength multiplier scales to.
const STRENGTH_MAX: f32 = 2.0;

/// A weak beat still peaks this high, so it is seen, just less.
pub const WEAK_BEAT_FLOOR: f32 = 0.35;

/// How high a beat's envelopes peak: 1 scaled without accents, else its impact over the floor,
/// times the track's dynamics scale; 0 in a bar with no rhythm.
pub fn accent_gain(event: &BeatEvent, track_scale: f32) -> f32 {
    if event.rhythmic == Some(false) {
        return 0.0;
    }
    match event.impact {
        None => track_scale,
        Some(impact) => (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * impact) * track_scale,
    }
}

/// The first beat index whose time is not before `time`.
fn first_at_or_after(events: &[BeatEvent], time: f64) -> usize {
    events.partition_point(|event| event.time < time)
}

/// The nearest beat within reach seconds of `time` (downbeats only when `downbeat`), or None.
/// Beats in arrhythmic bars do not count.
fn nearest_beat(events: &[BeatEvent], time: f64, reach: f64, downbeat: bool) -> Option<f64> {
    let mut best: Option<f64> = None;
    for event in events.iter().skip(first_at_or_after(events, time - reach)) {
        if event.time > time + reach {
            break;
        }
        if event.rhythmic == Some(false) || (downbeat && !event.downbeat) {
            continue;
        }
        if best.is_none_or(|at| (event.time - time).abs() < (at - time).abs()) {
            best = Some(event.time);
        }
    }
    best
}

/// Snap a cue's collisions onto beats, returning a new list (unsnappable ones unchanged).
/// `earliest` is the soonest a collision may happen (the cue's start: never snap into the
/// previous line). Times are song seconds: looping cues (time folds back) should not call this.
pub fn snap_collisions(collisions: &[Collision], events: &[BeatEvent], earliest: f64) -> Vec<Collision> {
    if events.is_empty() {
        return collisions.to_vec();
    }
    let mut taken: Vec<f64> = Vec::new();
    collisions
        .iter()
        .map(|hit| {
            let free = |time: Option<f64>| {
                time.is_some_and(|at| at >= earliest && taken.iter().all(|other| (other - at).abs() >= SNAP_APART))
            };
            let bar = nearest_beat(events, hit.time, SNAP_DOWNBEAT, true);
            let beat = nearest_beat(events, hit.time, SNAP_BEAT, false);
            let time = if free(bar) {
                bar.unwrap()
            } else if free(beat) {
                beat.unwrap()
            } else {
                hit.time
            };
            taken.push(time);
            if (time - hit.time).abs() < 1e-12 { *hit } else { Collision { time, ..*hit } }
        })
        .collect()
}

/// Write the beat rings as they look at `time`, continuing from `offset`. `time` is in song
/// seconds; `shift` is the cue's time minus song time (nonzero for looping cues); `strength`
/// the effect strength (0..2, 1 as tuned).
pub fn write_beat_rings(
    collisions: &[Collision],
    events: &[BeatEvent],
    time: f64,
    shift: f64,
    strength: f32,
    track_scale: f32,
    out: &mut [f32],
    offset: usize,
) -> usize {
    let mut count = offset;
    if collisions.is_empty() || strength <= 0.0 {
        return count;
    }
    let scale = strength.min(STRENGTH_MAX);
    for event in events.iter().skip(first_at_or_after(events, time - RING_LIFE)) {
        if event.time > time {
            break;
        }
        let gain = accent_gain(event, track_scale);
        if gain <= 0.0 {
            continue;
        }
        // The beat's collision site: balls flying in or fragments still settling, nearest in time.
        let at = event.time + shift;
        let mut site: Option<&Collision> = None;
        for hit in collisions {
            let since = at - hit.time;
            if since < -COLLISION_APPROACH || since >= COLLISION_LIFE {
                continue;
            }
            if site.is_none_or(|chosen| since.abs() < (at - chosen.time).abs()) {
                site = Some(hit);
            }
        }
        // The colliding beat itself: that one already has its own large ring.
        let Some(site) = site else { continue };
        if (at - site.time).abs() < 0.05 {
            continue;
        }
        let age = time - event.time;
        let fade = 1.0 - age / RING_LIFE;
        let reach = (if event.downbeat { 1.5 } else { 1.0 }) * (0.5 + 0.9 * gain as f64) * scale as f64;
        let radius = site.unit * (0.16 + reach * (1.0 - (-age * 1.1).exp()));
        // Freshly released it is an ink line; afterwards only an ever fainter tone.
        count = put_shape(
            out,
            count,
            SHAPE_RING,
            site.x,
            site.y,
            radius,
            radius,
            0.0,
            if age < 0.25 { 1.0 } else { 0.0 },
            fade,
            0.0,
            0.0,
        );
    }
    count
}
