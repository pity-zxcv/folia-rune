// Port of CameraRig.tsx + dioramaTransition.ts — the per-frame camera controller. Unlike the
// pure pose math in camera_path, the rig carries velocity state: SmoothDamp follow of the
// read-head, the cinematic transition flight flavouring that follow, the reading-alignment
// blend (回正) with per-shot ceilings, and the decoupled orientation pipeline — a composed
// TARGET quaternion that may kink, chased by a low-pass follower so twitching is structurally
// impossible. Seeks snap; everything else flows.

use super::camera_path::{
    DIORAMA_CAMERA_LIFT, DIORAMA_HERO_DISTANCE, DIORAMA_SAFE_FRAME_FRACTION, DIORAMA_SNAP_DISTANCE, DioramaFrame,
    DioramaVec, MotionParams, ShotContext, ShotKind, frame_half_width, hash_seed, resolve_camera_drift,
    resolve_hold_settle, resolve_read_head_truck, resolve_shot_offset, seeded_unit, smooth_damp,
};
use super::units::{Quat, frame_quaternion, quat_rotate};

// ─── Transition constants (dioramaTransition.ts) ───────────────────────────

pub const TRANSITION_DURATION: f64 = 3.2;
/// World distance the incoming corridor spawns from the outgoing one — beyond the fog far
/// plane, so the new scene begins fully fogged and only reveals as the camera closes in.
pub const TRANSITION_DISTANCE: f64 = 46.0;
pub const TRANSITION_BANK: f64 = 0.14;
pub const TRANSITION_AIM_SWEEP: f64 = 0.14;

/// Unit perpendicular to the flight direction in the horizontal plane — the axis the arc bows
/// along and the aim sweeps toward.
pub fn flight_perp(from: DioramaVec, to: DioramaVec) -> DioramaVec {
    let perp = DioramaVec { x: to.z - from.z, y: 0.0, z: -(to.x - from.x) };
    let l = (perp.x * perp.x + perp.y * perp.y + perp.z * perp.z).sqrt();
    if l < 1e-3 {
        DioramaVec { x: 1.0, y: 0.0, z: 0.0 }
    } else {
        DioramaVec { x: perp.x / l, y: perp.y / l, z: perp.z / l }
    }
}

/// Which side the arc bows / aim sweeps / camera banks — seeded per transition.
pub fn flight_side(seed: &str, epoch: u32) -> f64 {
    if seeded_unit(hash_seed(seed) + epoch as f64 * 17.0) < 0.5 { -1.0 } else { 1.0 }
}

/// The incoming corridor's spawn offset: TRANSITION_DISTANCE away, upward-biased.
pub fn pick_transition_offset(seed: &str, epoch: u32) -> DioramaVec {
    let base = hash_seed(seed) + epoch as f64 * 131.0;
    let azimuth = seeded_unit(base + 1.0) * std::f64::consts::TAU;
    let elevation = (seeded_unit(base + 2.0) - 0.35) * 1.3;
    let ce = elevation.cos();
    let dir = DioramaVec { x: azimuth.sin() * ce, y: elevation.sin(), z: -(azimuth.cos() * ce).abs() - 0.35 };
    let len = (dir.x * dir.x + dir.y * dir.y + dir.z * dir.z).sqrt().max(1e-9);
    DioramaVec {
        x: dir.x / len * TRANSITION_DISTANCE,
        y: dir.y / len * TRANSITION_DISTANCE,
        z: dir.z / len * TRANSITION_DISTANCE,
    }
}

/// Smootherstep — zero velocity at both ends.
pub fn transition_ease(t: f64) -> f64 {
    let c = t.clamp(0.0, 1.0);
    c * c * c * (c * (c * 6.0 - 15.0) + 10.0)
}

// ─── Reading alignment constants ───────────────────────────────────────────

fn align_shot_ceiling(kind: ShotKind) -> f64 {
    match kind {
        ShotKind::Hold => 0.9,
        ShotKind::PushIn => 0.85,
        ShotKind::Track => 0.85,
        ShotKind::Swell => 0.8,
        ShotKind::Float => 0.78,
        ShotKind::Glide => 0.72,
        ShotKind::Crane => 0.7,
        ShotKind::PullBack => 0.7,
        ShotKind::Arc => 0.62,
        ShotKind::Pendulum => 0.6,
        ShotKind::Orbit => 0.55,
        ShotKind::Spiral => 0.5,
        ShotKind::Flyby => 0.5,
    }
}

