// Monet's keyed lyric-line presence machine: component enter/exit lifetimes, velocity-preserving
// springs, and interrupted wall-clock tweens matching `AnimatePresence` + `MonetRailLine`.

use super::motion::{self, SWAP};
use crate::anim::{SpringState, tween};
use std::time::Instant;

const OPACITY_SECONDS: f64 = 0.28;
const BLUR_SECONDS: f64 = 0.32;
const EXIT_SECONDS: f64 = 0.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Waiting,
    Active,
    Passed,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Visual {
    pub(super) index: usize,
    pub(super) offset: i32,
    pub(super) status: Status,
    pub(super) y: f32,
    pub(super) scale: f32,
    pub(super) opacity: f32,
    pub(super) blur: f32,
    pub(super) base: f32,
    pub(super) z: i32,
}

#[derive(Debug, Clone, Copy)]
struct Pose {
    y: f64,
    scale: f64,
    opacity: f64,
    blur: f64,
}

impl Pose {
    fn target(target: Visual) -> Self {
        Self {
            y: f64::from(target.y),
            scale: f64::from(target.scale),
            opacity: f64::from(target.opacity),
            blur: f64::from(target.blur),
        }
    }
}

/// A wall-clock tween whose next retarget starts from its interrupted value.
#[derive(Debug)]
struct Tween {
    from: f64,
    to: f64,
    started: Instant,
    duration: f64,
}

impl Tween {
    fn new(value: f64, now: Instant) -> Self {
        Self { from: value, to: value, started: now, duration: 0.0 }
    }

    fn value(&self, now: Instant) -> f64 {
        tween(self.from, self.to, now.saturating_duration_since(self.started).as_secs_f64(), self.duration, SWAP)
    }

    fn drive(&mut self, target: f64, duration: f64, now: Instant) -> f64 {
        let value = self.value(now);
        if target != self.to || duration != self.duration {
            self.from = value;
            self.to = target;
            self.started = now;
            self.duration = duration;
        }
        value
    }

    fn finished(&self, now: Instant) -> bool {
        self.duration <= 0.0 || now.saturating_duration_since(self.started).as_secs_f64() >= self.duration
    }
}

#[derive(Debug, Clone, Copy)]
struct Exit {
    started: Instant,
    from: Pose,
    target: Pose,
    pre_y_velocity: f64,
    pre_scale_velocity: f64,
}

impl Exit {
    fn elapsed(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.started).as_secs_f64()
    }

    fn sample(from: f64, to: f64, elapsed: f64) -> f64 {
        let k = tween(0.0, 1.0, elapsed, EXIT_SECONDS, SWAP);
        from + (to - from) * k
    }

    fn pose(&self, now: Instant) -> Pose {
        let elapsed = self.elapsed(now);
        Pose {
            y: Self::sample(self.from.y, self.target.y, elapsed),
            scale: Self::sample(self.from.scale, self.target.scale, elapsed),
            opacity: Self::sample(self.from.opacity, self.target.opacity, elapsed),
            blur: Self::sample(self.from.blur, self.target.blur, elapsed),
        }
    }

    fn velocity(from: f64, to: f64, elapsed: f64) -> f64 {
        let elapsed = elapsed.clamp(0.0, EXIT_SECONDS);
        let step = 0.001;
        let (before, after) = if elapsed + step <= EXIT_SECONDS {
            (elapsed, elapsed + step)
        } else {
            ((elapsed - step).max(0.0), elapsed)
        };
        if after <= before {
            return 0.0;
        }
        (Self::sample(from, to, after) - Self::sample(from, to, before)) / (after - before)
    }

    fn velocities(&self, now: Instant) -> (f64, f64) {
        let elapsed = self.elapsed(now);
        if elapsed <= 0.0 {
            return (self.pre_y_velocity, self.pre_scale_velocity);
        }
        (
            Self::velocity(self.from.y, self.target.y, elapsed),
            Self::velocity(self.from.scale, self.target.scale, elapsed),
        )
    }

    fn finished(&self, now: Instant) -> bool {
        self.elapsed(now) >= EXIT_SECONDS
    }
}

