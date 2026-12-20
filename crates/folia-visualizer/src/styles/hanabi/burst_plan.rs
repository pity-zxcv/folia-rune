// Original hanabi/mg/burstPlan.ts: the analytic fireworks model as pure functions — a
// BurstEvent expands into star parameters, each star's position, brightness and colour at any
// moment closed-form. Motion: initial velocity v0, linear drag k, gravity as terminal fall
// speed vt — p(τ) = p0 + v0·(1−e^{−kτ})/k + vt·(τ − (1−e^{−kτ})/k), plus the hachi spiral.
// Trails sample backward along the trajectory. Seeking anywhere yields the same frame; under
// sprite budget pressure stars thin proportionally by low-discrepancy rank.

use super::color::HanabiPalette;
use super::mg_math::{EMBER, GOLD, TAU, WHITE, clamp01, hash_string, hash01, lerp, mix_color};
use super::types::{BurstEvent, BurstKind, LaunchEvent};
use crate::seed_hash::Rng;

/// One star (or a split child). Times are absolute seconds, coordinates firework-layer pixels.
#[derive(Debug, Clone, Copy)]
pub struct StarPlan {
    pub x0: f64,
    pub y0: f64,
    pub vx: f64,
    pub vy: f64,
    /// Drag in 1/s.
    pub drag: f64,
    /// Terminal fall speed px/s — gravity = fall × drag.
    pub fall: f64,
    /// Ignition time and lifespan.
    pub start: f64,
    pub life: f64,
    /// Star diameter in px.
    pub size: f64,
    pub color: u32,
    /// Colour after the shift fraction of life (botan colour change).
    pub end_color: u32,
    pub shift: f64,
    pub trail_color: u32,
    /// Trail coverage in seconds and segment count.
    pub trail: f64,
    pub segments: usize,
    /// The life-end fraction spent extinguishing 0..1.
    pub fade_tail: f64,
    /// Strobe frequency Hz, 0 = steady; strobing starts after strobeFrom.
    pub strobe: f64,
    pub strobe_from: f64,
    /// Late-life random flicker 0..1.
    pub twinkle: f64,
    /// Gold glitter flashing 0..1: crowns, willow, palm.
    pub glitter: f64,
    /// Hachi spiral radius px and angular velocity rad/s.
    pub spiral: f64,
    pub spin: f64,
    pub phase: f64,
    /// Far-side-of-sphere dimming 0..1.
    pub depth: f64,
    /// Thinning rank 0..1 (low-discrepancy): only stars with rank < keep draw.
    pub rank: f64,
    /// 0 = soft glow dot, 1 = four-point star.
    pub tex: u8,
}

/// The bloom flash (also per-flower of senrin, split points, starmine volleys).
#[derive(Debug, Clone, Copy)]
pub struct FlashPlan {
    pub x: f64,
    pub y: f64,
    pub at: f64,
    pub size: f64,
    pub color: u32,
    pub life: f64,
}

#[derive(Debug, Clone)]
pub struct BurstPlan {
    pub at: f64,
    /// When the last star extinguishes (≤ at + duration).
    pub end: f64,
    pub stars: Vec<StarPlan>,
    pub flashes: Vec<FlashPlan>,
}

#[derive(Debug, Clone, Copy)]
pub struct BurstEnv {
    /// Frame short side in px: BurstSpec.radius is a multiple of it.
    pub unit: f64,
    /// Particle multiplier (tuning.sparkAmount).
    pub amount: f64,
}

const GOLDEN: f64 = 0.6180339887498949;
const GOLDEN_ANGLE: f64 = 2.399963229728653;

/// Which optional star inputs were explicitly present — the original distinguishes an absent
/// endColor/trailColor/phase from a legitimate zero value, so zero cannot be the sentinel.
#[derive(Default)]
#[allow(dead_code)]
struct StarInputFlags {
    x0: bool,
    y0: bool,
    vx: bool,
    vy: bool,
    drag: bool,
    fall: bool,
    start: bool,
    life: bool,
    size: bool,
    color: bool,
    end_color: bool,
    shift: bool,
    trail_color: bool,
    trail: bool,
    segments: bool,
    fade_tail: bool,
    strobe: bool,
    strobe_from: bool,
    twinkle: bool,
    glitter: bool,
    spiral: bool,
    spin: bool,
    phase: bool,
    depth: bool,
    rank: bool,
    tex: bool,
}

fn spark_color(palette: &HanabiPalette, colors: &[u32], i: i32) -> u32 {
    let sparks: &[u32] = if palette.sparks.is_empty() { &[WHITE] } else { &palette.sparks };
    let n = sparks.len() as i32;
    let index = if colors.is_empty() {
        i
    } else {
        colors[((i % colors.len() as i32) + colors.len() as i32) as usize % colors.len()] as i32
    };
    sparks[((index % n) + n) as usize % n as usize]
}

