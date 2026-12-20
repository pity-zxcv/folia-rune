// Port of DioramaParticleField.tsx's frame driver — the audio→geometry boundary. A band
// onset writes ONE entry into the ripple pool and never touches the surface again; the
// shader propagates and settles it on its own clock, which is what makes the motion elastic
// rather than a per-frame redraw of band values. Flow time advances with PLAYBACK (not
// wall-clock), so a pause freezes drift and a seek resets the pool rather than smearing it.

use super::beat_ripples::{BeatCounter, beat_cluster_pulse, beat_ripple};
use super::camera_path::{DIORAMA_STEP_DISTANCE, hash_seed, seeded_unit};
use super::motes::CORRIDOR_RADIUS;
use super::particle_model::{
    BandTracker, ElasticState, RIPPLE_BANDS, RIPPLE_COUNT, RIPPLE_SLOTS_PER_BAND, audio_response, pulse_target,
    step_envelope,
};

/// The tunnel's along-coordinate per lyric line, in radius units — the space aWave.x is baked in.
const CORRIDOR_UNITS_PER_LINE: f64 = DIORAMA_STEP_DISTANCE / CORRIDOR_RADIUS;

/// Displacement is a FRACTION of each geometry's own radius — every number reads the same on
/// a 0.7-unit cloud and on the radius-7.4 tunnel.
const CLOUD_SWELL: f64 = 0.34;
const CORRIDOR_MAX_SWELL: f64 = 0.45;
const CORRIDOR_QUIET_SWELL: f64 = 0.1;
/// The wave value a full-strength wavefront actually reaches (the packet's envelopes multiply
/// most of the nominal strength away) — measured on the GPU in the original.
const MAX_WAVE: f64 = 0.85;
const CLOUD_MAX_SWELL_REACH: f64 = MAX_WAVE * CLOUD_SWELL;
const CORRIDOR_MAX_SWELL_REACH: f64 = MAX_WAVE * CORRIDOR_MAX_SWELL;

/// Seconds the camera must stay locked on the current lyric before the corridor gathers back.
const FORMATION_SETTLE_SECONDS: f64 = 0.4;

/// The pool of live ripple sources. vec4 per source: origin in the active mode's space
/// (clouds = unit sphere point; corridor = (along, angle) on the wall), w = birth time on the
/// flow clock. vec4 per shape: strength, speed, packet width, wavenumber.
pub struct RipplePool {
    pub sources: [f32; RIPPLE_COUNT * 4],
    pub shapes: [f32; RIPPLE_COUNT * 4],
    cursor: [usize; 3],
    spawned: u64,
}

impl RipplePool {
    pub fn new() -> Self {
        RipplePool { sources: [0.0; RIPPLE_COUNT * 4], shapes: [0.0; RIPPLE_COUNT * 4], cursor: [0; 3], spawned: 0 }
    }

    /// Writes one source, varying height/width/reach/speed around the band's character —
    /// deterministically, seeded by the spawn counter.
    pub fn spawn(&mut self, band_index: usize, strength: f64, now: f64, corridor: bool, read_head_along: f64) {
        let seed = hash_seed(&format!("diorama-ripple:{}", self.spawned));
        let preset = &RIPPLE_BANDS[band_index];
        let height = seeded_unit(seed + 1.0);
        let spread = seeded_unit(seed + 2.0);
        let pace = seeded_unit(seed + 3.0);
        let cursor = self.cursor[band_index];
        let offset = (band_index * RIPPLE_SLOTS_PER_BAND + cursor) * 4;

        if corridor {
            // Ahead of the read-head by 0.4..2.6 radius units, in front of the camera, so the
            // crest opens into view and then sweeps past.
            self.sources[offset] = (read_head_along + 0.4 + seeded_unit(seed + 4.0) * 2.2) as f32;
            self.sources[offset + 1] = (seeded_unit(seed + 5.0) * std::f64::consts::TAU) as f32;
            self.sources[offset + 2] = 0.0;
        } else {
            // An even point on the unit sphere.
            let up = seeded_unit(seed + 4.0) * 2.0 - 1.0;
            let around = seeded_unit(seed + 5.0) * std::f64::consts::TAU;
            let ring = (1.0 - up * up).max(0.0).sqrt();
            self.sources[offset] = (ring * around.cos()) as f32;
            self.sources[offset + 1] = up as f32;
            self.sources[offset + 2] = (ring * around.sin()) as f32;
        }
        self.sources[offset + 3] = now as f32;
        self.shapes[offset] = (preset.strength * strength * (0.7 + height * 0.6)) as f32;
        self.shapes[offset + 1] = (preset.speed * (0.8 + pace * 0.45)) as f32;
        self.shapes[offset + 2] = (preset.width * (0.78 + spread * 0.5)) as f32;
        self.shapes[offset + 3] = preset.wavenumber as f32;

        self.cursor[band_index] = (cursor + 1) % RIPPLE_SLOTS_PER_BAND;
        self.spawned += 1;
    }
}

