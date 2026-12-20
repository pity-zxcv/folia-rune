// Original hanabi/timeline.ts: one scene unit's timing as pure data — every shot's text
// enter/exit, launch trails, the world rise rise(t), the world spin spin(t), and in-shot
// camera moves. Everything is a function of t alone. The spin is designed by angular
// velocity: a slow cruise inside shots, and at each boundary's rise window the cruise
// switches by easeSeptic while easeSwing flings the remaining angle through — both curves
// have zero velocity and acceleration at their ends, so there's never a lurch where slow
// and fast rotation meet.

use super::motion::{clamp, ease_septic, ease_septic_integral};

/// Boundary rise windows last at most this long on each side (seconds).
pub const RISE_BEFORE: f64 = 0.6;
pub const RISE_AFTER: f64 = 0.6;
/// Launch trail flight time.
pub const LAUNCH_DURATION: f64 = 0.45;
/// Text enters this many seconds before the first glyph is sung.
pub const ENTER_LEAD: f64 = 0.4;
/// In-shot drift: about 3% of frame height per second, at most 15% over a whole shot.
const DRIFT_PER_SECOND: f64 = 0.03;
const DRIFT_MAX: f64 = 0.15;
/// Rise easing sharpness: the velocity curve is (1 − u²)^n, a domed bump — higher n eases
/// the ends softer and flings the middle faster.
const SWING_SHARPNESS: usize = 4;
/// Punch attack time: the shake spins up over a few frames rather than jumping in one.
const PUNCH_ATTACK: f64 = 0.05;

/// In-shot spin angular velocity cap (rad/s, ≈11°/s) and the most one shot cruises (≈49°).
const SPIN_CRUISE: f64 = 0.2;
const SPIN_CRUISE_TOTAL: f64 = 0.85;
/// Extra angle flung at boundaries beyond the cruise: 0.6–1.4 rad (≈34°–80°).
const SPIN_SWING_MIN: f64 = 0.6;
const SPIN_SWING_RANGE: f64 = 0.8;
/// Per-boundary direction-flip probability; reversed directions flip back with probability
/// 1/2, and the unit's last shot always returns to the opening direction.
const SPIN_FLIP: f64 = 0.2;

