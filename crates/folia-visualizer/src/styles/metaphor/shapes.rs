//! Metaballs and ornaments (`metaphorShapes.ts`): one plan per cue — tone clouds, distant ink
//! masses with orbiting droplets, edge-hugging drops, accent metaballs over the glyphs, rings —
//! plus collisions (two ink balls accelerating at each other, bursting into spiral fragments)
//! and the particle pairs freshly sung glyphs release. Everything is a direct function of
//! playback time: no integration, so seeking and pausing are exact.
//!
//! The instance layout matches the shader: ten floats per shape — position 2, half-axes 2,
//! rotation 1, ink/tone/accent 3, shape kind 1, its parameter 1.

use super::Rng;
use super::layout::{Glyph, Rect};

pub const SHAPE_STRIDE: usize = 10;
pub const SHAPE_CAPACITY: usize = 1024;
/// Instances reserved for the per-frame computed ones (glyph pairs, collisions, beat rings).
pub const DYNAMIC_RESERVE: usize = 384;
/// A cue's plan is capped so the dynamic shapes keep their room.
const PLAN_LIMIT: usize = 80;

pub const SHAPE_BLOB: f32 = 0.0;
pub const SHAPE_RING: f32 = 1.0;
pub const SHAPE_BAR: f32 = 2.0;
/// Arc: sx is the cell half side (the arc runs at 0.9 of it), sy the weight multiplier,
/// param the half angle as a fraction of π (1 is a full circle).
pub const SHAPE_ARC: f32 = 3.0;
/// Wave: sx the half length, sy the cell half height, param the half-wave count.
pub const SHAPE_WAVE: f32 = 4.0;

const TAU: f64 = std::f64::consts::TAU;
/// The flow tuning's maximum: plans leave room for drift at full flow.
const MAX_FLOW: f64 = 2.0;

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub shape: f32,
    pub x: f64,
    pub y: f64,
    pub sx: f64,
    pub sy: f64,
    pub param: f64,
    /// Seconds after the cue start when the shape appears.
    pub born: f64,
    pub rot: f64,
    pub ink: f64,
    pub tone: f64,
    pub accent: f64,
    /// Drift: amplitude per axis, angular frequencies, phases.
    pub amp_x: f64,
    pub amp_y: f64,
    pub w1: f64,
    pub w2: f64,
    pub p1: f64,
    pub p2: f64,
    /// Index of the shape this one orbits (droplets); -1 orbits its own position.
    pub parent: i32,
    pub orbit: f64,
    pub orbit_speed: f64,
    /// Constant orbit radius (otherwise it breathes nearer and farther).
    pub steady: bool,
    /// How much the shape swells with the audio level.
    pub pulse: f64,
}

pub fn static_shape(shape: f32) -> Shape {
    Shape {
        shape,
        x: 0.0,
        y: 0.0,
        sx: 1.0,
        sy: 1.0,
        param: 0.0,
        born: 0.0,
        rot: 0.0,
        ink: 0.0,
        tone: 0.0,
        accent: 0.0,
        amp_x: 0.0,
        amp_y: 0.0,
        w1: 0.0,
        w2: 0.0,
        p1: 0.0,
        p2: 0.0,
        parent: -1,
        orbit: 0.0,
        orbit_speed: 0.0,
        steady: false,
        pulse: 0.0,
    }
}

/// A line-art shape: no drift, no pulse.
pub fn line_shape(shape: f32, patch: impl FnOnce(&mut Shape)) -> Shape {
    let mut out = static_shape(shape);
    patch(&mut out);
    out
}

fn make(rng: &mut Rng, shape: f32, patch: impl FnOnce(&mut Shape)) -> Shape {
    let mut out = static_shape(shape);
    // One drift round-trip takes forty to a hundred seconds.
    out.w1 = 0.06 + rng.next() * 0.1;
    out.w2 = 0.06 + rng.next() * 0.1;
    out.p1 = rng.next() * TAU;
    out.p2 = rng.next() * TAU;
    patch(&mut out);
    out
}

#[derive(Clone, Copy)]
struct Stage {
    half_w: f64,
    half_h: f64,
    reach: f64,
}

fn stage_of(bounds: &Rect) -> Stage {
    let half_w = (bounds.x1 - bounds.x0) / 2.0;
    let half_h = (bounds.y1 - bounds.y0) / 2.0;
    Stage { half_w, half_h, reach: half_w.max(half_h).max(2.0) }
}

