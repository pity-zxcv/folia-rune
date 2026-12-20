// The lyric wheel's motion and transform composition, from VisualizerPendolo.tsx and
// PendoloRotatingLine.tsx. The layout re-centres on the active line instantly when it changes;
// the escapement spring's rotational kick is what carries the motion — at the moment the target
// jumps the spring is one step behind, rotating the rail back by exactly the re-centred amount,
// and it settles to zero as the spring arrives.

use super::geometry::LineItem;
use super::timeline::rotating_line_opacity;

/// The spring the wheel's ratchet runs on: framer-motion `useSpring` with mass 0.8, stiffness and
/// damping scaled by the tuning and the motion profile. Physics-based springs in framer integrate
/// semi-implicitly; substepping keeps this close at any frame dt.
#[derive(Clone, Copy, Debug, Default)]
pub struct TickSpring {
    pub position: f64,
    pub velocity: f64,
}

impl TickSpring {
    pub fn settled(&self, target: f64) -> bool {
        (self.position - target).abs() < 1e-4 && self.velocity.abs() < 1e-4
    }

    pub fn step(&mut self, target: f64, dt: f64, stiffness: f64, damping: f64, mass: f64) {
        let mut remaining = dt.min(0.1);
        while remaining > 1e-9 {
            let step = remaining.min(1.0 / 120.0);
            remaining -= step;
            let acceleration = ((target - self.position) * stiffness - self.velocity * damping) / mass;
            self.velocity += acceleration * step;
            self.position += self.velocity * step;
        }
        if self.settled(target) {
            self.position = target;
            self.velocity = 0.0;
        }
    }
}

/// Spring parameters: stiffness `180 * snappiness * escapementSpringMultiplier`,
/// damping `(18 + 4 / max(0.5, snappiness)) * escapementDampingMultiplier`, mass 0.8.
pub fn spring_params(tick_snappiness: f64, spring_multiplier: f64, damping_multiplier: f64) -> (f64, f64, f64) {
    (180.0 * tick_snappiness * spring_multiplier, (18.0 + 4.0 / tick_snappiness.max(0.5)) * damping_multiplier, 0.8)
}

/// The rail's on-screen rotation in degrees: `-(tick - target) * angleStep` then mirrored.
pub fn rail_rotation_deg(tick: f64, target: f64, angle_step_rad: f64, side_sign: f64) -> f64 {
    -(tick - target) * angle_step_rad.to_degrees() * side_sign
}

/// A 2×3 affine matrix mapping row-bitmap pixels (CSS px units) to screen CSS pixels.
/// [a c e; b d f] — x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Affine {
    pub const IDENTITY: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    /// The inverse affine when its linear part is not degenerate.
    pub fn inverse(self) -> Option<Affine> {
        let determinant = self.a * self.d - self.b * self.c;
        if determinant.abs() < 1e-6 {
            return None;
        }
        let a = self.d / determinant;
        let b = -self.b / determinant;
        let c = -self.c / determinant;
        let d = self.a / determinant;
        Some(Affine { a, b, c, d, e: -(a * self.e + c * self.f), f: -(b * self.e + d * self.f) })
    }

    pub fn translation(x: f32, y: f32) -> Affine {
        Affine { e: x, f: y, ..Affine::IDENTITY }
    }

    /// self ∘ other — apply other first, then self.
    pub fn then(self, other: Affine) -> Affine {
        Affine {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    fn rotation_about(deg: f32, ox: f32, oy: f32) -> Affine {
        let rad = deg.to_radians();
        let (sin, cos) = rad.sin_cos();
        // T(o) · R · T(-o)
        Affine { a: cos, b: sin, c: -sin, d: cos, e: ox - ox * cos + oy * sin, f: oy - ox * sin - oy * cos }
    }

    pub fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
}

/// The full flat-mode transform of one lyric line, transcribing the nested CSS chain:
/// translateY(-50%) inside, then rotate(side·angle·0.35)·scale, then rotate(-rail·0.65) — both
/// about the text origin — then positioned at the anchor and rotated with the rail about the hub.
/// `origin_x` is 0 for the unmirrored left-center origin, the block width when mirrored.
#[allow(clippy::too_many_arguments)]
pub fn line_transform(
    item: &LineItem,
    rail_deg: f32,
    side_sign: f32,
    hub_x: f32,
    hub_y: f32,
    origin_x: f32,
    block_height: f32,
) -> Affine {
    let origin_y = block_height / 2.0;
    // Innermost: the content shifts up by half its height.
    let shift = Affine::translation(0.0, -block_height / 2.0);
    // rotate(angle·0.35·side) scale(item.scale) about the origin — scale first, then rotate.
    let angle = side_sign * item.angle_deg * 0.35;
    let rad = angle.to_radians();
    let (sin, cos) = rad.sin_cos();
    let s = item.scale;
    let inner = Affine {
        a: cos * s,
        b: sin * s,
        c: -sin * s,
        d: cos * s,
        e: origin_x - origin_x * cos * s + origin_y * sin * s,
        f: origin_y - origin_x * sin * s - origin_y * cos * s,
    }
    .then(shift);
    // The text's own counter-rotation, again about the origin.
    let counter = Affine::rotation_about(-rail_deg * 0.65, origin_x, origin_y).then(inner);
    // Into rail space at the anchor, then the rail rotation about the hub.
    Affine::rotation_about(rail_deg, hub_x, hub_y).then(Affine::translation(item.x, item.y)).then(counter)
}

/// Opacity of one line on the wheel: the visible-arc fade over the base alpha, mirrored by the
/// caller passing the unmirrored rotation.
pub fn line_opacity(item: &LineItem, rail_deg: f64, mirrored: bool) -> f64 {
    let unmirrored = if mirrored { -rail_deg } else { rail_deg };
    rotating_line_opacity(item.angle_deg as f64, unmirrored, item.alpha as f64)
}

/// One lyric row's interactive block in screen space. `width` and `height` are in the line's
/// local, untransformed CSS px; `transform` is exactly the affine used for its bitmap quads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitBox {
    pub index: usize,
    pub transform: Affine,
    pub width: f32,
    pub height: f32,
}

/// The topmost lyric block containing `(x, y)`, or `None` outside every line. Boxes are supplied
/// in draw order; later rows win where the curved wheel overlaps them.
pub fn hit_test(boxes: &[HitBox], x: f32, y: f32) -> Option<usize> {
    boxes.iter().rev().find_map(|hit| {
        let inverse = hit.transform.inverse()?;
        let (local_x, local_y) = inverse.apply(x, y);
        (local_x >= 0.0 && local_x <= hit.width && local_y >= 0.0 && local_y <= hit.height).then_some(hit.index)
    })
}
