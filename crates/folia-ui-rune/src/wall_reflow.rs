//! Port of `components/wall/wallReflowMotion.ts` (including the motion-dom
//! spring generator it samples) and the pure half of
//! `useBravaisReflowDriver.ts` — `sampleReflowTrack`, `planReflowTracks`,
//! `splitStaleTracks`. Fixture-verified against motion-dom executed under
//! node (BRAVAIS_REFLOW_MS = 649, sample points in the test).

use std::collections::HashMap;

use crate::bravais_wall_shape::{bravais_block_shape, shape_slot_from_key, BravaisWallShape};

// ---- motion-dom spring (stiffness/damping/mass form) ----

/// The spring generator's state at time t (ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    pub done: bool,
    pub value: f64,
}

/// motion-dom's spring() for stiffness/damping/mass physics keyframes
/// [origin, target], zero initial velocity, default rest thresholds
/// (granular when |delta| < 5: 0.01/0.005, otherwise 2/0.5).
pub struct Spring {
    target: f64,
    delta: f64,
    rest_speed: f64,
    rest_delta: f64,
    // underdamped coefficients
    decay: f64,
    angular_freq: f64,
    a: f64,
    sin_c: f64,
    cos_c: f64,
    damping_ratio: f64,
    undamped_angular_freq: f64,
    velocity: f64,
}

impl Spring {
    pub fn new(stiffness: f64, damping: f64, mass: f64, origin: f64, target: f64) -> Spring {
        let damping_ratio = damping / (2.0 * (stiffness * mass).sqrt());
        let undamped_angular_freq = (stiffness / mass).sqrt() / 1000.0;
        let decay = damping_ratio * undamped_angular_freq;
        let delta = target - origin;
        let velocity = 0.0;
        let (rest_speed, rest_delta) = if delta.abs() < 5.0 {
            (0.01, 0.005)
        } else {
            (2.0, 0.5)
        };
        let mut spring = Spring {
            target,
            delta,
            rest_speed,
            rest_delta,
            decay,
            angular_freq: 0.0,
            a: 0.0,
            sin_c: 0.0,
            cos_c: 0.0,
            damping_ratio,
            undamped_angular_freq,
            velocity,
        };
        if damping_ratio < 1.0 {
            spring.angular_freq = undamped_angular_freq * (1.0 - damping_ratio * damping_ratio).sqrt();
            spring.a = (velocity + decay * delta) / spring.angular_freq;
            spring.sin_c = decay * spring.a + delta * spring.angular_freq;
            spring.cos_c = decay * delta - spring.a * spring.angular_freq;
        }
        spring
    }

    fn resolve(&self, t: f64) -> f64 {
        if self.damping_ratio < 1.0 {
            let env = (-self.decay * t).exp();
            let sin = (self.angular_freq * t).sin();
            let cos = (self.angular_freq * t).cos();
            self.target - env * (self.a * sin + self.delta * cos)
        } else if (self.damping_ratio - 1.0).abs() < f64::EPSILON {
            self.target
                - (-self.undamped_angular_freq * t).exp()
                    * (self.delta + (self.velocity + self.undamped_angular_freq * self.delta) * t)
        } else {
            let damped_freq = self.undamped_angular_freq * (self.damping_ratio * self.damping_ratio - 1.0).sqrt();
            let envelope = (-self.decay * t).exp();
            let freq_t = (damped_freq * t).min(300.0);
            self.target
                - (envelope
                    * ((self.velocity + self.decay * self.delta) * freq_t.sinh()
                        + damped_freq * self.delta * freq_t.cosh()))
                    / damped_freq
        }
    }

    fn resolve_velocity(&self, t: f64) -> f64 {
        if self.damping_ratio < 1.0 {
            let env = (-self.decay * t).exp();
            let sin = (self.angular_freq * t).sin();
            let cos = (self.angular_freq * t).cos();
            env * (self.sin_c * sin + self.cos_c * cos)
        } else if (self.damping_ratio - 1.0).abs() < f64::EPSILON {
            let c = self.velocity + self.undamped_angular_freq * self.delta;
            (-self.undamped_angular_freq * t).exp() * (self.undamped_angular_freq * c * t - self.velocity)
        } else {
            let damped_freq = self.undamped_angular_freq * (self.damping_ratio * self.damping_ratio - 1.0).sqrt();
            let p = (self.velocity + self.decay * self.delta) / damped_freq;
            let sinh_c = self.decay * p - self.delta * damped_freq;
            let cosh_c = self.decay * self.delta - p * damped_freq;
            let envelope = (-self.decay * t).exp();
            let freq_t = (damped_freq * t).min(300.0);
            envelope * (sinh_c * freq_t.sinh() + cosh_c * freq_t.cosh())
        }
    }