/// Walk from the center in a random direction until `pad` beyond the word box, then 0..far further.
fn outside_point(stage: &Stage, rng: &mut Rng, pad: f64, far: f64) -> (f64, f64) {
    let angle = rng.next() * TAU;
    let (cos, sin) = (angle.cos(), angle.sin());
    let edge = ((stage.half_w + pad) / cos.abs().max(0.001)).min((stage.half_h + pad) / sin.abs().max(0.001));
    let radius = edge + rng.next() * far;
    (cos * radius, sin * radius)
}

/// A cue's shape plan. Ink masses stay outside the word box (ink over ink hides the text); only
/// the accent metaballs cross it, and the develop pass draws ink over them so text stays readable.
pub fn plan_shapes(bounds: &Rect, rng: &mut Rng, amount: f64, interlude: bool) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let stage = stage_of(bounds);
    let (half_w, half_h, reach) = (stage.half_w, stage.half_h, stage.reach);
    let scale = amount * if interlude { 1.5 } else { 1.0 };
    let span = |rng: &mut Rng, min: f64, max: f64| min + rng.next() * (max - min);
    let count = |rng: &mut Rng, base: f64| (base * scale + rng.next() * 0.6 * scale.min(1.0)).round() as i32;
    let around = |rng: &mut Rng, min: f64, max: f64| {
        let angle = rng.next() * TAU;
        let radius = span(rng, min, max);
        (angle.cos() * radius * (half_w / reach + 0.6), angle.sin() * radius * (half_h / reach + 0.6))
    };

    for _ in 0..count(rng, 4.0) {
        let radius = span(rng, 0.5, 1.4) * reach;
        let (x, y) = around(rng, reach * 0.5, reach * 2.4);
        let tone = span(rng, 0.5, 1.0);
        let amp_x = span(rng, 0.3, 1.2);
        let amp_y = span(rng, 0.3, 1.0);
        shapes.push(make(rng, SHAPE_BLOB, |s| {
            s.x = x;
            s.y = y;
            s.sx = radius;
            s.sy = radius;
            s.tone = tone;
            s.amp_x = amp_x;
            s.amp_y = amp_y;
            s.pulse = 0.5;
        }));
    }

    // Interludes hold the line art: fewer, smaller ink masses so they do not swallow it.
    let masses = if interlude { count(rng, 1.2).min(2) } else { count(rng, 3.0) };
    for _ in 0..masses {
        let radius = if interlude { span(rng, 0.1, 0.24) } else { span(rng, 0.25, 0.7) } * reach;
        let amp_x = span(rng, 0.2, 0.9);
        let amp_y = span(rng, 0.2, 0.8);
        // Room covers the orbiting droplets (0.98 radius out), the swell and full-flow drift.
        let (x, y) = if interlude {
            around(rng, reach * 0.2, reach * 1.6)
        } else {
            outside_point(&stage, rng, radius * 1.4 + 0.2 + amp_x.max(amp_y) * MAX_FLOW, reach)
        };
        let parent = shapes.len() as i32;
        shapes.push(make(rng, SHAPE_BLOB, |s| {
            s.x = x;
            s.y = y;
            s.sx = radius;
            s.sy = radius;
            s.ink = 1.0;
            s.tone = 0.6;
            s.amp_x = amp_x;
            s.amp_y = amp_y;
            s.pulse = 1.0;
        }));
        for _ in 0..2 + (rng.next() * 2.0) as i32 {
            let small = radius * span(rng, 0.12, 0.3);
            let orbit = radius * span(rng, 0.55, 0.85);
            let direction = if rng.next() < 0.5 { -1.0 } else { 1.0 };
            let speed = direction * span(rng, 0.08, 0.22);
            shapes.push(make(rng, SHAPE_BLOB, |s| {
                s.sx = small;
                s.sy = small;
                s.ink = 1.0;
                s.parent = parent;
                s.orbit = orbit;
                s.orbit_speed = speed;
                s.pulse = 0.4;
            }));
        }
    }

    if !interlude {
        for _ in 0..count(rng, 4.0) {
            let radius = span(rng, 0.18, 0.45);
            let side = (rng.next() * 4.0) as i32;
            let along = span(rng, -1.0, 1.0);
            let out = span(rng, 0.35, 0.9);
            let (x, y) = if side < 2 {
                (along * half_w, if side == 0 { -1.0 } else { 1.0 } * (half_h + out))
            } else {
                (if side == 2 { -1.0 } else { 1.0 } * (half_w + out), along * half_h)
            };
            let amp = span(rng, 0.1, 0.45);
            let amp2 = span(rng, 0.1, 0.45);
            shapes.push(make(rng, SHAPE_BLOB, |s| {
                s.x = x;
                s.y = y;
                s.sx = radius;
                s.sy = radius;
                s.ink = 1.0;
                s.amp_x = amp;
                s.amp_y = amp2;
                s.pulse = 0.8;
            }));
        }
    }

    for _ in 0..count(rng, 1.6) {
        // Covers a word or two without swallowing the whole line.
        let radius = span(rng, 0.9, 1.5) * (half_w.min(half_h) * 0.9).clamp(0.45, 1.6);
        let x = span(rng, -0.9, 0.9) * half_w;
        let y = span(rng, -0.9, 0.9) * half_h;
        let amp_x = span(rng, 0.3, 0.9) * half_w.min(1.5);
        let amp_y = span(rng, 0.2, 0.6) * half_h.min(1.5);
        shapes.push(make(rng, SHAPE_BLOB, |s| {
            s.x = x;
            s.y = y;
            s.sx = radius;
            s.sy = radius;
            s.accent = 1.0;
            s.tone = 0.4;
            s.amp_x = amp_x;
            s.amp_y = amp_y;
            s.pulse = 1.0;
        }));
    }

    for _ in 0..count(rng, 0.8) {
        let radius = span(rng, 0.5, 1.5) * reach;
        let accent = rng.next() < 0.35;
        let (x, y) = around(rng, 0.0, reach * 2.0);
        let amp_x = span(rng, 0.0, 0.4);
        let amp_y = span(rng, 0.0, 0.4);
        shapes.push(make(rng, SHAPE_RING, |s| {
            s.x = x;
            s.y = y;
            s.sx = radius;
            s.sy = radius;
            s.ink = if accent { 0.0 } else { 1.0 };
            s.accent = if accent { 1.0 } else { 0.0 };
            s.amp_x = amp_x;
            s.amp_y = amp_y;
        }));
    }

    shapes.truncate(PLAN_LIMIT);
    shapes
}

