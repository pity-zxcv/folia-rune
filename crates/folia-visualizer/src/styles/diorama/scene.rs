// The diorama scene assembly — the stateful runtime tying the ported pieces together, the
// counterpart of VisualizerDiorama.tsx + DioramaScene.tsx's useFrame scheduling. One struct
// owns the sequencer, camera rig, particle field driver, band trackers and the text cache;
// each frame it resolves the playback state, advances the rig and the field, emits the
// lyric quads and packs the gpu::Frame. Composition is a function of absolute playback time
// wherever the original made it so — seeks repaint identical frames.

use std::sync::Arc;

use folia_core::Line;

use super::camera_path::{DioramaVec, MotionParams, diorama_shot, text_placement};
use super::camera_rig::resolve_word_progress;
use super::camera_rig::{CameraPose, CameraRig, RigFrame, pick_transition_offset};
use super::emit::{ActiveTextState, QuadDesc, TextCache, TextEffects, emit_text_quads};
use super::field::{FieldFrame, ParticleField};
use super::geometry::GeometryVisibility;
use super::gpu::Frame;
use super::layout::{build_particle_clusters, build_visible_lines, resolve_mounted_indices};
use super::math3d::Mat4;
use super::motes::{CORRIDOR_RADIUS, MOTE_LINES, build_corridor_window, recycle_mote_window};
use super::particle_model::{ParticleGeometry, build_cloud_geometry, build_corridor_geometry, wave_number_max};
use super::sequencer::Sequencer;

use super::constants::{CORRIDOR_LINES_AHEAD as CORRIDOR_AHEAD, CORRIDOR_LINES_BEHIND as CORRIDOR_BEHIND};
/// Camera lens — the original renders a fixed 55° vertical fov.
pub const VERTICAL_FOV: f64 = 55.0;

// ── Instrumental (no-lyric) flythrough ─────────────────────────────────────────────
// Mirrors VisualizerDiorama.tsx: a pure-music track synthesises a corridor of PHANTOM
// lines — empty-text rows carrying pseudo sections and periodic chorus swells — so the
// shot/formation/path machinery lays out a composed journey. The scan-based read-head
// advances through them by playback time naturally.
pub const INSTRUMENTAL_FRAMES: usize = 96;
pub const INSTRUMENTAL_SECONDS_PER_FRAME: f64 = 5.0;
/// A lyric-less song is inferred from PLAYBACK: once it has actually played this many
/// seconds past a confirmed reset with still no lyrics, it commits the phantom corridor.
pub const INSTRUMENTAL_COMMIT_SECONDS: f64 = 2.0;
/// Wall-clock cap so the gate can never hang (paused / failed start).
pub const READY_GRACE_SECONDS: f64 = 8.0;
/// Loop-restart detection: the scan landing at or below this index after having progressed
/// past it means the song returned to its top.
const LOOP_RESTART_MAX_INDEX: i64 = 1;

/// The phantom corridor for a lyric-less song — block structure every four rows, every
/// third block a chorus swell, exactly the original's synthesised journey.
pub fn build_instrumental_phantom_lines() -> Vec<Line> {
    (0..INSTRUMENTAL_FRAMES)
        .map(|i| {
            let block = (i / 4) as u32;
            let is_chorus = block % 3 == 2;
            Line {
                text: String::new(),
                start: i as f64 * INSTRUMENTAL_SECONDS_PER_FRAME,
                end: (i + 1) as f64 * INSTRUMENTAL_SECONDS_PER_FRAME,
                block_index: Some(block),
                song_part: Some(if is_chorus { "chorus" } else { "verse" }.to_string()),
                is_chorus,
                ..Default::default()
            }
        })
        .collect()
}

