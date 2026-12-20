// Time-based animation curves matching the framer-motion transitions the original styles use.

/// `cubic-bezier(x1, y1, x2, y2)` easing as CSS defines it.
#[derive(Debug, Clone, Copy)]
pub struct Ease(f64, f64, f64, f64);

impl Ease {
    pub const LINEAR: Ease = Ease(0.0, 0.0, 1.0, 1.0);
    pub const OUT: Ease = Ease(0.0, 0.0, 0.58, 1.0);
    pub const IN_OUT: Ease = Ease(0.42, 0.0, 0.58, 1.0);

    pub const fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Ease {
        Ease(x1, y1, x2, y2)
    }

    /// Eased progress for linear progress `t` in `0.0..=1.0`.
    pub fn at(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let Ease(x1, y1, x2, y2) = self;
        if x1 == y1 && x2 == y2 {
            return t;
        }
        let bezier = |a: f64, b: f64, s: f64| 3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3);
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if bezier(x1, x2, mid) < t {
                low = mid;
            } else {
                high = mid;
            }
        }
        bezier(y1, y2, (low + high) / 2.0)
    }
}

/// A tween from `from` to `to` that started `elapsed` seconds ago.
pub fn tween(from: f64, to: f64, elapsed: f64, duration: f64, ease: Ease) -> f64 {
    if duration <= 0.0 || elapsed >= duration {
        return to;
    }
    from + (to - from) * ease.at(elapsed.max(0.0) / duration)
}

/// A spring released at rest from `from` towards `to` `elapsed` seconds ago (unit mass).
pub fn spring(from: f64, to: f64, elapsed: f64, stiffness: f64, damping: f64) -> f64 {
    let t = elapsed.max(0.0);
    let offset = from - to;
    let omega = stiffness.sqrt();
    let zeta = damping / (2.0 * omega);
    let decay = (-zeta * omega * t).exp();
    let displacement = if zeta < 1.0 {
        let omega_d = omega * (1.0 - zeta * zeta).sqrt();
        offset * decay * ((omega_d * t).cos() + zeta * omega / omega_d * (omega_d * t).sin())
    } else {
        offset * decay * (1.0 + omega * t)
    };
    to + displacement
}

/// Position and velocity of one persistent framer-style spring. `advance` integrates the
/// constant-target linear system exactly, so retargeting preserves velocity instead of
/// restarting from rest.
#[cfg(any(test, feature = "style-cappella", feature = "style-monet"))]
#[derive(Debug, Clone, Copy)]
pub struct SpringState {
    value: f64,
    velocity: f64,
}

#[cfg(any(test, feature = "style-cappella", feature = "style-monet"))]
impl SpringState {
    pub fn new(value: f64) -> Self {
        Self { value, velocity: 0.0 }
    }

    pub fn with_velocity(value: f64, velocity: f64) -> Self {
        Self { value, velocity }
    }

    pub fn value(self) -> f64 {
        self.value
    }

    pub fn velocity(self) -> f64 {
        self.velocity
    }

    pub fn set(&mut self, value: f64) {
        self.value = value;
        self.velocity = 0.0;
    }

    pub fn advance(&mut self, target: f64, dt: f64, stiffness: f64, damping: f64, mass: f64) -> f64 {
        if dt <= 0.0 || !dt.is_finite() {
            return self.value;
        }
        let mass = mass.max(1.0e-4);
        let omega = (stiffness / mass).sqrt();
        let zeta = damping / (2.0 * (stiffness * mass).sqrt());
        let y0 = self.value - target;
        let v0 = self.velocity;
        let (y, v) = if (zeta - 1.0).abs() < 1.0e-9 {
            let decay = (-omega * dt).exp();
            let b = v0 + omega * y0;
            (decay * (y0 + b * dt), decay * (v0 - omega * b * dt))
        } else if zeta < 1.0 {
            let alpha = zeta * omega;
            let beta = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-alpha * dt).exp();
            let (sin, cos) = (beta * dt).sin_cos();
            let b = (v0 + alpha * y0) / beta;
            (decay * (y0 * cos + b * sin), decay * (v0 * cos - ((alpha * v0 + omega * omega * y0) / beta) * sin))
        } else {
            let alpha = zeta * omega;
            let beta = omega * (zeta * zeta - 1.0).sqrt();
            let decay = (-alpha * dt).exp();
            let arg = (beta * dt).min(300.0);
            let (sinh, cosh) = (arg.sinh(), arg.cosh());
            let b = (v0 + alpha * y0) / beta;
            (decay * (y0 * cosh + b * sinh), decay * (v0 * cosh - ((alpha * v0 + omega * omega * y0) / beta) * sinh))
        };
        self.value = target + y;
        self.velocity = v;
        self.value
    }
}

/// Evaluates keyframes `values` placed at `times` (fractions of `duration`), easing each segment.
pub fn keyframes(values: &[f64], times: &[f64], elapsed: f64, duration: f64, ease: Ease) -> f64 {
    let progress = if duration > 0.0 { (elapsed / duration).clamp(0.0, 1.0) } else { 1.0 };
    for (i, pair) in times.windows(2).enumerate() {
        if progress <= pair[1] {
            let span = pair[1] - pair[0];
            let local = if span > 0.0 { (progress - pair[0]) / span } else { 1.0 };
            return values[i] + (values[i + 1] - values[i]) * ease.at(local);
        }
    }
    values.last().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::SpringState;

    #[test]
    fn spring_state_preserves_velocity_on_retarget() {
        let mut spring = SpringState::new(1.0);
        for _ in 0..12 {
            spring.advance(1.18, 1.0 / 60.0, 360.0, 24.0, 0.68);
        }
        assert!(spring.velocity() > 0.01);
        let velocity = spring.velocity();
        let before = spring.value();
        let continuous = spring.advance(0.88, 1.0 / 60.0, 360.0, 24.0, 0.68);
        assert!((continuous - before).abs() < 0.03);
        assert!(spring.velocity().is_finite());
        assert_ne!(spring.velocity(), 0.0);
        assert!(spring.velocity().abs() > velocity.abs() * 0.1);
    }

    #[test]
    fn spring_state_matches_closed_form_release_from_rest() {
        let (k, c, m, target, elapsed) = (340.0, 28.0, 0.72, 1.12, 0.37);
        let mut state = SpringState::new(1.0);
        state.advance(target, elapsed, k, c, m);
        let expected = super::spring(1.0, target, elapsed, k / m, c / m);
        assert!((state.value() - expected).abs() < 1.0e-10, "{} != {}", state.value(), expected);
    }

    #[test]
    fn spring_state_settles_at_target() {
        let mut spring = SpringState::new(1.0);
        for _ in 0..600 {
            spring.advance(0.9, 1.0 / 60.0, 340.0, 28.0, 0.72);
        }
        assert!((spring.value() - 0.9).abs() < 0.001);
        assert!(spring.velocity().abs() < 0.001);
    }
}
