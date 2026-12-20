// The shared smart-beat clock: a persistent wall-clock state machine, not a seek reconstruction.

use folia_core::BeatEvent;

/// Envelope decay constants from `services/beatFx/clock.ts`.
pub const BEAT_DECAY_MS: f64 = 160.0;
pub const DOWNBEAT_DECAY_MS: f64 = 200.0;
/// A backwards step, or a forward step larger than this, is a seek: move the cursor without firing.
pub const SEEK_THRESHOLD_SEC: f64 = 0.3;
const WEAK_BEAT_FLOOR: f64 = 0.35;

/// `resolveBeatFxAccentGain`: rhythmless bars fire no effect; weak beats keep the floor.
pub fn accent_gain(event: &BeatEvent, track_scale: f64) -> f64 {
    if event.rhythmic == Some(false) {
        return 0.0;
    }
    event
        .impact
        .map_or(track_scale, |impact| (WEAK_BEAT_FLOOR + (1.0 - WEAK_BEAT_FLOOR) * f64::from(impact)) * track_scale)
}

/// The whole-track dynamics scale, repeated on accented events by the analysis contract.
pub fn track_scale(events: &[BeatEvent]) -> f64 {
    events.iter().find_map(|event| event.track_scale).map_or(1.0, f64::from)
}

/// One frame of the persistent clock. Counts are cumulative across tracks and seeks, as in the
/// original service, so consumers can diff them for exactly the events fired since the last frame.
#[derive(Clone, Debug)]
pub struct Frame {
    pub active: bool,
    pub beat_impact: f64,
    pub downbeat_impact: f64,
    pub rotation_sign: f64,
    pub fired_beats: u64,
    pub fired_downbeats: u64,
    pub last_beat: Option<BeatEvent>,
    pub last_downbeat: Option<BeatEvent>,
    pub track_scale: f64,
}

/// The original `BeatFxClockState`, owned by one visualizer runtime rather than reconstructed per frame.
pub struct BeatClock {
    key: Option<u64>,
    cursor: usize,
    last_time: Option<f64>,
    last_wall_ms: Option<f64>,
    beat_impact: f64,
    downbeat_impact: f64,
    rotation_sign: f64,
    fired_beats: u64,
    fired_downbeats: u64,
    last_beat: Option<BeatEvent>,
    last_downbeat: Option<BeatEvent>,
}

impl Default for BeatClock {
    fn default() -> Self {
        Self {
            key: None,
            cursor: 0,
            last_time: None,
            last_wall_ms: None,
            beat_impact: 0.0,
            downbeat_impact: 0.0,
            rotation_sign: 1.0,
            fired_beats: 0,
            fired_downbeats: 0,
            last_beat: None,
            last_downbeat: None,
        }
    }
}