fn smooth(value: f64) -> f64 {
    let t = clamp(value, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn binomial(n: usize, k: usize) -> f64 {
    let mut result = 1.0;
    for i in 1..=k {
        result = result * (n - k + i) as f64 / i as f64;
    }
    result
}

/// Antiderivative terms of (1 − u²)^n: Σ C(n,k)(−1)^k u^(2k+1)/(2k+1).
fn swing_primitive(u: f64) -> f64 {
    let u2 = u * u;
    let mut power = u;
    let mut sum = 0.0;
    for k in 0..=SWING_SHARPNESS {
        let term = binomial(SWING_SHARPNESS, k) * if k % 2 == 0 { 1.0 } else { -1.0 } / (2 * k + 1) as f64;
        sum += term * power;
        power *= u2;
    }
    sum
}

fn swing_half() -> f64 {
    swing_primitive(1.0)
}

/// The boundary transition easing: velocity is the domed bump (1 − u²)^SWING_SHARPNESS —
/// start and settle are soft (both velocity and acceleration zero at the ends) and the
/// middle flings through, like full-influence ease-in-out in MG without a hitch at the seam.
pub fn ease_swing(value: f64) -> f64 {
    0.5 + swing_primitive(2.0 * clamp(value, 0.0, 1.0) - 1.0) / (2.0 * swing_half())
}

#[derive(Debug, Clone, Copy)]
pub struct TimelineShot {
    pub start_time: f64,
    pub end_time: f64,
    /// When the first glyph is sung / the last finishes; null for interludes.
    pub first_sung: Option<f64>,
    pub last_sung_end: Option<f64>,
    pub is_bridge: bool,
    pub camera: super::types::CameraSpec,
}

#[derive(Debug, Clone, Copy)]
pub struct ShotTiming {
    pub start: f64,
    pub end: f64,
    /// The shot container's height offset inside the world (pixels, upward negative).
    pub world_y: f64,
    /// Launch trail departure, text enter (= trail arrival, main burst bloom), text exit.
    pub launch_at: f64,
    pub enter_at: f64,
    pub exit_at: f64,
    pub exit_duration: f64,
    /// Entrance punch time.
    pub punch_at: f64,
    /// The rise window entering this shot (null for the first).
    pub rise_in: Option<(f64, f64)>,
    /// In-shot steady upward drift speed (pixels/second).
    pub drift: f64,
    /// The angle the world has turned at the shot's midpoint (radians, cumulative); the shot
    /// counter-rotates by it, so the text is upright at the midpoint.
    pub spin: f64,
    /// In-shot slow-turn angular velocity (rad/s, signed).
    pub spin_drift: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CameraOffset {
    pub scale: f64,
    pub rotation: f64,
    pub dx: f64,
    pub dy: f64,
}

pub struct Timeline {
    pub shots: Vec<ShotTiming>,
    mids: Vec<f64>,
    /// Per boundary: the swing angle solved so each shot hits its own angle at its midpoint.
    spin_steps: Vec<Option<SpinStep>>,
    cameras: Vec<super::types::CameraSpec>,
    bridges: Vec<bool>,
    motion: f64,
    height: f64,
}

struct SpinStep {
    previous_spin: f64,
    previous_drift: f64,
    next_drift: f64,
    window: (f64, f64),
    from_mid: f64,
    swing: f64,
}

/// One unit's world-spin plan: the angle at each shot's midpoint (first 0) and the in-shot
/// cruise velocities, all multiplied by amount (tuning.spin). Starts turning in `direction`,
/// flips occasionally, always returns before the unit ends — so paragraphs always connect in
/// the same direction.
pub fn plan_spin(
    durations: &[f64],
    amount: f64,
    direction: f64,
    random: &mut dyn FnMut() -> f64,
) -> (Vec<f64>, Vec<f64>) {
    let mut angles: Vec<f64> = Vec::new();
    let mut drift: Vec<f64> = Vec::new();
    let mut direction = direction;
    let opening = direction;
    for (index, duration) in durations.iter().enumerate() {
        if index > 0 {
            let last = index == durations.len() - 1;
            let roll = random();
            let reversed = direction != opening;
            if if reversed { last || roll < 0.5 } else { !last && roll < SPIN_FLIP } {
                direction = -direction;
            }
        }
        let cruise = direction * amount * SPIN_CRUISE.min(SPIN_CRUISE_TOTAL / duration.max(0.5));
        drift.push(cruise);
        if index == 0 {
            angles.push(0.0);
            continue;
        }
        let swing = direction * amount * (SPIN_SWING_MIN + SPIN_SWING_RANGE * random());
        let next = angles[index - 1] + (drift[index - 1] * durations[index - 1] + cruise * duration) / 2.0 + swing;
        angles.push(next);
    }
    (angles, drift)
}

pub struct TimelineOptions<'a> {
    pub unit_start: f64,
    pub unit_end: f64,
    pub height: f64,
    /// tuning.riseSpeed.
    pub rise_speed: f64,
    /// Punch/roll amplitude multiplier (the theme's animation intensity).
    pub motion: f64,
    /// When the paragraph exit transition starts (the last shot's text exits after this);
    /// without a transition the text stays to the unit end.
    pub exit_start: Option<f64>,
    /// Spin angles at each shot's midpoint; no spin when empty.
    pub spin_angles: &'a [f64],
    /// In-shot cruise velocities; zero when empty.
    pub spin_drift: &'a [f64],
}

pub fn build_timeline(shots: &[TimelineShot], options: &TimelineOptions) -> Timeline {
    let (height, rise_speed, motion) = (options.height, options.rise_speed, options.motion);
    let count = shots.len();
    let duration_of = |index: usize| (shots[index].end_time - shots[index].start_time).max(0.05);
    // Boundary i (shot i−1 → i) rise window: at most 0.6s each side without eating the shots.
    let before: Vec<f64> =
        (0..count).map(|index| if index == 0 { 0.0 } else { RISE_BEFORE.min(0.45 * duration_of(index - 1)) }).collect();
    let after: Vec<f64> =
        (0..count).map(|index| if index == 0 { 0.0 } else { RISE_AFTER.min(0.35 * duration_of(index)) }).collect();

    let mut timings: Vec<ShotTiming> = Vec::new();
    let mut world_y = 0.0;
    for (index, shot) in shots.iter().enumerate() {
        if index > 0 {
            world_y -= clamp(shot.camera.rise, 0.0, 1.2) * rise_speed * height;
        }
        let boundary = shot.start_time;
        let sung = shot.first_sung.unwrap_or(boundary);
        let mut enter_at = if shot.is_bridge { boundary } else { boundary.min(sung) - ENTER_LEAD };
        if index > 0 {
            enter_at = enter_at.max(boundary - before[index]).max(timings[index - 1].enter_at + 0.1);
        }
        let duration = duration_of(index);
        timings.push(ShotTiming {
            start: shot.start_time,
            end: shot.end_time,
            world_y,
            launch_at: enter_at - LAUNCH_DURATION,
            enter_at,
            exit_at: 0.0,
            exit_duration: 0.0,
            punch_at: enter_at + 0.08,
            rise_in: if index == 0 { None } else { Some((boundary - before[index], boundary + after[index])) },
            drift: rise_speed * height * DRIFT_PER_SECOND.min(DRIFT_MAX / duration),
            spin: options.spin_angles.get(index).copied().unwrap_or(0.0),
            spin_drift: options.spin_drift.get(index).copied().unwrap_or(0.0),
        });
    }

    // Exits: inside the next boundary's rise (after the last sung end, at least 0.15s before
    // the boundary); the last shot exits at the unit end.
    for index in 0..count {
        let shot = shots[index];
        let sung_end = shot.last_sung_end.unwrap_or(timings[index].end);
        let (mut exit_at, exit_duration);
        if index < count - 1 {
            let boundary = timings[index].end;
            exit_at = clamp(sung_end, boundary - before[index + 1], boundary - 0.15);
            exit_duration = clamp(boundary + after[index + 1] - exit_at, 0.35, 0.9);
        } else if let Some(exit_start) = options.exit_start {
            exit_at = sung_end.max(exit_start).min(options.unit_end - 0.2);
            exit_duration = clamp(options.unit_end - exit_at, 0.25, 0.7);
        } else {
            // No exit transition (the song's last paragraph, lent shots, thumbnails): the text
            // stays to the unit end for the kernel or the credits to collect.
            exit_at = options.unit_end;
            exit_duration = 0.5;
        }
        timings[index].exit_at = exit_at.max(timings[index].enter_at + 0.3);
        timings[index].exit_duration = exit_duration;
    }

    // The spin steps: solve each boundary's swing so every shot hits its own angle exactly at
    // its midpoint, the drift switching continuous in position, velocity and acceleration.
    let mids: Vec<f64> = timings.iter().map(|t| (t.start + t.end) / 2.0).collect();
    let spin_steps: Vec<Option<SpinStep>> = (0..count)
        .map(|index| {
            if index == 0 {
                return None;
            }
            let previous = timings[index - 1];
            let timing = timings[index];
            let window = timing.rise_in.unwrap();
            let ramp = (window.1 - window.0).max(1e-3);
            let from = mids[index - 1];
            // The cruise part integrated from the previous midpoint to time.
            let drift_at = |time: f64| {
                let x = (time - window.0) / ramp;
                let switched = if x <= 0.0 {
                    0.0
                } else if x >= 1.0 {
                    ramp / 2.0 + (time - window.1)
                } else {
                    ramp * ease_septic_integral(x)
                };
                previous.spin_drift * (time - from) + (timing.spin_drift - previous.spin_drift) * switched
            };
            let swing = timing.spin - previous.spin - drift_at(mids[index]);
            Some(SpinStep {
                previous_spin: previous.spin,
                previous_drift: previous.spin_drift,
                next_drift: timing.spin_drift,
                window,
                from_mid: from,
                swing,
            })
        })
        .collect();

    Timeline {
        shots: timings,
        mids,
        spin_steps,
        cameras: shots.iter().map(|s| s.camera).collect(),
        bridges: shots.iter().map(|s| s.is_bridge).collect(),
        motion,
        height,
    }
}

impl Timeline {
    /// The shot at a time (the last one started; 0 before the first).
    pub fn shot_at(&self, time: f64) -> usize {
        let mut found = 0;
        for (index, timing) in self.shots.iter().enumerate() {
            if timing.start <= time {
                found = index;
            }
        }
        found
    }

    /// Value by shot: inside rise windows blend two shots' own continuing laws with
    /// easeSwing, elsewhere take the current shot — so velocities and accelerations at the
    /// seams are the shots' own.
    fn blended(&self, time: f64, value: impl Fn(usize, f64) -> f64) -> f64 {
        for index in 1..self.shots.len() {
            if let Some(window) = self.shots[index].rise_in {
                if time >= window.0 && time <= window.1 {
                    let k = ease_swing((time - window.0) / (window.1 - window.0).max(1e-3));
                    return value(index - 1, time) + (value(index, time) - value(index - 1, time)) * k;
                }
            }
        }
        value(self.shot_at(time), time)
    }

    /// The world container's y: about −worldY when a shot is frozen, slowly growing inside
    /// shots (the camera drifting up).
    pub fn rise(&self, time: f64) -> f64 {
        if self.shots.is_empty() {
            return 0.0;
        }
        self.blended(time, |index, time| {
            let timing = self.shots[index];
            -timing.world_y + timing.drift * (time - (timing.start + timing.end) / 2.0)
        })
    }

    /// The angle the world has turned around the frame centre: cruising inside shots, the
    /// boundary windows switching cruise velocity by easeSeptic while easeSwing flings the
    /// remaining angle — continuous in position, velocity and acceleration everywhere.
    pub fn spin(&self, time: f64) -> f64 {
        let count = self.shots.len();
        if count == 0 {
            return 0.0;
        }
        if time <= self.mids[0] {
            return self.shots[0].spin + self.shots[0].spin_drift * (time - self.mids[0]);
        }
        for index in 1..count {
            if time < self.mids[index] {
                let step = self.spin_steps[index].as_ref().unwrap();
                let ramp = (step.window.1 - step.window.0).max(1e-3);
                let x = (time - step.window.0) / ramp;
                let switched = if x <= 0.0 {
                    0.0
                } else if x >= 1.0 {
                    ramp / 2.0 + (time - step.window.1)
                } else {
                    ramp * ease_septic_integral(x)
                };
                let drift =
                    step.previous_drift * (time - step.from_mid) + (step.next_drift - step.previous_drift) * switched;
                return step.previous_spin + drift + step.swing * ease_swing((time - step.window.0) / ramp);
            }
        }
        let last = self.shots[count - 1];
        last.spin + last.spin_drift * (time - self.mids[count - 1])
    }

    /// In-shot push, roll and the entrance punch (about the frame centre).
    pub fn camera(&self, time: f64) -> CameraOffset {
        if self.shots.is_empty() {
            return CameraOffset { scale: 1.0, rotation: 0.0, dx: 0.0, dy: 0.0 };
        }
        let push_of = |index: usize, time: f64| {
            let timing = self.shots[index];
            1.0 + self.cameras[index].push * smooth((time - timing.start) / (timing.end - timing.start).max(0.05))
        };
        let roll_of = |index: usize, time: f64| {
            let timing = self.shots[index];
            self.cameras[index].roll * self.motion * ((time - timing.start) * 0.9 + index as f64 * 1.3).sin()
        };
        let mut scale = self.blended(time, push_of);
        let rotation = self.blended(time, roll_of);
        let mut dx = 0.0;
        let mut dy = 0.0;
        for (index, timing) in self.shots.iter().enumerate() {
            let age = time - timing.punch_at;
            let punch = self.cameras[index].punch;
            if age < 0.0 || age > 0.9 || punch <= 0.0 || self.bridges[index] {
                continue;
            }
            let amp = punch * self.motion * (-age / 0.16).exp() * smooth(age / PUNCH_ATTACK);
            dx += amp * 0.012 * self.height * (age * 70.0 + index as f64).sin();
            dy += amp * 0.016 * self.height * (age * 55.0 + index as f64 * 2.0).cos();
            scale *= 1.0 + amp * 0.03;
        }
        CameraOffset { scale, rotation, dx, dy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed_hash::Rng;
    use crate::styles::hanabi::types::CameraSpec;

    fn camera() -> CameraSpec {
        CameraSpec { rise: 0.6, push: 0.08, roll: 0.02, punch: 0.7 }
    }

    fn three_shots() -> Vec<TimelineShot> {
        [(0.0, 4.0, false), (4.0, 9.0, false), (9.0, 13.0, false)]
            .iter()
            .map(|&(start_time, end_time, is_bridge)| TimelineShot {
                start_time,
                end_time,
                first_sung: Some(start_time + 0.5),
                last_sung_end: Some(end_time - 0.8),
                is_bridge,
                camera: camera(),
            })
            .collect()
    }

    fn build() -> Timeline {
        let shots = three_shots();
        let durations: Vec<f64> = shots.iter().map(|s| s.end_time - s.start_time).collect();
        let mut random = Rng::from_str("test:spin");
        let (angles, drift) = plan_spin(&durations, 1.0, 1.0, &mut || random.next());
        build_timeline(
            &shots,
            &TimelineOptions {
                unit_start: 0.0,
                unit_end: 13.0,
                height: 720.0,
                rise_speed: 1.0,
                motion: 1.0,
                exit_start: None,
                spin_angles: &angles,
                spin_drift: &drift,
            },
        )
    }

    #[test]
    fn spin_hits_each_shots_angle_at_its_midpoint() {
        let timeline = build();
        for (index, timing) in timeline.shots.iter().enumerate() {
            let mid = (timing.start + timing.end) / 2.0;
            let spun = timeline.spin(mid);
            assert!(
                (spun - timing.spin).abs() < 1e-6,
                "shot {index}: spin {spun} should hit {} exactly at the midpoint",
                timing.spin
            );
        }
    }

    #[test]
    fn spin_is_continuous_everywhere() {
        let timeline = build();
        let mut previous = timeline.spin(0.0);
        let mut step = 0.0;
        while step <= 13.0 {
            step += 0.004;
            let now = timeline.spin(step);
            assert!((now - previous).abs() < 0.05, "no jumps in spin at t={step}");
            previous = now;
        }
    }

    #[test]
    fn rise_is_continuous_and_monotonic() {
        let timeline = build();
        let mut previous = timeline.rise(0.0);
        let mut time = 0.0;
        while time <= 13.0 {
            time += 0.004;
            let now = timeline.rise(time);
            assert!((now - previous).abs() < 30.0, "no jumps in rise at t={time}");
            assert!(now >= previous - 1e-9, "the world only rises");
            previous = now;
        }
    }

    #[test]
    fn world_offsets_accumulate_downward() {
        let timeline = build();
        assert_eq!(timeline.shots[0].world_y, 0.0);
        assert!(timeline.shots[1].world_y < 0.0);
        assert!(timeline.shots[2].world_y < timeline.shots[1].world_y, "each shot higher in the world");
    }

    #[test]
    fn exits_finish_before_the_next_boundary_rise() {
        let timeline = build();
        for index in 0..timeline.shots.len() - 1 {
            let timing = timeline.shots[index];
            assert!(timing.exit_at <= timing.end - 0.14, "exit starts before the boundary");
            assert!(timing.exit_at > timing.enter_at, "exits after entering");
        }
    }

    #[test]
    fn ease_swing_is_smooth_at_ends() {
        assert_eq!(ease_swing(0.0), 0.5 + swing_primitive(-1.0) / (2.0 * swing_half()));
        assert!((ease_swing(0.0) - 0.0).abs() < 1e-9, "starts at 0");
        assert!((ease_swing(1.0) - 1.0).abs() < 1e-9, "ends at 1");
        // Zero velocity at both ends: numerical derivative is tiny.
        let d0 = (ease_swing(0.001) - ease_swing(0.0)) / 0.001;
        let d1 = (ease_swing(1.0) - ease_swing(0.999)) / 0.001;
        assert!(d0 < 0.02, "soft start: {d0}");
        assert!(d1 < 0.02, "soft landing: {d1}");
    }

    #[test]
    fn plan_spin_returns_to_opening_direction() {
        let durations = [4.0, 5.0, 4.0, 3.0];
        let mut random = Rng::from_str("spin-test");
        let (_, drift) = plan_spin(&durations, 1.0, 1.0, &mut || random.next());
        let last = drift[drift.len() - 1];
        assert!(last > 0.0, "the last shot cruises in the opening direction");
    }

    #[test]
    fn punches_decay() {
        let timeline = build();
        let punch_time = timeline.shots[0].punch_at + 0.1;
        let late = timeline.shots[0].punch_at + 0.8;
        let early_offset = timeline.camera(punch_time);
        let late_offset = timeline.camera(late);
        let mag = |c: CameraOffset| c.dx.abs() + c.dy.abs();
        assert!(mag(early_offset) > mag(late_offset), "the entrance shake decays");
    }

    #[test]
    fn shot_at_tracks_starts() {
        let timeline = build();
        assert_eq!(timeline.shot_at(-1.0), 0);
        assert_eq!(timeline.shot_at(2.0), 0);
        assert_eq!(timeline.shot_at(5.0), 1);
        assert_eq!(timeline.shot_at(12.0), 2);
    }
}