impl Default for RipplePool {
    fn default() -> Self {
        Self::new()
    }
}

/// One frame's shader-driving output — everything the uniform packer needs.
pub struct FieldFrame {
    pub flow_time: f32,
    pub amplitude: f32,
    pub max_swell: f32,
    /// Sustained treble 0..1 × gain: fine texture riding existing crests.
    pub detail: f32,
    /// Mid sustained × gain: the whole-body sway gain.
    pub offset_gain: f32,
    pub formation: f32,
    pub pulse: f32,
    /// Treble-derived brightness proxy driving the hot-colour shift.
    pub spectral_centroid: f32,
    pub scatter_distance: f32,
    pub size_base: f32,
    pub size_gain: f32,
    /// Beat envelopes for the lyric hop (0 when band-driven).
    pub beat_envelope: f64,
    pub downbeat_envelope: f64,
}

pub struct ParticleField {
    trackers: [BandTracker; 3],
    beat_counter: BeatCounter,
    pool: RipplePool,
    flow_time: f64,
    previous_playback: Option<f64>,
    elastic: ElasticState,
    formation: f64,
    locked_seconds: f64,
}

impl ParticleField {
    pub fn new() -> Self {
        ParticleField {
            trackers: [BandTracker::new(), BandTracker::new(), BandTracker::new()],
            beat_counter: BeatCounter::new(),
            pool: RipplePool::new(),
            flow_time: 0.0,
            previous_playback: None,
            elastic: ElasticState::new(),
            formation: 1.0,
            locked_seconds: FORMATION_SETTLE_SECONDS,
        }
    }

    /// Song change: the trackers re-prime onto the new loudness rather than carrying the last
    /// song's floor and peak across.
    pub fn reset(&mut self) {
        self.trackers = [BandTracker::new(), BandTracker::new(), BandTracker::new()];
        self.beat_counter.reset();
        self.pool = RipplePool::new();
        self.flow_time = 0.0;
        self.previous_playback = None;
        self.elastic = ElasticState::new();
    }

    pub fn pool(&self) -> &RipplePool {
        &self.pool
    }