impl BeatClock {
    fn events_key(seed: &str, events: Option<&[BeatEvent]>) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        seed.hash(&mut hash);
        if let Some(events) = events {
            events.len().hash(&mut hash);
            for event in events {
                event.time.to_bits().hash(&mut hash);
                event.downbeat.hash(&mut hash);
                event.impact.map(f32::to_bits).hash(&mut hash);
                event.rhythmic.hash(&mut hash);
                event.tone_low.map(f32::to_bits).hash(&mut hash);
                event.tone_mid.map(f32::to_bits).hash(&mut hash);
                event.tone_high.map(f32::to_bits).hash(&mut hash);
                event.bar_pos.hash(&mut hash);
                event.track_scale.map(f32::to_bits).hash(&mut hash);
            }
        }
        hash.finish()
    }

    /// Advances by the wall-clock interval ending at `wall_ms`. `heard` is `None` while paused or
    /// stopped: the envelopes keep decaying, and resuming resynchronizes instead of retro-firing.
    pub fn step(&mut self, seed: &str, events: Option<&[BeatEvent]>, heard: Option<f64>, wall_ms: f64) -> Frame {
        let key = Self::events_key(seed, events);
        if self.key != Some(key) {
            // Installing or replacing a track's list resynchronizes the cursor without firing the
            // events before the current position. The impacts themselves are deliberately kept:
            // the original service lets the previous punch finish decaying across the hand-off.
            self.key = Some(key);
            self.cursor = 0;
            self.last_time = None;
            self.last_beat = None;
            self.last_downbeat = None;
        }

        let dt = self.last_wall_ms.map_or(0.0, |last| (wall_ms - last).max(0.0) / 1000.0);
        self.last_wall_ms = Some(wall_ms);
        self.beat_impact *= (-dt * 1000.0 / BEAT_DECAY_MS * 2.3).exp();
        self.downbeat_impact *= (-dt * 1000.0 / DOWNBEAT_DECAY_MS * 2.3).exp();
        if self.beat_impact < 1.0e-4 {
            self.beat_impact = 0.0;
        }
        if self.downbeat_impact < 1.0e-4 {
            self.downbeat_impact = 0.0;
        }

        let scale = events.map_or(1.0, track_scale);
        let Some(events) = events else {
            self.last_time = None;
            return self.frame(false, scale);
        };
        let Some(heard) = heard.filter(|time| time.is_finite()) else {
            self.last_time = None;
            return self.frame(!events.is_empty(), scale);
        };

        let previous = self.last_time;
        self.last_time = Some(heard);
        let delta = previous.map_or(f64::NAN, |previous| heard - previous);
        if previous.is_none() || delta < 0.0 || delta > SEEK_THRESHOLD_SEC {
            self.cursor = events.partition_point(|event| event.time <= heard);
            return self.frame(true, scale);
        }

        while self.cursor < events.len() && events[self.cursor].time <= heard {
            let event = events[self.cursor].clone();
            self.cursor += 1;
            let late_ms = (heard - event.time).max(0.0) * 1000.0;
            let gain = accent_gain(&event, scale);
            self.beat_impact = self.beat_impact.max(gain * (-late_ms / BEAT_DECAY_MS * 2.3).exp());
            self.rotation_sign = -self.rotation_sign;
            if event.downbeat {
                self.downbeat_impact = self.downbeat_impact.max(gain * (-late_ms / DOWNBEAT_DECAY_MS * 2.3).exp());
                self.fired_downbeats += 1;
                self.last_downbeat = Some(event);
            } else {
                self.last_beat = Some(event);
            }
            self.fired_beats += 1;
        }
        self.frame(true, scale)
    }

    fn frame(&self, active: bool, scale: f64) -> Frame {
        Frame {
            active,
            beat_impact: self.beat_impact,
            downbeat_impact: self.downbeat_impact,
            rotation_sign: self.rotation_sign,
            fired_beats: self.fired_beats,
            fired_downbeats: self.fired_downbeats,
            last_beat: self.last_beat.clone(),
            last_downbeat: self.last_downbeat.clone(),
            track_scale: scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(time: f64, downbeat: bool) -> BeatEvent {
        BeatEvent { time, downbeat, impact: Some(1.0), rhythmic: Some(true), ..BeatEvent::default() }
    }

    #[test]
    fn pause_decays_and_resume_does_not_retro_fire() {
        let events = vec![event(1.0, false), event(2.0, true)];
        let mut clock = BeatClock::default();
        clock.step("song", Some(&events), Some(0.9), 0.0);
        let hit = clock.step("song", Some(&events), Some(1.0), 16.0);
        assert_eq!(hit.beat_impact, 1.0);
        let paused = clock.step("song", Some(&events), None, 116.0);
        assert!(paused.beat_impact < 1.0 && paused.beat_impact > 0.0);
        let resumed = clock.step("song", Some(&events), Some(2.2), 216.0);
        assert_eq!(resumed.fired_beats, 1, "the beat crossed while paused must not fire on resume");
        assert_eq!(resumed.fired_downbeats, 0);
    }

    #[test]
    fn seeks_move_the_cursor_without_retro_firing() {
        let events = vec![event(1.0, false), event(2.0, false), event(3.0, true)];
        let mut clock = BeatClock::default();
        clock.step("song", Some(&events), Some(0.5), 0.0);
        clock.step("song", Some(&events), Some(0.6), 16.0);
        let after = clock.step("song", Some(&events), Some(3.2), 32.0);
        assert_eq!(after.fired_beats, 0);
        assert_eq!(after.beat_impact, 0.0);
        let next = clock.step("song", Some(&events), Some(3.25), 48.0);
        assert_eq!(next.fired_beats, 0);
    }

    #[test]
    fn late_fire_starts_at_the_decayed_height() {
        let events = vec![event(1.0, false)];
        let mut clock = BeatClock::default();
        clock.step("song", Some(&events), Some(0.98), 0.0);
        let frame = clock.step("song", Some(&events), Some(1.05), 16.0);
        let expected = (-50.0 / BEAT_DECAY_MS * 2.3f64).exp();
        assert!((frame.beat_impact - expected).abs() < 1.0e-12);
        assert_eq!(frame.rotation_sign, -1.0);
    }
}