/// One keyed `MonetRailLine` component. React/framer keeps this state across target retargets;
/// `AnimatePresence` keeps it briefly after removal and deletes it when the exit completes.
struct LineMotion {
    target: Visual,
    y: SpringState,
    scale: SpringState,
    opacity: Tween,
    blur: Tween,
    advanced_at: Instant,
    exit_enabled: bool,
    exit: Option<Exit>,
}

impl LineMotion {
    fn enter(target: Visual, animate: bool, manual: bool, card_height: Option<f32>, now: Instant) -> Self {
        let pose = if animate {
            let initial_base = card_height.map_or(target.y, |height| height * 0.46);
            Pose {
                y: f64::from(initial_base + if target.offset >= 0 { 34.0 } else { -34.0 }),
                scale: if card_height.is_some() { 0.7 } else { f64::from(target.scale * 0.98) },
                opacity: 0.0,
                blur: 5.0,
            }
        } else {
            Pose::target(target)
        };
        Self {
            target,
            y: SpringState::new(pose.y),
            scale: SpringState::new(pose.scale),
            opacity: Tween::new(pose.opacity, now),
            blur: Tween::new(pose.blur, now),
            advanced_at: now,
            exit_enabled: !manual,
            exit: None,
        }
    }

    fn pose(&self, now: Instant) -> Pose {
        if let Some(exit) = self.exit {
            return exit.pose(now);
        }
        Pose {
            y: self.y.value(),
            scale: self.scale.value(),
            opacity: self.opacity.value(now),
            blur: self.blur.value(now),
        }
    }

    fn visual(&self, now: Instant) -> Visual {
        let pose = self.pose(now);
        Visual {
            y: pose.y as f32,
            scale: pose.scale as f32,
            opacity: pose.opacity as f32,
            blur: pose.blur as f32,
            ..self.target
        }
    }

    /// Advances the live component. When a spring target changes on this frame, the frame's elapsed
    /// time first finishes the old constant-target course; the new course starts at `now`, exactly as
    /// a framer retarget committed by this render. Skipped lyric boundaries are therefore not retro-fired.
    fn advance_present(&mut self, target: Visual, manual: bool, now: Instant) {
        let previous = self.target;
        let dt = now.saturating_duration_since(self.advanced_at).as_secs_f64();
        self.advanced_at = now;
        let y_target = if target.y == previous.y { target.y } else { previous.y };
        let scale_target = if target.scale == previous.scale { target.scale } else { previous.scale };
        self.y.advance(f64::from(y_target), dt, motion::SCROLL_STIFFNESS, motion::SCROLL_DAMPING, motion::SCROLL_MASS);
        self.scale.advance(
            f64::from(scale_target),
            dt,
            motion::SCALE_STIFFNESS,
            motion::SCALE_DAMPING,
            motion::SCALE_MASS,
        );
        self.opacity.drive(f64::from(target.opacity), OPACITY_SECONDS, now);
        self.blur.drive(f64::from(target.blur), BLUR_SECONDS, now);
        self.target = target;
        self.exit_enabled = !manual;
    }

    fn start_exit(&mut self, now: Instant) {
        let target = self.target;
        // The removal commit stops the animate course at the wall-clock instant it is observed.
        self.advance_present(target, !self.exit_enabled, now);
        let from = self.pose(now);
        let direction = if target.status == Status::Passed || target.offset < 0 { -38.0 } else { 38.0 };
        self.exit = Some(Exit {
            started: now,
            from,
            target: Pose {
                y: f64::from(target.y) + direction,
                scale: f64::from(target.scale * 0.98),
                opacity: 0.0,
                blur: 6.0,
            },
            pre_y_velocity: self.y.velocity(),
            pre_scale_velocity: self.scale.velocity(),
        });
    }

    fn reenter(&mut self, target: Visual, manual: bool, now: Instant) {
        let Some(exit) = self.exit else { return };
        let pose = exit.pose(now);
        let (y_velocity, scale_velocity) = exit.velocities(now);
        self.y = SpringState::with_velocity(pose.y, y_velocity);
        self.scale = SpringState::with_velocity(pose.scale, scale_velocity);
        self.opacity = Tween::new(pose.opacity, now);
        self.blur = Tween::new(pose.blur, now);
        self.advanced_at = now;
        self.exit = None;
        self.advance_present(target, manual, now);
    }

