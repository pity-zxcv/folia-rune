// Port of dioramaParticleModel.ts — the deterministic point buffers for both geometry modes
// against one shared attribute layout (a single shader renders whichever mode is active),
// plus the audio-response shaping: per-band valley/peak tracking that can never decide the
// drums are the new background, per-band ripple scales, and the under-damped elastic spring
// so a beat lands as a bounce instead of a snap.

use super::camera_path::{DIORAMA_PARTICLE_AUDIO_SCALE_MAX, DIORAMA_STEP_DISTANCE, ShapeKind, hash_seed, seeded_unit};
use super::motes::{CORRIDOR_RADIUS, CorridorSpan};
use super::surfaces::{Surface, build_surface};

pub const DENSITY_MIN: usize = 96;
pub const DENSITY_MAX: usize = 1536;
pub const DENSITY_STEP: usize = 24;

pub const MAX_PARTICLE_POINTS: usize = 65536;
// Per-unit point counts are FIXED (density slider only), NOT divided by the mounted count:
// a cloud tessellates identically however many neighbours are on screen, so overlapping
// regions are pixel-identical frame to frame and the window slides without a jump.
const MAX_CLOUD_POINTS_PER_CLUSTER: usize = 1024;
const MAX_CORRIDOR_POINTS_PER_SPAN: usize = 2048;

fn family_index(kind: ShapeKind) -> f32 {
    match kind {
        ShapeKind::Box => 0.0,
        ShapeKind::Sphere => 1.0,
        ShapeKind::Cone => 2.0,
        ShapeKind::Torus => 3.0,
    }
}

/// Shared attribute layout consumed by the particle shader. Every point carries a base local
/// offset, a unit displacement direction, the anchor it breathes around, a scale triple, a
/// phase, a style triple, and a wave coordinate.
pub struct ParticleGeometry {
    /// vec3 base local offset from anchor.
    pub positions: Vec<f32>,
    /// vec3 unit displacement direction.
    pub normals: Vec<f32>,
    /// vec3 world centre to translate + pulse around.
    pub anchors: Vec<f32>,
    /// vec3 (uniform scale, yStretch, localRadius) — the shader displaces by a fraction of
    /// localRadius so one amplitude reads the same on a small cloud and on the tunnel.
    pub scales: Vec<f32>,
    /// float palette + ripple phase.
    pub phases: Vec<f32>,
    /// vec3 (familyIndex, colorSlot, isFar).
    pub styles: Vec<f32>,
    /// vec2 wave coordinate: neighbouring points get near-identical values so the shader's
    /// coherent travelling-wave field moves them together.
    pub waves: Vec<f32>,
    pub point_count: usize,
    pub points_per_unit: usize,
    /// The coarsest neighbour gap in the ripple field's unit space — the shader's wavenumber
    /// ceiling derives from it.
    pub spacing: f64,
}

impl ParticleGeometry {
    /// The empty buffer — the pre-commit state renders fog only.
    pub fn empty() -> Self {
        ParticleGeometry {
            positions: Vec::new(),
            normals: Vec::new(),
            anchors: Vec::new(),
            scales: Vec::new(),
            phases: Vec::new(),
            styles: Vec::new(),
            waves: Vec::new(),
            point_count: 0,
            points_per_unit: 0,
            spacing: 1.0,
        }
    }

    /// Append world-space background motes in the shared particle layout. Family 4 is the
    /// shader's mote branch: zero normal/wave means no ripple displacement, the anchor is
    /// the point itself, and the original dust layer's size/alpha/colour uniforms apply.
    pub fn append_motes(&mut self, xyz: &[f32]) {
        for point in xyz.chunks_exact(3) {
            self.positions.extend_from_slice(&[0.0, 0.0, 0.0]);
            self.normals.extend_from_slice(&[0.0, 0.0, 0.0]);
            self.anchors.extend_from_slice(point);
            self.scales.extend_from_slice(&[1.0, 1.0, 1.0]);
            self.phases.push(0.0);
            self.styles.extend_from_slice(&[4.0, 0.0, 0.0]);
            self.waves.extend_from_slice(&[0.0, 0.0]);
            self.point_count += 1;
        }
    }
}

