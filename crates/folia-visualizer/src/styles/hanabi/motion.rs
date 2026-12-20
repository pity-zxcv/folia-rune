// Original hanabi/timeline.ts easing core: the septic ease whose position, velocity and
// acceleration are all continuous at both ends — used wherever one motion hands off to the
// next (spin drift, transition launch), where cubic or bezier easings would kink.

pub fn clamp01(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

pub fn clamp(value: f64, min: f64, max: f64) -> f64 {
    if min > max {
        // The original's Math.min(Math.max(...)) semantics: degenerate timing windows (short
        // bridge shots) invert the bounds, and JavaScript quietly resolves to the high end.
        return max;
    }
    value.clamp(min, max)
}

/// Position, velocity and acceleration all zero at both ends.
pub fn ease_septic(value: f64) -> f64 {
    let t = clamp01(value);
    t.powi(4) * (35.0 + t * (-84.0 + t * (70.0 - 20.0 * t)))
}

/// easeSeptic integrated from 0 to t; at 1 the integral is 1/2. The spin-drift velocity
/// blending integrates the eased angular velocity over time.
pub fn ease_septic_integral(t: f64) -> f64 {
    t.powi(5) * (7.0 + t * (-14.0 + t * (10.0 - 2.5 * t)))
}

/// Starts at rest, accelerates, and at 1 arrives exactly at uniform speed (velocity 2,
/// acceleration 0); past 1 it continues uniformly. The ascend transition's outgoing scene
/// keeps sliding and spinning past the boundary at this speed instead of stopping dead.
pub fn launch(p: f64) -> f64 {
    if p <= 0.0 {
        0.0
    } else if p >= 1.0 {
        1.0 + 2.0 * (p - 1.0)
    } else {
        p * p * p * (2.0 - p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn septic_endpoints_and_continuity() {
        assert_eq!(ease_septic(0.0), 0.0);
        assert!((ease_septic(1.0) - 1.0).abs() < 1e-9);
        // Velocity near both ends approaches zero: tiny first/last steps.
        assert!(ease_septic(0.01) < 1e-5, "slow start: {}", ease_septic(0.01));
        assert!((ease_septic(1.0) - ease_septic(0.99)) < 1e-3, "slow end");
    }

    #[test]
    fn launch_is_uniform_past_one() {
        let slope_before = launch(1.01) - launch(1.0);
        let slope_later = launch(1.11) - launch(1.1);
        assert!((slope_before - slope_later).abs() < 1e-9, "constant velocity beyond 1");
        assert!((launch(1.0) - 1.0).abs() < 1e-9);
    }
}
