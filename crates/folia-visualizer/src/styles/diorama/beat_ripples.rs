// Port of dioramaBeatRipples.ts — the smart-beat share of the ripple spawning. Once the
// track's beats are known they take over bass/mid ripple spawning from the band onsets;
// treble stays on its band (hi-hats are not beats). The Rust adaptation counts beats
// directly from the deterministic event timeline (how many events have time <= now) rather
// than diffing a frame-stepped counter — identical semantics, seek-correct by construction.
//
// Accent analysis now carries the original inputs end-to-end: a plain beat whose low band
// carries most of its hit takes the bass scale, and every accent gain is multiplied by the
// whole-track dynamics scale measured with the beats.

use folia_core::BeatEvent;

use super::camera_path::DIORAMA_PARTICLE_AUDIO_SCALE_MAX;

/// Ripple strength a beat hands the spawn at strength 1 — well past a band onset's
/// transient on purpose: the beat-driven reading is the exaggerated one.
pub const BEAT_RIPPLE_STRENGTH: f64 = 1.6;
pub const DOWNBEAT_RIPPLE_STRENGTH: f64 = 2.2;

/// Counts of beats/downbeats elapsed at `now` — the clock the trigger diffing reads.
pub fn beat_counts_at(events: &[BeatEvent], now: f64) -> (u64, u64) {
    let mut beats = 0u64;
    let mut downbeats = 0u64;
    for event in events {
        if event.time <= now {
            beats += 1;
            if event.downbeat {
                downbeats += 1;
            }
        } else {
            break;
        }
    }
    (beats, downbeats)
}

/// What fired since the last step. Several beats in one step still spawn one ripple of each
/// kind — the pool has three slots a band and a burst would evict live ripples.
pub struct BeatCounter {
    beats: u64,
    downbeats: u64,
    synced: bool,
}

impl BeatCounter {
    pub fn new() -> Self {
        BeatCounter { beats: 0, downbeats: 0, synced: false }
    }

    pub fn reset(&mut self) {
        self.beats = 0;
        self.downbeats = 0;
        self.synced = false;
    }

    /// Returns (plain beats fired, downbeats fired) as booleans.
    pub fn step(&mut self, beats: u64, downbeats: u64) -> (bool, bool) {
        let new_beats = if self.synced { beats.saturating_sub(self.beats) } else { 0 };
        let new_downbeats = if self.synced { downbeats.saturating_sub(self.downbeats) } else { 0 };
        self.beats = beats;
        self.downbeats = downbeats;
        self.synced = true;
        // The count includes downbeats as beats; a downbeat spawns its own ripple instead.
        (new_beats.saturating_sub(new_downbeats) > 0, new_downbeats > 0)
    }
}

impl Default for BeatCounter {
    fn default() -> Self {
        Self::new()
    }
}

/// The whole-body breath from the beat envelopes — a clear swell on every beat, bigger on
/// the downbeat.
pub fn beat_cluster_pulse(beat: f64, downbeat: f64) -> f64 {
    (1.0 + beat.max(0.0) * 0.2 + downbeat.max(0.0) * 0.28).min(DIORAMA_PARTICLE_AUDIO_SCALE_MAX)
}

/// A plain beat whose low band carries more than this share of its hit spawns a bass-scale ripple.
pub const LOW_BEAT_SHARE: f32 = 0.5;

/// The clock's envelope decay constants (milliseconds), from services/beatFx/clock.ts.
pub const BEAT_DECAY_MS: f64 = 160.0;
pub const DOWNBEAT_DECAY_MS: f64 = 200.0;

/// `resolveBeatFxAccentGain`: rhythmless bars fire nothing, a weak accented beat keeps the
/// 0.35 floor, and an accentless beat uses the track scale unchanged.
fn accent_gain(event: &BeatEvent, track_scale: f64) -> f64 {
    if event.rhythmic == Some(false) {
        return 0.0;
    }
    event.impact.map_or(track_scale, |impact| (0.35 + 0.65 * f64::from(impact)) * track_scale)
}