    /// One frame. `bands` are the shared 0..1 levels (bass, mid, treble). `beats` is the
    /// deterministic event timeline when the smart-beat mode is ready. `gain` is the
    /// audio-response slider — the ONE place it applies, scaling displacement at the output
    /// rather than a detection threshold that was already saturated.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        now: f64,
        delta: f64,
        bands: (f64, f64, f64),
        beats: Option<&crate::beat_clock::Frame>,
        gain: f64,
        beat_strength: f64,
        is_corridor: bool,
        read_head_line: i64,
        transition_active: bool,
    ) -> FieldFrame {
        let delta = delta.min(0.1);
        let (bass, mid, treble) = (
            self.trackers[0].step(bands.0, delta),
            self.trackers[1].step(bands.1, delta),
            self.trackers[2].step(bands.2, delta),
        );
        let (flow_speed, cluster_pulse) = audio_response(&bass, &mid);
        let gain = gain.max(0.0);

        // Flow time advances with playback: pause freezes drift, seek/loop resets the pool —
        // sources carry a birth on this clock and would otherwise be born in the future.
        let playback = now.max(0.0);
        let playback_delta = self.previous_playback.map(|p| playback - p).unwrap_or(0.0);
        let discontinuity = self.previous_playback.is_none() || playback_delta < -0.05 || playback_delta > 0.5;
        if discontinuity {
            self.flow_time = playback * 0.28;
            self.pool = RipplePool::new();
        } else if playback_delta > 0.0 {
            self.flow_time += playback_delta * flow_speed;
        }
        self.previous_playback = Some(playback);

        // AUDIO → GEOMETRY, the only crossing point: one hit is one ripple (rising edge with
        // hysteresis), then the shader owns the motion.
        let read_head_along = read_head_line as f64 * CORRIDOR_UNITS_PER_LINE;
        if gain > 0.001 {
            let beats_ready = beats.is_some_and(|clock| clock.active);
            for (index, signal) in [&bass, &mid, &treble].iter().enumerate() {
                if !signal.onset {
                    continue;
                }
                // With the beats in, they spawn the bass and mid scales; treble stays.
                if beats_ready && index < 2 {
                    continue;
                }
                self.pool.spawn(index, signal.transient, self.flow_time, is_corridor, read_head_along);
            }
            if let Some(clock) = beats.filter(|clock| clock.active) {
                let (beat_fired, downbeat_fired) = self.beat_counter.step(clock.fired_beats, clock.fired_downbeats);
                if downbeat_fired {
                    let (index, strength) =
                        beat_ripple(true, clock.last_downbeat.clone(), beat_strength, clock.track_scale);
                    // A beat in a bar with no rhythm has strength 0: no ripple, no pool slot taken.
                    if strength > 0.0 {
                        self.pool.spawn(index, strength, self.flow_time, is_corridor, read_head_along);
                    }
                }
                if beat_fired {
                    // The original clock updates `lastBeat` only on plain beats. On a downbeat
                    // frame the plain trigger therefore reuses the previous plain beat's tone —
                    // and before the first plain beat it has no event at all.
                    let (index, strength) =
                        beat_ripple(false, clock.last_beat.clone(), beat_strength, clock.track_scale);
                    if strength > 0.0 {
                        self.pool.spawn(index, strength, self.flow_time, is_corridor, read_head_along);
                    }
                }
            }
        }

        // Beat breath envelopes: the same decaying event scan the original clock produces in
        // continuous playback, including impact, rhythmless-bar and whole-track scale shaping.
        let (beat_env, downbeat_env) =
            beats.filter(|clock| clock.active).map_or((0.0, 0.0), |clock| (clock.beat_impact, clock.downbeat_impact));

        // The corridor keeps only a trace of the whole-body pulse; clouds keep it in full.
        let pulse_target_value = if beats.is_some_and(|clock| clock.active) {
            beat_cluster_pulse(beat_env, downbeat_env)
        } else {
            cluster_pulse
        };
        let elastic_pulse = self.elastic.step(pulse_target(pulse_target_value, gain, is_corridor), delta);

        // Disperse while the transition flight runs; gather back once the camera has locked
        // on and held — a new corridor forms out of the scattered points.
        self.locked_seconds =
            if transition_active { 0.0 } else { (self.locked_seconds + delta).min(FORMATION_SETTLE_SECONDS) };
        let formation_target =
            if !transition_active && self.locked_seconds >= FORMATION_SETTLE_SECONDS { 1.0 } else { 0.0 };
        self.formation = step_envelope(self.formation, formation_target, 1.5, 3.2, delta);

        let amplitude = gain
            * if is_corridor {
                CORRIDOR_MAX_SWELL.min(CORRIDOR_QUIET_SWELL + bass.sustained * 0.18 + mid.sustained * 0.08)
            } else {
                CLOUD_SWELL
            };
        let centroid = (0.2 + treble.sustained * 0.8).min(1.0);

        FieldFrame {
            flow_time: self.flow_time as f32,
            amplitude: amplitude as f32,
            max_swell: if is_corridor { CORRIDOR_MAX_SWELL_REACH } else { CLOUD_MAX_SWELL_REACH } as f32,
            detail: (treble.sustained * gain).min(1.0) as f32,
            offset_gain: (mid.sustained * gain) as f32,
            formation: self.formation as f32,
            pulse: elastic_pulse as f32,
            spectral_centroid: centroid as f32,
            scatter_distance: if is_corridor { 6.0 } else { 1.4 },
            // Bigger, sparser points on the tunnel wall; the corridor's swell rarely saturates,
            // so the size gain is larger — that growth is the real signature, not the travel.
            size_base: if is_corridor { 0.072 } else { 0.05 },
            size_gain: if is_corridor { 0.34 } else { 0.3 },
            beat_envelope: beat_env,
            downbeat_envelope: downbeat_env,
        }
    }
}

