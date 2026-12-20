// Original hanabi/text/animations.ts: per-glyph animation curves as pure functions — 17
// entrances, 9 sung emphases, 7 exits, plus the enter/exit schedules and stamp's group shake.
// Displacement is in font-size units (dx = 1 moves one em), rotation in radians; amplitudes
// uniformly multiply motion, alpha never does.

use super::types::{EnterFx, ExitFx, SingFx};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphPose {
    pub dx: f64,
    pub dy: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    pub alpha: f64,
    pub skew: f64,
    /// scramble: when >= 0, shows index into the scramble glyph table (modulo); -1 = the char.
    pub scramble: f64,
    /// glitch: the red/cyan split distance in font-size units.
    pub rgb_split: f64,
    /// Blur approximation 0..1 (zoom/dissolve: drawn as a magnified translucent ghost).
    pub blur: f64,
    /// split: the two glyph halves' separation 0..1 (0 = joined).
    pub split: f64,
    /// flip: the backside tint applies while scaleX < 0.
    pub backside: bool,
    /// wipe: the fraction revealed along the row direction 0..1.
    pub reveal: f64,
}

/// Sung emphasis layered over enter/exit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SingPose {
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    /// 0..1 glyph colour mixing toward the flash tint (momentary).
    pub flash: f64,
    /// 0..1 halo strength.
    pub glow: f64,
    /// 0..1 glyph colour mixing toward the sung tint (kept after singing).
    pub color: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct FxContext {
    /// The glyph's index in the line and the visible glyph total.
    pub index: usize,
    pub count: usize,
    /// Four seed-fixed randoms 0..1.
    pub rand: [f64; 4],
    /// Vector from the glyph centre toward the text-group centre, in font-size units.
    pub to_center_x: f64,
    pub to_center_y: f64,
    /// The row's forward direction as a unit vector.
    pub dir_x: f64,
    pub dir_y: f64,
    /// Seconds since this animation stretch started (scramble flipping, glitch jitter).
    pub time: f64,
    /// Motion amplitude multiplier.
    pub motion: f64,
    /// The slide exit's travel distance in font-size units.
    pub slide_distance: f64,
}

/// Per-entrance single-glyph duration in seconds.
pub fn enter_duration(fx: EnterFx) -> f64 {
    match fx {
        EnterFx::Pop => 0.45,
        EnterFx::Drop => 0.62,
        EnterFx::Rise => 0.6,
        EnterFx::Spin => 0.62,
        EnterFx::Wipe => 0.42,
        EnterFx::Type => 0.12,
        EnterFx::Scramble => 0.75,
        EnterFx::Stretch => 0.55,
        EnterFx::Elastic => 0.85,
        EnterFx::Split => 0.5,
        EnterFx::Spiral => 0.85,
        EnterFx::Flip => 0.55,
        EnterFx::Glitch => 0.6,
        EnterFx::Stamp => 0.5,
        EnterFx::Wave => 0.75,
        EnterFx::Zoom => 0.6,
        EnterFx::Burst => 0.75,
    }
}

/// Roughly where in the entrance the glyph "arrives" (blocks appear then, so no empty block
/// waits for a flying glyph).
pub fn enter_arrival(fx: EnterFx) -> f64 {
    match fx {
        EnterFx::Pop => 0.0,
        EnterFx::Drop => 0.4,
        EnterFx::Rise => 0.3,
        EnterFx::Spin => 0.2,
        EnterFx::Wipe => 0.0,
        EnterFx::Type => 0.0,
        EnterFx::Scramble => 0.0,
        EnterFx::Stretch => 0.1,
        EnterFx::Elastic => 0.1,
        EnterFx::Split => 0.3,
        EnterFx::Spiral => 0.45,
        EnterFx::Flip => 0.15,
        EnterFx::Glitch => 0.0,
        EnterFx::Stamp => 0.35,
        EnterFx::Wave => 0.3,
        EnterFx::Zoom => 0.25,
        EnterFx::Burst => 0.3,
    }
}

/// The moment stamp slams home, as a fraction of its duration — the group shakes then.
pub const STAMP_IMPACT: f64 = 0.5;

// ─── Easings ────────────────────────────────────────────────────────────

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