const ALIGN_LEAD_IN: f64 = 0.6;
const ALIGN_SETTLE: f64 = 0.35;
const ALIGN_RELEASE: f64 = 1.0;
const ALIGN_RATE: f64 = 1.2;
const ALIGN_TURN_RATE: f64 = 2.6;
/// Keep-in-frame guarantee: the read-head never leaves this fraction of the half-FOV cone.
const FRAME_KEEP_FRACTION: f64 = 0.7;
const ORIENT_FOLLOW_RATE: f64 = 4.2;
const FLIGHT_SMOOTH_TIME: f64 = 1.1;
const FLIGHT_ARC_FRAC: f64 = 0.16;

fn smoothstep01(t: f64) -> f64 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

// ─── Quaternion helpers beyond the units module ────────────────────────────

fn quat_slerp(a: Quat, b: Quat, t: f64) -> Quat {
    let mut cos_half = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let mut b = b;
    if cos_half < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        cos_half = -cos_half;
    }
    if cos_half >= 1.0 {
        return a;
    }
    let t = t.clamp(0.0, 1.0);
    if cos_half > 0.9995 {
        // Linear for small angles, then normalise.
        let out =
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t];
        return quat_normalize(out);
    }
    let half = cos_half.acos();
    let sin_half = half.sin();
    let ra = ((1.0 - t) * half).sin() / sin_half;
    let rb = (t * half).sin() / sin_half;
    [a[0] * ra + b[0] * rb, a[1] * ra + b[1] * rb, a[2] * ra + b[2] * rb, a[3] * ra + b[3] * rb]
}

fn quat_normalize(q: Quat) -> Quat {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-12);
    [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
}

/// The look-at quaternion: camera at `eye` looking at `target`, world-up level (no roll).
/// Matches three.js Matrix4.lookAt + setFromRotationMatrix on a z-forward camera basis.
pub fn look_at_quaternion(eye: DioramaVec, target: DioramaVec) -> Quat {
    let mut z = DioramaVec { x: eye.x - target.x, y: eye.y - target.y, z: eye.z - target.z };
    let len = (z.x * z.x + z.y * z.y + z.z * z.z).sqrt().max(1e-12);
    z = DioramaVec { x: z.x / len, y: z.y / len, z: z.z / len };
    // x = up × z
    let up = DioramaVec { x: 0.0, y: 1.0, z: 0.0 };
    let mut x = DioramaVec { x: up.y * z.z - up.z * z.y, y: up.z * z.x - up.x * z.z, z: up.x * z.y - up.y * z.x };
    let xlen = (x.x * x.x + x.y * x.y + x.z * x.z).sqrt();
    if xlen < 1e-9 {
        // Looking straight up/down: fall back to a level reference.
        x = DioramaVec { x: 1.0, y: 0.0, z: 0.0 };
    } else {
        x = DioramaVec { x: x.x / xlen, y: x.y / xlen, z: x.z / xlen };
    }
    // y = z × x
    let y = DioramaVec { x: z.y * x.z - z.z * x.y, y: z.z * x.x - z.x * x.z, z: z.x * x.y - z.y * x.x };
    super::units::quat_from_basis_pub([x.x, x.y, x.z], [y.x, y.y, y.z], [z.x, z.y, z.z])
}

// ─── The rig ───────────────────────────────────────────────────────────────

/// One frame's resolved inputs for the rig — everything it needs that the caller derives from
/// the sequencer and the playback clock.
pub struct RigFrame {
    pub frame: DioramaFrame,
    pub local_index: usize,
    pub seed: String,
    pub shot: ShotKind,
    /// Text placement offsets for the line.
    pub offset_r: f64,
    pub offset_u: f64,
    pub look_r: f64,
    pub roll: f64,
    pub yaw: f64,
    /// Time progress through the line 0..1 and the sung-grapheme reveal fraction.
    pub progress: f64,
    pub word_progress: f64,
    /// The line's measured world width (written by the scene's layout pass).
    pub line_width: f64,
    /// Line timing for the alignment ramps; None holds the camera free (instrumental).
    pub line_window: Option<(f64, f64)>,
    pub rtl: bool,
}

/// The camera's output pose for one frame.
#[derive(Debug, Clone, Copy)]
pub struct CameraPose {
    pub position: DioramaVec,
    pub orientation: Quat,
    /// The look target after damping — the scene reads it for the keep-in-frame math.
    pub look: DioramaVec,
}