fn normalize_density(density: usize) -> usize {
    let clamped = density.clamp(DENSITY_MIN, DENSITY_MAX);
    (clamped / DENSITY_STEP * DENSITY_STEP).max(DENSITY_MIN)
}

/// The shortest wavelength a lattice of this spacing can carry, as a wavenumber. Four samples
/// per wavelength is the practical floor — at two, neighbours land on opposite phases and a
/// crest reads as scattered dots.
pub fn wave_number_max(spacing: f64) -> f64 {
    std::f64::consts::TAU / (spacing * 4.0).max(1e-4)
}

fn allocate(point_count: usize, points_per_unit: usize, spacing: f64) -> ParticleGeometry {
    ParticleGeometry {
        positions: vec![0.0; point_count * 3],
        normals: vec![0.0; point_count * 3],
        anchors: vec![0.0; point_count * 3],
        scales: vec![0.0; point_count * 3],
        phases: vec![0.0; point_count],
        styles: vec![0.0; point_count * 3],
        waves: vec![0.0; point_count * 2],
        point_count,
        points_per_unit,
        spacing,
    }
}

/// One visible formation anchor, as the geometry builder consumes it.
pub struct ClusterAnchor {
    pub kind: ShapeKind,
    pub position: super::camera_path::DioramaVec,
    pub scale: f64,
    pub stretch_y: f64,
    pub color_slot: f32,
    pub particle_seed: String,
    pub far: bool,
}

/// Expands each visible formation anchor into a deterministic surface lattice (clouds mode).
pub fn build_cloud_geometry(clusters: &[ClusterAnchor], density: usize) -> ParticleGeometry {
    let budget = normalize_density(density.min(MAX_CLOUD_POINTS_PER_CLUSTER));
    let surfaces: Vec<Surface> = clusters.iter().map(|c| build_surface(c.kind, budget, c.stretch_y)).collect();
    let point_count: usize = surfaces.iter().map(|s| s.count).sum();
    // One shared buffer draws every cluster, so the detail ceiling must satisfy the COARSEST
    // lattice present — a fine sphere must not alias the tetrahedron drawn alongside it.
    let spacing = surfaces.iter().fold(0.0f64, |widest, s| widest.max(s.spacing));
    let mut data = allocate(point_count, budget, spacing);
    let mut target = 0usize;
    for (cluster, surface) in clusters.iter().zip(surfaces.iter()) {
        // The upstream seed string interpolates the lowercase kind name — not the enum's
        // debug spelling — and every wave phase derives from it.
        let seed = hash_seed(&format!("{}|{}", cluster.particle_seed, cluster.kind.seed_name()));
        // One shared phase keeps every vertex of a cluster inside the same coherent ripple.
        let cluster_phase = seeded_unit(seed + 31.0) * std::f64::consts::TAU;
        let family = family_index(cluster.kind);
        let is_far = if cluster.far { 1.0 } else { 0.0 };
        for point_index in 0..surface.count {
            let v = target * 3;
            let px = surface.positions[point_index * 3];
            let py = surface.positions[point_index * 3 + 1];
            let pz = surface.positions[point_index * 3 + 2];
            data.positions[v] = px;
            data.positions[v + 1] = py;
            data.positions[v + 2] = pz;
            data.normals[v] = surface.normals[point_index * 3];
            data.normals[v + 1] = surface.normals[point_index * 3 + 1];
            data.normals[v + 2] = surface.normals[point_index * 3 + 2];
            data.anchors[v] = cluster.position.x as f32;
            data.anchors[v + 1] = cluster.position.y as f32;
            data.anchors[v + 2] = cluster.position.z as f32;
            data.scales[v] = cluster.scale as f32;
            data.scales[v + 1] = cluster.stretch_y as f32;
            data.scales[v + 2] = surface.radius as f32;
            data.phases[target] = cluster_phase as f32;
            // Survives only as the per-point seed the dissolve scatters by.
            data.waves[target * 2] = (cluster_phase + (px as f64 + pz as f64 * 0.6) * 2.2) as f32;
            data.waves[target * 2 + 1] = (cluster_phase * 0.7 + py as f64 * 2.6) as f32;
            data.styles[v] = family;
            data.styles[v + 1] = cluster.color_slot;
            data.styles[v + 2] = is_far;
            target += 1;
        }
    }
    data
}