/// The whole-track dynamics scale, repeated on accented events by the analysis contract;
/// unaccented timelines use the original's neutral 1.
pub fn beat_track_scale(events: &[BeatEvent]) -> f64 {
    events.iter().find_map(|event| event.track_scale).map_or(1.0, f64::from)
}

fn decayed_gain(event: &BeatEvent, now: f64, decay_ms: f64, track_scale: f64) -> f64 {
    let elapsed_ms = (now - event.time).max(0.0) * 1000.0;
    accent_gain(event, track_scale) * (-elapsed_ms / decay_ms * 2.3).exp()
}

/// The plain-beat envelope at `now`: strongest decaying peak of every beat at or before it.
/// Downbeats count as beats too, exactly like the original clock.
pub fn beat_envelope(events: &[BeatEvent], now: f64) -> f64 {
    let track_scale = beat_track_scale(events);
    let strongest = events
        .iter()
        .filter(|event| event.time <= now)
        .map(|event| decayed_gain(event, now, BEAT_DECAY_MS, track_scale))
        .fold(0.0f64, f64::max);
    if strongest < 1e-4 { 0.0 } else { strongest }
}

/// The downbeat envelope at `now`.
pub fn downbeat_envelope(events: &[BeatEvent], now: f64) -> f64 {
    let track_scale = beat_track_scale(events);
    let strongest = events
        .iter()
        .filter(|event| event.downbeat && event.time <= now)
        .map(|event| decayed_gain(event, now, DOWNBEAT_DECAY_MS, track_scale))
        .fold(0.0f64, f64::max);
    if strongest < 1e-4 { 0.0 } else { strongest }
}

/// The ripple one fired beat spawns: (band index 0 bass / 1 mid, strength). Downbeats always
/// use the bass scale; a plain beat joins them when its measured low-band share crosses the
/// original threshold. Accent gain mirrors `resolveBeatFxAccentGain`.
pub fn beat_ripple(downbeat: bool, event: Option<BeatEvent>, intensity: f64, track_scale: f64) -> (usize, f64) {
    let gain = event.as_ref().map_or(track_scale, |event| accent_gain(event, track_scale));
    if downbeat {
        (0, DOWNBEAT_RIPPLE_STRENGTH * intensity * gain)
    } else {
        let low = event.as_ref().and_then(|event| event.tone_low).is_some_and(|low| low > LOW_BEAT_SHARE);
        (if low { 0 } else { 1 }, BEAT_RIPPLE_STRENGTH * intensity * gain)
    }
}

/// How far the word being sung jumps up, in line heights, from the beat envelopes.
pub const LYRIC_HOP_BEAT: f64 = 0.25;
pub const LYRIC_HOP_DOWNBEAT: f64 = 0.4;
const LYRIC_HOP_MAX: f64 = 0.8;