pub struct CameraRig {
    pos: DioramaVec,
    pos_vel: DioramaVec,
    look: DioramaVec,
    look_vel: DioramaVec,
    align: f64,
    align_quat: Quat,
    align_init: bool,
    orient: Quat,
    orient_init: bool,
    // Transition flight state.
    flying: bool,
    flight_epoch: u32,
    flight_start: f64,
    flight_perp: DioramaVec,
    flight_side: f64,
    flight_len: f64,
}

impl CameraRig {
    pub fn new() -> Self {
        CameraRig {
            pos: DioramaVec { x: 0.0, y: 0.6, z: 9.0 },
            pos_vel: DioramaVec::default(),
            look: DioramaVec { x: 0.0, y: 0.0, z: -10.0 },
            look_vel: DioramaVec::default(),
            align: 0.0,
            align_quat: [0.0, 0.0, 0.0, 1.0],
            align_init: false,
            orient: [0.0, 0.0, 0.0, 1.0],
            orient_init: false,
            flying: false,
            flight_epoch: 0,
            flight_start: 0.0,
            flight_perp: DioramaVec { x: 1.0, y: 0.0, z: 0.0 },
            flight_side: 1.0,
            flight_len: 1.0,
        }
    }

    /// One frame. `now` is the playback clock, `elapsed` the wall clock (the flight arc is a
    /// real-time gesture), `delta` the frame seconds. `transition_epoch` bumps on each song
    /// change; 0 means none.
    pub fn update(
        &mut self,
        now: f64,
        elapsed: f64,
        delta: f64,
        input: &RigFrame,
        motion: &MotionParams,
        fov_deg: f64,
        aspect: f64,
        transition_epoch: u32,
    ) -> CameraPose {
        let frame = &input.frame;
        let (r, u, f) = (frame.right, frame.up, frame.forward);
        let visible_half = frame_half_width(DIORAMA_HERO_DISTANCE, fov_deg, aspect) * DIORAMA_SAFE_FRAME_FRACTION;

        // A shot held far past its line releases its composition (instrumental settle).
        let settle = input.line_window.map(|(_, end)| resolve_hold_settle(now - end)).unwrap_or(1.0);

        // Read-head: the line's text position plus the sung-word truck.
        let word_progress = if input.rtl { 1.0 - input.word_progress } else { input.word_progress };
        let truck = resolve_read_head_truck(word_progress, input.line_width, visible_half) * settle;
        let head_r = input.offset_r + truck;
        let head_u = input.offset_u;
        let base = DioramaVec {
            x: frame.position.x + r.x * head_r + u.x * head_u,
            y: frame.position.y + r.y * head_r + u.y * head_u,
            z: frame.position.z + r.z * head_r + u.z * head_u,
        };

        // Shot offset + idle drift composed into the world pose.
        let shot = resolve_shot_offset(
            input.shot,
            &ShotContext {
                progress: input.progress,
                word_progress: input.word_progress,
                hero: DIORAMA_HERO_DISTANCE,
                lift: DIORAMA_CAMERA_LIFT,
                seed: &input.seed,
                line_index: input.local_index,
                move_scale: motion.move_scale * settle,
            },
        );
        let drift = resolve_camera_drift(now, &input.seed, motion.drift_scale);
        let off_right = shot.right + drift.sway_x;
        let off_up = shot.up + drift.sway_y + drift.lift;
        let off_back = shot.back + drift.dist;
        let pose = DioramaVec {
            x: base.x + r.x * off_right + u.x * off_up - f.x * off_back,
            y: base.y + r.y * off_right + u.y * off_up - f.y * off_back,
            z: base.z + r.z * off_right + u.z * off_up - f.z * off_back,
        };

        // ── Transition flight: flavouring the normal follow, never replacing it ──
        if transition_epoch != self.flight_epoch && transition_epoch > 0 {
            self.flight_epoch = transition_epoch;
            self.flying = true;
            self.flight_start = elapsed;
            self.flight_perp = flight_perp(self.pos, pose);
            self.flight_side = flight_side(&input.seed, transition_epoch);
            let d = DioramaVec { x: pose.x - self.pos.x, y: pose.y - self.pos.y, z: pose.z - self.pos.z };
            self.flight_len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1e-9);
        }
        let mut flying = false;
        let mut te = 1.0;
        if self.flying {
            te = (elapsed - self.flight_start) / TRANSITION_DURATION;
            if te >= 1.0 {
                self.flying = false;
            } else {
                flying = true;
            }
        }
        let follow_smooth = if flying {
            FLIGHT_SMOOTH_TIME + (motion.smooth_time - FLIGHT_SMOOTH_TIME) * transition_ease(te)
        } else {
            motion.smooth_time
        };
        // sin² is zero in value AND velocity at both ends — the arc releases without a kick.
        let sway_env = if flying { (std::f64::consts::PI * te).sin().powi(2) } else { 0.0 };
        let arc_mag = sway_env * self.flight_len * FLIGHT_ARC_FRAC;
        let sweep_mag = sway_env * self.flight_len * TRANSITION_AIM_SWEEP * self.flight_side;
        let bank = sway_env * TRANSITION_BANK * self.flight_side;