/// Merge several plans into one. Droplet parents are indices inside their own plan, so plans
/// appended after others shift them by the preceding lengths.
pub fn join_shapes(groups: &[&[Shape]]) -> Vec<Shape> {
    let mut joined = Vec::new();
    for group in groups {
        let base = joined.len() as i32;
        for shape in group.iter() {
            let mut shape = *shape;
            if shape.parent >= 0 && base > 0 {
                shape.parent += base;
            }
            joined.push(shape);
        }
    }
    joined
}

/// Write one shape into the instance data, returning the next free index.
pub fn put_shape(
    out: &mut [f32],
    count: usize,
    shape: f32,
    x: f64,
    y: f64,
    sx: f64,
    sy: f64,
    rot: f64,
    ink: f64,
    tone: f64,
    accent: f64,
    param: f64,
) -> usize {
    if count >= SHAPE_CAPACITY {
        return count;
    }
    let at = count * SHAPE_STRIDE;
    out[at] = x as f32;
    out[at + 1] = y as f32;
    out[at + 2] = sx as f32;
    out[at + 3] = sy as f32;
    out[at + 4] = rot as f32;
    out[at + 5] = ink as f32;
    out[at + 6] = tone as f32;
    out[at + 7] = accent as f32;
    out[at + 8] = shape;
    out[at + 9] = param as f32;
    count + 1
}