/// Everything the scene needs from the host for one frame.
pub struct SceneInput<'a> {
    /// The committed song's lyric lines (empty while loading / instrumental).
    pub lines: &'a [Line],
    pub seed: &'a str,
    /// Playback clock seconds.
    pub time: f64,
    /// Wall clock seconds — the transition flight is a real-time gesture.
    pub elapsed: f64,
    /// Frame delta seconds.
    pub delta: f64,
    /// Audio bands 0..1: (bass, mid, treble).
    pub bands: (f64, f64, f64),
    /// Overall loudness 0..1 — the mote layer's opacity input.
    pub audio_power: f64,
    /// Beat-list events while smart-beat mode is listening.
    pub beat_events: Option<&'a [folia_core::BeatEvent]>,
    /// The smart-beat heard position while listening; `None` means paused/not hearing.
    pub beat_heard: Option<f64>,
    /// Shared wall clock in milliseconds for the persistent beat state machine.
    pub beat_wall_ms: f64,
    /// Beat-ripple user strength 0..2.
    pub beat_strength: f64,
    pub show_particles: bool,
    pub mote_circumference: usize,
    pub mote_radial: usize,
    pub geometry_visibility: GeometryVisibility,
    pub particle_density: usize,
    pub particle_scale: f64,
    pub motion: MotionParams,
    /// Contrast-adapted theme colours, linear space.
    pub primary: [f32; 3],
    pub accent: [f32; 3],
    pub secondary: [f32; 3],
    /// Fog/background tone.
    pub clear: [f32; 4],
    /// Raw linear text colours and background — lyric colouring in the original does not use
    /// the particle contrast adaptation; keyword targets are resolved against these values.
    pub text_primary: [f32; 3],
    pub text_accent: [f32; 3],
    pub background: [f32; 3],
    pub word_colors: &'a [folia_core::WordColor],
    pub keyword_coloring: bool,
    pub aspect: f64,
    /// Lyric sung-glow effective strength (0 when its toggle is off).
    pub glow_intensity: f32,
    /// Soul-drift effective strength and its current-word sub-switch.
    pub soul_intensity: f32,
    pub soul_active_enabled: bool,
    /// Gradient follow-sing effective strength.
    pub gradient_intensity: f32,
    /// Global lyric font-size scale from the host's typography settings.
    pub lyrics_font_scale: f32,
    /// Point-cloud aura controls — independent of the lyric sung glow.
    pub particle_glow_enabled: bool,
    pub particle_glow_intensity: f32,
    pub paused: bool,
}

/// One frame's composed output: the GPU frame plus the camera pose (the rig's look target
/// feeds diagnostics and, eventually, formation/mote anchoring).
pub struct SceneFrame {
    pub frame: Frame,
    pub pose: CameraPose,
    pub quads: usize,
}

pub struct DioramaScene {
    sequencer: Sequencer,
    rig: CameraRig,
    field: ParticleField,
    beat_clock: crate::beat_clock::BeatClock,
    text_cache: TextCache,
    active_text: ActiveTextState,
    /// Song-commit state: the seed the corridor currently plays and the lyric signature it
    /// committed — a late lyric load swaps lines in place under the same seed.
    committed_seed: String,
    committed_signature: String,
    /// Instrumental gate: the seed awaiting its lyric verdict, the wall time the wait
    /// started, and whether playback was seen near the song's start (the reset witness).
    pending_seed: String,
    pending_since_wall: f64,
    pending_saw_reset: bool,
    /// Bumps per song change / loop restart — keys the transition flight.
    transition_epoch: u32,
    /// The global index the camera is leaving during a transition, if any.
    outgoing_index: Option<i64>,
    outgoing_until: f64,
    /// Loop detection: the last frame's resolved local index.
    last_local_index: i64,
    /// Loop-restart detection: the previous frame's raw scan position and its seed — a
    /// backward jump to the very top under the SAME seed is a loop, never a scrub.
    last_scan_index: i64,
    last_scan_seed: String,
    /// Cached corridor point buffer — rebuilt only when the mounted window slides.
    geometry: Option<Arc<ParticleGeometry>>,
    geometry_key: u64,
    generation: u64,
    /// The active line's measured world width — the rig's lateral truck reads it.
    line_width: f64,
    /// Background-mote audio envelopes — the original steps them every frame in the scene's
    /// useFrame and drives the dust size/opacity from them.
    treble_env: f64,
    mote_power_env: f64,
    /// Damped theme colours (COLOR_DAMP_RATE 1.2): a song/theme switch glides rather than
    /// snaps — the particle uniforms and the lyric colours each chase their own targets at
    /// the same rate, exactly the original's two damping chains. None until the first frame,
    /// which seeds them at the targets outright (no initial glide).
    damped_particles: Option<([f32; 3], [f32; 3], [f32; 3])>,
    damped_text: Option<([f32; 3], [f32; 3])>,
    damped_bg: Option<[f32; 3]>,
    /// Background motes: the line currently written in each fixed ring slot, and the world
    /// positions in ring order. Both rebuild only when the window slides or the density changes.
    mote_written: [i64; MOTE_LINES],
    mote_positions: Vec<f32>,
    mote_key: (usize, usize, String),
}