impl Default for ParticleField {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onset_spawns_one_ripple() {
        let mut field = ParticleField::new();
        // Silent warmup, then a kick.
        for i in 0..120 {
            field.update(i as f64 / 60.0, 1.0 / 60.0, (0.02, 0.02, 0.02), None, 1.0, 1.0, true, 0, false);
        }
        for i in 0..20 {
            field.update(2.0 + i as f64 / 60.0, 1.0 / 60.0, (0.95, 0.1, 0.1), None, 1.0, 1.0, true, 0, false);
        }
        let live = field.pool().shapes.chunks(4).filter(|s| s[0] > 0.0).count();
        assert!(live >= 1 && live <= 3, "a kick spawns ripples but not a flood: {live}");
    }

    #[test]
    fn seek_resets_the_pool() {
        let mut field = ParticleField::new();
        for i in 0..60 {
            field.update(i as f64 / 60.0, 1.0 / 60.0, (0.9, 0.5, 0.3), None, 1.0, 1.0, true, 0, false);
        }
        // Seek backwards: the pool clears rather than leaving sources born in the future.
        field.update(0.1, 1.0 / 60.0, (0.5, 0.3, 0.2), None, 1.0, 1.0, true, 0, false);
        let live = field.pool().shapes.chunks(4).filter(|s| s[0] > 0.0).count();
        assert_eq!(live, 0, "seek clears the pool");
    }

    #[test]
    fn transition_disperses_and_reforms() {
        let mut field = ParticleField::new();
        // Settle in.
        for i in 0..120 {
            field.update(i as f64 / 60.0, 1.0 / 60.0, (0.1, 0.1, 0.1), None, 1.0, 1.0, true, 0, false);
        }
        assert!(field.formation > 0.9, "formed at rest");
        // Transition flight: formation falls.
        for i in 0..60 {
            field.update(2.0 + i as f64 / 60.0, 1.0 / 60.0, (0.1, 0.1, 0.1), None, 1.0, 1.0, true, 0, true);
        }
        assert!(field.formation < 0.5, "dispersed mid-flight: {}", field.formation);
        // Camera locked: gathers back after the settle.
        for i in 0..300 {
            field.update(3.0 + i as f64 / 60.0, 1.0 / 60.0, (0.1, 0.1, 0.1), None, 1.0, 1.0, true, 0, false);
        }
        assert!(field.formation > 0.9, "reformed after locking: {}", field.formation);
    }

    #[test]
    fn corridor_amplitude_has_a_quiet_floor() {
        let mut field = ParticleField::new();
        let frame = field.update(1.0, 1.0 / 60.0, (0.0, 0.0, 0.0), None, 1.0, 1.0, true, 0, false);
        assert!(frame.amplitude > 0.05, "the tunnel breathes between hits: {}", frame.amplitude);
        let cloud = field.update(1.1, 1.0 / 60.0, (0.0, 0.0, 0.0), None, 1.0, 1.0, false, 0, false);
        assert!((cloud.amplitude as f64 - CLOUD_SWELL).abs() < 1e-4, "clouds use the fixed conversion");
    }
}