/// Write the plan as it looks at `time`. `audio` is 0..1, `flow` the drift multiplier;
/// `since` is how long the cue has run — shapes not yet born are skipped.
pub fn write_shapes(
    shapes: &[Shape],
    time: f64,
    audio: f64,
    flow: f64,
    out: &mut [f32],
    since: f64,
    limit: usize,
) -> usize {
    // The caller chooses the limit (the runtime passes CAPACITY-DYNAMIC_RESERVE); the
    // original does not clamp a larger custom reservation back down.
    let limit = limit.min(SHAPE_CAPACITY);
    let mut count = 0;
    let mut xs = Vec::with_capacity(shapes.len());
    let mut ys = Vec::with_capacity(shapes.len());
    for shape in shapes {
        if count >= limit {
            break;
        }
        let mut x = shape.x + shape.amp_x * flow * (time * shape.w1 + shape.p1).sin();
        let mut y = shape.y + shape.amp_y * flow * (time * shape.w2 + shape.p2).cos();
        if shape.orbit > 0.0 {
            let angle = time * shape.orbit_speed + shape.p1;
            let radius =
                if shape.steady { shape.orbit } else { shape.orbit * (0.8 + 0.35 * (time * 0.3 + shape.p2).sin()) };
            let (px, py) =
                if shape.parent >= 0 { (xs[shape.parent as usize], ys[shape.parent as usize]) } else { (x, y) };
            x = px + angle.cos() * radius;
            y = py + angle.sin() * radius;
        }
        xs.push(x);
        ys.push(y);
        if shape.born > since {
            continue;
        }
        let swell = 1.0 + shape.pulse * (0.06 * (time * 0.4 + shape.p2).sin() + 0.14 * audio);
        count = put_shape(
            out,
            count,
            shape.shape,
            x,
            y,
            shape.sx * swell,
            shape.sy * swell,
            shape.rot,
            shape.ink,
            shape.tone,
            shape.accent,
            shape.param,
        );
    }
    count
}