        // SmoothDamp toward the pose; snap only on a real seek while not flying.
        let pos_gap =
            ((pose.x - self.pos.x).powi(2) + (pose.y - self.pos.y).powi(2) + (pose.z - self.pos.z).powi(2)).sqrt();
        let snapped = !flying && pos_gap > DIORAMA_SNAP_DISTANCE;
        if snapped {
            self.pos = pose;
            self.pos_vel = DioramaVec::default();
        } else {
            let (sx, vx) = smooth_damp(self.pos.x, pose.x, self.pos_vel.x, follow_smooth, delta);
            let (sy, vy) = smooth_damp(self.pos.y, pose.y, self.pos_vel.y, follow_smooth, delta);
            let (sz, vz) = smooth_damp(self.pos.z, pose.z, self.pos_vel.z, follow_smooth, delta);
            self.pos = DioramaVec { x: sx, y: sy, z: sz };
            self.pos_vel = DioramaVec { x: vx, y: vy, z: vz };
        }
        // The bowed arc is a decaying visual offset ON TOP of the damped follow — never stored.
        let cam_pos = DioramaVec {
            x: self.pos.x + self.flight_perp.x * arc_mag,
            y: self.pos.y + self.flight_perp.y * arc_mag + arc_mag * 0.5,
            z: self.pos.z + self.flight_perp.z * arc_mag,
        };

        // Aim beside the read-head by the compositional look offset; sweeps mid-flight.
        let look_off = input.look_r * settle;
        let look_target = DioramaVec {
            x: base.x + r.x * look_off + self.flight_perp.x * sweep_mag,
            y: base.y + r.y * look_off + self.flight_perp.y * sweep_mag,
            z: base.z + r.z * look_off + self.flight_perp.z * sweep_mag,
        };
        let look_gap = ((look_target.x - self.look.x).powi(2)
            + (look_target.y - self.look.y).powi(2)
            + (look_target.z - self.look.z).powi(2))
        .sqrt();
        if !flying && look_gap > DIORAMA_SNAP_DISTANCE {
            self.look = look_target;
            self.look_vel = DioramaVec::default();
        } else {
            let (lx, lvx) = smooth_damp(self.look.x, look_target.x, self.look_vel.x, follow_smooth, delta);
            let (ly, lvy) = smooth_damp(self.look.y, look_target.y, self.look_vel.y, follow_smooth, delta);
            let (lz, lvz) = smooth_damp(self.look.z, look_target.z, self.look_vel.z, follow_smooth, delta);
            self.look = DioramaVec { x: lx, y: ly, z: lz };
            self.look_vel = DioramaVec { x: lvx, y: lvy, z: lvz };
        }

        // Pure aim orientation (level horizon), then the alignment blend on top.
        let look_quat = look_at_quaternion(cam_pos, self.look);

        // The alignment target: the text plane's own orientation (basis + yaw/roll).
        let align_target = frame_quaternion(frame, input.roll, input.yaw);
        if snapped || !self.align_init {
            self.align_quat = align_target;
            self.align_init = true;
        } else {
            self.align_quat = quat_slerp(self.align_quat, align_target, 1.0 - (-ALIGN_TURN_RATE * delta).exp());
        }