    fn animating(&self, now: Instant) -> bool {
        if self.exit.is_some() {
            return true;
        }
        if !self.opacity.finished(now) || !self.blur.finished(now) {
            return true;
        }
        let y_delta = (self.y.value() - f64::from(self.target.y)).abs();
        let scale_delta = (self.scale.value() - f64::from(self.target.scale)).abs();
        (y_delta > 0.5 || self.y.velocity().abs() > 2.0) || (scale_delta > 0.005 || self.scale.velocity().abs() > 0.01)
    }
}

/// The keyed children of one rail's `AnimatePresence`. Each rail instance owns one machine, keeping
/// the full poster rail and the lattice card rail independent even when they show the same lyric key.
#[derive(Default)]
pub(super) struct Presence {
    states: Vec<(String, LineMotion)>,
    mounted: bool,
}

impl Presence {
    pub(super) fn reset(&mut self) {
        self.states.clear();
        self.mounted = false;
    }

    /// Reconciles one frame of target children. `manual` is the rail's `disableEntryMotion` mode:
    /// it makes newly mounted children snap to target and makes removals instant, while existing
    /// components keep their positions and velocities across either mode switch.
    pub(super) fn sync(
        &mut self,
        targets: &[(String, Visual)],
        manual: bool,
        card_height: Option<f32>,
        now: Instant,
    ) -> Vec<Visual> {
        if targets.is_empty() {
            // The original does not render AnimatePresence at all when the positioned entry list is
            // empty, so every child is unmounted immediately rather than exiting.
            self.reset();
            return Vec::new();
        }
        let initial_mount = !self.mounted;
        self.mounted = true;
        let present: Vec<&str> = targets.iter().map(|(key, _)| key.as_str()).collect();
        let mut out = Vec::with_capacity(targets.len() + self.states.len());

        for (key, target) in targets {
            let position = match self.states.iter().position(|(held, _)| held == key) {
                Some(position) => position,
                None => {
                    let animate = !initial_mount && !manual;
                    self.states.push((key.clone(), LineMotion::enter(*target, animate, manual, card_height, now)));
                    self.states.len() - 1
                }
            };
            let state = &mut self.states[position].1;
            if state.exit.is_some() {
                state.reenter(*target, manual, now);
            } else {
                state.advance_present(*target, manual, now);
            }
            out.push(state.visual(now));
        }

        let mut index = 0;
        while index < self.states.len() {
            if present.iter().any(|key| *key == self.states[index].0) {
                index += 1;
                continue;
            }
            let mut remove = false;
            {
                let state = &mut self.states[index].1;
                if state.exit.is_none() {
                    if state.exit_enabled {
                        state.start_exit(now);
                    } else {
                        remove = true;
                    }
                }
                if !remove {
                    if state.exit.as_ref().is_some_and(|exit| exit.finished(now)) {
                        remove = true;
                    } else {
                        out.push(state.visual(now));
                    }
                }
            }
            if remove {
                self.states.remove(index);
            } else {
                index += 1;
            }
        }
        out
    }

    pub(super) fn animating(&self, now: Instant) -> bool {
        self.states.iter().any(|(_, state)| state.animating(now))
    }
}

#[cfg(test)]
mod tests {
    use super::{Presence, Status, Visual};
    use std::time::{Duration, Instant};

    fn target(index: usize, y: f32, opacity: f32, scale: f32) -> Visual {
        Visual { index, offset: 0, status: Status::Active, y, scale, opacity, blur: 0.0, base: 0.34, z: 4 }
    }