pub fn lyric_hop(beat: f64, downbeat: f64) -> f64 {
    (beat.max(0.0) * LYRIC_HOP_BEAT + downbeat.max(0.0) * LYRIC_HOP_DOWNBEAT).min(LYRIC_HOP_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events() -> Vec<BeatEvent> {
        // 4/4 at 120bpm: beat every 0.5s, downbeat every 2s.
        (0..20)
            .map(|i| BeatEvent {
                time: i as f64 * 0.5,
                downbeat: i % 4 == 0,
                impact: Some(1.0),
                rhythmic: Some(true),
                ..BeatEvent::default()
            })
            .collect()
    }

    #[test]
    fn counts_are_seek_correct() {
        let ev = events();
        let (beats, downbeats) = beat_counts_at(&ev, 4.2);
        assert_eq!(beats, 9);
        assert_eq!(downbeats, 3);
        // Jumping backwards re-reads the same deterministic counts — no state to poison.
        let (b2, _) = beat_counts_at(&ev, 1.0);
        assert_eq!(b2, 3);
    }

    #[test]
    fn counter_fires_once_per_beat() {
        let ev = events();
        let mut counter = BeatCounter::new();
        // First step only syncs.
        let (b, d) = counter.step(0, 0);
        assert!(!b && !d);
        let mut fired = 0;
        for frame in 1..600 {
            let now = frame as f64 / 60.0;
            let (beats, downbeats) = beat_counts_at(&ev, now);
            let (beat, _) = counter.step(beats, downbeats);
            if beat {
                fired += 1;
            }
        }
        // 10 seconds at 120bpm ≈ 20 beats, minus the 5 downbeats = 15 plain.
        assert!((12..=16).contains(&fired), "one ripple per beat: {fired}");
    }

    #[test]
    fn downbeat_takes_the_bass_scale() {
        let (index, strength) = beat_ripple(true, Some(events()[0].clone()), 1.0, 1.0);
        assert_eq!(index, 0);
        assert!(strength > 2.0);
        let (index, _) = beat_ripple(false, None, 1.0, 1.0);
        assert_eq!(index, 1);
    }

    #[test]
    fn track_scale_is_an_explicit_gain_multiplier() {
        let quiet =
            BeatEvent { time: 0.0, downbeat: false, impact: None, rhythmic: Some(true), ..BeatEvent::default() };
        let (_, neutral) = beat_ripple(false, Some(quiet.clone()), 1.0, 1.0);
        let (_, compressed) = beat_ripple(false, Some(quiet), 1.0, 0.75);
        assert!((compressed - neutral * 0.75).abs() < 1e-9, "accentless beats use the track scale unchanged");
        let accented = BeatEvent { impact: Some(0.5), ..events()[1].clone() };
        let (_, scaled) = beat_ripple(false, Some(accented), 1.0, 0.75);
        assert!((scaled - BEAT_RIPPLE_STRENGTH * (0.35 + 0.65 * 0.5) * 0.75).abs() < 1e-9);
    }

    #[test]
    fn low_plain_beats_take_the_bass_scale() {
        let low = BeatEvent { tone_low: Some(0.51), ..events()[1].clone() };
        let mid = BeatEvent { tone_low: Some(0.5), ..events()[1].clone() };
        assert_eq!(beat_ripple(false, Some(low), 1.0, 1.0).0, 0, "strictly over half is bass-scale");
        assert_eq!(beat_ripple(false, Some(mid), 1.0, 1.0).0, 1, "the original comparison is strict");
    }

    #[test]
    fn timeline_track_scale_comes_from_accented_events() {
        let mut ev = events();
        assert_eq!(beat_track_scale(&ev), 1.0);
        ev[3].track_scale = Some(0.62);
        assert!((beat_track_scale(&ev) - 0.62).abs() < 1e-6);
    }

    #[test]
    fn envelopes_use_accent_gain_and_clock_decays() {
        let mut ev = events();
        for event in &mut ev {
            event.track_scale = Some(0.8);
        }
        ev[2].impact = Some(0.5);
        let at_hit = beat_envelope(&ev, 1.0);
        assert!((at_hit - (0.35 + 0.65 * 0.5) * 0.8).abs() < 1e-6, "impact floor times track scale");
        let later = beat_envelope(&ev, 1.16);
        let expected = at_hit * (-160.0 / BEAT_DECAY_MS * 2.3f64).exp();
        assert!((later - expected).abs() < 1e-6, "160ms beat decay");
        let down = downbeat_envelope(&ev, 0.2);
        assert!((down - 0.8 * (-200.0 / DOWNBEAT_DECAY_MS * 2.3f64).exp()).abs() < 1e-6, "200ms downbeat decay");
    }

    #[test]
    fn rhythmless_events_add_no_envelope_peak() {
        let mut ev = vec![BeatEvent {
            time: 1.0,
            downbeat: false,
            impact: Some(1.0),
            rhythmic: Some(false),
            track_scale: Some(1.0),
            ..BeatEvent::default()
        }];
        assert_eq!(beat_envelope(&ev, 1.0), 0.0);
        ev[0].rhythmic = Some(true);
        assert_eq!(beat_envelope(&ev, 1.0), 1.0);
    }
}