impl Default for DioramaScene {
    fn default() -> Self {
        Self::new()
    }
}

impl DioramaScene {
    pub fn new() -> Self {
        DioramaScene {
            sequencer: Sequencer::new(),
            rig: CameraRig::new(),
            field: ParticleField::new(),
            beat_clock: crate::beat_clock::BeatClock::default(),
            text_cache: TextCache::default(),
            active_text: ActiveTextState::default(),
            committed_seed: String::new(),
            committed_signature: String::new(),
            pending_seed: String::new(),
            pending_since_wall: 0.0,
            pending_saw_reset: false,
            transition_epoch: 0,
            outgoing_index: None,
            outgoing_until: 0.0,
            last_local_index: -1,
            last_scan_index: -1,
            last_scan_seed: String::new(),
            geometry: None,
            geometry_key: 0,
            generation: 0,
            line_width: 0.0,
            treble_env: 0.0,
            mote_power_env: 0.0,
            damped_particles: None,
            damped_text: None,
            damped_bg: None,
            mote_written: [i64::MIN; MOTE_LINES],
            mote_positions: Vec::new(),
            mote_key: (0, 0, String::new()),
        }
    }

    /// The lyric signature the commit logic compares — line count plus the first line's
    /// text, mirroring the original's cheap change detector.
    fn signature(lines: &[Line]) -> String {
        if lines.is_empty() {
            return String::new();
        }
        format!("{}|{}", lines.len(), lines[0].text)
    }

    /// Keep the corridor grafted to the song: first sight appends at the world origin, a
    /// seed change or loop restart spawns the next segment at the transition offset, a lyric
    /// swap under the same seed rebuilds in place.
    fn commit(&mut self, input: &SceneInput) {
        let signature = Self::signature(input.lines);
        // The instrumental gate: a lyric-less song is indistinguishable from a still-loading
        // one (both hand empty lines), so — exactly as the original — playback decides. Once
        // the song has PLAYED past INSTRUMENTAL_COMMIT_SECONDS after a confirmed reset, or a
        // wall-clock grace elapses, the phantom corridor commits.
        let instrumental_ready = |scene: &Self, input: &SceneInput| {
            (scene.pending_saw_reset && input.time >= INSTRUMENTAL_COMMIT_SECONDS)
                || input.elapsed - scene.pending_since_wall >= READY_GRACE_SECONDS
        };
        if input.seed != self.committed_seed || self.committed_seed.is_empty() {
            if self.pending_seed != input.seed {
                self.pending_seed = input.seed.to_string();
                self.pending_since_wall = input.elapsed;
                self.pending_saw_reset = false;
            }
            if input.time < 1.0 {
                self.pending_saw_reset = true;
            }
        }
        if self.committed_seed.is_empty() {
            if input.lines.is_empty() {
                if instrumental_ready(self, input) {
                    let phantom = build_instrumental_phantom_lines();
                    self.committed_signature = Self::signature(&phantom);
                    self.sequencer.append(input.seed, phantom, 0, DioramaVec::default());
                    self.committed_seed = input.seed.to_string();
                }
                return;
            }
            self.sequencer.append(input.seed, input.lines.to_vec(), 0, DioramaVec::default());
            self.committed_seed = input.seed.to_string();
            self.committed_signature = signature;
            return;
        }
        if input.seed != self.committed_seed && input.lines.is_empty() && instrumental_ready(self, input) {
            // Instrumental commit after the grace: fly to a phantom corridor.
            let phantom = build_instrumental_phantom_lines();
            let anchor = self.rig_pose_anchor();
            let offset = pick_transition_offset(input.seed, self.transition_epoch + 1);
            let origin = DioramaVec { x: anchor.x + offset.x, y: anchor.y + offset.y, z: anchor.z + offset.z };
            self.committed_signature = Self::signature(&phantom);
            self.sequencer.append(input.seed, phantom, 0, origin);
            self.transition_epoch += 1;
            self.committed_seed = input.seed.to_string();
            self.outgoing_index = Some(self.last_local_index.max(0));
            self.outgoing_until = input.elapsed + super::camera_rig::TRANSITION_DURATION;
            return;
        }
        if input.seed != self.committed_seed && !input.lines.is_empty() {
            // Song change: the new corridor spawns a full TRANSITION_DISTANCE away, beyond
            // the fog, so the camera's flight reveals it out of the haze.
            let anchor = self.rig_pose_anchor();
            let offset = pick_transition_offset(input.seed, self.transition_epoch + 1);
            let origin = DioramaVec { x: anchor.x + offset.x, y: anchor.y + offset.y, z: anchor.z + offset.z };
            self.sequencer.append(input.seed, input.lines.to_vec(), 0, origin);
            self.transition_epoch += 1;
            self.committed_seed = input.seed.to_string();
            self.committed_signature = signature;
            // The outgoing window rides on the line the camera leaves.
            self.outgoing_index = Some(self.last_local_index.max(0));
            self.outgoing_until = input.elapsed + super::camera_rig::TRANSITION_DURATION;
        } else if input.seed == self.committed_seed && signature != self.committed_signature && !input.lines.is_empty()
        {
            // Late lyric load — same song, lines arrived (or changed) after the commit.
            self.sequencer.update_active_lines(input.lines.to_vec());
            self.committed_signature = signature;
        }
    }