    /// generator.next(t): t in milliseconds.
    pub fn next(&self, t: f64) -> SpringState {
        let current = self.resolve(t);
        let velocity = Self::to_seconds(self.resolve_velocity(t));
        let done = velocity.abs() <= self.rest_speed && (self.target - current).abs() <= self.rest_delta;
        SpringState {
            done,
            value: if done { self.target } else { current },
        }
    }

    fn to_seconds(per_ms: f64) -> f64 {
        per_ms * 1000.0
    }
}

/// calcGeneratorDuration — 1ms steps, 20000ms cap.
pub fn calc_generator_duration(spring: &Spring, time_step: f64) -> f64 {
    let mut duration = 0.0;
    let mut state = spring.next(duration);
    while !state.done && duration < 20000.0 {
        duration += time_step;
        state = spring.next(duration);
    }
    if duration >= 20000.0 {
        f64::INFINITY
    } else {
        duration
    }
}

// ---- wallReflowMotion.ts ----

/// WALL_REFLOW_SPRING — the shared reflow spring (mass 1).
pub const WALL_REFLOW_SPRING_STIFFNESS: f64 = 300.0;
pub const WALL_REFLOW_SPRING_DAMPING: f64 = 34.0;

/// The controls row reveal on the expanded card.
pub const WALL_REFLOW_CONTROLS_REVEAL_DELAY_MS: f64 = 140.0;
pub const WALL_REFLOW_CONTROLS_REVEAL_DURATION_MS: f64 = 240.0;
pub const WALL_REFLOW_CONTROLS_REVEAL_RISE_PX: f64 = 12.0;

const CURVE_STEP_MS: f64 = 4.0;

fn reflow_generator(distance: f64) -> Spring {
    Spring::new(WALL_REFLOW_SPRING_STIFFNESS, WALL_REFLOW_SPRING_DAMPING, 1.0, 0.0, distance)
}

/// wallReflowSettleMs — when framer calls this spring at rest for this
/// displacement.
pub fn wall_reflow_settle_ms(distance: f64) -> f64 {
    calc_generator_duration(&reflow_generator(distance.abs().max(1.0)), 1.0)
}

/// WallReflowCurve — the spring sampled into a polyline: duration, plus a
/// normalized-progress ease interpolating the same points.
pub struct WallReflowCurve {
    pub duration_ms: f64,
    pub points: Vec<f64>,
}

impl WallReflowCurve {
    /// ease — normalized progress → normalized displacement, matching the
    /// CSS linear() points exactly.
    pub fn ease(&self, progress: f64) -> f64 {
        if progress <= 0.0 {
            return self.points[0];
        }
        if progress >= 1.0 {
            return 1.0;
        }
        let position = progress * (self.points.len() - 1) as f64;
        let index = position.floor() as usize;
        let from = self.points[index];
        from + (self.points[index + 1] - from) * (position - index as f64)
    }
}

/// createWallReflowCurve — the spring's normalized progress sampled every
/// ~4ms of its settle duration (first point 0, last forced to 1).
pub fn create_wall_reflow_curve(distance: f64) -> WallReflowCurve {
    let span = distance.abs().max(1.0);
    let duration_ms = wall_reflow_settle_ms(span);
    let generator = reflow_generator(span);
    let count = (duration_ms / CURVE_STEP_MS).round().max(2.0) as usize + 1;
    let points = (0..count)
        .map(|index| {
            if index == count - 1 {
                return 1.0;
            }
            let value = generator.next(duration_ms * index as f64 / (count - 1) as f64).value;
            ((value / span) * 1e5).round() / 1e5
        })
        .collect();
    WallReflowCurve { duration_ms, points }
}

/// The bravais curve: sampled on a full block's width (no block-internal
/// displacement exceeds it). BLOCK_COLS × pitch − gap.
pub fn bravais_reflow_curve() -> WallReflowCurve {
    let metrics = crate::bravais::bravais_metrics();
    let pitch = crate::lattice_wall::get_pitch(metrics);
    let span = f64::from(crate::lattice_wall::BLOCK_COLS) * pitch - metrics.gap;
    create_wall_reflow_curve(span)
}

/// BRAVAIS_REFLOW_MS — the reflow duration (649ms for the 128/8 grid).
pub fn bravais_reflow_ms() -> f64 {
    bravais_reflow_curve().duration_ms
}

// ---- useBravaisReflowDriver.ts: the pure track planning ----

pub const BRAVAIS_REFLOWING_ATTRIBUTE: &str = "data-bravais-reflowing";
pub const BRAVAIS_PLATE_LIVE_ATTRIBUTE: &str = "data-bravais-plate-live";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlateRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReflowTrack {
    pub from: PlateRect,
    pub to: PlateRect,
    pub start: f64,
    pub shape_id: String,
}

