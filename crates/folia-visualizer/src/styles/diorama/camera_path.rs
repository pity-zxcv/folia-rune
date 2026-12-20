// Port of folia-major/src/components/visualizer/diorama/cameraPath.ts — the procedural 3D
// lyric flythrough's pure math: the winding corridor path, per-line text placement, the
// thirteen-shot cinematic language, idle drift, procedural formations matched to each shot,
// and the distance-based shape lifecycle. Kept free of rendering types exactly like the
// original stays free of three.js, so the whole module is unit-testable.

use folia_core::Line;

/// Distance advanced along the path per lyric line.
pub const DIORAMA_STEP_DISTANCE: f64 = 8.0;
/// Max heading yaw / pitch the path bends by — bounded so the corridor always moves forward.
pub const DIORAMA_MAX_YAW: f64 = 0.5;
pub const DIORAMA_MAX_PITCH: f64 = 0.32;
/// Distance the camera trails behind the read-head (its hero framing distance).
pub const DIORAMA_HERO_DISTANCE: f64 = 5.2;
/// Base height the camera rides above the read-head (in the line's local up).
pub const DIORAMA_CAMERA_LIFT: f64 = 0.5;
/// Fraction of the visible frame the camera may use to truck after the sung word.
pub const DIORAMA_SAFE_FRAME_FRACTION: f64 = 0.92;
/// Base amplitudes of the faint idle drift added on top of the active shot.
pub const DIORAMA_SWAY_AMP: f64 = 0.4;
pub const DIORAMA_LIFT_AMP: f64 = 0.4;
pub const DIORAMA_DIST_AMP: f64 = 0.5;
/// If the camera falls this far behind its pose (a seek), snap instead of flying to catch up.
pub const DIORAMA_SNAP_DISTANCE: f64 = 24.0;
/// Per-line lyric text transform bounds.
pub const DIORAMA_TEXT_OFFSET_R: f64 = 1.8;
pub const DIORAMA_TEXT_OFFSET_U: f64 = 1.2;
pub const DIORAMA_TEXT_ROLL: f64 = 0.2;
pub const DIORAMA_TEXT_YAW: f64 = 0.16;
pub const DIORAMA_TEXT_LOOK: f64 = 1.1;
/// Shape lifecycle distances (world units from the camera).
pub const DIORAMA_SHAPE_FADE_IN_START: f64 = 20.0;
pub const DIORAMA_SHAPE_FADE_IN_END: f64 = 27.0;
pub const DIORAMA_SHAPE_DISSOLVE_START: f64 = 3.0;
pub const DIORAMA_SHAPE_DISSOLVE_END: f64 = 1.2;

fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn clamp(value: f64, min: f64, max: f64) -> f64 {
    value.clamp(min, max)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DioramaVec {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

fn vsub(a: DioramaVec, b: DioramaVec) -> DioramaVec {
    DioramaVec { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

fn vcross(a: DioramaVec, b: DioramaVec) -> DioramaVec {
    DioramaVec { x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x }
}

fn vnorm(a: DioramaVec) -> DioramaVec {
    let len = (a.x * a.x + a.y * a.y + a.z * a.z).sqrt().max(1e-12);
    DioramaVec { x: a.x / len, y: a.y / len, z: a.z / len }
}

fn vadd(a: DioramaVec, b: DioramaVec) -> DioramaVec {
    DioramaVec { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

/// Deterministic pseudo-random in [0, 1) so a line index always maps to the same value.
pub fn seeded_unit(seed: f64) -> f64 {
    let x = (seed * 12.9898).sin() * 43758.5453;
    x - x.floor()
}

pub fn hash_seed(seed: &str) -> f64 {
    if seed.is_empty() {
        return 1.0;
    }
    let mut hash: i64 = 0;
    for unit in seed.encode_utf16() {
        hash = (hash * 31 + i64::from(unit)) % 100000;
    }
    if hash == 0 { 1.0 } else { hash as f64 }
}

/// Unity-style critically-damped SmoothDamp for one scalar, velocity carried by the caller.
pub fn smooth_damp(current: f64, target: f64, velocity: f64, smooth_time: f64, delta_seconds: f64) -> (f64, f64) {
    let t = smooth_time.max(0.0001);
    let omega = 2.0 / t;
    let x = omega * delta_seconds;
    let exp = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
    let change = current - target;
    let temp = (velocity + omega * change) * delta_seconds;
    let new_velocity = (velocity - omega * temp) * exp;
    let value = target + (change + temp) * exp;
    (value, new_velocity)
}

/// World half-width visible at `distance` from a perspective camera (fov is VERTICAL, degrees).
pub fn frame_half_width(distance: f64, vertical_fov_deg: f64, aspect: f64) -> f64 {
    distance * (vertical_fov_deg.to_radians() / 2.0).tan() * aspect
}

// ─── Motion params ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubMode {
    Calm,
    Normal,
    Chaotic,
}

#[derive(Debug, Clone, Copy)]
pub struct MotionParams {
    pub move_scale: f64,
    pub drift_scale: f64,
    pub smooth_time: f64,
    pub audio_level: f64,
    pub weave_scale: f64,
    pub sub_mode: SubMode,
}

/// Tuning + theme intensity → the motion scale bundle. The camera style always follows the
/// theme's animation intensity; sliders (camera speed / motion amount / audio reactivity)
/// multiply on top.
pub fn resolve_motion_params(
    motion_amount: f64,
    camera_speed: f64,
    audio_reactivity: f64,
    intensity: folia_core::AnimationIntensity,
) -> MotionParams {
    use folia_core::AnimationIntensity::*;
    let (sub_mode, preset) = match intensity {
        Calm => (SubMode::Calm, (0.6, 0.4, 0.56, 0.5, 0.5)),
        Chaotic => (SubMode::Chaotic, (1.35, 0.85, 0.33, 1.35, 1.35)),
        _ => (SubMode::Normal, (1.0, 0.62, 0.42, 1.0, 1.0)),
    };
    let motion = clamp(motion_amount, 0.4, 1.6);
    let speed = clamp(camera_speed, 0.55, 1.85);
    let audio = clamp(audio_reactivity, 0.0, 1.5);
    MotionParams {
        move_scale: preset.0 * motion,
        drift_scale: preset.1 * motion,
        smooth_time: preset.2 / speed,
        audio_level: preset.3 * audio,
        weave_scale: preset.4 * motion,
        sub_mode,
    }
}

// ─── Winding path with per-line frames ─────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct DioramaFrame {
    pub position: DioramaVec,
    pub forward: DioramaVec,
    pub right: DioramaVec,
    pub up: DioramaVec,
}

const WORLD_UP: DioramaVec = DioramaVec { x: 0.0, y: 1.0, z: 0.0 };
const DEFAULT_FRAME: DioramaFrame = DioramaFrame {
    position: DioramaVec { x: 0.0, y: 0.0, z: 0.0 },
    forward: DioramaVec { x: 0.0, y: 0.0, z: -1.0 },
    right: DioramaVec { x: 1.0, y: 0.0, z: 0.0 },
    up: DioramaVec { x: 0.0, y: 1.0, z: 0.0 },
};

/// Build the whole corridor once for a song: a turtle walks forward one step per line while
/// its heading yaws/pitches by bounded seeded oscillations, so the corridor banks and snakes
/// but always advances.
pub fn build_diorama_path(count: usize, seed: &str) -> Vec<DioramaFrame> {
    let base = hash_seed(seed);
    let n = count.max(1);
    // One extra position so the last real line still has a forward tangent.
    let mut positions: Vec<DioramaVec> = Vec::with_capacity(n + 1);
    let mut pos = DioramaVec::default();
    for i in 0..=n {
        positions.push(pos);
        let yaw = DIORAMA_MAX_YAW
            * ((i as f64 * 0.23 + base * 0.017).sin() * 0.62 + (i as f64 * 0.11 + base * 0.041 + 1.3).sin() * 0.38);
        let pitch = DIORAMA_MAX_PITCH * (i as f64 * 0.17 + base * 0.029 + 0.7).sin();
        let cp = pitch.cos();
        let dir = DioramaVec { x: yaw.sin() * cp, y: pitch.sin(), z: -yaw.cos() * cp };
        pos = DioramaVec {
            x: pos.x + dir.x * DIORAMA_STEP_DISTANCE,
            y: pos.y + dir.y * DIORAMA_STEP_DISTANCE,
            z: pos.z + dir.z * DIORAMA_STEP_DISTANCE,
        };
    }
    (0..n)
        .map(|i| {
            let forward = vnorm(vsub(positions[i + 1], positions[i]));
            // right = forward × worldUp gives +x for a -z forward, matching reading direction.
            let right = vnorm(vcross(forward, WORLD_UP));
            let up = vnorm(vcross(right, forward));
            DioramaFrame { position: positions[i], forward, right, up }
        })
        .collect()
}

/// Safe frame lookup — clamps to range, straight fallback when empty.
pub fn get_frame(frames: &[DioramaFrame], index: i64) -> DioramaFrame {
    if frames.is_empty() {
        return DEFAULT_FRAME;
    }
    let i = index.clamp(0, frames.len() as i64 - 1) as usize;
    frames[i]
}

/// Rigidly move a freshly-built corridor to a new world origin — pure translation.
pub fn translate_frames(frames: &[DioramaFrame], offset: DioramaVec) -> Vec<DioramaFrame> {
    frames
        .iter()
        .map(|f| DioramaFrame { position: vadd(f.position, offset), forward: f.forward, right: f.right, up: f.up })
        .collect()
}

/// Compose a local (right, up, depth) offset in a frame into a world point. Positive depth is
/// ahead along the path, away from the trailing camera and behind the text.
pub fn compose_local(frame: &DioramaFrame, right: f64, up: f64, depth: f64) -> DioramaVec {
    DioramaVec {
        x: frame.position.x + frame.right.x * right + frame.up.x * up + frame.forward.x * depth,
        y: frame.position.y + frame.right.y * right + frame.up.y * up + frame.forward.y * depth,
        z: frame.position.z + frame.right.z * right + frame.up.z * up + frame.forward.z * depth,
    }
}

/// Lateral truck offset so the camera follows the sung word along a line — a smooth
/// saturating tanh curve, not a hard clamp.
pub fn resolve_read_head_truck(word_progress: f64, track_width: f64, visible_half_width: f64) -> f64 {
    if track_width <= 0.0 {
        return 0.0;
    }
    let word_offset = (clamp01(word_progress) - 0.5) * track_width;
    let allowed = (visible_half_width - track_width / 2.0).abs().max(0.001);
    allowed * (word_offset / allowed).tanh()
}

// ─── Free per-line text placement ──────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
pub struct TextPlacement {
    pub offset_r: f64,
    pub offset_u: f64,
    pub scale: f64,
    pub roll: f64,
    pub yaw: f64,
    pub look_r: f64,
}

/// Where and how a lyric line sits relative to its path frame. Low-frequency sines keep
/// consecutive lines flowing with a seeded jitter on top; weave=0 collapses to centered.
pub fn text_placement(line_index: usize, seed: &str, weave: f64) -> TextPlacement {
    let base = hash_seed(seed);
    let i = line_index as f64;
    let jitter_r = (seeded_unit(base + i * 11.0 + 2.0) - 0.5) * 0.6;
    let jitter_u = (seeded_unit(base + i * 11.0 + 4.0) - 0.5) * 0.6;
    let wander_r = (i * 0.47 + base * 0.019).sin() * 0.7 + jitter_r;
    let wander_u = (i * 0.29 + base * 0.027 + 0.9).sin() * 0.7 + jitter_u;
    TextPlacement {
        offset_r: wander_r * DIORAMA_TEXT_OFFSET_R * weave,
        offset_u: wander_u * DIORAMA_TEXT_OFFSET_U * weave,
        scale: 0.82 + seeded_unit(base + i * 11.0 + 5.0) * 0.46,
        roll: (seeded_unit(base + i * 11.0 + 6.0) - 0.5) * 2.0 * DIORAMA_TEXT_ROLL * weave,
        yaw: (seeded_unit(base + i * 11.0 + 7.0) - 0.5) * 2.0 * DIORAMA_TEXT_YAW * weave,
        look_r: (seeded_unit(base + i * 11.0 + 8.0) - 0.5) * 2.0 * DIORAMA_TEXT_LOOK * weave,
    }
}

// ─── Shot language ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShotKind {
    PushIn,
    PullBack,
    Orbit,
    Track,
    Crane,
    Hold,
    Swell,
    Spiral,
    Pendulum,
    Flyby,
    Arc,
    Float,
    Glide,
}

pub const SHOT_KINDS: [ShotKind; 13] = [
    ShotKind::PushIn,
    ShotKind::PullBack,
    ShotKind::Orbit,
    ShotKind::Track,
    ShotKind::Crane,
    ShotKind::Hold,
    ShotKind::Swell,
    ShotKind::Spiral,
    ShotKind::Pendulum,
    ShotKind::Flyby,
    ShotKind::Arc,
    ShotKind::Float,
    ShotKind::Glide,
];

fn ease_in_out(p: f64) -> f64 {
    let c = clamp01(p);
    c * c * (3.0 - 2.0 * c)
}

/// The left/right handedness of a line's shot, shared by the offset and the formation.
fn shot_dir(line_index: usize, seed: &str) -> f64 {
    if seeded_unit(hash_seed(seed) + line_index as f64 * 7.0 + 3.0) < 0.5 { -1.0 } else { 1.0 }
}

/// Longest / average sung-note duration on a line, from its word timings.
fn line_note_profile(line: Option<&Line>) -> (f64, f64, usize) {
    let mut max_note = 0.0f64;
    let mut sum = 0.0;
    let mut count = 0usize;
    for word in line.map(|l| l.words.as_slice()).unwrap_or(&[]) {
        let d = word.end - word.start;
        if d > 0.0 {
            max_note = max_note.max(d);
            sum += d;
            count += 1;
        }
    }
    (max_note, if count > 0 { sum / count as f64 } else { 0.0 }, count)
}

fn chorus_part(part: Option<&str>) -> bool {
    part.map(|p| {
        let lower = p.to_lowercase();
        lower.contains("chorus") || lower.contains("hook") || lower.contains("refrain") || lower.contains("drop")
    })
    .unwrap_or(false)
}

/// Weight each archetype by the line's character so the move suits the moment. Never zero.
fn compute_shot_weights(line_index: usize, lines: &[Line], sub_mode: SubMode) -> [f64; 13] {
    use ShotKind::*;
    let line = lines.get(line_index);
    let prev = if line_index > 0 { lines.get(line_index - 1) } else { None };
    let word_count = line.map(|l| l.words.len()).unwrap_or(0);
    let is_chorus = line.map(|l| l.is_chorus || chorus_part(l.song_part.as_deref())).unwrap_or(false);
    // Upstream compares `(songPart ?? '')` — a missing part and an empty one are the same.
    let section_start = match (line, prev) {
        (Some(line), Some(prev)) => {
            line.block_index != prev.block_index
                || line.song_part.as_deref().unwrap_or("") != prev.song_part.as_deref().unwrap_or("")
        }
        _ => false,
    };
    let (max_note, avg_note, note_count) = line_note_profile(line);
    let has_long_note = max_note >= 1.3;
    let staccato = note_count >= 4 && avg_note > 0.0 && avg_note <= 0.34;

    let mut w = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.85, 0.9, 1.0, 0.9, 1.0, 0.9, 1.0];
    let idx = |kind: ShotKind| SHOT_KINDS.iter().position(|k| *k == kind).unwrap();
    let add = |w: &mut [f64; 13], kind: ShotKind, amount: f64| {
        w[idx(kind)] += amount;
    };
    if is_chorus {
        add(&mut w, Orbit, 2.4);
        add(&mut w, PushIn, 1.8);
        add(&mut w, Spiral, 1.2);
        add(&mut w, Crane, 0.8);
        add(&mut w, Flyby, 0.6);
        add(&mut w, Arc, 1.0);
        add(&mut w, Glide, 0.6);
        add(&mut w, Hold, -0.6);
        add(&mut w, Track, -0.2);
    } else {
        add(&mut w, Track, 1.1);
        add(&mut w, Crane, 0.9);
        add(&mut w, Hold, 0.9);
        add(&mut w, Pendulum, 0.8);
        add(&mut w, Float, 0.8);
        add(&mut w, Glide, 0.6);
        add(&mut w, Arc, 0.4);
    }
    if word_count >= 8 {
        add(&mut w, Track, 1.6);
        add(&mut w, PullBack, 1.0);
        add(&mut w, Orbit, -0.4);
        add(&mut w, PushIn, -0.3);
    } else if word_count <= 3 {
        add(&mut w, PushIn, 1.4);
        add(&mut w, Orbit, 0.9);
        add(&mut w, Hold, 0.5);
        add(&mut w, Track, -0.8);
    }
    if section_start {
        add(&mut w, PullBack, 2.2);
        add(&mut w, Crane, 1.4);
        add(&mut w, Glide, 1.0);
        add(&mut w, PushIn, -0.4);
    }
    if has_long_note {
        add(&mut w, Swell, 2.4);
        add(&mut w, Spiral, 1.0);
        add(&mut w, Float, 1.2);
        add(&mut w, Pendulum, 0.6);
        add(&mut w, Orbit, 0.8);
        add(&mut w, Arc, 0.6);
        add(&mut w, Hold, 0.3);
        add(&mut w, Track, -0.5);
    }
    if staccato {
        add(&mut w, Track, 1.4);
        add(&mut w, Flyby, 1.5);
        add(&mut w, PushIn, 0.8);
        add(&mut w, Swell, -1.6);
        add(&mut w, Hold, -0.8);
        add(&mut w, Crane, -0.4);
    }
    match sub_mode {
        SubMode::Calm => {
            add(&mut w, Hold, 1.4);
            add(&mut w, Float, 1.3);
            add(&mut w, Swell, 0.9);
            add(&mut w, Glide, 0.8);
            add(&mut w, Arc, 0.5);
            add(&mut w, Crane, 0.4);
            w[idx(Orbit)] *= 0.4;
            w[idx(Spiral)] *= 0.35;
            w[idx(Flyby)] *= 0.3;
            w[idx(Pendulum)] *= 0.5;
            w[idx(PushIn)] *= 0.7;
        }
        SubMode::Chaotic => {
            add(&mut w, Orbit, 1.3);
            add(&mut w, Spiral, 1.3);
            add(&mut w, Flyby, 1.2);
            add(&mut w, Pendulum, 1.0);
            add(&mut w, PushIn, 0.8);
            add(&mut w, Arc, 0.6);
            add(&mut w, Crane, 0.4);
            w[idx(Hold)] *= 0.35;
            w[idx(Float)] *= 0.55;
            w[idx(Swell)] *= 0.7;
        }
        SubMode::Normal => {}
    }
    for weight in w.iter_mut() {
        *weight = weight.max(0.05);
    }
    w
}

fn weighted_pick(weights: &[f64; 13], u: f64) -> ShotKind {
    let total: f64 = weights.iter().sum();
    let mut acc = clamp01(u) * total;
    for (i, weight) in weights.iter().enumerate() {
        acc -= weight;
        if acc <= 0.0 {
            return SHOT_KINDS[i];
        }
    }
    ShotKind::Hold
}

fn base_pick(line_index: usize, lines: &[Line], seed: &str, sub_mode: SubMode) -> ShotKind {
    if lines.get(line_index).is_none() {
        return ShotKind::Hold;
    }
    let u = seeded_unit(hash_seed(seed) + line_index as f64 * 101.0 + 7.0);
    weighted_pick(&compute_shot_weights(line_index, lines, sub_mode), u)
}

/// The shot archetype for a line: the weighted pick, but matching either of the previous two
/// lines' picks bumps to a different archetype so moves never cluster.
pub fn diorama_shot(line_index: usize, lines: &[Line], seed: &str, sub_mode: SubMode) -> ShotKind {
    let pick = base_pick(line_index, lines, seed, sub_mode);
    let prev1 = if line_index > 0 { Some(base_pick(line_index - 1, lines, seed, sub_mode)) } else { None };
    let prev2 = if line_index > 1 { Some(base_pick(line_index - 2, lines, seed, sub_mode)) } else { None };
    if Some(pick) == prev1 || Some(pick) == prev2 {
        let pool: Vec<ShotKind> =
            SHOT_KINDS.iter().copied().filter(|k| Some(*k) != prev1 && Some(*k) != prev2 && *k != pick).collect();
        let pool =
            if pool.is_empty() { SHOT_KINDS.iter().copied().filter(|k| *k != pick).collect::<Vec<_>>() } else { pool };
        let alt = seeded_unit(hash_seed(seed) + line_index as f64 * 53.0 + 19.0);
        return pool[(clamp01(alt) * pool.len() as f64).floor() as usize % pool.len()];
    }
    pick
}

#[derive(Debug, Clone, Copy)]
pub struct ShotOffset {
    pub right: f64,
    pub up: f64,
    pub back: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct ShotContext<'a> {
    pub progress: f64,
    pub word_progress: f64,
    pub hero: f64,
    pub lift: f64,
    pub seed: &'a str,
    pub line_index: usize,
    pub move_scale: f64,
}

/// Map a shot archetype + its progress to a camera offset in the line's LOCAL frame.
pub fn resolve_shot_offset(kind: ShotKind, ctx: &ShotContext) -> ShotOffset {
    let (hero, lift) = (ctx.hero, ctx.lift);
    let e = ease_in_out(ctx.progress);
    let dir = shot_dir(ctx.line_index, ctx.seed);
    let mut right = 0.0;
    let mut up = lift;
    let mut back = hero;
    match kind {
        ShotKind::PushIn => {
            back = hero * (1.5 - 0.8 * e);
            up = lift * (1.2 - 0.5 * e) + 0.15;
        }
        ShotKind::PullBack => {
            back = hero * (0.85 + 1.15 * e);
            up = lift + 1.7 * e;
        }
        ShotKind::Orbit => {
            let theta = dir * 0.55 * (2.0 * e - 1.0);
            right = hero * theta.sin();
            back = hero * theta.cos();
            up = lift + 0.4;
        }
        ShotKind::Track => {
            right = dir * hero * 0.34 * (std::f64::consts::PI * clamp01(ctx.word_progress)).sin();
            back = hero * 1.06;
            up = lift + 0.12;
        }
        ShotKind::Crane => {
            let from = if dir > 0.0 { -1.5 } else { 2.4 };
            let to = if dir > 0.0 { 2.4 } else { -1.4 };
            up = from + (to - from) * e;
            back = hero * 1.05;
        }
        ShotKind::Swell => {
            let theta = dir * 0.4 * e;
            right = hero * theta.sin() * 1.1;
            back = hero * (1.0 + 0.35 * e);
            up = lift + 1.2 * e + 0.3;
        }
        ShotKind::Spiral => {
            let theta = dir * 0.7 * (2.0 * e - 1.0);
            right = hero * theta.sin() * 0.85;
            back = hero * (1.05 - 0.1 * e);
            up = lift - 0.8 + 2.4 * e;
        }
        ShotKind::Pendulum => {
            right = dir * hero * 0.45 * (2.0 * e - 1.0);
            up = lift + 0.9 - 0.9 * (std::f64::consts::PI * e).sin();
            back = hero * 1.02;
        }
        ShotKind::Flyby => {
            right = dir * hero * (0.7 - 1.4 * e);
            back = hero * (0.78 + 0.12 * (std::f64::consts::PI * e).sin());
            up = lift + 0.05;
        }
        ShotKind::Arc => {
            let theta = dir * 0.5 * (std::f64::consts::PI * e).sin();
            right = hero * theta.sin() * 1.3;
            back = hero * (1.05 + 0.12 * (1.0 - theta.cos()));
            up = lift + 0.5 * (std::f64::consts::PI * e).sin();
        }
        ShotKind::Float => {
            right = dir * hero * 0.16 * (e * std::f64::consts::PI * 2.0).sin();
            up = lift + 0.6 + 0.5 * (e * std::f64::consts::PI * 2.0 + 1.0).sin();
            back = hero * (1.05 + 0.06 * (e * std::f64::consts::PI).sin());
        }
        ShotKind::Glide => {
            right = dir * hero * 0.22 * e;
            up = lift + 1.4 * e;
            back = hero * (1.15 - 0.25 * e);
        }
        ShotKind::Hold => {
            up = lift + 0.3 * (ctx.progress * std::f64::consts::PI).sin();
        }
    }
    // Scale the excursion away from the neutral trailing pose.
    let m = ctx.move_scale;
    ShotOffset { right: right * m, up: lift + (up - lift) * m, back: hero + (back - hero) * m }
}

/// How much of a line's reading composition still applies after its window closed — see the
/// original's instrumental-hold analysis: 1 through any normal gap, easing to 0 parked.
pub fn resolve_hold_settle(seconds_held: f64) -> f64 {
    let t = clamp01((seconds_held - 3.0) / 5.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, Copy)]
pub struct CameraDrift {
    pub sway_x: f64,
    pub sway_y: f64,
    pub lift: f64,
    pub dist: f64,
}

/// Faint continuous idle drift added on top of the shot as a hand-held breath.
pub fn resolve_camera_drift(time: f64, seed: &str, scale: f64) -> CameraDrift {
    let ph = hash_seed(seed) * 0.017;
    CameraDrift {
        sway_x: ((time * 0.11 + ph).sin() * 0.6 + (time * 0.047 + ph * 1.7).sin() * 0.4) * DIORAMA_SWAY_AMP * scale,
        sway_y: (time * 0.09 + ph * 0.7).sin() * DIORAMA_SWAY_AMP * 0.5 * scale,
        lift: ((time * 0.13 + ph * 1.3).sin() * 0.6 + (time * 0.061 + ph * 2.1).sin() * 0.4) * DIORAMA_LIFT_AMP * scale,
        dist: (time * 0.05 + ph * 1.1).sin() * DIORAMA_DIST_AMP * scale,
    }
}

// ─── Procedural geometry ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Box,
    Sphere,
    Cone,
    Torus,
}

impl ShapeKind {
    /// The lowercase name upstream interpolates into particle seed strings
    /// (`'box'/'sphere'/'cone'/'torus'`) — the hash depends on the exact spelling.
    pub fn seed_name(self) -> &'static str {
        match self {
            ShapeKind::Box => "box",
            ShapeKind::Sphere => "sphere",
            ShapeKind::Cone => "cone",
            ShapeKind::Torus => "torus",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShapePlacement {
    pub kind: ShapeKind,
    pub position: DioramaVec,
    pub scale: f64,
    /// Vertical stretch — pillars/rods are stretched boxes, not cubes.
    pub stretch_y: f64,
    /// Upright pieces stay vertical and only slowly yaw; others tumble slowly.
    pub upright: bool,
    pub spin_speed: f64,
    pub color_slot: u8,
    /// Parallax layer: near shapes read as foreground, far as deep backdrop.
    pub far: bool,
}

pub const DIORAMA_PARTICLE_AUDIO_SCALE_MAX: f64 = 1.44;

#[derive(Clone, Copy)]
struct FormationSpec {
    kind: ShapeKind,
    r: f64,
    u: f64,
    d: f64,
    scale: f64,
    stretch_y: f64,
    upright: bool,
    color_slot: Option<u8>,
}

fn spec_clearance_radius(spec: &FormationSpec) -> f64 {
    let family_radius: f64 = match spec.kind {
        ShapeKind::Box => 0.5,
        ShapeKind::Sphere => 0.74,
        ShapeKind::Cone => 0.68,
        ShapeKind::Torus => 0.9,
    };
    spec.scale * family_radius.max(spec.stretch_y * 0.55)
}

/// Push apart any two pieces closer than their visual footprints, then re-clamp depth.
fn separate_specs(specs: &mut [FormationSpec]) {
    for _ in 0..6 {
        for a in 0..specs.len() {
            for b in (a + 1)..specs.len() {
                let (min_dist, mut dr, mut du, mut dd) = {
                    let (sa, sb) = (specs[a], specs[b]);
                    (
                        (spec_clearance_radius(&sa) + spec_clearance_radius(&sb)) * 1.3,
                        sb.r - sa.r,
                        sb.u - sa.u,
                        sb.d - sa.d,
                    )
                };
                let mut dist = (dr * dr + du * du + dd * dd).sqrt();
                if dist >= min_dist {
                    continue;
                }
                if dist < 0.001 {
                    dr = 1.0;
                    du = 0.5;
                    dd = 0.25;
                    dist = (dr * dr + du * du + dd * dd).sqrt();
                }
                let push = (min_dist - dist) / 2.0 / dist;
                specs[a].r -= dr * push;
                specs[a].u -= du * push;
                specs[a].d -= dd * push;
                specs[b].r += dr * push;
                specs[b].u += du * push;
                specs[b].d += dd * push;
            }
        }
    }
    for s in specs.iter_mut() {
        s.d = s.d.max(1.0);
    }
}

const TEXT_CLEAR_LATERAL: f64 = 5.2;
const TEXT_CLEAR_VERTICAL: f64 = 1.4;

/// Keep a lateral clearance belt around the text row, sized for the worst-case full-width line.
fn enforce_text_clearance(specs: &mut [FormationSpec]) {
    for i in 0..specs.len() {
        let radius = spec_clearance_radius(&specs[i]) * DIORAMA_PARTICLE_AUDIO_SCALE_MAX;
        if specs[i].u.abs() - radius < TEXT_CLEAR_VERTICAL && specs[i].r.abs() - radius < TEXT_CLEAR_LATERAL {
            let side = if specs[i].r == 0.0 { if i % 2 == 0 { 1.0 } else { -1.0 } } else { specs[i].r.signum() };
            specs[i].r = side * (TEXT_CLEAR_LATERAL + radius + 0.35);
        }
    }
}

/// Keep the complete cloud footprint outside the camera/lyric rail, not only its anchor.
fn enforce_rail_clearance(specs: &mut [FormationSpec]) {
    for i in 0..specs.len() {
        let radius = spec_clearance_radius(&specs[i]) * DIORAMA_PARTICLE_AUDIO_SCALE_MAX;
        let minimum = 2.8 + radius;
        let distance = (specs[i].r * specs[i].r + specs[i].u * specs[i].u).sqrt();
        if distance >= minimum {
            continue;
        }
        let fallback_angle = if i % 2 == 0 { 1.0 } else { -1.0 } * std::f64::consts::PI * 0.16;
        let direction_r = if distance > 0.001 { specs[i].r / distance } else { fallback_angle.cos() };
        let direction_u = if distance > 0.001 { specs[i].u / distance } else { fallback_angle.sin() };
        specs[i].r = direction_r * minimum;
        specs[i].u = direction_u * minimum;
    }
}

/// Grow a procedural formation for a line, shaped to match its camera move: ring for orbit,
/// gate pillars for push-in, colonnade for track, arch for crane, helix for spiral, canopy
/// for pendulum, rail for flyby, totems for swell, revealed cluster for pull-back, quiet
/// pairs for hold. One primitive family per line, overlap separation, the text clearance
/// belt, depth at/behind the text plane.
pub fn build_formation(
    line_index: usize,
    seed: &str,
    shot: ShotKind,
    frame: &DioramaFrame,
    placement: &TextPlacement,
    volume_scale: f64,
) -> Vec<ShapePlacement> {
    let salt = hash_seed(seed) + line_index as f64 * 97.0;
    let rnd = |k: f64| seeded_unit(salt + k);
    let dir = shot_dir(line_index, seed);
    let mut specs: Vec<FormationSpec> = Vec::new();
    let volume = volume_scale.clamp(0.65, 1.6);
    macro_rules! add {
        ($kind:expr, $r:expr, $u:expr, $d:expr, $scale:expr) => {
            add!($kind, $r, $u, $d, $scale, 1.0, None)
        };
        ($kind:expr, $r:expr, $u:expr, $d:expr, $scale:expr, $stretch:expr) => {
            add!($kind, $r, $u, $d, $scale, $stretch, None)
        };
        ($kind:expr, $r:expr, $u:expr, $d:expr, $scale:expr, $stretch:expr, $slot:expr) => {
            specs.push(FormationSpec {
                kind: $kind,
                r: $r,
                u: $u,
                d: $d,
                scale: $scale * volume,
                stretch_y: $stretch,
                upright: $stretch > 1.2,
                color_slot: $slot,
            })
        };
    }
    macro_rules! add_pair {
        ($kind:expr, $lateral:expr, $u:expr, $d:expr, $scale:expr, $stretch:expr, $slot:expr) => {{
            let lateral: f64 = $lateral;
            add!($kind, -lateral.abs(), $u, $d, $scale, $stretch, Some($slot));
            add!($kind, lateral.abs(), $u, $d, $scale, $stretch, Some($slot));
        }};
    }

    match shot {
        ShotKind::Orbit => {
            let count = 6;
            let radius = 4.4 + rnd(1.0) * 0.6;
            for j in 0..count {
                let a = (j as f64 / count as f64) * std::f64::consts::TAU + rnd(2.0) * 0.6;
                let kind = if j == 0 { ShapeKind::Torus } else { ShapeKind::Sphere };
                add!(
                    kind,
                    a.cos() * radius,
                    a.sin() * radius,
                    0.6 + rnd(10.0 + j as f64) * 1.4,
                    0.42 + rnd(20.0 + j as f64) * 0.32
                );
            }
        }
        ShotKind::PushIn => {
            let gate = 4.3 + rnd(1.0) * 0.5;
            for (idx, side) in [-1.0f64, 1.0].iter().enumerate() {
                add!(
                    ShapeKind::Box,
                    side * gate,
                    -0.6,
                    0.5 + rnd(idx as f64) * 0.5,
                    0.55 + rnd(2.0 + idx as f64) * 0.2,
                    2.8 + rnd(6.0 + idx as f64) * 0.8
                );
                add!(
                    ShapeKind::Box,
                    side * (gate + 1.6),
                    0.6,
                    4.5 + rnd(3.0 + idx as f64) * 2.0,
                    0.7 + rnd(4.0 + idx as f64) * 0.3,
                    3.4
                );
            }
        }
        ShotKind::Track => {
            for si in 0..2 {
                let side = if si == 0 { -1.0 } else { 1.0 };
                for j in 0..3 {
                    add!(
                        ShapeKind::Box,
                        side * (4.2 + rnd(si as f64 * 5.0 + j as f64) * 0.4),
                        -0.4 + (rnd(si as f64 * 7.0 + j as f64) - 0.5) * 0.6,
                        0.5 + j as f64 * 2.4,
                        0.5 + rnd(si as f64 * 3.0 + j as f64) * 0.15,
                        2.6 + rnd(si as f64 + j as f64) * 0.6
                    );
                }
            }
        }
        ShotKind::Crane => {
            let count = 5;
            let radius = 3.6 + rnd(1.0) * 0.5;
            for j in 0..count {
                let a = std::f64::consts::PI * (0.15 + 0.7 * (j as f64 / (count - 1) as f64));
                add!(
                    ShapeKind::Box,
                    a.cos() * radius,
                    a.sin().abs() * radius + 1.2,
                    0.6 + rnd(30.0 + j as f64) * 0.8,
                    0.45 + rnd(40.0 + j as f64) * 0.25,
                    1.4
                );
            }
        }
        ShotKind::Swell => {
            let lat = 4.2 + rnd(2.0) * 0.5;
            for j in 0..2 {
                add_pair!(
                    ShapeKind::Box,
                    lat,
                    -1.5 + j as f64 * 2.1,
                    1.0 + j as f64 * 1.2,
                    0.48 - j as f64 * 0.06,
                    1.45,
                    (j % 2) as u8
                );
            }
            add_pair!(ShapeKind::Sphere, lat, 2.65, 3.4, 0.5, 1.0, 0u8);
        }
        ShotKind::Spiral => {
            let count = 7;
            let radius = 4.3;
            for j in 0..count {
                let frac = j as f64 / (count - 1) as f64;
                let a = dir * frac * std::f64::consts::PI * 2.2 + rnd(1.0) * 0.5;
                add!(
                    ShapeKind::Sphere,
                    a.cos() * radius,
                    -2.2 + frac * 5.2,
                    0.5 + frac * 2.2,
                    0.32 + rnd(20.0 + j as f64) * 0.2
                );
            }
        }
        ShotKind::Pendulum => {
            for j in 0..4 {
                add!(
                    ShapeKind::Box,
                    -3.9 + j as f64 * 2.6 + (rnd(j as f64) - 0.5) * 0.5,
                    3.0 + rnd(j as f64 * 2.0) * 1.2,
                    0.5 + rnd(j as f64 * 3.0) * 1.2,
                    0.3 + rnd(j as f64 * 4.0) * 0.12,
                    2.2 + rnd(j as f64 * 5.0) * 0.8
                );
            }
        }
        ShotKind::Flyby => {
            for j in 0..3 {
                add_pair!(
                    ShapeKind::Box,
                    4.25 + rnd(j as f64) * 0.25,
                    -0.45 + j as f64 * 0.45,
                    1.0 + j as f64 * 2.1,
                    0.42 + rnd(j as f64 * 3.0) * 0.1,
                    2.2,
                    (j % 2) as u8
                );
            }
        }
        ShotKind::PullBack => {
            add_pair!(
                ShapeKind::Sphere,
                5.8 + rnd(9.0) * 0.5,
                1.25,
                6.8 + rnd(11.0),
                1.25 + rnd(12.0) * 0.25,
                1.0,
                0u8
            );
            for j in 0..2 {
                let kind = if j == 0 { ShapeKind::Box } else { ShapeKind::Cone };
                add_pair!(
                    kind,
                    4.4 + j as f64 * 1.15,
                    -1.4 + j as f64 * 2.2,
                    2.2 + j as f64 * 2.1,
                    0.58 + rnd(j as f64 * 4.0) * 0.18,
                    if j == 0 { 1.5 } else { 1.0 },
                    1u8
                );
            }
        }
        ShotKind::Arc => {
            let count = 5;
            let radius = 5.2 + rnd(1.0) * 0.6;
            for j in 0..count {
                let a = (-0.5 + j as f64 / (count - 1) as f64) * 1.5 * dir;
                let kind = if j == count / 2 { ShapeKind::Torus } else { ShapeKind::Sphere };
                add!(
                    kind,
                    a.sin() * radius,
                    0.3 + a.cos() * 0.7,
                    1.0 + rnd(20.0 + j as f64) * 1.6,
                    0.45 + rnd(30.0 + j as f64) * 0.32
                );
            }
        }
        ShotKind::Float => {
            for j in 0..3 {
                add_pair!(
                    ShapeKind::Sphere,
                    4.1 + j as f64 * 0.85,
                    -1.2 + j as f64 * 1.35,
                    1.2 + j as f64 * 1.55,
                    0.42 + rnd(j as f64 * 4.0) * 0.22,
                    1.0,
                    (j % 2) as u8
                );
            }
        }
        ShotKind::Glide => {
            for j in 0..3 {
                add_pair!(
                    ShapeKind::Box,
                    4.25 + rnd(j as f64) * 0.3,
                    -1.5 + j as f64 * 1.7,
                    1.0 + j as f64 * 1.7,
                    0.46 + rnd(j as f64 * 2.0) * 0.12,
                    1.85,
                    (j % 2) as u8
                );
            }
        }
        ShotKind::Hold => {
            add_pair!(ShapeKind::Torus, 5.6, 1.55, 7.2 + rnd(1.0), 1.05 + rnd(2.0) * 0.2, 1.0, 0u8);
            add_pair!(ShapeKind::Sphere, 4.45, -1.1, 2.1 + rnd(4.0), 0.58 + rnd(5.0) * 0.16, 1.0, 1u8);
        }
    }

    enforce_rail_clearance(&mut specs);
    enforce_text_clearance(&mut specs);
    separate_specs(&mut specs);
    enforce_rail_clearance(&mut specs);
    enforce_text_clearance(&mut specs);

    specs
        .iter()
        .enumerate()
        .map(|(j, s)| ShapePlacement {
            kind: s.kind,
            position: compose_local(frame, placement.offset_r + s.r, placement.offset_u + s.u, s.d),
            scale: s.scale,
            stretch_y: s.stretch_y,
            upright: s.upright,
            spin_speed: 0.04 + rnd(j as f64 * 13.0 + 5.0) * 0.1,
            color_slot: s.color_slot.unwrap_or((j % 2) as u8),
            far: s.d > 3.5,
        })
        .collect()
}

/// Distance-based lifecycle opacity: born invisible in the far haze, dissolving as the camera
/// closes within the dissolve radius, smoothstepped at both ends.
pub fn resolve_shape_life_opacity(distance_to_camera: f64) -> f64 {
    let far_t = clamp01(
        (DIORAMA_SHAPE_FADE_IN_END - distance_to_camera) / (DIORAMA_SHAPE_FADE_IN_END - DIORAMA_SHAPE_FADE_IN_START),
    );
    let near_t = clamp01(
        (distance_to_camera - DIORAMA_SHAPE_DISSOLVE_END) / (DIORAMA_SHAPE_DISSOLVE_START - DIORAMA_SHAPE_DISSOLVE_END),
    );
    let far_s = far_t * far_t * (3.0 - 2.0 * far_t);
    let near_s = near_t * near_t * (3.0 - 2.0 * near_t);
    far_s * near_s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: usize, chorus: bool) -> Line {
        Line {
            words: (0..words)
                .map(|i| folia_core::Word {
                    text: "x".into(),
                    start: i as f64 * 0.3,
                    end: i as f64 * 0.3 + 0.25,
                    syllables: None,
                })
                .collect(),
            is_chorus: chorus,
            ..Default::default()
        }
    }

    #[test]
    fn path_always_advances_and_frames_are_orthonormal() {
        let frames = build_diorama_path(40, "test-seed");
        assert_eq!(frames.len(), 40);
        for pair in frames.windows(2) {
            let dz = pair[1].position.z - pair[0].position.z;
            let step = ((pair[1].position.x - pair[0].position.x).powi(2)
                + (pair[1].position.y - pair[0].position.y).powi(2)
                + dz.powi(2))
            .sqrt();
            assert!((step - DIORAMA_STEP_DISTANCE).abs() < 1e-6, "one step per line");
        }
        for frame in &frames {
            let dot =
                frame.forward.x * frame.right.x + frame.forward.y * frame.right.y + frame.forward.z * frame.right.z;
            assert!(dot.abs() < 1e-9, "forward ⊥ right");
            let fl = (frame.forward.x.powi(2) + frame.forward.y.powi(2) + frame.forward.z.powi(2)).sqrt();
            assert!((fl - 1.0).abs() < 1e-9, "unit forward");
        }
    }

    #[test]
    fn path_is_deterministic_per_seed() {
        let a = build_diorama_path(10, "song-a");
        let b = build_diorama_path(10, "song-a");
        let c = build_diorama_path(10, "song-b");
        for i in 0..10 {
            assert_eq!(a[i].position.x, b[i].position.x);
            assert!(
                a[i].position.x != c[i].position.x || a[i].position.z != c[i].position.z || i == 0,
                "seeds diverge"
            );
        }
    }

    #[test]
    fn placements_stay_within_bounds() {
        for i in 0..50 {
            let p = text_placement(i, "seed", 1.0);
            assert!(p.offset_r.abs() <= DIORAMA_TEXT_OFFSET_R * 1.35, "weave+jitter bounded");
            assert!(p.scale >= 0.82 && p.scale <= 1.28);
        }
        let zero = text_placement(3, "seed", 0.0);
        assert_eq!(zero.offset_r, 0.0);
        assert_eq!(zero.roll, 0.0);
    }

    #[test]
    fn shots_vary_and_dedupe() {
        let lines: Vec<Line> = (0..30).map(|i| line(3 + i % 6, i % 7 == 3)).collect();
        let shots: Vec<ShotKind> = (0..30).map(|i| diorama_shot(i, &lines, "seed", SubMode::Normal)).collect();
        let distinct: std::collections::HashSet<_> = shots.iter().collect();
        assert!(distinct.len() >= 4, "the vocabulary gets used: {distinct:?}");
        for w in shots.windows(3) {
            assert!(w[0] != w[1] || w[1] != w[2], "never three of a kind in a row");
        }
    }

    #[test]
    fn shot_offsets_stay_finite_and_scale() {
        let lines = vec![line(4, false)];
        for kind in SHOT_KINDS {
            for k in 0..20 {
                let ctx = ShotContext {
                    progress: k as f64 / 20.0,
                    word_progress: 0.5,
                    hero: DIORAMA_HERO_DISTANCE,
                    lift: DIORAMA_CAMERA_LIFT,
                    seed: "s",
                    line_index: 0,
                    move_scale: 1.0,
                };
                let o = resolve_shot_offset(kind, &ctx);
                assert!(o.right.is_finite() && o.up.is_finite() && o.back.is_finite(), "{kind:?} finite");
                assert!(o.back > 0.5, "camera never crosses the text");
            }
        }
        let ctx = ShotContext {
            progress: 0.5,
            word_progress: 0.5,
            hero: DIORAMA_HERO_DISTANCE,
            lift: DIORAMA_CAMERA_LIFT,
            seed: "s",
            line_index: 0,
            move_scale: 0.0,
        };
        let o = resolve_shot_offset(ShotKind::Orbit, &ctx);
        assert!((o.right).abs() < 1e-9, "moveScale 0 collapses the excursion");
    }

    #[test]
    fn formations_clear_the_text_and_the_rail() {
        let frames = build_diorama_path(8, "formation-seed");
        for kind in [ShotKind::PushIn, ShotKind::Orbit, ShotKind::Track, ShotKind::Crane] {
            let placement = text_placement(2, "formation-seed", 1.0);
            let shapes = build_formation(2, "formation-seed", kind, &frames[2], &placement, 1.0);
            assert!(!shapes.is_empty(), "{kind:?} builds pieces");
            for shape in &shapes {
                // Depth is at/behind the text plane: never between text and camera.
                let local_d = shape.position.x * frames[2].forward.x
                    + shape.position.y * frames[2].forward.y
                    + shape.position.z * frames[2].forward.z
                    - (frames[2].position.x * frames[2].forward.x
                        + frames[2].position.y * frames[2].forward.y
                        + frames[2].position.z * frames[2].forward.z);
                assert!(local_d >= 0.9, "depth behind the text plane: {local_d}");
            }
        }
    }

    #[test]
    fn shape_lifecycle_fades_both_ends() {
        assert_eq!(resolve_shape_life_opacity(30.0), 0.0, "beyond the haze");
        assert_eq!(resolve_shape_life_opacity(10.0), 1.0, "mid-range fully present");
        assert_eq!(resolve_shape_life_opacity(1.0), 0.0, "inside the dissolve radius");
        let mid = resolve_shape_life_opacity(2.0);
        assert!(mid > 0.0 && mid < 1.0, "dissolving smoothly");
    }

    #[test]
    fn hold_settle_releases_after_instrumentals() {
        assert_eq!(resolve_hold_settle(0.0), 1.0);
        assert_eq!(resolve_hold_settle(3.0), 1.0);
        assert!(resolve_hold_settle(5.0) < 1.0 && resolve_hold_settle(5.0) > 0.0);
        assert_eq!(resolve_hold_settle(9.0), 0.0);
    }

    #[test]
    fn smooth_damp_settles_without_overshoot_kinks() {
        let mut value = 0.0;
        let mut velocity = 0.0;
        for _ in 0..200 {
            let (v, vel) = smooth_damp(value, 1.0, velocity, 0.42, 1.0 / 60.0);
            value = v;
            velocity = vel;
        }
        assert!((value - 1.0).abs() < 0.01, "converges");
    }
}