    fn keyed(visual: Visual) -> (String, Visual) {
        (format!("{}-1-line-{}", visual.index, visual.index), visual)
    }

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn first_automatic_mount_snaps_like_animate_presence_initial_false() {
        let start = crate::clock::now();
        let mut presence = Presence::default();
        let targets = vec![keyed(target(0, 100.0, 1.0, 1.0))];
        let out = presence.sync(&targets, false, None, start);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].y, 100.0);
        assert_eq!(out[0].opacity, 1.0);
        assert_eq!(out[0].scale, 1.0);
    }

    #[test]
    fn spring_retarget_preserves_velocity_on_the_same_key() {
        let start = crate::clock::now();
        let mut presence = Presence::default();
        let key = keyed(target(0, 100.0, 1.0, 1.0)).0;
        let mut visual = target(0, 100.0, 1.0, 1.0);
        presence.sync(&[(key.clone(), visual)], false, None, start);
        presence.sync(&[(key.clone(), visual)], false, None, at(start, 100));

        visual.y = 160.0;
        presence.sync(&[(key.clone(), visual)], false, None, at(start, 116));
        presence.sync(&[(key.clone(), visual)], false, None, at(start, 200));
        let before_retarget =
            presence.states.iter().find(|(held, _)| held == &key).map(|(_, state)| state.y.velocity());
        assert!(before_retarget.is_some_and(|velocity| velocity > 1.0));

        visual.y = 80.0;
        presence.sync(&[(key.clone(), visual)], false, None, at(start, 216));
        presence.sync(&[(key.clone(), visual)], false, None, at(start, 232));
        let state = presence.states.iter().find(|(held, _)| held == &key).map(|(_, state)| state).expect("line state");
        assert!(state.y.velocity() > 0.0, "retarget restarted the spring from rest");
        assert!(state.y.value().is_finite());
    }

    #[test]
    fn automatic_exit_is_retained_then_removed() {
        let start = crate::clock::now();
        let mut presence = Presence::default();
        let outgoing = keyed(target(0, 100.0, 0.72, 0.9));
        let remaining = keyed(target(1, 180.0, 1.0, 1.0));
        presence.sync(&[outgoing.clone(), remaining.clone()], false, None, start);
        presence.sync(&[outgoing.clone(), remaining.clone()], false, None, at(start, 100));
        presence.sync(&[remaining.clone()], false, None, at(start, 116));

        let mid = presence.sync(&[remaining.clone()], false, None, at(start, 216));
        assert!(mid.iter().any(|visual| visual.index == 0), "automatic removal should keep an exiting child");
        let exiting = mid.iter().find(|visual| visual.index == 0).expect("exiting visual");
        assert!(exiting.opacity < 0.72 && exiting.opacity > 0.0);

        let done = presence.sync(&[remaining], false, None, at(start, 330));
        assert!(!done.iter().any(|visual| visual.index == 0), "exit should unmount after 0.2s");
    }

    #[test]
    fn manual_entries_snap_and_manual_removals_are_instant() {
        let start = crate::clock::now();
        let mut presence = Presence::default();
        let first = keyed(target(0, 100.0, 1.0, 1.0));
        presence.sync(&[first.clone()], false, None, start);
        presence.sync(&[first.clone()], false, None, at(start, 100));

        let mut added_visual = target(1, 180.0, 0.72, 0.9);
        added_visual.offset = 1;
        let added = keyed(added_visual);
        let manual = presence.sync(&[first.clone(), added.clone()], true, None, at(start, 116));
        let added = manual.iter().find(|visual| visual.index == 1).expect("manual addition");
        assert_eq!(added.opacity, 0.72);
        assert_eq!(added.scale, 0.9);

        let after_removal = presence.sync(&[first], true, None, at(start, 132));
        assert!(!after_removal.iter().any(|visual| visual.index == 1), "manual removal must not exit");
    }

    #[test]
    fn reentering_cancels_exit_from_the_interrupted_pose() {
        let start = crate::clock::now();
        let mut presence = Presence::default();
        let outgoing = keyed(target(0, 100.0, 0.72, 0.9));
        let remaining = keyed(target(1, 180.0, 1.0, 1.0));
        presence.sync(&[outgoing.clone(), remaining.clone()], false, None, start);
        presence.sync(&[outgoing.clone(), remaining.clone()], false, None, at(start, 100));
        presence.sync(&[remaining.clone()], false, None, at(start, 116));
        let before = presence.sync(&[remaining.clone()], false, None, at(start, 176));
        let interrupted = before.iter().find(|visual| visual.index == 0).expect("exiting line");
        let (interrupted_y, interrupted_opacity) = (interrupted.y, interrupted.opacity);

        let reentered = presence.sync(&[outgoing.clone(), remaining.clone()], false, None, at(start, 176));
        let line = reentered.iter().find(|visual| visual.index == 0).expect("reentered line");
        assert!((line.y - interrupted_y).abs() < 0.001, "reentry jumped vertically");
        assert!((line.opacity - interrupted_opacity).abs() < 0.001, "reentry restarted opacity");
        assert!(line.opacity > 0.0, "reentry must not restart from the enter pose");
    }
}