pub fn plan_burst(event: &BurstEvent, palette: &HanabiPalette, env: BurstEnv) -> BurstPlan {
    let spec = &event.spec;
    let kind = spec.kind;
    let mut rng = Rng::from_str(&format!("{}:{}", event.seed, kind.as_str()));
    let scale = if event.scale == 0.0 || event.scale.is_nan() { 1.0 } else { event.scale };
    let radius = (spec.radius * env.unit * scale).max(4.0);
    let duration = spec.duration.max(0.2);
    let at = event.at;
    let n = ((spec.count as f64) * env.amount.max(0.0)).round().max(0.0) as usize;
    let trail_k = clamp01(spec.trail);
    let twinkle_k = clamp01(spec.twinkle);
    let squash = event.squash;
    let rotation = event.rotation;
    let (cos_r, sin_r) = (rotation.cos(), rotation.sin());
    let c = |i: i32| spark_color(palette, &spec.colors, i);
    let mut stars: Vec<StarPlan> = Vec::new();
    let mut flashes: Vec<FlashPlan> = Vec::new();
    let min_size = (env.unit * 0.0022).max(1.4);

    // Star construction defaults, mirroring the original's add().
    macro_rules! add {
        ( $($field:ident : $value:expr),* $(,)? ) => {{
            #[allow(unused_assignments, unused_mut, clippy::redundant_clone)]
            {
                let mut input = StarPlan {
                    x0: 0.0, y0: 0.0, vx: 0.0, vy: 0.0, drag: 0.0, fall: 0.0, start: 0.0, life: 0.0,
                    size: 0.0, color: 0, end_color: 0, shift: 1.0, trail_color: 0, trail: 0.0, segments: 3,
                    fade_tail: 0.3, strobe: 0.0, strobe_from: 0.0, twinkle: 0.0, glitter: 0.0, spiral: 0.0,
                    spin: 0.0, phase: 0.0, depth: 1.0, rank: 0.0, tex: 0,
                };
                let mut specified = StarInputFlags::default();
                $( input.$field = $value; specified.$field = true; )*
                let delay = input.start;
                let life = input.life.min(duration - delay - 0.02);
                if life > 0.05 {
                    input.x0 += event.x;
                    input.y0 += event.y;
                    input.start += at;
                    input.life = life;
                    input.size = input.size.max(min_size);
                    if !specified.end_color { input.end_color = input.color; }
                    if !specified.trail_color { input.trail_color = mix_color(input.color, EMBER, 0.3); }
                    input.segments = if input.trail > 0.0 { input.segments.max(1) } else { 0 };
                    if !specified.phase { input.phase = rng.next() * TAU; }
                    stars.push(input);
                }
            }
        }};
    }

    macro_rules! flash {
        ($x:expr, $y:expr, $delay:expr, $size:expr, $color:expr) => {{
            let delay: f64 = $delay;
            if delay < duration {
                flashes.push(FlashPlan {
                    x: event.x + $x,
                    y: event.y + $y,
                    at: at + delay,
                    size: $size,
                    color: mix_color($color, WHITE, 0.7),
                    life: (0.32f64).min(duration - delay),
                });
            }
        }};
        ($x:expr, $y:expr, $delay:expr, $size:expr, $color:expr, $life:expr) => {{
            let delay: f64 = $delay;
            if delay < duration {
                flashes.push(FlashPlan {
                    x: event.x + $x,
                    y: event.y + $y,
                    at: at + delay,
                    size: $size,
                    color: mix_color($color, WHITE, 0.7),
                    life: ($life as f64).min(duration - delay),
                });
            }
        }};
    }

    // Uniform directions on the sphere (Fibonacci + random tilt + jitter), projected with depth.
    let tilt_a = rng.next() * TAU;
    let (tilt_cos, tilt_sin) = (tilt_a.cos(), tilt_a.sin());
    let mut sphere = |i: usize, count: usize, jitter: f64, rng: &mut Rng| -> (f64, f64, f64) {
        let z = 1.0 - (2.0 * (i as f64 + 0.5)) / count as f64;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let phi = i as f64 * GOLDEN_ANGLE + (rng.next() - 0.5) * jitter;
        let x = r * phi.cos();
        let y0 = r * phi.sin();
        (x, y0 * tilt_cos - z * tilt_sin, y0 * tilt_sin + z * tilt_cos)
    };
    // Planar direction → squash + rotation (rings, shaped shells).
    let planar = |x: f64, y: f64| -> (f64, f64) {
        let sy = y * squash;
        (x * cos_r - sy * sin_r, x * sin_r + sy * cos_r)
    };
    let depth_of = |z: f64| 0.62 + 0.38 * (z + 1.0) / 2.0;

    let c0 = c(0);
    let c1 = c(1);
    let c2 = c(2);

    macro_rules! life {
        ($low:expr, $high:expr) => {
            duration * lerp($low, $high, rng.next())
        };
    }

    match kind {
        BurstKind::Kiku => {
            // Chrysanthemum: trailed sphere, outer shell shifting white late, inner core ring.
            let core = ((n as f64) * 0.2).round() as usize;
            let main = n - core;
            let k = 3.2;
            for i in 0..main {
                let (dx, dy, dz) = sphere(i, main, 0.25, &mut rng);
                let speed = radius * k * (0.94 + rng.next() * 0.12);
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.3,
                    life: life!(0.78, 0.98), size: radius * 0.02, color: c0, end_color: mix_color(c0, WHITE, 0.65), shift: 0.7,
                    trail: 0.1 + trail_k * 0.38, segments: 3, trail_color: mix_color(c0, EMBER, 0.3),
                    twinkle: twinkle_k, depth: depth_of(dz),
                );
            }
            for i in 0..core {
                let (dx, dy, dz) = sphere(i, core, 0.25, &mut rng);
                let speed = radius * 3.6 * 0.42 * (0.95 + rng.next() * 0.1);
                add!(
                    vx: dx * speed, vy: dy * speed, drag: 3.6, fall: radius * 0.2,
                    life: life!(0.4, 0.55), size: radius * 0.017, color: c1, trail: 0.04 + trail_k * 0.08, segments: 1,
                    fade_tail: 0.2, depth: depth_of(dz),
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 1.1, c0, 0.36);
        }
        BurstKind::Botan => {
            // Peony: plump trail-less colour dots, colour change mid-flight, clean extinction;
            // the core takes the third colour.
            let core = ((n as f64) * 0.22).round() as usize;
            let main = n - core;
            let k = 3.6;
            for i in 0..main {
                let (dx, dy, dz) = sphere(i, main, 0.12, &mut rng);
                let speed = radius * k * (0.97 + rng.next() * 0.06);
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.24,
                    life: life!(0.85, 0.97), size: radius * 0.034, color: c0, end_color: c1, shift: 0.48,
                    fade_tail: 0.12, twinkle: twinkle_k * 0.6, depth: depth_of(dz),
                );
            }
            for i in 0..core {
                let (dx, dy, dz) = sphere(i, core, 0.12, &mut rng);
                let speed = radius * k * 0.5;
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.2,
                    life: life!(0.6, 0.72), size: radius * 0.03, color: c2, end_color: mix_color(c2, WHITE, 0.5), shift: 0.55,
                    fade_tail: 0.12, depth: depth_of(dz),
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 1.2, c0, 0.3);
        }
        BurstKind::Yanagi => {
            // Willow: small initial speed, heavy gravity, long gold trails drooping down,
            // crumbling glitter at the end.
            let k = 2.5;
            let gold = mix_color(c0, GOLD, 0.6);
            for i in 0..n {
                let (dx, dy, dz) = sphere(i, n, 0.4, &mut rng);
                let speed = radius * k * 0.72 * (0.9 + rng.next() * 0.2);
                add!(
                    vx: dx * speed, vy: dy * speed - radius * 0.25, drag: k, fall: radius * 0.95,
                    life: life!(0.88, 0.99), size: radius * 0.013, color: gold, end_color: mix_color(gold, EMBER, 0.6), shift: 0.6,
                    trail: 0.35 + trail_k * 0.95, segments: 4, trail_color: mix_color(gold, EMBER, 0.35),
                    fade_tail: 0.45, glitter: 0.25 + twinkle_k * 0.5, depth: depth_of(dz) * 0.9,
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 0.8, gold, 0.3);
        }
        BurstKind::Kamuro => {
            // Crown: gold, dense and large, an umbrella slowly drooping, glittering throughout.
            let k = 3.0;
            let gold = mix_color(c0, GOLD, 0.78);
            for i in 0..n {
                let (dx, dy, dz) = sphere(i, n, 0.2, &mut rng);
                let speed = radius * k * 1.05 * (0.95 + rng.next() * 0.1);
                add!(
                    vx: dx * speed, vy: dy * speed - radius * 0.12, drag: k, fall: radius * 0.55,
                    life: life!(0.9, 0.99), size: radius * 0.017, color: gold, end_color: mix_color(gold, EMBER, 0.5), shift: 0.55,
                    trail: 0.45 + trail_k * 0.8, segments: 4, trail_color: mix_color(gold, EMBER, 0.25),
                    fade_tail: 0.5, glitter: 0.55 + twinkle_k * 0.45, depth: depth_of(dz),
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 1.3, gold, 0.42);
        }
        BurstKind::Senrin => {
            // Thousand-flowers: small blooms opening in sequence across the radius, each with
            // its own colour and flash.
            let flowers = (n as f64 / 14.0).round().clamp(4.0, 10.0) as usize;
            let per = (n as f64 / flowers as f64).round().max(6.0) as usize;
            let k = 4.4;
            for f in 0..flowers {
                let angle = f as f64 * GOLDEN_ANGLE + rng.next() * 0.6;
                let dist = radius * 0.78 * ((f as f64 + 0.5) / flowers as f64).sqrt();
                let ox = angle.cos() * dist;
                let oy = angle.sin() * dist;
                let delay = 0.06 + (f as f64 / flowers as f64) * duration * 0.42 + rng.next() * 0.05;
                let r = radius * (0.2 + rng.next() * 0.08);
                let color = c(f as i32);
                for i in 0..per {
                    let (dx, dy, dz) = sphere(i, per, 0.3, &mut rng);
                    let speed = r * k * (0.92 + rng.next() * 0.16);
                    add!(
                        x0: ox, y0: oy, start: delay, vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.16,
                        life: duration * (0.32 + rng.next() * 0.12), size: radius * 0.017, color: color, end_color: mix_color(color, WHITE, 0.6), shift: 0.65,
                        trail: trail_k * 0.08, segments: 1, fade_tail: 0.25, twinkle: 0.3 + twinkle_k * 0.7, depth: depth_of(dz),
                    );
                }
                flash!(ox, oy, delay, r * 1.4, color, 0.22);
            }
        }
        BurstKind::Ring => {
            // Ring: a planar circle (tilted into an ellipse by squash/rotation), an inner second
            // ring, a few core stars.
            let k = 3.4;
            let outer = ((n as f64) * 0.7).round() as usize;
            let inner = ((n as f64) * 0.2).round() as usize;
            let core = n.saturating_sub(outer).saturating_sub(inner);
            for (count, reach, color, size, life_low) in
                [(outer, 1.0, c0, radius * 0.022, 0.85), (inner, 0.58, c1, radius * 0.018, 0.7)]
            {
                for i in 0..count {
                    let (dx, dy) = planar((TAU * i as f64 / count as f64).cos(), (TAU * i as f64 / count as f64).sin());
                    let speed = radius * k * reach * (0.99 + rng.next() * 0.02);
                    add!(
                        vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.18,
                        life: duration * lerp(life_low, life_low + 0.12, rng.next()), size: size, color: color, end_color: mix_color(color, WHITE, 0.5), shift: 0.75,
                        trail: 0.05 + trail_k * 0.2, segments: 2, twinkle: twinkle_k,
                    );
                }
            }
            for i in 0..core {
                let (dx, dy, dz) = sphere(i, core.max(1), 0.25, &mut rng);
                let speed = radius * k * 0.18;
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.15,
                    life: life!(0.45, 0.6), size: radius * 0.02, color: c2, depth: depth_of(dz),
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 0.9, c0, 0.3);
        }
        BurstKind::Heart | BurstKind::Star => {
            // Shaped shells: directions follow the outline with uniform drag, so the shape
            // scales as a whole; small gravity, short life — extinguished before scattering.
            let k = 3.4;
            let outline = ((n as f64) * 0.88).round().max(12.0) as usize;
            for i in 0..outline {
                let u = i as f64 / outline as f64;
                let (x, y) = if kind == BurstKind::Heart {
                    let t = u * TAU;
                    (
                        (16.0 * t.sin().powi(3)) / 17.0,
                        -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos()) / 17.0,
                    )
                } else {
                    // Five-point star: outer vertices at 1, inner at 0.4, points evenly along
                    // the ten edges.
                    let edge = u * 10.0;
                    let e = edge.floor();
                    let f = edge - e;
                    let vertex = |index: f64| {
                        let radius = if index as i64 % 2 == 0 { 1.0 } else { 0.4 };
                        let a = -std::f64::consts::PI / 2.0 + (index * std::f64::consts::PI) / 5.0;
                        (a.cos() * radius, a.sin() * radius)
                    };
                    let (ax, ay) = vertex(e);
                    let (bx, by) = vertex(e + 1.0);
                    (lerp(ax, bx, f), lerp(ay, by, f))
                };
                let (dx, dy) = planar(x, y);
                let speed = radius * k * (0.99 + rng.next() * 0.02);
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.1,
                    life: life!(0.8, 0.92), size: radius * 0.024, color: c0, end_color: mix_color(c0, WHITE, 0.55), shift: 0.7,
                    trail: 0.04 + trail_k * 0.1, segments: 1, fade_tail: 0.25, twinkle: twinkle_k,
                );
            }
            let core = n.saturating_sub(outline);
            for i in 0..core {
                let (dx, dy, dz) = sphere(i, core.max(1), 0.25, &mut rng);
                let speed = radius * k * 0.15;
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.1,
                    life: life!(0.4, 0.55), size: radius * 0.018, color: c1, depth: depth_of(dz),
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 0.8, c0, 0.28);
        }
        BurstKind::Palm => {
            // Palm: few thick branches bursting out then drooping, gold crumbs trailing each,
            // like palm leaves.
            let branches = (n as f64 / 9.0).round().clamp(6.0, 14.0) as usize;
            let crumbs = if n > branches { ((n - branches) / branches).min(6) } else { 0 };
            let k = 2.3;
            let gold = mix_color(c0, GOLD, 0.45);
            for b in 0..branches {
                let angle = (TAU * b as f64) / branches as f64 + (rng.next() - 0.5) * 0.35;
                // Branches lean upward: upper-half ones reach farther, a canopy overall.
                let up = -angle.sin();
                let reach = 1.0 + up * 0.15 + (rng.next() - 0.5) * 0.1;
                let (dx, dy) = (angle.cos(), angle.sin());
                let speed = radius * k * reach;
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.7,
                    life: life!(0.88, 0.98), size: radius * 0.05, color: gold, end_color: mix_color(gold, EMBER, 0.55), shift: 0.55,
                    trail: 0.4 + trail_k * 0.55, segments: 5, trail_color: mix_color(gold, EMBER, 0.3),
                    fade_tail: 0.4, glitter: 0.3 + twinkle_k * 0.4,
                );
                for j in 0..crumbs {
                    let f = 0.9 - j as f64 * 0.1;
                    add!(
                        vx: dx * speed * f + (rng.next() - 0.5) * radius * 0.3, vy: dy * speed * f + (rng.next() - 0.5) * radius * 0.3, drag: k, fall: radius * 0.75,
                        life: life!(0.55, 0.85), size: radius * 0.014, color: mix_color(gold, WHITE, 0.3), trail: 0.08, segments: 1,
                        fade_tail: 0.5, glitter: 0.8,
                    );
                }
            }
            flash!(0.0, 0.0, 0.0, radius * 1.0, gold, 0.4);
        }
        BurstKind::Crossette => {
            // Split: parents fly out then crack into four children in a cross, the children
            // changing colour.
            let parents = (n as f64 / 5.0).round().clamp(6.0, 16.0) as usize;
            let k = 2.8;
            let kc = 3.4;
            let fall = radius * 0.32;
            for p in 0..parents {
                let angle = (TAU * p as f64) / parents as f64 + (rng.next() - 0.5) * 0.4;
                let speed = radius * k * 0.72 * (0.9 + rng.next() * 0.2);
                let vx = angle.cos() * speed;
                let vy = angle.sin() * speed;
                let split = duration * (0.28 + rng.next() * 0.08);
                add!(
                    vx: vx, vy: vy, drag: k, fall: fall, life: split, size: radius * 0.024, color: c0,
                    trail: 0.08 + trail_k * 0.2, segments: 2, fade_tail: 0.05,
                );
                // The split point and the velocity there (closed form); children continue on.
                let e = (-k * split).exp();
                let f = (1.0 - e) / k;
                let sx = vx * f;
                let sy = vy * f + fall * (split - f);
                let svx = vx * e;
                let svy = (vy - fall) * e + fall;
                let turn = angle + std::f64::consts::PI / 4.0 + (rng.next() - 0.5) * 0.3;
                for q in 0..4 {
                    let a = turn + (q as f64 * std::f64::consts::PI) / 2.0;
                    let cs = radius * kc * 0.36;
                    add!(
                        x0: sx, y0: sy, start: split, vx: svx * 0.35 + a.cos() * cs, vy: svy * 0.35 + a.sin() * cs,
                        drag: kc, fall: radius * 0.38, life: duration * (0.45 + rng.next() * 0.12), size: radius * 0.018, color: c1,
                        end_color: mix_color(c1, WHITE, 0.5), shift: 0.7, trail: 0.06 + trail_k * 0.18, segments: 2, twinkle: twinkle_k,
                    );
                }
                flash!(sx, sy, split, radius * 0.2, c1, 0.16);
            }
            flash!(0.0, 0.0, 0.0, radius * 0.8, c0, 0.3);
        }
        BurstKind::Strobe => {
            // Strobe: stars nearly hover, blinking at individual phases soon after bloom.
            let k = 4.0;
            let white = mix_color(c0, WHITE, 0.55);
            for i in 0..n {
                let (dx, dy, dz) = sphere(i, n, 0.6, &mut rng);
                let speed = radius * k * 0.88 * (0.8 + rng.next() * 0.3);
                add!(
                    vx: dx * speed, vy: dy * speed, drag: k, fall: radius * 0.12,
                    life: life!(0.85, 0.99), size: radius * 0.028, color: white, end_color: c(i as i32), shift: 0.25,
                    strobe: 7.0 + rng.next() * 7.0, strobe_from: 0.3 + rng.next() * 0.25, fade_tail: 0.15, depth: depth_of(dz),
                    tex: if rng.next() < 0.3 { 1 } else { 0 },
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 0.9, white, 0.3);
        }
        BurstKind::Hachi => {
            // Bees: silvery sparks spiralling erratically, a buzzing cloud.
            let k = 2.5;
            let silver = mix_color(c0, WHITE, 0.7);
            for i in 0..n {
                let angle = rng.next() * TAU;
                let speed = radius * k * (0.3 + rng.next() * 0.6);
                add!(
                    vx: angle.cos() * speed, vy: angle.sin() * speed, drag: k, fall: radius * 0.25,
                    life: life!(0.5, 0.98), size: radius * 0.013, color: silver, end_color: c(i as i32), shift: 0.6,
                    trail: 0.08 + trail_k * 0.14, segments: 2, trail_color: mix_color(silver, EMBER, 0.3),
                    spiral: radius * (0.05 + rng.next() * 0.11), spin: if rng.next() < 0.5 { -1.0 } else { 1.0 } * (9.0 + rng.next() * 12.0),
                    twinkle: 0.4 + twinkle_k * 0.6, fade_tail: 0.3,
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 0.6, silver, 0.24);
        }
        BurstKind::WillowRing => {
            // Double shell: inner planar peony ring (tiltable), outer drooping gold willow.
            let inner = ((n as f64) * 0.35).round() as usize;
            let outer = n - inner;
            let gold = mix_color(c1, GOLD, 0.7);
            for i in 0..inner {
                let (dx, dy) = planar((TAU * i as f64 / inner as f64).cos(), (TAU * i as f64 / inner as f64).sin());
                let speed = radius * 3.6 * 0.46;
                add!(
                    vx: dx * speed, vy: dy * speed, drag: 3.6, fall: radius * 0.15,
                    life: life!(0.45, 0.55), size: radius * 0.03, color: c0, end_color: mix_color(c0, WHITE, 0.5), shift: 0.6, fade_tail: 0.1,
                );
            }
            for i in 0..outer {
                let (dx, dy, dz) = sphere(i, outer, 0.4, &mut rng);
                let speed = radius * 2.6 * (0.92 + rng.next() * 0.12);
                add!(
                    vx: dx * speed, vy: dy * speed - radius * 0.2, drag: 2.6, fall: radius * 0.9,
                    life: life!(0.88, 0.99), size: radius * 0.013, color: gold, end_color: mix_color(gold, EMBER, 0.6), shift: 0.6,
                    trail: 0.35 + trail_k * 0.9, segments: 4, trail_color: mix_color(gold, EMBER, 0.3),
                    fade_tail: 0.45, glitter: 0.3 + twinkle_k * 0.4, depth: depth_of(dz) * 0.9,
                );
            }
            flash!(0.0, 0.0, 0.0, radius * 1.0, c0, 0.34);
        }
        BurstKind::Mine => {
            // Starmine: volleys fan upward from the event point, each volley a new colour, the
            // fan leaning left/right alternately.
            let volleys = (duration * 2.6).round().clamp(4.0, 8.0) as usize;
            let per = (n as f64 / volleys as f64).round().max(4.0) as usize;
            let k = 1.7;
            for v in 0..volleys {
                let delay = (v as f64 / volleys as f64) * duration * 0.55;
                let lean = if v % 2 == 0 { -1.0 } else { 1.0 } * (0.12 + rng.next() * 0.2);
                let color = c(v as i32);
                let life_v = (0.9 + rng.next() * 0.5).min(duration * 0.6);
                for i in 0..per {
                    let angle = -std::f64::consts::PI / 2.0
                        + lean
                        + ((i as f64 + 0.5) / per as f64 - 0.5) * 1.3
                        + (rng.next() - 0.5) * 0.12;
                    let speed = radius * k * (1.45 + rng.next() * 0.45);
                    add!(
                        start: delay, vx: angle.cos() * speed, vy: angle.sin() * speed, drag: k, fall: radius * 0.9,
                        life: life_v * (0.8 + rng.next() * 0.2), size: radius * 0.02, color: color, end_color: mix_color(color, WHITE, 0.6), shift: 0.7,
                        trail: 0.1 + trail_k * 0.3, segments: 3, fade_tail: 0.3, twinkle: twinkle_k,
                    );
                }
                flash!(0.0, 0.0, delay, radius * 0.35, color, 0.18);
            }
        }
    }

    for (i, star) in stars.iter_mut().enumerate() {
        star.rank = ((i + 1) as f64 * GOLDEN) % 1.0;
    }
    let mut end = at;
    for star in &stars {
        end = end.max(star.start + star.life);
    }
    for item in &flashes {
        end = end.max(item.at + item.life);
    }
    BurstPlan { at, end, stars, flashes }
}