        // Continuous reading-need × the shot's ceiling.
        let mut read_target = 0.0;
        if let Some((start, render_end)) = input.line_window {
            let ramp_in = smoothstep01((now - (start - ALIGN_LEAD_IN)) / (ALIGN_LEAD_IN + ALIGN_SETTLE));
            let ramp_out = 1.0 - smoothstep01((now - render_end) / ALIGN_RELEASE);
            read_target = ramp_in.min(ramp_out) * align_shot_ceiling(input.shot);
        }
        self.align += (read_target - self.align) * (1.0 - (-ALIGN_RATE * delta).exp());

        // Target composition (allowed to kink): aim blended toward the text plane.
        let mut target = quat_slerp(look_quat, self.align_quat, self.align.clamp(0.0, 1.0));

        // Keep-in-frame on the TARGET: pull back toward the pure aim if alignment would carry
        // the read-head out of the safe cone.
        let view_dir = {
            let d = DioramaVec { x: self.look.x - cam_pos.x, y: self.look.y - cam_pos.y, z: self.look.z - cam_pos.z };
            let len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1e-12);
            [d.x / len, d.y / len, d.z / len]
        };
        let cam_forward = quat_rotate(target, [0.0, 0.0, -1.0]);
        let cos_angle = (cam_forward[0] * view_dir[0] + cam_forward[1] * view_dir[1] + cam_forward[2] * view_dir[2])
            .clamp(-1.0, 1.0);
        let off_axis = cos_angle.acos();
        let half_v = fov_deg.to_radians() / 2.0;
        let half_h = (half_v.tan() * aspect).atan();
        let max_off_axis = half_v.min(half_h) * FRAME_KEEP_FRACTION;
        if off_axis > max_off_axis && off_axis > 1e-9 {
            target = quat_slerp(target, look_quat, 1.0 - max_off_axis / off_axis);
        }

        // The orientation FOLLOWER — the only output writer. Upstream kinks become smooth turns.
        if snapped || !self.orient_init {
            self.orient = target;
            self.orient_init = true;
        } else {
            self.orient = quat_normalize(quat_slerp(self.orient, target, 1.0 - (-ORIENT_FOLLOW_RATE * delta).exp()));
        }
        // The bank is visual-only, on top of the follower — a roll about the view axis.
        let mut orientation = self.orient;
        if bank != 0.0 {
            orientation = quat_multiply_roll(orientation, bank);
        }
        CameraPose { position: cam_pos, orientation, look: self.look }
    }
}

impl Default for CameraRig {
    fn default() -> Self {
        Self::new()
    }
}

/// Post-multiply a roll about the local z axis (three.js rotateZ).
fn quat_multiply_roll(q: Quat, angle: f64) -> Quat {
    let half = angle / 2.0;
    let roll = [0.0, 0.0, half.sin(), half.cos()];
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let (bx, by, bz, bw) = (roll[0], roll[1], roll[2], roll[3]);
    [
        qx * bw + qw * bx + qy * bz - qz * by,
        qy * bw + qw * by + qz * bx - qx * bz,
        qz * bw + qw * bz + qx * by - qy * bx,
        qw * bw - qx * bx - qy * by - qz * bz,
    ]
}