fn normalize_vec(x: f64, y: f64, z: f64) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt().max(1e-12);
    [x / length, y / length, z / length]
}

/// Ring segment count grows with the per-span budget so the tunnel wall stays evenly
/// tessellated at every density without ever exceeding it.
fn ring_segments(points_per_span: usize) -> usize {
    ((points_per_span as f64 * 2.4).sqrt().round() as usize).clamp(12, 256)
}

/// Sweeps a regular ring grid straight along the mounted path spans (corridor mode). Ring
/// centres ride exact path centres at constant radius — a true cylinder that can never
/// drift, tilt, or morph. Deterministic: identical spans yield identical buffers.
pub fn build_corridor_geometry(spans: &[CorridorSpan], density: usize, radius: f64) -> ParticleGeometry {
    let radius = if radius == 0.0 { CORRIDOR_RADIUS } else { radius };
    let active: Vec<&CorridorSpan> = spans.iter().filter(|s| s.enabled).collect();
    let points_per_span = normalize_density(density.min(MAX_CORRIDOR_POINTS_PER_SPAN));
    let ring_segs = ring_segments(points_per_span);
    let rings = (points_per_span / ring_segs).max(1);
    let per_span = ring_segs * rings;
    let point_count = active.len() * per_span;
    // One span spans DIORAMA_STEP_DISTANCE of path; in radius units cut into `rings`. Around,
    // the gap is the ring arc. The coarser of the two is the ceiling.
    let span_units = DIORAMA_STEP_DISTANCE / radius;
    let spacing = (span_units / rings.max(1) as f64).max(std::f64::consts::TAU / ring_segs as f64);
    let mut data = allocate(point_count, per_span, spacing);
    let mut target = 0usize;
    for span in active {
        for ring in 0..rings {
            let t = if rings > 1 { ring as f64 / (rings - 1) as f64 } else { 0.5 };
            let cx = span.start.x + (span.end.x - span.start.x) * t;
            let cy = span.start.y + (span.end.y - span.start.y) * t;
            let cz = span.start.z + (span.end.z - span.start.z) * t;
            let right = normalize_vec(
                span.start_right.x + (span.end_right.x - span.start_right.x) * t,
                span.start_right.y + (span.end_right.y - span.start_right.y) * t,
                span.start_right.z + (span.end_right.z - span.start_right.z) * t,
            );
            let up = normalize_vec(
                span.start_up.x + (span.end_up.x - span.start_up.x) * t,
                span.start_up.y + (span.end_up.y - span.start_up.y) * t,
                span.start_up.z + (span.end_up.z - span.start_up.z) * t,
            );
            // ABSOLUTE longitudinal (global path coordinate): the wave phase at a world
            // section is identical wherever the mounted window starts — the tunnel never
            // rolls when it slides.
            let longitudinal = span.path_start as f64 + t;
            for segment in 0..ring_segs {
                let angle = (segment as f64 / ring_segs as f64) * std::f64::consts::TAU;
                let (sin, cos) = angle.sin_cos();
                let radial = normalize_vec(
                    right[0] * cos + up[0] * sin,
                    right[1] * cos + up[1] * sin,
                    right[2] * cos + up[2] * sin,
                );
                let v = target * 3;
                data.positions[v] = (radial[0] * radius) as f32;
                data.positions[v + 1] = (radial[1] * radius) as f32;
                data.positions[v + 2] = (radial[2] * radius) as f32;
                data.normals[v] = radial[0] as f32;
                data.normals[v + 1] = radial[1] as f32;
                data.normals[v + 2] = radial[2] as f32;
                data.anchors[v] = cx as f32;
                data.anchors[v + 1] = cy as f32;
                data.anchors[v + 2] = cz as f32;
                data.scales[v] = 1.0;
                data.scales[v + 1] = 1.0;
                data.scales[v + 2] = radius as f32;
                // A ring shares ONE phase (no angular term): it sways as one rigid ring,
                // which is what a tunnel does. An angular term stepped 2.2 rad at the seam
                // and read as a ring-wide offset.
                data.phases[target] = (longitudinal * 1.7) as f32;
                // Wave coordinate: along in RADIUS UNITS (same unit space as the clouds) and
                // the raw angle — the shader wraps it rather than baking a discontinuity in.
                data.waves[target * 2] = (longitudinal * span_units) as f32;
                data.waves[target * 2 + 1] = angle as f32;
                // A slow colour band alternates along the tunnel, keyed off the absolute
                // path coordinate so the banding is stable as the window slides.
                data.styles[v] = 3.0;
                data.styles[v + 1] = ((span.path_start + ring as i64) % 2) as f32;
                data.styles[v + 2] = 0.0;
                target += 1;
            }
        }
    }
    data
}