    /// Where the camera currently reads — the transition offset anchors from here. Mirrors
    /// the original exactly: the STICKY line's frame (where the camera is flying away from),
    /// never the corridor tail.
    fn rig_pose_anchor(&self) -> DioramaVec {
        self.sequencer
            .active()
            .and_then(|segment| {
                let local = (self.last_local_index - segment.global_start).max(0) as usize;
                segment.frames.get(local.min(segment.frames.len().saturating_sub(1))).map(|frame| frame.position)
            })
            .unwrap_or_default()
    }

    /// The raw scan result: the local index of the last line that has started, and whether
    /// ANY line has started yet (the pre-first-line intro is the original's -1).
    fn scan(&self, time: f64) -> (usize, bool) {
        let Some(segment) = self.sequencer.active() else { return (0, false) };
        let mut index = 0usize;
        let mut started = false;
        for (i, line) in segment.lines.iter().enumerate() {
            if line.start <= time {
                index = i;
                started = true;
            } else {
                break;
            }
        }
        (index, started)
    }

    /// The sticky global index: the active line in the newest segment, or the closest past
    /// line through instrumental gaps — the camera never loses its place in the tunnel.
    /// An interlude row ('……') is a placeholder, never the framed line: the scan walks
    /// back to the last real lyric, exactly the original's sticky-index behaviour.
    fn global_index(&self, time: f64) -> i64 {
        let Some(segment) = self.sequencer.active() else { return 0 };
        if segment.lines.is_empty() {
            return segment.global_start;
        }
        let (mut index, _) = self.scan(time);
        while index > 0 && segment.lines[index].is_interlude() {
            index -= 1;
        }
        segment.global_start + index as i64
    }