/// A fragment thrown out on a spiral track.
#[derive(Clone, Copy, Debug)]
pub struct Fragment {
    /// Departure direction, radians.
    pub dir: f64,
    /// Radians turned per unit travelled: sign picks the spiral side, small fragments turn faster.
    pub curl: f64,
    pub range: f64,
    pub size: f64,
    pub life: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Collision {
    /// The impact moment, in cue time.
    pub time: f64,
    pub x: f64,
    pub y: f64,
    /// The direction the two ink balls arrive along.
    pub angle: f64,
    /// This collision's scale: ball sizes, approach distance and fragment ranges derive from it.
    pub unit: f64,
    pub fragments: [Fragment; MAX_FRAGMENTS],
    pub fragment_count: usize,
}

pub const MAX_FRAGMENTS: usize = 14;

/// Approach duration: almost still at first, accelerating.
pub const COLLISION_APPROACH: f64 = 2.6;
/// How long fragments live after the impact at most.
pub const COLLISION_LIFE: f64 = 6.5;
const TRAIL_DOTS: usize = 5;
const TRAIL_GAP: f64 = 0.3;

/// A cue's collisions at the given impact times. Impacts stay outside the word box (centered in
/// interludes); fragments are small enough not to cover text as they pass.
pub fn plan_collisions(bounds: &Rect, rng: &mut Rng, times: &[f64], amount: f64, interlude: bool) -> Vec<Collision> {
    if amount <= 0.0 {
        return Vec::new();
    }
    let stage = stage_of(bounds);
    let span = |rng: &mut Rng, min: f64, max: f64| min + rng.next() * (max - min);
    times
        .iter()
        .map(|time| {
            let unit = (stage.reach * 0.32).max(1.0) * span(rng, 0.8, 1.2);
            let (x, y) = if interlude {
                (span(rng, -0.5, 0.5) * stage.half_w, span(rng, -0.5, 0.5) * stage.half_h)
            } else {
                outside_point(&stage, rng, unit * 0.9, stage.reach * 0.5)
            };
            let total = (span(rng, 5.0, 9.0) * amount.min(1.5)).round().max(3.0) as usize;
            let mut fragments = [Fragment { dir: 0.0, curl: 0.0, range: 0.0, size: 0.0, life: 0.0 }; MAX_FRAGMENTS];
            let fragment_count = total.min(MAX_FRAGMENTS);
            for fragment in fragments.iter_mut().take(fragment_count) {
                let size = span(rng, 0.05, 0.15);
                *fragment = Fragment {
                    dir: rng.next() * TAU,
                    curl: if rng.next() < 0.5 { -1.0 } else { 1.0 } * span(rng, 0.5, 1.2) * (0.16 / (size + 0.04)),
                    range: unit * span(rng, 1.2, 3.2),
                    size: unit * size,
                    life: span(rng, 3.5, COLLISION_LIFE),
                };
            }
            Collision { time: *time, x, y, angle: rng.next() * TAU, unit, fragments, fragment_count }
        })
        .collect()
}

/// Write the collisions as they look at `time`, continuing from `offset`.
pub fn write_collisions(collisions: &[Collision], time: f64, out: &mut [f32], offset: usize) -> usize {
    let mut count = offset;
    for hit in collisions {
        let since = time - hit.time;
        if since < -COLLISION_APPROACH || since >= COLLISION_LIFE {
            continue;
        }
        let (cos, sin) = (hit.angle.cos(), hit.angle.sin());
        if since < 0.0 {
            // Accelerating approach: distance left shrinks as 1 - u³, trailing three shrinking dots.
            for dot in 0..=3 {
                let u = 1.0 + since / COLLISION_APPROACH - dot as f64 * 0.035;
                if u < 0.0 {
                    continue;
                }
                let left = hit.unit * 5.0 * (1.0 - u * u * u);
                let radius = hit.unit * if dot == 0 { 0.22 } else { 0.13 - dot as f64 * 0.025 };
                count = put_shape(
                    out,
                    count,
                    SHAPE_BLOB,
                    hit.x + cos * left,
                    hit.y + sin * left,
                    radius,
                    radius,
                    0.0,
                    1.0,
                    0.3,
                    0.0,
                    0.0,
                );
                count = put_shape(
                    out,
                    count,
                    SHAPE_BLOB,
                    hit.x - cos * left,
                    hit.y - sin * left,
                    radius,
                    radius,
                    0.0,
                    1.0,
                    0.3,
                    0.0,
                    0.0,
                );
            }
            continue;
        }
        // The impact: an ink burst that collapses back, a shock ring spreading (ink first, tone later).
        let burst = hit.unit * 0.95 * (-since * 1.6).exp();
        if burst > hit.unit * 0.04 {
            count = put_shape(out, count, SHAPE_BLOB, hit.x, hit.y, burst, burst, 0.0, 1.0, 0.8, 0.0, 0.0);
        }
        if since < 4.0 {
            let ring = hit.unit * (0.35 + 2.6 * (1.0 - (-since * 0.55).exp()));
            count = put_shape(
                out,
                count,
                SHAPE_RING,
                hit.x,
                hit.y,
                ring,
                ring,
                0.0,
                if since < 2.2 { 1.0 } else { 0.0 },
                1.0,
                0.0,
                0.0,
            );
        }
        for fragment in hit.fragments.iter().take(hit.fragment_count) {
            for dot in 0..=TRAIL_DOTS {
                let age = since - dot as f64 * TRAIL_GAP;
                if age < 0.0 || age >= fragment.life {
                    continue;
                }
                // Ever slower; the turned angle is proportional to the distance travelled,
                // so the track is an inward-curling spiral.
                let travelled = fragment.range * (1.0 - (-age * 0.6).exp());
                let angle = fragment.dir + (fragment.curl * travelled) / hit.unit;
                let fade = 1.0 - age / fragment.life;
                let radius = fragment.size * fade * if dot == 0 { 1.0 } else { 0.6 - dot as f64 * 0.07 };
                count = put_shape(
                    out,
                    count,
                    SHAPE_BLOB,
                    hit.x + angle.cos() * travelled,
                    hit.y + angle.sin() * travelled,
                    radius,
                    radius,
                    0.0,
                    1.0,
                    0.25,
                    0.0,
                    0.0,
                );
            }
        }
    }
    count
}

const PAIR_LIFE: f64 = 3.6;

/// Freshly sung glyphs release a pair of particles in opposite directions, spiralling opposite
/// ways, slowing and shrinking. Writes after `offset`.
pub fn write_pairs(glyphs: &[Glyph], time: f64, out: &mut [f32], offset: usize) -> usize {
    let mut count = offset;
    for glyph in glyphs {
        let age = time - glyph.t0;
        if age < 0.0 || age >= PAIR_LIFE {
            continue;
        }
        let life = age / PAIR_LIFE;
        let travelled = glyph.size * (0.4 + 1.5 * (1.0 - (-age * 0.7).exp()));
        let radius = glyph.size * (0.07 + glyph.seed * 0.05) * (1.0 - life * life);
        let curl = 0.9 + glyph.seed * 1.4;
        let ink = if glyph.accent { 0.0 } else { 1.0 };
        let accent = if glyph.accent { 1.0 } else { 0.0 };
        for side in [1.0, -1.0] {
            let angle = glyph.seed * TAU
                + if side > 0.0 { 0.0 } else { std::f64::consts::PI }
                + (side * curl * travelled) / glyph.size;
            count = put_shape(
                out,
                count,
                SHAPE_BLOB,
                glyph.x + angle.cos() * travelled,
                glyph.y + angle.sin() * travelled,
                radius,
                radius,
                0.0,
                ink,
                0.3,
                accent,
                0.0,
            );
        }
    }
    count
}