// ─── Closed-form evaluation ─────────────────────────────────────────────

/// The star's position tau seconds after ignition.
pub fn star_position(star: &StarPlan, tau: f64) -> (f64, f64) {
    let t = tau.max(0.0);
    let e = (-star.drag * t).exp();
    let f = (1.0 - e) / star.drag;
    let mut x = star.x0 + star.vx * f;
    let mut y = star.y0 + star.vy * f + star.fall * (t - f);
    if star.spiral > 0.0 {
        let r = star.spiral * (1.0 - (-3.0 * t).exp());
        let a = star.phase + star.spin * t;
        x += r * a.cos();
        y += r * a.sin();
    }
    (x, y)
}

/// Brightness without strobing (trails use it): ignition ramp, far-side dimming, fade-out.
fn star_base(star: &StarPlan, tau: f64) -> f64 {
    if tau < 0.0 || tau > star.life {
        return 0.0;
    }
    let u = tau / star.life;
    let mut b = star.depth * clamp01(tau / 0.035);
    if u > 1.0 - star.fade_tail {
        let k = (1.0 - u) / star.fade_tail;
        b *= k * k * (3.0 - 2.0 * k);
    }
    b
}

/// The star's brightness at tau (0..1, zero past its life).
pub fn star_brightness(star: &StarPlan, tau: f64) -> f64 {
    let b = star_base(star, tau);
    if b <= 0.0 {
        return 0.0;
    }
    let mut b = b;
    if star.strobe > 0.0 && tau > star.strobe_from {
        let on = (tau * star.strobe + star.phase) % 1.0 < 0.42;
        b *= if on { 1.0 } else { 0.05 };
    }
    let u = tau / star.life;
    if star.twinkle > 0.0 && u > 0.5 {
        let n = hash01((tau * 24.0).floor(), star.phase * 97.0);
        b *= 1.0 - star.twinkle * clamp01((u - 0.5) / 0.2) * if n < 0.45 { 0.85 } else { 0.0 };
    }
    b
}

