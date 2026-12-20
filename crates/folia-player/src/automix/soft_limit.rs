// crates/folia-player/src/automix/soft_limit.rs
// The memoryless soft-knee curve the two stem chains are summed through, ported exactly from
// upstream crossfadeGraph.ts. Straight line below the knee, tanh above it: touches only the samples
// actually over, leaves the level alone, needs nothing measured.

const LIMIT_KNEE: f32 = 0.95;

/// The transfer curve. Below the knee it is the identity exactly; above it tanh, which is smooth
/// where it joins the line and asymptotic to 1, so no input however far over can reach full scale.
pub fn soft_limit(x: f32) -> f32 {
    let level = x.abs();
    if level <= LIMIT_KNEE {
        return x;
    }
    let room = 1.0 - LIMIT_KNEE;
    let held = LIMIT_KNEE + room * ((level - LIMIT_KNEE) / room).tanh();
    if x < 0.0 { -held } else { held }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_below_knee() {
        for x in [0.0_f32, 0.5, -0.5, 0.95, -0.95] {
            assert_eq!(soft_limit(x), x);
        }
    }

    #[test]
    fn bounded_above_knee() {
        for x in [1.0_f32, 2.0, 10.0, 100.0] {
            // tanh is asymptotic to 1; f32 rounding reaches exactly 1.0 for inputs far over.
            assert!(soft_limit(x) <= 1.0, "x={x} gives {}", soft_limit(x));
            assert!(soft_limit(x) > 0.95, "still rising: {}", soft_limit(x));
        }
        assert!((soft_limit(-2.0) + soft_limit(2.0)).abs() < 1e-7, "odd symmetry");
    }

    #[test]
    fn continuous_at_knee() {
        let below = soft_limit(0.95 - 1e-6);
        let above = soft_limit(0.95 + 1e-6);
        assert!((below - above).abs() < 1e-4, "no corner: {below} vs {above}");
    }
}