    /// Compose one frame. Returns None before the first commit (lyrics not yet loaded).
    pub fn update(&mut self, input: &SceneInput) -> Option<SceneFrame> {
        self.commit(input);
        let global_index = self.global_index(input.time);
        let resolved = self.sequencer.resolve(global_index)?;
        let local_index = resolved.local_index;
        let line = resolved.line;
        let seed = resolved.segment.seed.clone();
        let frame = resolved.frame;

        // ─── Loop restart: the read-head jumped back to the very top under the same seed
        // after progressing past it. No new corridor spawns — the flight carries the camera
        // back to THIS corridor's opening, so the round forms a continuous closed loop.
        let (raw_scan, scan_started) = self.scan(input.time);
        if scan_started
            && raw_scan as i64 <= LOOP_RESTART_MAX_INDEX
            && self.last_scan_index > raw_scan as i64
            && self.last_scan_index > LOOP_RESTART_MAX_INDEX
            && self.last_scan_seed == input.seed
        {
            self.transition_epoch += 1;
            self.outgoing_index = Some(self.last_local_index.max(0));
            self.outgoing_until = input.elapsed + super::camera_rig::TRANSITION_DURATION;
        }
        if scan_started {
            self.last_scan_index = raw_scan as i64;
        }
        self.last_scan_seed = input.seed.to_string();

        // ─── Camera rig inputs ───
        let placement = text_placement(local_index, &seed, input.motion.weave_scale);
        let shot = diorama_shot(local_index, &resolved.segment.lines, &seed, input.motion.sub_mode);
        let (progress, word_progress, line_window) = if let Some(line) = line {
            let render_end = folia_lyrics::RenderHints::of(line).render_end;
            let span = render_end - line.start;
            let progress = if span > 0.0 {
                ((input.time - line.start) / span).clamp(0.0, 1.0)
            } else if input.time >= line.start {
                1.0
            } else {
                0.0
            };
            let timeline: Vec<(usize, f64, f64)> =
                folia_lyrics::grapheme_timeline(line).iter().enumerate().map(|(i, t)| (i, t.start, t.end)).collect();
            let word_progress = resolve_word_progress(line.start, render_end, &timeline, input.time);
            (progress, word_progress, Some((line.start, render_end)))
        } else {
            (1.0, 0.0, None)
        };
        // The line's measured world width feeds the lateral truck — measure through the
        // raster cache so the camera reads the SAME width the planes render.
        if let Some(line) = line {
            let epoch = resolved.segment.lines_epoch;
            let layout = self.text_cache.unit_layout(line, epoch);
            // The rig trucks along the width the line actually renders at: raster width ×
            // the same fixed-reference fit the emit pass applies.
            let fit = super::units::resolve_frame_fit_scale(
                layout.line_width as f64,
                super::camera_path::DIORAMA_HERO_DISTANCE,
                VERTICAL_FOV,
                input.aspect,
            ) * placement.scale
                * f64::from(input.lyrics_font_scale);
            self.line_width = layout.line_width as f64 * fit;
        }
        let rig_frame = RigFrame {
            frame,
            local_index,
            seed: seed.clone(),
            shot,
            offset_r: placement.offset_r,
            offset_u: placement.offset_u,
            look_r: placement.look_r,
            roll: placement.roll,
            yaw: placement.yaw,
            progress,
            word_progress,
            line_width: self.line_width,
            line_window,
            rtl: line.map(|l| super::units::is_rtl(&l.text)).unwrap_or(false),
        };
        let transition_active = input.elapsed < self.outgoing_until;
        let epoch_for_rig =
            if transition_active || input.elapsed < self.outgoing_until + 0.1 { self.transition_epoch } else { 0 };
        let pose = self.rig.update(
            input.time,
            input.elapsed,
            input.delta,
            &rig_frame,
            &input.motion,
            VERTICAL_FOV,
            input.aspect,
            epoch_for_rig,
        );
        if transition_active && self.outgoing_index.is_none() {
            // Late commit edge — no outgoing line resolved yet.
        }
        if !transition_active {
            self.outgoing_index = None;
        }

        // ─── Particle field ───
        let seed = self.sequencer.active().map(|segment| segment.seed.as_str()).unwrap_or(input.seed);
        let beat_clock = self.beat_clock.step(seed, input.beat_events, input.beat_heard, input.beat_wall_ms);
        let field_frame: FieldFrame = self.field.update(
            input.time,
            input.delta,
            input.bands,
            Some(&beat_clock),
            input.motion.audio_level,
            input.beat_strength,
            true,
            global_index,
            transition_active,
        );

        // ─── Particle geometry + background motes, rebuilt only when their window slides ───
        let total = self.sequencer.total_global_lines();
        let mounted = resolve_mounted_indices(global_index, self.outgoing_index, total);
        let seed_key = self.sequencer.active().map(|segment| segment.seed.clone()).unwrap_or_default();
        let mote_key = (input.mote_circumference, input.mote_radial, seed_key.clone());
        if self.mote_key != mote_key {
            self.mote_written = [i64::MIN; MOTE_LINES];
            self.mote_positions = vec![0.0; MOTE_LINES * input.mote_circumference * input.mote_radial * 3];
            self.mote_key = mote_key;
        }
        if input.show_particles {
            recycle_mote_window(
                &mut self.mote_written,
                &mut self.mote_positions,
                &self.sequencer,
                global_index,
                total,
                input.mote_circumference,
                input.mote_radial,
                &seed_key,
            );
        }

        use std::hash::{Hash, Hasher};
        let mut key_hash = std::collections::hash_map::DefaultHasher::new();
        global_index.hash(&mut key_hash);
        self.outgoing_index.hash(&mut key_hash);
        self.sequencer.active().map(|s| s.lines_epoch).hash(&mut key_hash);
        seed_key.hash(&mut key_hash);
        input.geometry_visibility.enabled.hash(&mut key_hash);
        input.geometry_visibility.clouds_mode.hash(&mut key_hash);
        input.geometry_visibility.strands.hash(&mut key_hash);
        input.geometry_visibility.blobs.hash(&mut key_hash);
        input.geometry_visibility.ribbons.hash(&mut key_hash);
        input.geometry_visibility.rings.hash(&mut key_hash);
        input.particle_density.hash(&mut key_hash);
        input.particle_scale.to_bits().hash(&mut key_hash);
        input.show_particles.hash(&mut key_hash);
        input.mote_circumference.hash(&mut key_hash);
        input.mote_radial.hash(&mut key_hash);
        // The motes move only when the same sliding line window moves, so the key above is enough.
        let window_key = key_hash.finish();
        if self.geometry_key != window_key || self.geometry.is_none() {
            let mut geometry = if input.geometry_visibility.enabled {
                if input.geometry_visibility.clouds_mode {
                    let clusters = build_particle_clusters(
                        &self.sequencer,
                        &mounted,
                        true,
                        input.motion,
                        input.geometry_visibility,
                        input.particle_scale,
                    );
                    build_cloud_geometry(&clusters, input.particle_density)
                } else {
                    // Both tunnels coexist through a transition — the departing one recedes
                    // whole rather than vanishing, exactly the original's concatenation.
                    let mut spans = if let Some(outgoing) = self.outgoing_index {
                        build_corridor_window(&self.sequencer, outgoing, CORRIDOR_BEHIND, CORRIDOR_AHEAD)
                    } else {
                        Vec::new()
                    };
                    spans.extend(build_corridor_window(&self.sequencer, global_index, CORRIDOR_BEHIND, CORRIDOR_AHEAD));
                    build_corridor_geometry(&spans, input.particle_density, CORRIDOR_RADIUS)
                }
            } else {
                ParticleGeometry::empty()
            };
            if input.show_particles {
                geometry.append_motes(&self.mote_positions);
            }
            self.geometry = Some(Arc::new(geometry));
            self.geometry_key = window_key;
            self.generation += 1;
        }
        let geometry = self.geometry.clone()?;

        // Theme-colour damping — one rate (1.2) for both chains, exactly the original. The
        // keyword adaptation keeps reading the UNDAMPED targets, as upstream's colorTargets do.
        let color_k = (1.0 - (-1.2 * input.delta).exp()) as f32;
        let damp = |current: [f32; 3], target: [f32; 3]| -> [f32; 3] {
            [
                current[0] + (target[0] - current[0]) * color_k,
                current[1] + (target[1] - current[1]) * color_k,
                current[2] + (target[2] - current[2]) * color_k,
            ]
        };
        let particles = self
            .damped_particles
            .map(|(p, a, s)| (damp(p, input.primary), damp(a, input.accent), damp(s, input.secondary)))
            .unwrap_or((input.primary, input.accent, input.secondary));
        self.damped_particles = Some(particles);
        let text_colors = self
            .damped_text
            .map(|(p, a)| (damp(p, input.text_primary), damp(a, input.text_accent)))
            .unwrap_or((input.text_primary, input.text_accent));
        self.damped_text = Some(text_colors);
        let bg = self.damped_bg.map(|b| damp(b, input.background)).unwrap_or(input.background);
        self.damped_bg = Some(bg);

        // ─── Visible lines + text emission ───
        let visible =
            build_visible_lines(&self.sequencer, &mounted, global_index, self.outgoing_index, input.motion.weave_scale);
        let camera_pos = [pose.position.x as f32, pose.position.y as f32, pose.position.z as f32];
        let text_effects = TextEffects {
            word_colors: input.word_colors,
            keyword_coloring: input.keyword_coloring,
            background: input.background,
            keyword_primary: input.text_primary,
            keyword_accent: input.text_accent,
            secondary: input.secondary,
            glow_intensity: input.glow_intensity,
            soul_intensity: input.soul_intensity,
            soul_active_enabled: input.soul_active_enabled,
            gradient_intensity: input.gradient_intensity,
            lyrics_font_scale: input.lyrics_font_scale,
            audio_power: input.audio_power * input.motion.audio_level,
            elapsed: input.elapsed,
            delta: input.delta,
            beat_fx_on: beat_clock.active,
            beat_impact: beat_clock.beat_impact,
            downbeat_impact: beat_clock.downbeat_impact,
            fired_beats: beat_clock.fired_beats,
        };
        let text_quads: Vec<QuadDesc> = emit_text_quads(
            &visible,
            global_index,
            self.outgoing_index,
            input.time,
            &mut self.text_cache,
            &mut self.active_text,
            camera_pos,
            text_colors.0,
            text_colors.1,
            &text_effects,
            VERTICAL_FOV,
            input.aspect,
        );
        let quads = text_quads.len();

        // Background-mote envelopes — upstream DioramaScene useFrame: treble sharpens the
        // dust size, loudness lifts its opacity; both scaled by the tuning's audio level.
        let treble01 = (input.bands.2 * input.motion.audio_level).clamp(0.0, 1.0);
        let power01 = (input.audio_power * input.motion.audio_level).clamp(0.0, 1.0);
        self.treble_env = super::constants::step_envelope(self.treble_env, treble01, 14.0, 3.2, input.delta);
        self.mote_power_env = super::constants::step_envelope(self.mote_power_env, power01, 18.0, 3.5, input.delta);

        // ─── The GPU frame ───
        let ripple_sources = self.field.pool().sources;
        let ripple_shapes = self.field.pool().shapes;
        let view = Mat4::view(pose.position, pose.orientation);
        let proj = Mat4::perspective(VERTICAL_FOV, input.aspect, 0.1, 200.0);
        let frame = Frame {
            geometry,
            generation: self.generation,
            view,
            proj,
            camera_pos,
            time: field_frame.flow_time,
            corridor: if input.geometry_visibility.clouds_mode { 0.0 } else { 1.0 },
            amplitude: field_frame.amplitude,
            max_swell: field_frame.max_swell,
            wave_number_max: wave_number_max(0.3) as f32,
            detail: field_frame.detail,
            offset_gain: field_frame.offset_gain,
            formation: field_frame.formation,
            scatter: field_frame.scatter_distance,
            pulse: field_frame.pulse,
            spectral_centroid: field_frame.spectral_centroid,
            size_base: field_frame.size_base,
            size_gain: field_frame.size_gain,
            particle_glow_intensity: input.particle_glow_intensity,
            particle_glow_enabled: input.particle_glow_enabled,
            mote_time: input.elapsed as f32,
            mote_size: (0.03 * (1.0 + 0.42 * self.treble_env)) as f32,
            mote_alpha: (0.16 + 0.18 * self.mote_power_env) as f32,
            primary: particles.0,
            accent: particles.1,
            secondary: particles.2,
            ripple_sources,
            ripple_shapes,
            // The fog/clear tone rides the damped background (the darkening coefficients are
            // the documented adaptation of the upstream transparent-canvas haze).
            clear: [bg[0] * 0.12, bg[1] * 0.12, bg[2] * 0.16 + 0.012, 1.0],
            fog: [super::constants::FOG_NEAR as f32, super::constants::FOG_FAR as f32],
            text_quads,
        };
        self.last_local_index = global_index;
        Some(SceneFrame { frame, pose, quads })
    }