fn ease_out_cubic(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_cubic(t: f64) -> f64 {
    t * t * t
}

fn ease_in_quad(t: f64) -> f64 {
    t * t
}

fn ease_out_quad(t: f64) -> f64 {
    1.0 - (1.0 - t) * (1.0 - t)
}

fn ease_out_expo(t: f64) -> f64 {
    if t >= 1.0 { 1.0 } else { 1.0 - 2f64.powf(-10.0 * t) }
}

fn ease_out_back(t: f64, s: f64) -> f64 {
    1.0 + (s + 1.0) * (t - 1.0).powi(3) + s * (t - 1.0).powi(2)
}

fn ease_in_back(t: f64, s: f64) -> f64 {
    (s + 1.0) * t * t * t - s * t * t
}

/// Damped cosine/sine: the (1 - q) factor lands them exactly at zero when q = 1.
fn damped_cos(q: f64, freq: f64, decay: f64) -> f64 {
    (-decay * q).exp() * (freq * q).cos() * (1.0 - q)
}

fn damped_sin(q: f64, freq: f64, decay: f64) -> f64 {
    (-decay * q).exp() * (freq * q).sin() * (1.0 - q)
}

/// Integer hash to 0..1 (scramble and glitch read frames off it; pure).
pub fn hash01(a: u32, b: u32) -> f64 {
    let mut h = (a ^ 0x9e3779b9).wrapping_mul(0x85ebca6b) ^ (b.wrapping_add(0x632be5ab)).wrapping_mul(0xc2b2ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a2d39);
    h ^= h >> 15;
    f64::from(h) / 4294967296.0
}

// ─── Poses ──────────────────────────────────────────────────────────────

pub fn rest_pose() -> GlyphPose {
    GlyphPose {
        dx: 0.0,
        dy: 0.0,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation: 0.0,
        alpha: 1.0,
        skew: 0.0,
        scramble: -1.0,
        rgb_split: 0.0,
        blur: 0.0,
        split: 0.0,
        backside: false,
        reveal: 1.0,
    }
}

pub fn rest_sing() -> SingPose {
    SingPose {
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        scale_x: 1.0,
        scale_y: 1.0,
        rotation: 0.0,
        flash: 0.0,
        glow: 0.0,
        color: 0.0,
    }
}

/// Scale the motion amplitude (displacement, rotation, deviation of scale from 1, skew, split).
fn apply_motion(mut pose: GlyphPose, motion: f64) -> GlyphPose {
    if motion == 1.0 {
        return pose;
    }
    pose.dx *= motion;
    pose.dy *= motion;
    pose.rotation *= motion;
    pose.skew *= motion;
    pose.rgb_split *= motion;
    pose.scale_x = 1.0 + (pose.scale_x - 1.0) * motion;
    pose.scale_y = 1.0 + (pose.scale_y - 1.0) * motion;
    pose
}

fn scaled(pose: &mut GlyphPose, scale: f64) {
    pose.scale_x = scale;
    pose.scale_y = scale;
}

/// Entrance: p = this glyph's progress 0..1; at p = 1 the pose is exactly rest.
pub fn enter_pose(fx: EnterFx, p: f64, ctx: &FxContext) -> GlyphPose {
    let mut pose = rest_pose();
    if p >= 1.0 {
        return pose;
    }
    let q = clamp01(p);
    let [r0, r1, r2, _] = ctx.rand;
    match fx {
        EnterFx::Pop => {
            // Pops from 0 past 1.2 and settles, squash and stretch alternating.
            let s = ease_out_back(q, 2.4);
            scaled(&mut pose, s);
            pose.scale_y = s * (1.0 + 0.14 * damped_sin(q, 14.0, 3.0));
            pose.scale_x = s * (1.0 - 0.1 * damped_sin(q, 14.0, 3.0));
            pose.rotation = (r0 - 0.5) * 0.7 * (1.0 - ease_out_cubic(q));
            pose.dy = 0.25 * (1.0 - ease_out_cubic(q));
            pose.alpha = clamp01(q * 6.0);
        }
        EnterFx::Drop => {
            // Free fall (stretching vertically), squash on landing, two bounces.
            if q < 0.48 {
                let f = q / 0.48;
                pose.dy = -2.4 * (1.0 - f * f);
                pose.scale_y = 1.0 + 0.3 * f;
                pose.scale_x = 1.0 - 0.12 * f;
            } else {
                let f = (q - 0.48) / 0.52;
                pose.dy = -0.32 * (f * std::f64::consts::PI * 2.0).sin().abs() * (-3.0 * f).exp() * (1.0 - f);
                pose.scale_y = 1.0 - 0.3 * damped_cos(f, 16.0, 4.0);
                pose.scale_x = 1.0 + 0.22 * damped_cos(f, 16.0, 4.0);
            }
            pose.alpha = clamp01(q * 7.0);
        }
        EnterFx::Rise => {
            // Rises from below stretching vertically, squashes flat on arrival.
            let f = clamp01(q / 0.58);
            let e = ease_out_cubic(f);
            pose.dy = 1.7 * (1.0 - e);
            if q < 0.58 {
                pose.scale_y = 1.0 + 0.55 * (1.0 - e);
                pose.scale_x = 1.0 - 0.28 * (1.0 - e);
            } else {
                let g = (q - 0.58) / 0.42;
                pose.scale_y = 1.0 - 0.2 * damped_sin(g, 11.0, 2.5);
                pose.scale_x = 1.0 + 0.16 * damped_sin(g, 11.0, 2.5);
                pose.dy += 0.08 * damped_sin(g, 11.0, 2.5);
            }
            pose.alpha = clamp01(q * 4.0);
        }
        EnterFx::Spin => {
            let e = ease_out_back(q, 1.9);
            pose.rotation = -2.6 * (1.0 - e) * if r0 < 0.5 { 1.0 } else { -1.0 };
            scaled(&mut pose, 0.15 + 0.85 * e);
            pose.dx = -0.7 * (1.0 - ease_out_cubic(q)) * ctx.dir_x;
            pose.dy = -0.7 * (1.0 - ease_out_cubic(q)) * ctx.dir_y - 0.3 * (std::f64::consts::PI * q).sin() * (1.0 - q);
            pose.alpha = clamp01(q * 4.0);
        }
        EnterFx::Wipe => {
            // Masked reveal; the glyph itself slides slightly along the row with a skew.
            let e = ease_out_cubic(q);
            pose.reveal = ease_out_cubic(clamp01(q / 0.8));
            pose.dx = -0.35 * (1.0 - e) * ctx.dir_x;
            pose.dy = -0.35 * (1.0 - e) * ctx.dir_y;
            pose.skew = -0.3 * (1.0 - e);
            pose.alpha = clamp01(q * 8.0);
        }
        EnterFx::Type => {
            // Appears at once with a very short overshoot.
            pose.alpha = if q > 0.0 { 1.0 } else { 0.0 };
            scaled(&mut pose, 1.0 + 0.3 * (1.0 - clamp01(q / 0.6)).powi(2));
        }
        EnterFx::Scramble => {
            // Random glyphs flipping (~22/s) for the first 72%, a soft overshoot on settle.
            pose.alpha = clamp01(q * 8.0);
            if q < 0.72 {
                let frame = (ctx.time * 22.0).floor() as u32;
                pose.scramble = (hash01(frame, (r0 * 1e6) as u32) * 1e6).floor();
                pose.dy = (hash01(frame + 7, (r1 * 1e6) as u32) - 0.5) * 0.12;
                pose.alpha *= 0.75 + 0.25 * hash01(frame + 13, 1);
            } else {
                scaled(&mut pose, 1.0 + 0.16 * (1.0 - (q - 0.72) / 0.28).powi(2));
            }
        }
        EnterFx::Stretch => {
            // Stretches horizontally to 3x flattened, snaps back quivering.
            let k = (1.0 - q).powi(3);
            pose.scale_x = 1.0 + 2.0 * k - 0.16 * damped_sin(q, 13.0, 3.0);
            pose.scale_y = 1.0 - 0.72 * k + 0.12 * damped_sin(q, 13.0, 3.0);
            pose.dx = -1.4 * k * ctx.dir_x;
            pose.dy = -1.4 * k * ctx.dir_y;
            pose.alpha = clamp01(q * 5.0);
        }
        EnterFx::Elastic => {
            // Springs back from a random-direction offset, stretching along the motion.
            let angle = r0 * std::f64::consts::PI * 2.0;
            let spring = (-4.2 * q).exp() * (q * std::f64::consts::PI * 4.5).cos() * (1.0 - q);
            pose.dx = angle.cos() * 1.6 * spring;
            pose.dy = angle.sin() * 1.6 * spring;
            pose.rotation = (r1 - 0.5) * 0.8 * spring;
            pose.scale_x = 1.0 + 0.18 * spring.abs();
            pose.scale_y = 1.0 - 0.12 * spring.abs();
            pose.alpha = clamp01(q * 5.0);
        }
        EnterFx::Split => {
            // Two halves joining from the sides (the scene draws two half textures), a small
            // shudder as they meet.
            pose.split = 1.0 - ease_out_expo(clamp01(q / 0.8));
            if q > 0.8 {
                let g = (q - 0.8) / 0.2;
                pose.scale_x = 1.0 + 0.1 * damped_sin(g, 10.0, 2.0);
                pose.scale_y = 1.0 - 0.08 * damped_sin(g, 10.0, 2.0);
            }
            pose.alpha = clamp01(q * 5.0);
        }
        EnterFx::Spiral => {
            let e = ease_out_cubic(q);
            let radius = 3.4 * (1.0 - e);
            let angle = r0 * std::f64::consts::PI * 2.0 + std::f64::consts::PI * 2.5 * (1.0 - e);
            pose.dx = angle.cos() * radius;
            pose.dy = angle.sin() * radius * 0.8;
            pose.rotation = -std::f64::consts::PI * 2.0 * (1.0 - e) * if r1 < 0.5 { 1.0 } else { -1.0 };
            scaled(&mut pose, 0.25 + 0.75 * ease_out_back(q, 1.5));
            pose.alpha = clamp01(q * 3.0);
        }
        EnterFx::Flip => {
            // Flip about the vertical axis: edge-on through the back to the front, slightly
            // lifted mid-flip.
            let phi = std::f64::consts::PI * 2.5 * (1.0 - ease_out_cubic(q));
            pose.scale_x = phi.cos();
            pose.backside = pose.scale_x < 0.0;
            pose.scale_y = 1.0 + 0.08 * phi.sin();
            pose.dy = -0.3 * (std::f64::consts::PI * q).sin() * (1.0 - q);
            pose.alpha = clamp01(q * 6.0);
        }
        EnterFx::Glitch => {
            // Per-frame jumps for the first 80%: horizontal offsets, RGB split, skew,
            // occasional dropouts; stable after.
            if q < 0.8 {
                let frame = (ctx.time * 24.0).floor() as u32;
                let seed = (r0 * 1e6) as u32;
                let intensity = 1.0 - q / 0.8;
                let h1 = hash01(frame, seed);
                let h2 = hash01(frame, seed + 1);
                let h3 = hash01(frame, seed + 2);
                let h4 = hash01(frame, seed + 3);
                pose.dx = if h2 > 0.35 { (h1 - 0.5) * 0.9 * intensity } else { 0.0 };
                pose.rgb_split = (0.05 + 0.13 * h3) * intensity;
                pose.skew = if h4 > 0.7 { (h1 - 0.5) * 0.9 * intensity } else { 0.0 };
                pose.scale_x = if h2 > 0.82 { 1.0 + 0.4 * intensity } else { 1.0 };
                pose.alpha = clamp01(q * 10.0) * if hash01(frame, seed + 4) > 0.18 { 1.0 } else { 0.25 };
            }
        }
        EnterFx::Stamp => {
            // Accelerates down from 2.6x, squashes flat on impact and rebounds (the group
            // shake comes from stamp_shake).
            if q < STAMP_IMPACT {
                let f = q / STAMP_IMPACT;
                scaled(&mut pose, 2.6 - 1.6 * ease_in_quad(f));
                pose.rotation = (r0 - 0.5) * 0.35 * (1.0 - f);
                pose.alpha = clamp01(f * 2.2);
            } else {
                let f = (q - STAMP_IMPACT) / (1.0 - STAMP_IMPACT);
                pose.scale_x = 1.0 + 0.22 * damped_cos(f, 17.0, 4.0);
                pose.scale_y = 1.0 - 0.22 * damped_cos(f, 17.0, 4.0);
            }
        }
        EnterFx::Wave => {
            let k = (1.0 - q).powf(1.5);
            pose.dy = 1.1 * k * (q * std::f64::consts::PI * 3.0).cos();
            pose.rotation = 0.4 * k * (q * std::f64::consts::PI * 3.0).sin();
            pose.scale_y = 1.0 + 0.18 * k * (q * std::f64::consts::PI * 3.0 + 0.6).sin();
            pose.alpha = clamp01(q * 4.0);
        }
        EnterFx::Zoom => {
            // Pulls back from the lens (large, blurred): glyphs farther from centre fling
            // farther out while enlarged.
            let e = ease_out_expo(q);
            let k = 1.8 * (1.0 - e);
            scaled(&mut pose, 1.0 + k * 1.5);
            pose.dx = -ctx.to_center_x * k;
            pose.dy = -ctx.to_center_y * k;
            pose.blur = (1.0 - q).powf(1.4);
            pose.alpha = clamp01(q * 3.5);
        }
        EnterFx::Burst => {
            // Explodes outward from the group centre: overshoots home and returns, spinning.
            let e = ease_out_back(q, 1.8);
            pose.dx = ctx.to_center_x * (1.0 - e);
            pose.dy = ctx.to_center_y * (1.0 - e);
            scaled(&mut pose, 0.2 + 0.8 * ease_out_back(clamp01(q * 1.3), 1.6));
            pose.rotation = (r2 - 0.5) * 4.0 * (1.0 - ease_out_cubic(q));
            pose.alpha = clamp01(q * 6.0);
        }
    }
    apply_motion(pose, ctx.motion)
}

/// Exit: p = this glyph's progress 0..1; p = 0 is rest, at p = 1 alpha is always 0.
pub fn exit_pose(fx: ExitFx, p: f64, ctx: &FxContext) -> GlyphPose {
    let mut pose = rest_pose();
    if p <= 0.0 {
        return pose;
    }
    let q = clamp01(p);
    let [r0, r1, r2, _] = ctx.rand;
    match fx {
        ExitFx::Ascend => {
            // A soft dip gathering force, then accelerating upward stretched vertically.
            let e = ease_in_cubic(q);
            let dip = if q < 0.22 { ((q / 0.22) * std::f64::consts::PI).sin() * 0.12 } else { 0.0 };
            pose.dy = dip - 2.8 * e;
            pose.dx = (r0 - 0.5) * 0.7 * e;
            pose.rotation = (r1 - 0.5) * 0.5 * e;
            pose.scale_y = 1.0 + 0.45 * e;
            pose.scale_x = 1.0 - 0.22 * e;
            pose.alpha = 1.0 - ease_in_quad(q);
        }
        ExitFx::Scatter => {
            // Outward from the group centre with random deflection, rotation, shrinking.
            let mut ox = -ctx.to_center_x + (r0 - 0.5) * 2.0;
            let mut oy = -ctx.to_center_y + (r1 - 0.5) * 2.0;
            // JavaScript's `Math.hypot(...) || 1`: only zero (or NaN) falls back; tiny
            // nonzero vectors keep their exact length.
            let mut len = ox.hypot(oy);
            if len == 0.0 || len.is_nan() {
                len = 1.0;
            }
            ox /= len;
            oy /= len;
            let e = ease_out_cubic(q);
            let dist = 2.4 + r2 * 1.8;
            pose.dx = ox * dist * e;
            pose.dy = oy * dist * e;
            pose.rotation = (r1 - 0.5) * 3.2 * e;
            scaled(&mut pose, 1.0 - 0.65 * e);
            pose.alpha = 1.0 - q.powf(1.6);
        }
        ExitFx::Shrink => {
            // Swells first, then accelerates into a point.
            let s = if q < 0.2 {
                1.0 + 0.16 * ((q / 0.2) * std::f64::consts::PI / 2.0).sin()
            } else {
                1.16 * (1.0 - ease_in_back((q - 0.2) / 0.8, 1.4))
            };
            scaled(&mut pose, s.max(0.0));
            pose.rotation = (r0 - 0.5) * 0.9 * q;
            pose.alpha = if q > 0.8 { (1.0 - q) / 0.2 } else { 1.0 };
        }
        ExitFx::Slide => {
            // Pulls back along the layout direction then flings out, stretching and skewing
            // with speed.
            let e = ease_in_back(q, 1.6);
            let dist = ctx.slide_distance.max(0.0);
            pose.dx = ctx.dir_x * dist * e;
            pose.dy = ctx.dir_y * dist * e;
            pose.scale_x = 1.0 + 0.45 * ease_in_quad(q) * ctx.dir_x.abs();
            pose.scale_y = 1.0 + 0.45 * ease_in_quad(q) * ctx.dir_y.abs();
            pose.skew = -0.45 * ease_in_quad(q) * if ctx.dir_x >= 0.0 { 1.0 } else { -1.0 };
            pose.alpha = 1.0 - clamp01((q - 0.45) / 0.55).powf(1.5);
        }
        ExitFx::Dissolve => {
            // Crumbles into sparks: flickering fade, slight swelling upward drift, ghost
            // dispersal (the sparks themselves are MG's at the glyph centre).
            let frame = (ctx.time * 20.0).floor() as u32;
            let flicker = hash01(frame, (r0 * 1e6) as u32);
            pose.alpha = (1.0 - q).powf(1.3) * (1.0 - 0.45 * q * flicker);
            scaled(&mut pose, 1.0 + 0.14 * ease_out_quad(q));
            pose.dy = -0.35 * ease_out_quad(q);
            pose.blur = q;
        }
        ExitFx::Fall => {
            // Drops like willow fire: accelerating fall, gentle sway, stretching, slow fade.
            let e = ease_in_quad(q);
            pose.dy = 3.0 * e;
            pose.dx = 0.28 * (q * std::f64::consts::PI * 2.0 + r0 * 6.0).sin() * q;
            pose.rotation = (r1 - 0.5) * 1.2 * e;
            pose.scale_y = 1.0 + 0.4 * e;
            pose.scale_x = 1.0 - 0.25 * e;
            pose.alpha = 1.0 - q.powf(1.6);
        }
        ExitFx::Blink => {
            // On-off-on-off, the lit moments shortening, ending dark.
            let on = q < 0.14
                || (0.24..0.4).contains(&q)
                || (0.5..0.6).contains(&q)
                || (0.7..0.76).contains(&q)
                || (0.82..0.85).contains(&q);
            pose.alpha = if on && q < 1.0 { 1.0 } else { 0.0 };
            scaled(&mut pose, 1.0 + if on { 0.05 * q } else { 0.0 });
        }
    }
    if q >= 1.0 {
        pose.alpha = 0.0;
    }
    apply_motion(pose, ctx.motion)
}

/// Emphasis: u = seconds since the glyph started being sung (< 0 = not yet), duration = how
/// long it is sung.
pub fn sing_pose(fx: SingFx, u: f64, duration: f64, rand: f64, motion: f64) -> SingPose {
    let mut pose = rest_sing();
    if u < 0.0 || fx == SingFx::None {
        return pose;
    }
    let hold = duration.max(0.12);
    // Held while sung, released within 0.35s after.
    let envelope = clamp01(u / 0.08) * (1.0 - clamp01((u - hold) / 0.35));
    match fx {
        SingFx::Bounce => {
            let period = 0.3;
            if u < period {
                pose.dy = -0.26 * ((u / period) * std::f64::consts::PI).sin();
                pose.scale_y = 1.0 + 0.08 * ((u / period) * std::f64::consts::PI).sin();
            } else if u < period + 0.16 {
                pose.dy = -0.06 * (((u - period) / 0.16) * std::f64::consts::PI).sin();
            }
            let land = u - period;
            if (0.0..0.3).contains(&land) {
                let f = land / 0.3;
                pose.scale_y = 1.0 - 0.14 * damped_cos(f, 14.0, 3.0);
                pose.scale_x = 1.0 + 0.1 * damped_cos(f, 14.0, 3.0);
            }
        }
        SingFx::Flash => {
            pose.flash = (-u / 0.16).exp();
            pose.scale = 1.0 + 0.2 * (-u / 0.1).exp() * clamp01(u / 0.03);
        }
        SingFx::Swell => {
            pose.scale = 1.0 + 0.24 * ease_out_back(clamp01(u / 0.18), 2.0) * (1.0 - clamp01((u - hold) / 0.35));
        }
        SingFx::Shake => {
            let decay = (-(u - hold).max(0.0) / 0.08).exp();
            let k = clamp01(u / 0.04) * decay * if u < hold + 0.4 { 1.0 } else { 0.0 };
            pose.dx = 0.06 * (u * 61.0 + rand * 9.0).sin() * k;
            pose.dy = 0.04 * (u * 47.0 + rand * 5.0).sin() * k;
            pose.rotation = 0.08 * (u * 53.0 + rand * 7.0).sin() * k;
        }
        SingFx::Jump => {
            let period = 0.42;
            if u < period {
                let f = u / period;
                pose.dy = -0.5 * (f * std::f64::consts::PI).sin();
                pose.rotation =
                    if rand < 0.5 { 1.0 } else { -1.0 } * 0.22 * (f * std::f64::consts::PI * 2.0).sin() * (1.0 - f);
                pose.scale_y = 1.0 + 0.2 * (f * std::f64::consts::PI).sin() * (1.0 - f);
                pose.scale_x = 1.0 - 0.12 * (f * std::f64::consts::PI).sin() * (1.0 - f);
            } else if u < period + 0.35 {
                let f = (u - period) / 0.35;
                pose.scale_y = 1.0 - 0.2 * damped_cos(f, 13.0, 3.0);
                pose.scale_x = 1.0 + 0.16 * damped_cos(f, 13.0, 3.0);
            }
        }
        SingFx::Glow => {
            pose.glow = envelope;
            pose.flash = 0.35 * envelope;
            pose.scale = 1.0 + 0.07 * envelope;
        }
        SingFx::Underline => {
            // The underline itself is drawn separately by the text engine; the glyph only lifts.
            pose.dy = -0.05 * envelope;
        }
        SingFx::Color => {
            pose.color = clamp01(u / 0.1);
            pose.scale = 1.0 + 0.14 * (-u / 0.12).exp() * clamp01(u / 0.03);
        }
        SingFx::None => {}
    }
    if motion != 1.0 {
        pose.dx *= motion;
        pose.dy *= motion;
        pose.rotation *= motion;
        pose.scale = 1.0 + (pose.scale - 1.0) * motion;
        pose.scale_x = 1.0 + (pose.scale_x - 1.0) * motion;
        pose.scale_y = 1.0 + (pose.scale_y - 1.0) * motion;
    }
    pose
}

/// Compose: enter ∘ exit — displacement adds, scale and alpha multiply, special fields take
/// whichever side is not at rest.
pub fn combine_poses(a: &GlyphPose, b: &GlyphPose) -> GlyphPose {
    GlyphPose {
        dx: a.dx + b.dx,
        dy: a.dy + b.dy,
        scale_x: a.scale_x * b.scale_x,
        scale_y: a.scale_y * b.scale_y,
        rotation: a.rotation + b.rotation,
        alpha: a.alpha * b.alpha,
        skew: a.skew + b.skew,
        scramble: if a.scramble >= 0.0 { a.scramble } else { b.scramble },
        rgb_split: a.rgb_split + b.rgb_split,
        blur: a.blur.max(b.blur),
        split: a.split.max(b.split),
        backside: a.backside || b.backside,
        reveal: a.reveal.min(b.reveal),
    }
}

// ─── Schedules ──────────────────────────────────────────────────────────

/// Entrance order: reading order; scramble/glitch shuffled; zoom/burst from the middle out.
pub fn enter_order(fx: EnterFx, count: usize, rand: &mut dyn FnMut() -> f64) -> Vec<f64> {
    let order: Vec<usize> = (0..count).collect();
    if fx == EnterFx::Scramble || fx == EnterFx::Glitch {
        let mut order = order;
        for i in (1..count).rev() {
            let j = (rand() * (i + 1) as f64).floor() as usize;
            order.swap(i, j.min(i));
        }
        // order[k] = the glyph appearing k-th — convert to "where glyph i ranks".
        let mut rank = vec![0.0; count];
        for (k, glyph) in order.iter().enumerate() {
            rank[*glyph] = k as f64;
        }
        return rank;
    }
    if fx == EnterFx::Zoom || fx == EnterFx::Burst {
        let mid = (count as f64 - 1.0) / 2.0;
        return order.iter().map(|index| ((*index as f64 - mid).abs() * 2.0).round() / 2.0).collect();
    }
    order.iter().map(|index| *index as f64).collect()
}

/// Per-entrance stagger multiplier: burst opens nearly at once, stamp slams one by one.
fn stagger_factor(fx: EnterFx) -> f64 {
    match fx {
        EnterFx::Burst => 0.35,
        EnterFx::Zoom => 0.6,
        EnterFx::Stamp => 1.35,
        EnterFx::Type => 1.0,
        _ => 1.0,
    }
}

pub struct EnterSchedule {
    /// When each glyph starts entering (NaN for blanks).
    pub start: Vec<f64>,
    /// The compressed single-glyph duration.
    pub duration: f64,
    pub landed: Vec<f64>,
}

/// The entrance schedule. ranks[i] = glyph i's appearance rank (-1 blanks; ties allowed).
/// The last glyph lands no later than the deadline (the line's first sung glyph): compress
/// the stagger first, then the per-glyph duration (never under 0.1s).
pub fn schedule_enter(fx: EnterFx, ranks: &[f64], enter_at: f64, stagger: f64, deadline: f64) -> EnterSchedule {
    let max_rank = ranks.iter().copied().fold(0.0, f64::max);
    let mut step = stagger.max(0.0) * stagger_factor(fx);
    let mut duration = enter_duration(fx);
    let available = deadline - enter_at;
    if step * max_rank + duration > available {
        step = if max_rank > 0.0 { step.min((available - duration) / max_rank).max(0.0) } else { 0.0 };
        if step * max_rank + duration > available {
            // Compressed as far as stagger goes: duration and interval shrink proportionally.
            let ratio = available.max(0.0) / (step * max_rank + duration);
            step *= ratio;
            duration = (duration * ratio).max(0.1);
            if step * max_rank + duration > available {
                step = if max_rank > 0.0 { ((available - duration) / max_rank).max(0.0) } else { 0.0 };
            }
        }
    }
    let start: Vec<f64> =
        ranks.iter().map(|rank| if *rank < 0.0 { f64::NAN } else { enter_at + rank * step }).collect();
    EnterSchedule { duration, landed: start.iter().map(|value| value + duration).collect(), start }
}

pub struct ExitSchedule {
    pub start: Vec<f64>,
    pub end: Vec<f64>,
}

/// The exit schedule: staggered per glyph, everything done by exitAt + exitDuration.
pub fn schedule_exit(ranks: &[f64], exit_at: f64, exit_duration: f64) -> ExitSchedule {
    let max_rank = ranks.iter().copied().fold(0.0, f64::max);
    let total = exit_duration.max(0.001);
    let step = if max_rank > 0.0 { (total * 0.4 / max_rank).min(0.05) } else { 0.0 };
    let each = total - step * max_rank;
    let start: Vec<f64> = ranks.iter().map(|rank| if *rank < 0.0 { f64::NAN } else { exit_at + rank * step }).collect();
    ExitSchedule { end: start.iter().map(|value| value + each).collect(), start }
}

/// stamp's whole-group shake in pixels as each glyph slams home.
pub fn stamp_shake(time: f64, impacts: &[f64], amplitude: f64) -> (f64, f64) {
    let (mut x, mut y) = (0.0, 0.0);
    for (i, impact) in impacts.iter().enumerate() {
        let tau = time - impact;
        if !(0.0..=0.45).contains(&tau) {
            continue;
        }
        let k = amplitude * (-tau / 0.085).exp();
        x += k * (tau * 96.0 + i as f64 * 1.7).sin();
        y += k * 0.8 * (tau * 77.0 + i as f64 * 2.3 + 1.0).sin();
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> FxContext {
        FxContext {
            index: 0,
            count: 8,
            rand: [0.3, 0.6, 0.9, 0.1],
            to_center_x: 0.5,
            to_center_y: -0.2,
            dir_x: 1.0,
            dir_y: 0.0,
            time: 0.3,
            motion: 1.0,
            slide_distance: 7.0,
        }
    }

    const ENTERS: [EnterFx; 17] = [
        EnterFx::Pop,
        EnterFx::Drop,
        EnterFx::Rise,
        EnterFx::Spin,
        EnterFx::Wipe,
        EnterFx::Type,
        EnterFx::Scramble,
        EnterFx::Stretch,
        EnterFx::Elastic,
        EnterFx::Split,
        EnterFx::Spiral,
        EnterFx::Flip,
        EnterFx::Glitch,
        EnterFx::Stamp,
        EnterFx::Wave,
        EnterFx::Zoom,
        EnterFx::Burst,
    ];

    #[test]
    fn every_entrance_lands_exactly_at_rest() {
        for fx in ENTERS {
            assert_eq!(enter_pose(fx, 1.0, &ctx()), rest_pose(), "{fx:?} at p=1");
            assert_eq!(enter_pose(fx, 1.5, &ctx()), rest_pose(), "{fx:?} past the end");
        }
    }

    #[test]
    fn entrances_start_invisible_or_displaced() {
        for fx in ENTERS {
            let start = enter_pose(fx, 0.0, &ctx());
            let displaced = start.alpha < 1.0
                || start.dx.abs() > 0.01
                || start.dy.abs() > 0.01
                || (start.scale_x - 1.0).abs() > 0.01
                || start.reveal < 1.0
                || start.split > 0.0;
            assert!(displaced, "{fx:?} starts displaced: {start:?}");
        }
    }

    #[test]
    fn every_exit_ends_invisible() {
        for fx in [
            ExitFx::Ascend,
            ExitFx::Scatter,
            ExitFx::Shrink,
            ExitFx::Slide,
            ExitFx::Dissolve,
            ExitFx::Fall,
            ExitFx::Blink,
        ] {
            assert_eq!(exit_pose(fx, 1.0, &ctx()).alpha, 0.0, "{fx:?} ends invisible");
            assert_eq!(exit_pose(fx, 0.0, &ctx()), rest_pose(), "{fx:?} starts at rest");
        }
    }

    #[test]
    fn ascend_dips_before_rising() {
        let early = exit_pose(ExitFx::Ascend, 0.1, &ctx());
        assert!(early.dy > 0.0, "dips down first: {}", early.dy);
        let late = exit_pose(ExitFx::Ascend, 0.8, &ctx());
        assert!(late.dy < -1.0, "then flies up: {}", late.dy);
    }

    #[test]
    fn sing_poses_rest_before_being_sung() {
        for fx in [
            SingFx::Bounce,
            SingFx::Flash,
            SingFx::Swell,
            SingFx::Shake,
            SingFx::Jump,
            SingFx::Glow,
            SingFx::Underline,
            SingFx::Color,
        ] {
            assert_eq!(sing_pose(fx, -0.1, 0.4, 0.5, 1.0), rest_sing(), "{fx:?} before");
        }
    }

    #[test]
    fn glow_envelope_holds_and_releases() {
        let held = sing_pose(SingFx::Glow, 0.3, 0.5, 0.5, 1.0);
        assert!(held.glow > 0.9, "held while sung: {}", held.glow);
        let after = sing_pose(SingFx::Glow, 1.2, 0.5, 0.5, 1.0);
        assert!(after.glow < 0.5, "released after: {}", after.glow);
    }

    #[test]
    fn combine_takes_the_active_side() {
        let mut a = rest_pose();
        a.dx = 1.0;
        a.scramble = 4.0;
        let mut b = rest_pose();
        b.dy = 2.0;
        b.blur = 0.5;
        let out = combine_poses(&a, &b);
        assert_eq!(out.dx, 1.0);
        assert_eq!(out.dy, 2.0);
        assert_eq!(out.scramble, 4.0, "scramble from the non-rest side");
        assert_eq!(out.blur, 0.5);
    }

    #[test]
    fn enter_schedule_compresses_to_the_deadline() {
        let ranks: Vec<f64> = (0..10).map(|i| i as f64).collect();
        let schedule = schedule_enter(EnterFx::Pop, &ranks, 1.0, 0.1, 1.6);
        let last_land = schedule.landed.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(last_land <= 1.6 + 1e-9, "lands by the deadline: {last_land}");
    }

    #[test]
    fn zoom_orders_from_the_middle_out() {
        let order = enter_order(EnterFx::Zoom, 5, &mut || 0.5);
        assert_eq!(order, vec![2.0, 1.0, 0.0, 1.0, 2.0]);
    }

    #[test]
    fn stamp_shake_impacts_then_settles() {
        let impacts = [1.0];
        let (x, y) = stamp_shake(1.02, &impacts, 5.0);
        assert!(x.abs() + y.abs() > 0.1, "shaking at impact");
        let (x2, y2) = stamp_shake(2.0, &impacts, 5.0);
        assert_eq!((x2, y2), (0.0, 0.0), "settled long after");
    }
}