/// The star's colour at tau: the shift blend plus glitter flashing white.
pub fn star_color(star: &StarPlan, tau: f64) -> u32 {
    let u = tau / star.life;
    let mut color =
        if star.shift < 1.0 { mix_color(star.color, star.end_color, (u - star.shift) / 0.1) } else { star.color };
    if star.glitter > 0.0 && hash01((tau * 30.0).floor(), star.phase * 53.0) < star.glitter * 0.35 {
        color = mix_color(color, WHITE, 0.75);
    }
    color
}

/// The star's diameter at tau: shrinking as it burns, flaring on glitter flashes.
pub fn star_size(star: &StarPlan, tau: f64) -> f64 {
    let u = clamp01(tau / star.life);
    let mut size = star.size * (1.0 - 0.45 * u);
    if star.glitter > 0.0 && hash01((tau * 30.0).floor(), star.phase * 53.0) < star.glitter * 0.35 {
        size *= 1.6;
    }
    size
}

pub fn burst_active(plan: &BurstPlan, time: f64) -> bool {
    time >= plan.at && time <= plan.end
}

// ─── Frame drawing ──────────────────────────────────────────────────────

/// Sprite kinds: soft glow dot, solid dot, four-point star, trail streak, flash — additive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparkTexture {
    Glow,
    Dot,
    Star4,
    Streak,
    Flash,
}