// ─── Audio response ────────────────────────────────────────────────────────

pub fn step_envelope(current: f64, target: f64, attack: f64, release: f64, delta: f64) -> f64 {
    current + (target - current) * (1.0 - (-(if target > current { attack } else { release }) * delta).exp())
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// Per-band tracker separating the two signals the geometry needs, without losing
/// sensitivity to a beat that keeps playing. `floor` rises slowly and falls fast — a kick
/// is too brief to drag it up, so it settles in the gaps BETWEEN kicks and `fast - floor`
/// stays the kick's full height forever. `peak` rises fast and falls slowly (~3.5s memory) —
/// it can only adapt to how loud the SONG is. MIN_RANGE stops near-silence being amplified.
pub struct BandTracker {
    pub fast: f64,
    pub floor: f64,
    pub peak: f64,
    /// Schmitt trigger: armed once a transient crossed the high edge, until under the low.
    pub armed: bool,
    primed: bool,
}

impl BandTracker {
    pub fn new() -> Self {
        BandTracker { fast: 0.0, floor: 0.0, peak: 0.0, armed: false, primed: false }
    }

    /// One frame. `level` is the band's 0..1 energy this frame.
    pub fn step(&mut self, level: f64, delta: f64) -> BandSignal {
        let safe = clamp01(level);
        if !self.primed {
            // Start ON the signal, not at zero: otherwise the first frames read a full-scale
            // transient nothing later in the song can match.
            self.fast = safe;
            self.floor = safe;
            self.peak = safe;
            self.primed = true;
        } else {
            self.fast = step_envelope(self.fast, safe, FAST_ATTACK, FAST_RELEASE, delta);
            self.floor = step_envelope(self.floor, safe, FLOOR_RISE, FLOOR_FALL, delta);
            self.peak = step_envelope(self.peak, safe, PEAK_RISE, PEAK_FALL, delta);
        }
        let range = (self.peak - self.floor).max(MIN_RANGE);
        let transient = clamp01((self.fast - self.floor) / range);
        let sustained = clamp01(self.fast / self.peak.max(MIN_PEAK));
        let mut onset = false;
        if !self.armed && transient >= TRIGGER_HIGH {
            self.armed = true;
            onset = true;
        } else if self.armed && transient <= TRIGGER_LOW {
            self.armed = false;
        }
        BandSignal { transient, sustained, onset }
    }
}

impl Default for BandTracker {
    fn default() -> Self {
        Self::new()
    }
}

const FAST_ATTACK: f64 = 22.0;
const FAST_RELEASE: f64 = 7.0;
/// The floor's rise: slow enough a hit cannot drag it up to itself, fast enough to settle
/// into the gaps of a dense band (below 2.0 continuous hi-hats latch the trigger armed).
const FLOOR_RISE: f64 = 2.5;
const FLOOR_FALL: f64 = 4.0;
const PEAK_RISE: f64 = 9.0;
const PEAK_FALL: f64 = 0.28;
const MIN_RANGE: f64 = 0.12;
const MIN_PEAK: f64 = 0.22;
/// Hysteresis — one ripple per hit: fire crossing HIGH, re-arm only below LOW.
const TRIGGER_HIGH: f64 = 0.42;
const TRIGGER_LOW: f64 = 0.2;

pub struct BandSignal {
    /// 0..1 kick strength, normalised against the band's own dynamic range.
    pub transient: f64,
    /// 0..1 continuous energy relative to the song's loudness — does not self-cancel.
    pub sustained: f64,
    /// True on the single frame a hit crosses the trigger — the only thing spawning a ripple.
    pub onset: bool,
}

/// Each band spawns its OWN SCALE of ripple: bass throws slow wide swells, treble flicks
/// small fast tight ones. Strengths are stated before the packet envelopes (which swallow
/// ~80%), so they read far higher than the swell they produce. Wavenumbers are a REQUEST —
/// the shader clamps each against the buffer's lattice spacing.
pub struct RippleBand {
    pub strength: f64,
    pub speed: f64,
    pub width: f64,
    pub wavenumber: f64,
}

pub const RIPPLE_BANDS: [RippleBand; 3] = [
    RippleBand { strength: 1.45, speed: 0.9, width: 0.66, wavenumber: 3.4 }, // bass
    RippleBand { strength: 0.9, speed: 1.6, width: 0.36, wavenumber: 5.5 },  // mid
    RippleBand { strength: 0.5, speed: 2.5, width: 0.22, wavenumber: 9.0 },  // treble
];

/// Slots each band owns in the pool. A private range means a ripple can only be replaced by
/// the next ripple of its OWN band — a bass wave lives ~3 kicks whatever the treble is doing.
pub const RIPPLE_SLOTS_PER_BAND: usize = 3;
pub const RIPPLE_COUNT: usize = 3 * RIPPLE_SLOTS_PER_BAND;

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let amount = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

/// The two whole-body behaviours, each fed by the signal that belongs to it: tunnel drift
/// rides SUSTAINED bass (a loud passage moves the world along), the beat scale rides the
/// TRANSIENT (a kick is an event, not a level).
pub fn audio_response(bass: &BandSignal, mid: &BandSignal) -> (f64, f64) {
    let flow_speed = (0.3 + clamp01(bass.sustained) * 1.25).min(1.55);
    // A gentle whole-body breath — deliberately small so the wave field, not an overall
    // scale pump, carries the motion.
    let cluster_pulse =
        (1.0 + smoothstep(0.1, 0.9, bass.transient) * 0.14 + smoothstep(0.15, 0.95, mid.transient) * 0.05)
            .min(DIORAMA_PARTICLE_AUDIO_SCALE_MAX);
    (flow_speed, cluster_pulse)
}

/// The corridor keeps only this share of the beat pulse: a tunnel pumping its whole wall in
/// and out at once, AROUND the camera, reads as mechanical contraction — the beat belongs to
/// crests travelling across the wall, not the wall itself.
pub const CORRIDOR_PULSE_SHARE: f64 = 0.12;

pub fn pulse_target(cluster_pulse: f64, gain: f64, is_corridor: bool) -> f64 {
    1.0 + (cluster_pulse - 1.0) * gain * if is_corridor { CORRIDOR_PULSE_SHARE } else { 1.0 }
}

/// An under-damped spring so a beat lands as a bounce that overshoots and settles.
pub struct ElasticState {
    pub value: f64,
    pub velocity: f64,
}

impl ElasticState {
    pub fn new() -> Self {
        ElasticState { value: 1.0, velocity: 0.0 }
    }

    pub fn step(&mut self, target: f64, delta: f64) -> f64 {
        let mut remaining = delta.clamp(0.0, 0.1);
        let safe_target = target.clamp(0.9, DIORAMA_PARTICLE_AUDIO_SCALE_MAX);
        while remaining > 0.0 {
            let step = remaining.min(1.0 / 240.0);
            let acceleration = (safe_target - self.value) * 150.0 - self.velocity * 15.0;
            self.velocity += acceleration * step;
            self.value += self.velocity * step;
            remaining -= step;
        }
        self.value = self.value.clamp(0.9, DIORAMA_PARTICLE_AUDIO_SCALE_MAX);
        self.value
    }
}

impl Default for ElasticState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::DioramaVec;
    use crate::styles::diorama::motes::build_corridor_window;
    use crate::styles::diorama::sequencer::Sequencer;
    use folia_core::Line;

    fn lines(count: usize) -> Vec<Line> {
        (0..count)
            .map(|i| Line {
                text: format!("l{i}"),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect()
    }

    #[test]
    fn steady_kick_never_becomes_background() {
        let mut tracker = BandTracker::new();
        let dt = 1.0 / 60.0;
        let mut onsets = 0;
        // 2 Hz kick for 20 seconds: brief pulses at 1.0, silence otherwise.
        for frame in 0..(20 * 60) {
            let t = frame as f64 * dt;
            let level = if (t * 2.0).fract() < 0.08 { 0.9 } else { 0.05 };
            let signal = tracker.step(level, dt);
            if signal.onset {
                onsets += 1;
            }
        }
        // ~40 kicks in 20s; the tracker must keep firing near all of them — the original's
        // regression was ZERO after a few seconds.
        assert!(onsets > 30, "the beat survives as long as it plays: {onsets}");
    }

    #[test]
    fn silence_is_not_amplified() {
        let mut tracker = BandTracker::new();
        for _ in 0..300 {
            tracker.step(0.0, 1.0 / 60.0);
        }
        let signal = tracker.step(0.001, 1.0 / 60.0);
        assert!(signal.transient < 0.5, "MIN_RANGE floors the denominators: {}", signal.transient);
    }

    #[test]
    fn elastic_overshoots_and_settles() {
        let mut spring = ElasticState::new();
        let mut max_value = 1.0f64;
        for _ in 0..120 {
            let v = spring.step(1.2, 1.0 / 60.0);
            max_value = max_value.max(v);
        }
        assert!(max_value > 1.2, "under-damped overshoot: {max_value}");
        assert!((spring.value - 1.2).abs() < 0.02, "settles on the target: {}", spring.value);
    }

    #[test]
    fn cloud_geometry_is_deterministic() {
        let cluster = ClusterAnchor {
            kind: ShapeKind::Box,
            position: DioramaVec::default(),
            scale: 1.0,
            stretch_y: 1.0,
            color_slot: 0.0,
            particle_seed: "test".to_string(),
            far: false,
        };
        let a = build_cloud_geometry(&[cluster], 384);
        let cluster2 = ClusterAnchor {
            kind: ShapeKind::Box,
            position: DioramaVec::default(),
            scale: 1.0,
            stretch_y: 1.0,
            color_slot: 0.0,
            particle_seed: "test".to_string(),
            far: false,
        };
        let b = build_cloud_geometry(&[cluster2], 384);
        assert_eq!(a.point_count, b.point_count);
        assert_eq!(a.positions, b.positions);
        assert!(a.point_count > 0 && a.point_count <= MAX_CLOUD_POINTS_PER_CLUSTER + 64);
    }

    #[test]
    fn corridor_rings_share_one_phase() {
        let mut seq = Sequencer::new();
        seq.append("corr-model", lines(4), 0, DioramaVec::default());
        let spans = build_corridor_window(&seq, 1, 1, 2);
        let data = build_corridor_geometry(&spans, 384, CORRIDOR_RADIUS);
        assert!(data.point_count > 0);
        // Within one ring (points_per_unit/ring group), phases are identical.
        let ring_segs = ring_segments(384);
        let first_ring: Vec<f32> = data.phases[..ring_segs].to_vec();
        assert!(first_ring.iter().all(|p| (*p - first_ring[0]).abs() < 1e-5), "a ring sways as one");
    }

    #[test]
    fn wavenumber_ceiling_scales_with_spacing() {
        assert!(wave_number_max(0.1) > wave_number_max(0.4), "finer lattice carries finer waves");
    }

    #[test]
    fn corridor_pulse_is_a_trace() {
        let target = pulse_target(1.4, 1.0, true);
        assert!(target < 1.06, "the wall stays nearly still: {target}");
        assert!(pulse_target(1.4, 1.0, false) > 1.3, "clouds keep the full breath");
    }
}