    /// Drop segments the camera has flown past — the prune margin mirrors the original's.
    pub fn prune(&mut self) {
        if let Some(active) = self.sequencer.active() {
            let keep_from = active.global_start - 4;
            if keep_from > 0 {
                self.sequencer.prune(keep_from);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_lines() -> Vec<Line> {
        let texts = [
            "夜の歌が響く",
            "星の海を越えて",
            "あなたの声がする",
            "月光浴びて踊る",
            "静寂の中で光る",
            "風に乗り届ける",
            "夢の続きを見よう",
            "朝焼けの空へ",
        ];
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| Line {
                text: t.to_string(),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect()
    }

    fn input<'a>(lines: &'a [Line], time: f64) -> SceneInput<'a> {
        SceneInput {
            lines,
            seed: "scene-test",
            time,
            elapsed: time,
            delta: 1.0 / 60.0,
            bands: (0.4, 0.3, 0.2),
            audio_power: 0.35,
            beat_events: None,
            beat_heard: None,
            beat_wall_ms: 0.0,
            beat_strength: 1.0,
            show_particles: true,
            mote_circumference: 28,
            mote_radial: 2,
            geometry_visibility: super::super::geometry::GeometryVisibility::default(),
            particle_density: 576,
            particle_scale: 1.0,
            motion: MotionParams {
                move_scale: 1.0,
                drift_scale: 0.62,
                smooth_time: 0.42,
                audio_level: 1.0,
                weave_scale: 1.0,
                sub_mode: super::super::camera_path::SubMode::Normal,
            },
            primary: [0.92, 0.92, 0.96],
            accent: [0.42, 0.83, 0.91],
            secondary: [0.91, 0.42, 0.61],
            clear: [0.012, 0.012, 0.03, 1.0],
            aspect: 16.0 / 9.0,
            text_primary: [0.92, 0.92, 0.96],
            text_accent: [0.42, 0.83, 0.91],
            background: [0.012, 0.012, 0.03],
            word_colors: &[],
            keyword_coloring: true,
            glow_intensity: 1.0,
            soul_intensity: 1.0,
            soul_active_enabled: false,
            gradient_intensity: 0.0,
            lyrics_font_scale: 1.0,
            particle_glow_enabled: true,
            particle_glow_intensity: 0.65,
            paused: false,
        }
    }

    #[test]
    fn scene_composes_frames_across_the_song() {
        let lines = test_lines();
        let mut scene = DioramaScene::new();
        // Before lyrics commit: nothing.
        let empty: Vec<Line> = Vec::new();
        assert!(scene.update(&input(&empty, 0.0)).is_none(), "no corridor before lyrics");
        for step in 0..40 {
            let time = step as f64 * 0.5;
            let result = scene.update(&input(&lines, time));
            assert!(result.is_some(), "frame composes at {time}");
            let composed = result.unwrap();
            assert!(composed.quads > 0, "text emits at {time}");
        }
    }

    #[test]
    fn seek_repaints_stable_geometry() {
        let lines = test_lines();
        let mut scene = DioramaScene::new();
        // Steady playback inside one window never rebuilds the point buffer — generation
        // only moves when the window actually slides.
        for step in 0..15 {
            scene.update(&input(&lines, step as f64 * 0.5));
        }
        // 7.0s sits inside line 2 (6.0-8.5) — subsequent frames in the same window.
        let gen_at_2 = scene.generation;
        // Same line, many frames — no churn.
        scene.update(&input(&lines, 6.4));
        scene.update(&input(&lines, 6.6));
        scene.update(&input(&lines, 6.8));
        assert_eq!(gen_at_2, scene.generation, "steady playback inside one window never rebuilds");
        // Seeking backward within the same mounted window also reuses the buffer.
        scene.update(&input(&lines, 6.2));
        assert_eq!(gen_at_2, scene.generation, "a seek inside the window repaints identically");
    }

    #[test]
    fn song_change_grafts_and_flies() {
        let lines = test_lines();
        let mut scene = DioramaScene::new();
        for step in 0..8 {
            scene.update(&input(&lines, step as f64 * 0.5));
        }
        let other: Vec<Line> = ["新しい歌", "別の旋律"]
            .iter()
            .enumerate()
            .map(|(i, t)| Line {
                text: t.to_string(),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
                ..Default::default()
            })
            .collect();
        let mut changed = input(&other, 4.0);
        changed.seed = "scene-test-2";
        scene.update(&changed);
        assert_eq!(scene.transition_epoch, 1, "the flight epoch bumped");
        assert!(scene.sequencer.segments.len() == 2, "both corridors coexist during the flight");
        // The new segment is far from the old — beyond the fog.
        let first = &scene.sequencer.segments[0].frames[0].position;
        let second = &scene.sequencer.segments[1].frames[0].position;
        let dx = first.x - second.x;
        let dy = first.y - second.y;
        let dz = first.z - second.z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!(distance > 30.0, "the incoming corridor spawns past the fog: {distance}");
    }
}