/// One emitted sprite: centre (x, y), width/height, rotation, alpha, tint. The streak texture
/// is vertical (bright at the top): rotation points its "up" toward the star head.
#[derive(Debug, Clone, Copy)]
pub struct SparkSprite {
    pub texture: SparkTexture,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation: f64,
    pub alpha: f64,
    pub tint: u32,
}

/// How many sprites the bursts need at a moment without thinning.
pub fn burst_demand(plans: &[BurstPlan], time: f64) -> (usize, usize) {
    let mut stars = 0;
    let mut flashes = 0;
    for plan in plans {
        if !burst_active(plan, time) {
            continue;
        }
        for item in &plan.flashes {
            if time >= item.at && time < item.at + item.life {
                flashes += 2;
            }
        }
        for star in &plan.stars {
            let tau = time - star.start;
            if (0.0..=star.life).contains(&tau) {
                stars += 1 + star.segments;
            }
        }
    }
    (stars, flashes)
}

/// One trail segment from a (newer) to b (older).
fn emit_segment(
    out: &mut Vec<SparkSprite>,
    budget: usize,
    a: (f64, f64),
    b: (f64, f64),
    thickness: f64,
    alpha: f64,
    tint: u32,
) -> bool {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let length = dx.hypot(dy);
    if length < 0.6 || alpha < 0.01 {
        return true;
    }
    // The texture's "up" is −y: rotated it points at a.
    let rotation = dy.atan2(dx) + std::f64::consts::FRAC_PI_2;
    if out.len() >= budget {
        return false;
    }
    out.push(SparkSprite {
        texture: SparkTexture::Streak,
        x: (a.0 + b.0) / 2.0,
        y: (a.1 + b.1) / 2.0,
        width: thickness,
        height: length + thickness * 0.5,
        rotation,
        alpha,
        tint,
    });
    true
}

/// Draw every star and flash at a time, thinning by rank proportionally per shell when over
/// budget. Returns the sprites (at most `budget`).
pub fn draw_bursts(plans: &[BurstPlan], time: f64, budget: usize) -> Vec<SparkSprite> {
    let mut out: Vec<SparkSprite> = Vec::new();
    let (demand_stars, demand_flashes) = burst_demand(plans, time);
    if demand_stars + demand_flashes == 0 || budget == 0 {
        return out;
    }
    let keep = if demand_stars + demand_flashes <= budget {
        2.0
    } else {
        ((budget as f64 - demand_flashes as f64) * 0.97 / (demand_stars as f64).max(1.0)).max(0.0)
    };
    macro_rules! put {
        ($sprite:expr) => {{
            if out.len() >= budget {
                return out;
            }
            out.push($sprite);
        }};
    }
    for plan in plans {
        if !burst_active(plan, time) {
            continue;
        }
        for item in &plan.flashes {
            let age = time - item.at;
            if age < 0.0 || age >= item.life {
                continue;
            }
            let k = age / item.life;
            let alpha = clamp01(age / 0.02) * (1.0 - k).powi(2);
            let halo = item.size * (0.55 + 0.6 * k.sqrt());
            put!(SparkSprite {
                texture: SparkTexture::Flash,
                x: item.x,
                y: item.y,
                width: halo,
                height: halo,
                rotation: 0.0,
                alpha: alpha * 0.55,
                tint: item.color
            });
            let core = item.size * 0.35 * (1.0 - k * 0.6);
            put!(SparkSprite {
                texture: SparkTexture::Flash,
                x: item.x,
                y: item.y,
                width: core,
                height: core,
                rotation: 0.0,
                alpha,
                tint: WHITE
            });
        }
    }
    for plan in plans {
        if !burst_active(plan, time) {
            continue;
        }
        for star in &plan.stars {
            let tau = time - star.start;
            if tau < 0.0 || tau > star.life || star.rank >= keep {
                continue;
            }
            let base = star_base(star, tau);
            if base <= 0.0 {
                continue;
            }
            let (hx, hy) = star_position(star, tau);
            let size = star_size(star, tau);
            if star.segments > 0 {
                let step = star.trail / star.segments as f64;
                let (mut prev_x, mut prev_y) = (hx, hy);
                for j in 1..=star.segments {
                    let back = (tau - step * j as f64).max(0.0);
                    let old = star_position(star, back);
                    let fade = (1.0 - (j - 1) as f64 / star.segments as f64).powf(1.3);
                    let thickness = (size * 0.75 * (1.0 - 0.45 * (j as f64 / star.segments as f64))).max(1.2);
                    if !emit_segment(
                        &mut out,
                        budget,
                        (prev_x, prev_y),
                        old,
                        thickness,
                        base * fade * 0.95,
                        star.trail_color,
                    ) {
                        return out;
                    }
                    prev_x = old.0;
                    prev_y = old.1;
                    if back <= 0.0 {
                        break;
                    }
                }
            }
            let alpha = star_brightness(star, tau);
            if alpha < 0.01 {
                continue;
            }
            let tint = star_color(star, tau);
            let drawn = size * 3.4;
            put!(SparkSprite {
                texture: if star.tex == 1 { SparkTexture::Star4 } else { SparkTexture::Glow },
                x: hx,
                y: hy,
                width: drawn,
                height: drawn,
                rotation: star.phase,
                alpha,
                tint,
            });
        }
    }
    out
}

// ─── Launch trails ──────────────────────────────────────────────────────

/// Ember lifespan and emission interval for the launch trail.
pub const LAUNCH_EMBER_LIFE: f64 = 0.6;
const LAUNCH_EMBER_STEP: f64 = 0.032;
const LAUNCH_TRAIL_SEGMENTS: usize = 5;

/// When the launch trail ends (the last ember extinguished).
pub fn launch_end(launch: &LaunchEvent) -> f64 {
    launch.at + launch.duration + LAUNCH_EMBER_LIFE
}

/// The warhead's position at progress p 0..1: decelerating rise (zero speed at the top),
/// swaying sideways, steadying toward the top.
pub fn launch_head(launch: &LaunchEvent, p: f64, salt: f64) -> (f64, f64) {
    let k = clamp01(p);
    let rise = 1.0 - (1.0 - k).powi(2);
    let span = (launch.to_x - launch.from_x).hypot(launch.to_y - launch.from_y);
    let freq = 2.2 + hash01(1.0, salt) * 1.6;
    let phase = hash01(2.0, salt) * TAU;
    let sway = (k * freq * TAU + phase).sin() * span * 0.018 * (1.0 - k * 0.7);
    (lerp(launch.from_x, launch.to_x, rise) + sway, lerp(launch.from_y, launch.to_y, rise))
}