fn is_same_rect(a: &PlateRect, b: &PlateRect) -> bool {
    a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height
}

/// Where a slot rests when no reflow table holds it.
fn resting_rect(slot_key: &str, shape: &BravaisWallShape) -> Option<PlateRect> {
    let slot = shape_slot_from_key(shape, Some(slot_key))?;
    Some(PlateRect {
        x: slot.x,
        y: slot.y,
        width: slot.width,
        height: slot.height,
    })
}

fn is_track_done(track: &ReflowTrack, now: f64, reflow_ms: f64) -> bool {
    now - track.start >= reflow_ms
}

/// sampleReflowTrack — the rect at `now` (the spring never overshoots).
pub fn sample_reflow_track(track: &ReflowTrack, now: f64, ease: impl Fn(f64) -> f64, reflow_ms: f64) -> PlateRect {
    let progress = ((now - track.start) / reflow_ms).clamp(0.0, 1.0);
    if progress >= 1.0 {
        return track.to;
    }
    let eased = ease(progress);
    let mix = |from: f64, to: f64| from + (to - from) * eased;
    PlateRect {
        x: mix(track.from.x, track.to.x),
        y: mix(track.from.y, track.to.y),
        width: mix(track.from.width, track.to.width),
        height: mix(track.from.height, track.to.height),
    }
}

/// planReflowTracks — the reflow table changing previous→next starts a
/// track per slot from its currently drawn rect (mid-flight: the live
/// sample) to the new resting rect; unchanged ones drop out. Tracks planned
/// on another shape do not count as running.
pub fn plan_reflow_tracks(
    tracks: &HashMap<String, ReflowTrack>,
    previous: &HashMap<String, PlateRect>,
    next: &HashMap<String, PlateRect>,
    now: f64,
    shape: &BravaisWallShape,
    ease: impl Fn(f64) -> f64 + Copy,
    reflow_ms: f64,
) -> HashMap<String, ReflowTrack> {
    let mut out = HashMap::new();
    for (key, track) in tracks {
        if !is_track_done(track, now, reflow_ms) && track.shape_id == shape.id {
            out.insert(key.clone(), track.clone());
        }
    }
    let keys: std::collections::HashSet<String> = previous.keys().chain(next.keys()).cloned().collect();
    for key in keys {
        let resting = resting_rect(&key, shape);
        let running = out.get(&key).cloned();
        let from = match &running {
            Some(track) => Some(sample_reflow_track(track, now, ease, reflow_ms)),
            None => previous.get(&key).copied().or(resting),
        };
        let to = next.get(&key).copied().or(resting);
        let (Some(from), Some(to)) = (from, to) else {
            out.remove(&key);
            continue;
        };
        if is_same_rect(&from, &to) {
            out.remove(&key);
            continue;
        }
        out.insert(
            key,
            ReflowTrack {
                from,
                to,
                start: now,
                shape_id: shape.id.clone(),
            },
        );
    }
    out
}

/// splitStaleTracks — the wall changed shape: tracks planned on another
/// shape are void, their tiles settling on the current rect (the reflow
/// table's or the shape's resting rect; None when the shape has no such
/// slot). Same-shape tracks keep running.
pub fn split_stale_tracks(
    tracks: &HashMap<String, ReflowTrack>,
    reflow: &HashMap<String, PlateRect>,
    shape: &BravaisWallShape,
) -> (HashMap<String, ReflowTrack>, HashMap<String, Option<PlateRect>>) {
    let mut live = HashMap::new();
    let mut settled = HashMap::new();
    for (key, track) in tracks {
        if track.shape_id == shape.id {
            live.insert(key.clone(), track.clone());
            continue;
        }
        let rect = reflow.get(key).copied().or_else(|| resting_rect(key, shape));
        settled.insert(key.clone(), rect);
    }
    (live, settled)
}

/// The default block shape helper for callers without a shape in scope.
pub fn block_shape() -> BravaisWallShape {
    bravais_block_shape()
}

/// `bravais_reflow_curve()` as a plain copyable easing fn: the curve is a
/// constant, so it is cached once process-wide.
pub fn bravais_reflow_ease(progress: f64) -> f64 {
    static POINTS: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let points = POINTS.get_or_init(|| bravais_reflow_curve().points);
    if progress <= 0.0 {
        return points[0];
    }
    if progress >= 1.0 {
        return 1.0;
    }
    let position = progress * (points.len() - 1) as f64;
    let index = position.floor() as usize;
    points[index] + (points[index + 1] - points[index]) * (position - index as f64)
}