/// Grapheme-reveal fraction of a line at `now`, interpolating within the active grapheme —
/// mirrors the on-text highlight exactly so the camera tracks what the reader sees.
pub fn resolve_word_progress(line_start: f64, render_end: f64, timeline: &[(usize, f64, f64)], now: f64) -> f64 {
    if timeline.is_empty() {
        return 0.0;
    }
    if now >= render_end {
        return 1.0;
    }
    if now <= line_start {
        return 0.0;
    }
    let mut revealed = 0.0f64;
    for (i, timing) in timeline.iter().enumerate() {
        if now >= timing.2 {
            revealed = (i + 1) as f64;
        } else if now >= timing.1 {
            let span = (timing.2 - timing.1).max(0.001);
            revealed = i as f64 + ((now - timing.1) / span).clamp(0.0, 1.0);
            break;
        } else {
            break;
        }
    }
    revealed / timeline.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::diorama::camera_path::{SubMode, build_diorama_path, diorama_shot};
    use folia_core::Line;

    fn rig_input(frame: DioramaFrame, seed: &str) -> RigFrame {
        RigFrame {
            frame,
            local_index: 0,
            seed: seed.to_string(),
            shot: ShotKind::Hold,
            offset_r: 0.0,
            offset_u: 0.0,
            look_r: 0.0,
            roll: 0.0,
            yaw: 0.0,
            progress: 0.5,
            word_progress: 0.5,
            line_width: 4.0,
            line_window: Some((1.0, 4.0)),
            rtl: false,
        }
    }

    fn motion() -> MotionParams {
        MotionParams {
            move_scale: 1.0,
            drift_scale: 0.62,
            smooth_time: 0.42,
            audio_level: 1.0,
            weave_scale: 1.0,
            sub_mode: SubMode::Normal,
        }
    }

    #[test]
    fn rig_converges_on_the_trailing_pose() {
        let frames = build_diorama_path(6, "rig-test");
        let mut rig = CameraRig::new();
        let input = rig_input(frames[1], "rig-test");
        let motion = motion();
        let mut pose = rig.update(2.0, 0.0, 1.0 / 60.0, &input, &motion, 55.0, 1.6, 0);
        for k in 1..600 {
            pose = rig.update(2.0, k as f64 / 60.0, 1.0 / 60.0, &input, &motion, 55.0, 1.6, 0);
        }
        // The camera settles behind the read-head, roughly the hero distance away.
        let gap = ((pose.position.x - input.frame.position.x).powi(2)
            + (pose.position.y - input.frame.position.y).powi(2)
            + (pose.position.z - input.frame.position.z).powi(2))
        .sqrt();
        assert!(gap > 2.0 && gap < 12.0, "trailing at hero scale: {gap}");
        // Orientation is a unit quaternion.
        let len = pose.orientation.iter().map(|c| c * c).sum::<f64>().sqrt();
        assert!((len - 1.0).abs() < 1e-6, "unit quaternion");
    }

    #[test]
    fn seek_snaps_instead_of_flying() {
        let frames = build_diorama_path(30, "rig-seek");
        let mut rig = CameraRig::new();
        let motion = motion();
        let input_a = rig_input(frames[1], "rig-seek");
        rig.update(2.0, 0.0, 1.0 / 60.0, &input_a, &motion, 55.0, 1.6, 0);
        // Jump 20 lines down the corridor — past the snap distance.
        let input_b = rig_input(frames[25], "rig-seek");
        let pose = rig.update(80.0, 0.5, 1.0 / 60.0, &input_b, &motion, 55.0, 1.6, 0);
        let expected_gap = ((pose.position.x - input_b.frame.position.x).powi(2)
            + (pose.position.z - input_b.frame.position.z).powi(2))
        .sqrt();
        assert!(expected_gap < 12.0, "snapped near the new line immediately: {expected_gap}");
    }

    #[test]
    fn transition_flight_does_not_snap() {
        let frames = build_diorama_path(10, "rig-flight");
        let mut rig = CameraRig::new();
        let motion = motion();
        let input = rig_input(frames[1], "rig-flight");
        rig.update(2.0, 0.0, 1.0 / 60.0, &input, &motion, 55.0, 1.6, 0);
        // A far target appearing WITH an epoch bump flies instead of snapping.
        let far_frame = DioramaFrame { position: DioramaVec { x: 46.0, y: 10.0, z: -46.0 }, ..frames[3] };
        let input_far = rig_input(far_frame, "rig-flight");
        let pose = rig.update(2.5, 0.1, 1.0 / 60.0, &input_far, &motion, 55.0, 1.6, 1);
        let gap = ((pose.position.x - 46.0).powi(2) + (pose.position.z + 46.0).powi(2)).sqrt();
        assert!(gap > 20.0, "mid-flight: still travelling, not snapped: {gap}");
    }

    #[test]
    fn word_progress_interpolates() {
        let timeline = vec![(0, 1.0, 2.0), (0, 2.0, 3.0), (1, 3.0, 4.0)];
        assert_eq!(resolve_word_progress(1.0, 4.0, &timeline, 0.5), 0.0);
        let mid = resolve_word_progress(1.0, 4.0, &timeline, 1.5);
        assert!(mid > 0.0 && mid < 0.4, "inside the first grapheme");
        assert_eq!(resolve_word_progress(1.0, 4.0, &timeline, 4.5), 1.0);
    }

    #[test]
    fn transition_offset_is_beyond_the_fog() {
        let offset = pick_transition_offset("seed", 1);
        let len = (offset.x * offset.x + offset.y * offset.y + offset.z * offset.z).sqrt();
        assert!((len - TRANSITION_DISTANCE).abs() < 0.5, "flight length exact: {len}");
        assert!(len > 30.0, "beyond the fog far plane");
    }
}