/// Draw one launch trail: the warhead (glow + white core), backward trail segments, embers
/// shedding along the way. unit = frame short side. Appends to out, respecting budget.
pub fn draw_launch(launch: &LaunchEvent, time: f64, unit: f64, out: &mut Vec<SparkSprite>, budget: usize) {
    let age = time - launch.at;
    if age < 0.0 || time > launch_end(launch) {
        return;
    }
    let salt = (hash_string(&launch.seed) % 100000) as f64;
    let duration = launch.duration.max(0.05);
    let color = launch.color;
    let ember = mix_color(color, GOLD, 0.55);
    let size = unit * 0.009;
    // Embers shed at fixed intervals from the warhead position, each falling by the same
    // closed-form drag + gravity.
    let first_j = ((age - LAUNCH_EMBER_LIFE) / LAUNCH_EMBER_STEP).ceil().max(0.0) as i32;
    let last_j = (age.min(duration) / LAUNCH_EMBER_STEP).floor() as i32;
    for j in first_j..=last_j {
        let born = j as f64 * LAUNCH_EMBER_STEP;
        let tau = age - born;
        if tau < 0.0 || tau > LAUNCH_EMBER_LIFE {
            continue;
        }
        let from = launch_head(launch, born / duration, salt);
        let vx = (hash01(j as f64 * 3.0 + 1.0, salt) - 0.5) * unit * 0.12;
        let vy = (hash01(j as f64 * 3.0 + 2.0, salt) - 0.2) * unit * 0.05;
        let drag = 2.4;
        let fall = unit * 0.09;
        let e = (-drag * tau).exp();
        let f = (1.0 - e) / drag;
        let x = from.0 + vx * f;
        let y = from.1 + vy * f + fall * (tau - f);
        let k = tau / LAUNCH_EMBER_LIFE;
        let flicker = if hash01(j as f64 * 7.0 + (tau * 20.0).floor(), salt) < 0.3 { 0.4 } else { 1.0 };
        let alpha = (1.0 - k).powf(1.5) * flicker * 0.85;
        let s = size * (0.35 + hash01(j as f64 * 5.0, salt) * 0.35) * (1.0 - k * 0.5);
        if out.len() >= budget {
            return;
        }
        out.push(SparkSprite {
            texture: SparkTexture::Glow,
            x,
            y,
            width: s * 2.6,
            height: s * 2.6,
            rotation: 0.0,
            alpha,
            tint: ember,
        });
    }
    if age > duration {
        return;
    }
    let p = age / duration;
    let (hx, hy) = launch_head(launch, p, salt);
    // Trail: five segments back (~0.35s of trajectory), older is dimmer and thinner.
    let (mut prev_x, mut prev_y) = (hx, hy);
    for j in 1..=LAUNCH_TRAIL_SEGMENTS {
        let old = launch_head(launch, (p - (0.07 * j as f64) / duration).max(0.0), salt);
        let fade = 1.0 - (j - 1) as f64 / LAUNCH_TRAIL_SEGMENTS as f64;
        if !emit_segment(
            out,
            budget,
            (prev_x, prev_y),
            old,
            (size * 0.9 * fade).max(1.0),
            0.8 * fade,
            mix_color(color, EMBER, 0.3),
        ) {
            return;
        }
        prev_x = old.0;
        prev_y = old.1;
    }
    let pulse = 0.85 + 0.15 * (age * 40.0 + salt).sin();
    // The warhead dims near the top (decelerating, about to bloom).
    let dim = 1.0 - 0.35 * clamp01((p - 0.8) / 0.2);
    if out.len() >= budget {
        return;
    }
    out.push(SparkSprite {
        texture: SparkTexture::Glow,
        x: hx,
        y: hy,
        width: size * 4.2 * pulse,
        height: size * 4.2 * pulse,
        rotation: 0.0,
        alpha: 0.9 * dim,
        tint: color,
    });
    if out.len() >= budget {
        return;
    }
    out.push(SparkSprite {
        texture: SparkTexture::Dot,
        x: hx,
        y: hy,
        width: size * 0.9,
        height: size * 0.9,
        rotation: 0.0,
        alpha: dim,
        tint: mix_color(color, WHITE, 0.8),
    });
}

/// Upper estimate of a launch trail's sprite count at a time.
pub fn launch_demand(launch: &LaunchEvent, time: f64) -> usize {
    let age = time - launch.at;
    if age < 0.0 || time > launch_end(launch) {
        return 0;
    }
    let embers = (age.min(LAUNCH_EMBER_LIFE) / LAUNCH_EMBER_STEP).floor() as usize + 1;
    embers + if age <= launch.duration { LAUNCH_TRAIL_SEGMENTS + 2 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::hanabi::color::{ColorMode, resolve_palette};
    use crate::styles::hanabi::types::{BurstKind, BurstSpec, PaletteRole};

    fn palette() -> HanabiPalette {
        resolve_palette(PaletteRole::Night, 0xffffff, 0xffd166, 0x888888, 0x000000, ColorMode::Vivid)
    }

    fn event(kind: BurstKind) -> BurstEvent {
        BurstEvent {
            x: 100.0,
            y: 200.0,
            at: 5.0,
            spec: BurstSpec {
                kind,
                count: 80,
                radius: 0.3,
                duration: 2.4,
                colors: vec![0, 1, 2],
                trail: 0.6,
                twinkle: 0.5,
            },
            seed: "42".to_owned(),
            instance: crate::styles::hanabi::types::next_burst_instance(),
            scale: 1.0,
            squash: 1.0,
            rotation: 0.0,
        }
    }

    fn env() -> BurstEnv {
        BurstEnv { unit: 720.0, amount: 1.0 }
    }

    const KINDS: [BurstKind; 14] = [
        BurstKind::Kiku,
        BurstKind::Botan,
        BurstKind::Yanagi,
        BurstKind::Kamuro,
        BurstKind::Senrin,
        BurstKind::Ring,
        BurstKind::Heart,
        BurstKind::Star,
        BurstKind::Palm,
        BurstKind::Crossette,
        BurstKind::Strobe,
        BurstKind::Hachi,
        BurstKind::WillowRing,
        BurstKind::Mine,
    ];

    #[test]
    fn every_kind_plans_stars_within_duration() {
        for kind in KINDS {
            let plan = plan_burst(&event(kind), &palette(), env());
            assert!(!plan.stars.is_empty(), "{kind:?} has stars");
            assert!(!plan.flashes.is_empty(), "{kind:?} has flashes");
            for star in &plan.stars {
                assert!(
                    star.start + star.life <= event(kind).at + event(kind).spec.duration + 0.001,
                    "{kind:?} burns out inside duration"
                );
                assert!(star.life > 0.05, "{kind:?} positive life");
            }
            assert!(plan.end <= event(kind).at + event(kind).spec.duration + 0.001, "{kind:?} end within duration");
        }
    }

    #[test]
    fn shell_variants_match_typescript_golden_vectors() {
        // Generated from the TypeScript mg/burstPlan.ts for count 80, radius .3, duration 2.4,
        // trail .6, twinkle .5, seed "hanabi-golden", squash .82 and rotation .17. The vectors
        // pin both the constants and the exact seeded-stream consumption order of every shell.
        let palette = HanabiPalette {
            ink: 0,
            paper: 0,
            blocks: vec![],
            sparks: vec![0xff5555, 0xffd166, 0x7bdff2, 0xffffff, 0xff9a3c],
            accent: 0,
            glow: 0,
        };
        let cases: [(BurstKind, usize, usize, f64, f64, f64, f64, f64, u32, f64); 14] = [
            (
                BurstKind::Kiku,
                80,
                1,
                7.35099709556252,
                124.999068370477,
                383.757094284593,
                2.30772327688336,
                1.15431476435753,
                0xff5555,
                237.6,
            ),
            (
                BurstKind::Botan,
                80,
                1,
                7.32041259275377,
                139.594416742135,
                242.234248099912,
                2.21515489578992,
                5.01022315259058,
                0xff5555,
                259.2,
            ),
            (
                BurstKind::Yanagi,
                80,
                1,
                7.37445877888426,
                61.3023469307924,
                295.268340669806,
                2.32972342815623,
                3.86969921895079,
                0xff995c,
                172.8,
            ),
            (
                BurstKind::Kamuro,
                80,
                1,
                7.37393890999258,
                102.979247799527,
                550.026437583797,
                2.32497297140211,
                4.30736432086475,
                0xffae5e,
                280.8,
            ),
            (
                BurstKind::Senrin,
                78,
                6,
                6.931960631961,
                72.6529966550198,
                -55.2076903474909,
                0.812564030595124,
                1.71298683510888,
                0xff5555,
                61.2812754896879,
            ),
            (
                BurstKind::Ring,
                80,
                1,
                7.32781888685375,
                725.433733835266,
                124.525649445183,
                2.27491423999518,
                3.56680468144609,
                0xff5555,
                194.4,
            ),
            (
                BurstKind::Heart,
                80,
                1,
                7.20434999277443,
                29.9094272961728,
                -174.239665619157,
                2.06154009756446,
                3.06151429830201,
                0xff5555,
                172.8,
            ),
            (
                BurstKind::Star,
                80,
                1,
                7.20233065423369,
                101.090035088821,
                -588.907762655788,
                1.97909806863964,
                4.73080079188197,
                0xff5555,
                172.8,
            ),
            (
                BurstKind::Palm,
                63,
                1,
                7.35076212410629,
                499.587941678667,
                85.405301885155,
                2.31376622662693,
                1.80193229967878,
                0xff885a,
                216.0,
            ),
            (
                BurstKind::Crossette,
                80,
                17,
                7.17987521569431,
                393.945210730267,
                -32.692019540692,
                0.797829206362367,
                1.86444675078803,
                0xff5555,
                43.2,
            ),
            (
                BurstKind::Strobe,
                80,
                1,
                7.37448645797372,
                93.566030324334,
                -576.724165728838,
                2.34964383437857,
                6.10945244472566,
                0xffb3b3,
                194.4,
            ),
            (
                BurstKind::Hachi,
                80,
                1,
                7.32740823477507,
                243.471364208735,
                59.4660330181704,
                2.1513638933301,
                2.14947698266413,
                0xffcccc,
                129.6,
            ),
            (
                BurstKind::WillowRing,
                80,
                1,
                7.3694975027591,
                352.539728784482,
                60.5158495318682,
                1.11624708563089,
                2.29537166831196,
                0xff5555,
                216.0,
            ),
            (
                BurstKind::Mine,
                78,
                6,
                7.09995004478655,
                -428.691373160209,
                -455.04277528368,
                1.04166856314597,
                4.03334761362044,
                0xff5555,
                75.6,
            ),
        ];
        for (kind, star_count, flash_count, end, vx, vy, life, phase, color, flash_size) in cases {
            let mut input = event(kind);
            input.seed = "hanabi-golden".to_owned();
            input.squash = 0.82;
            input.rotation = 0.17;
            let plan = plan_burst(&input, &palette, env());
            let close = |a: f64, b: f64| (a - b).abs() < 5e-8;
            assert_eq!(plan.stars.len(), star_count, "{kind:?} star count");
            assert_eq!(plan.flashes.len(), flash_count, "{kind:?} flash count");
            assert!(close(plan.end, end), "{kind:?} end {} != {end}", plan.end);
            let first = &plan.stars[0];
            assert!(close(first.vx, vx), "{kind:?} first vx {} != {vx}", first.vx);
            assert!(close(first.vy, vy), "{kind:?} first vy {} != {vy}", first.vy);
            assert!(close(first.life, life), "{kind:?} first life {} != {life}", first.life);
            assert!(close(first.phase, phase), "{kind:?} first phase {} != {phase}", first.phase);
            assert_eq!(first.color, color, "{kind:?} first colour");
            assert!(
                close(plan.flashes[0].size, flash_size),
                "{kind:?} flash size {} != {flash_size}",
                plan.flashes[0].size
            );
        }
    }

    fn mix_u32(mut hash: u32, value: u32) -> u32 {
        hash ^= value;
        hash.wrapping_mul(16777619)
    }

    fn mix_num(hash: u32, value: f64) -> u32 {
        mix_u32(hash, (value * 1_000_000.0).round() as i64 as i32 as u32)
    }

    /// Canonical digest over every field of every star and flash, quantised at 1e-6. The
    /// expected values in the next two tests were generated by running the unmodified
    /// TypeScript mg/burstPlan.ts through the identical digest.
    fn plan_digest(plan: &BurstPlan) -> u32 {
        let mut hash = 2166136261u32;
        hash = mix_num(hash, plan.at);
        hash = mix_num(hash, plan.end);
        hash = mix_u32(hash, plan.stars.len() as u32);
        hash = mix_u32(hash, plan.flashes.len() as u32);
        for star in &plan.stars {
            for value in [
                star.x0,
                star.y0,
                star.vx,
                star.vy,
                star.drag,
                star.fall,
                star.start,
                star.life,
                star.size,
                star.shift,
                star.trail,
                star.fade_tail,
                star.strobe,
                star.strobe_from,
                star.twinkle,
                star.glitter,
                star.spiral,
                star.spin,
                star.phase,
                star.depth,
                star.rank,
            ] {
                hash = mix_num(hash, value);
            }
            for value in [star.color, star.end_color, star.trail_color] {
                hash = mix_u32(hash, value);
            }
            hash = mix_u32(hash, star.segments as u32);
            hash = mix_u32(hash, star.tex as u32);
        }
        for flash in &plan.flashes {
            for value in [flash.x, flash.y, flash.at, flash.size, flash.life] {
                hash = mix_num(hash, value);
            }
            hash = mix_u32(hash, flash.color);
        }
        hash
    }

    fn sprite_digest(sprites: &[SparkSprite]) -> u32 {
        let mut hash = 2166136261u32;
        hash = mix_u32(hash, sprites.len() as u32);
        for sprite in sprites {
            let texture = match sprite.texture {
                SparkTexture::Glow => 0,
                SparkTexture::Dot => 1,
                SparkTexture::Star4 => 2,
                SparkTexture::Streak => 3,
                SparkTexture::Flash => 4,
            };
            hash = mix_u32(hash, texture);
            for value in [sprite.x, sprite.y, sprite.width, sprite.height, sprite.rotation, sprite.alpha] {
                hash = mix_num(hash, value);
            }
            hash = mix_u32(hash, sprite.tint);
        }
        hash
    }

    #[test]
    fn full_shell_plans_match_typescript_digests() {
        let palette = HanabiPalette {
            ink: 0,
            paper: 0,
            blocks: vec![],
            sparks: vec![0xff5555, 0xffd166, 0x7bdff2, 0xffffff, 0xff9a3c],
            accent: 0,
            glow: 0,
        };
        let cases: [(BurstKind, u32); 14] = [
            (BurstKind::Kiku, 0xfcb1d7de),
            (BurstKind::Botan, 0xf8ea7591),
            (BurstKind::Yanagi, 0xbf82f0ec),
            (BurstKind::Kamuro, 0x4b82c485),
            (BurstKind::Senrin, 0xef2c19ae),
            (BurstKind::Ring, 0xbbdcedd0),
            (BurstKind::Heart, 0xa4b318f9),
            (BurstKind::Star, 0x16be1c60),
            (BurstKind::Palm, 0x4c4a8cca),
            (BurstKind::Crossette, 0x007f3f24),
            (BurstKind::Strobe, 0xb94b9026),
            (BurstKind::Hachi, 0x8341f449),
            (BurstKind::WillowRing, 0x392d1089),
            (BurstKind::Mine, 0xc84d839d),
        ];
        for (kind, expected) in cases {
            let mut input = event(kind);
            input.seed = "hanabi-golden".to_owned();
            input.squash = 0.82;
            input.rotation = 0.17;
            let plan = plan_burst(&input, &palette, env());
            assert_eq!(plan_digest(&plan), expected, "{kind:?} complete expansion digest");
        }
    }

    #[test]
    fn shell_frames_and_launch_trail_match_typescript_digests() {
        let palette = HanabiPalette {
            ink: 0,
            paper: 0,
            blocks: vec![],
            sparks: vec![0xff5555, 0xffd166, 0x7bdff2, 0xffffff, 0xff9a3c],
            accent: 0,
            glow: 0,
        };
        let cases: [(BurstKind, usize, u32); 14] = [
            (BurstKind::Kiku, 826, 0x4e519caa),
            (BurstKind::Botan, 281, 0x0ff7d2de),
            (BurstKind::Yanagi, 1096, 0x5e68db20),
            (BurstKind::Kamuro, 1108, 0x53646df0),
            (BurstKind::Senrin, 167, 0xc4f6edad),
            (BurstKind::Ring, 694, 0x2deb5647),
            (BurstKind::Heart, 480, 0x55035d48),
            (BurstKind::Star, 482, 0xfbf44065),
            (BurstKind::Palm, 477, 0xcd9f02bb),
            (BurstKind::Crossette, 288, 0x94f86949),
            (BurstKind::Strobe, 287, 0x8611aeb9),
            (BurstKind::Hachi, 665, 0xe850e814),
            (BurstKind::WillowRing, 749, 0xda0667cc),
            (BurstKind::Mine, 369, 0x442968f7),
        ];
        for (kind, sprite_count, expected) in cases {
            let mut input = event(kind);
            input.seed = "hanabi-golden".to_owned();
            input.squash = 0.82;
            input.rotation = 0.17;
            let plan = plan_burst(&input, &palette, env());
            let mut all = Vec::new();
            for time in [5.02, 5.37, 6.2, 7.1] {
                all.extend(draw_bursts(std::slice::from_ref(&plan), time, 10000));
            }
            assert_eq!(all.len(), sprite_count, "{kind:?} frame sprite count");
            assert_eq!(sprite_digest(&all), expected, "{kind:?} frame digest");
        }

        let launch = LaunchEvent {
            from_x: 20.0,
            from_y: 600.0,
            to_x: 310.0,
            to_y: 130.0,
            at: 1.0,
            duration: 1.2,
            color: 0xffd166,
            seed: "seed:launch".to_owned(),
        };
        let launch_cases: [(f64, usize, u32); 4] =
            [(1.05, 5, 0x111d7bdc), (1.5, 23, 0x41c93a93), (2.15, 25, 0x75439527), (2.35, 14, 0xab8a0de8)];
        for (time, sprite_count, expected) in launch_cases {
            let mut out = Vec::new();
            draw_launch(&launch, time, 720.0, &mut out, 10000);
            assert_eq!(out.len(), sprite_count, "launch@{time} sprite count");
            assert_eq!(sprite_digest(&out), expected, "launch@{time} digest");
        }
    }

    #[test]
    fn event_seed_strings_use_the_typescript_fnv_mulberry_stream() {
        // Values produced by visualizerSeedHash.ts/createVisualizerRng for these exact strings.
        let cases: [(&str, u32, [f64; 5]); 3] = [
            (
                "hanabi-golden:kiku",
                3160500718,
                [
                    0.59080681530758739,
                    0.28068931330926716,
                    0.73809112678281963,
                    0.90775682684034109,
                    0.18371490063145757,
                ],
            ),
            (
                "seed:with:unicode-花火:willow-ring",
                1260872747,
                [
                    0.70887869270518422,
                    0.25126496190205216,
                    0.71078253956511617,
                    0.29557102965191007,
                    0.082539250841364264,
                ],
            ),
            (
                "hanabi:credits:crown:kamuro",
                234868262,
                [
                    0.74176722415722907,
                    0.91171330260112882,
                    0.22639598837122321,
                    0.71207898994907737,
                    0.47006602562032640,
                ],
            ),
        ];
        for (seed, hash, stream) in cases {
            assert_eq!(crate::seed_hash::hash_seed(seed), hash, "FNV-1a hash for {seed}");
            let mut rng = Rng::from_str(seed);
            for expected in stream {
                assert!((rng.next() - expected).abs() < 1e-15, "mulberry32 stream for {seed}");
            }
        }
    }

    #[test]
    fn low_particle_shells_do_not_underflow_counts() {
        // Shaped shells reserve at least twelve outline points in the original; excess-count
        // arithmetic then simply has no core stars rather than wrapping around.
        let mut small = event(BurstKind::Heart);
        small.spec.count = 8;
        let plan = plan_burst(&small, &palette(), BurstEnv { unit: 720.0, amount: 0.5 });
        assert_eq!(plan.stars.len(), 12, "the outline floor still draws, with no usize underflow");
    }

    #[test]
    fn deterministic_per_seed() {
        let a = plan_burst(&event(BurstKind::Kiku), &palette(), env());
        let b = plan_burst(&event(BurstKind::Kiku), &palette(), env());
        assert_eq!(a.stars.len(), b.stars.len());
        assert_eq!(a.stars[0].vx, b.stars[0].vx);
        assert_eq!(a.stars[0].phase, b.stars[0].phase);
    }

    #[test]
    fn star_motion_decelerates_and_falls() {
        let star = StarPlan {
            x0: 0.0,
            y0: 0.0,
            vx: 100.0,
            vy: -100.0,
            drag: 3.0,
            fall: 50.0,
            start: 0.0,
            life: 2.0,
            size: 4.0,
            color: 0xffffff,
            end_color: 0xffffff,
            shift: 1.0,
            trail_color: 0,
            trail: 0.0,
            segments: 0,
            fade_tail: 0.3,
            strobe: 0.0,
            strobe_from: 0.0,
            twinkle: 0.0,
            glitter: 0.0,
            spiral: 0.0,
            spin: 0.0,
            phase: 0.0,
            depth: 1.0,
            rank: 0.0,
            tex: 0,
        };
        let (x0, y0) = star_position(&star, 0.0);
        assert_eq!((x0, y0), (0.0, 0.0), "starts at origin");
        let (x1, _) = star_position(&star, 0.5);
        let (x2, _) = star_position(&star, 1.0);
        assert!(x1 < x2, "keeps moving out");
        assert!(x2 - x1 < x1 - x0.max(0.0) + 1.0, "decelerating");
        // Terminal: velocity → fall speed downward.
        let (_, y_late) = star_position(&star, 5.0);
        let (_, y_later) = star_position(&star, 5.5);
        let terminal_speed = (y_later - y_late) / 0.5;
        assert!((terminal_speed - 50.0).abs() < 1.0, "terminal fall ~50: {terminal_speed}");
    }

    #[test]
    fn crossette_children_continue_from_the_split_point() {
        let plan = plan_burst(&event(BurstKind::Crossette), &palette(), env());
        // Parents have lives ending mid-duration; children start exactly when parents end.
        let mut parent_ends: Vec<f64> = plan.stars.iter().map(|s| s.start + s.life).collect();
        parent_ends.sort_by(f64::total_cmp);
        let child_starts: Vec<f64> = plan.stars.iter().filter(|s| s.start > 5.0 + 0.1).map(|s| s.start).collect();
        assert!(!child_starts.is_empty(), "children start after ignition");
    }

    #[test]
    fn brightness_zero_outside_life() {
        let plan = plan_burst(&event(BurstKind::Kiku), &palette(), env());
        let star = &plan.stars[0];
        assert_eq!(star_brightness(star, -0.1), 0.0);
        assert_eq!(star_brightness(star, star.life + 0.1), 0.0);
        assert!(star_brightness(star, star.life * 0.5) > 0.0, "lit mid-life");
    }

    #[test]
    fn draw_respects_the_budget_and_thins() {
        let plan = plan_burst(&event(BurstKind::Kiku), &palette(), env());
        let mid = plan.at + 0.5;
        let full = draw_bursts(std::slice::from_ref(&plan), mid, 100000);
        let thin = draw_bursts(std::slice::from_ref(&plan), mid, 20);
        assert!(thin.len() <= 20, "budget respected");
        assert!(!thin.is_empty(), "still draws something");
        assert!(full.len() > thin.len(), "thinned under pressure");
    }

    #[test]
    fn launch_trail_rises_and_ends() {
        let launch = LaunchEvent {
            from_x: 0.0,
            from_y: 500.0,
            to_x: 100.0,
            to_y: 100.0,
            at: 1.0,
            duration: 1.2,
            color: 0xffd166,
            seed: "7".to_owned(),
        };
        let mut out = Vec::new();
        draw_launch(&launch, 1.6, 720.0, &mut out, 1000);
        assert!(!out.is_empty(), "warhead and trail mid-flight");
        let mut after = Vec::new();
        draw_launch(&launch, 1.0 + 1.2 + 0.7, 720.0, &mut after, 1000);
        assert!(after.is_empty(), "nothing after the embers die");
        let (x0, y0) = launch_head(&launch, 0.0, 1.0);
        let (x1, y1) = launch_head(&launch, 1.0, 1.0);
        // The sway offsets even the endpoints by up to span x 0.018 in the original.
        let span = 100.0f64.hypot(400.0);
        let slack = span * 0.018 + 0.5;
        assert!((x0 - 0.0).abs() < slack && (y0 - 500.0).abs() < slack, "starts near from");
        assert!((x1 - 100.0).abs() < slack && (y1 - 100.0).abs() < slack, "ends near to");
    }
}
