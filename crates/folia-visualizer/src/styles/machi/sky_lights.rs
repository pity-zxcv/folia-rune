// Port of machi/engine/skyLights.ts — the sky light direction math shared by all three
// scenes: one directional light that is the moon at night, a low orange sun at dusk, a high
// sun by day. Direction interpolates with daylight; intensities swell with lightning. The
// shadow redraw hysteresis ports as pure functions for the GPU layer.

use super::environment::DAYLIGHT_DUSK;

/// The three directions (pointing at the light): the dusk sun leans in low from the front
/// left, warming the facades and stretching shadows back right.
pub const DIRECTION_NIGHT: [f64; 3] = [-6.5, 14.0, -5.0];
pub const DIRECTION_DUSK: [f64; 3] = [-11.0, 5.5, 6.0];
pub const DIRECTION_DAY: [f64; 3] = [-6.0, 16.0, 8.0];
/// The light sits this far along the direction.
pub const LIGHT_DISTANCE: f64 = 17.0;
/// The sun turning by this much (unit-vector distance) redraws the shadow map once.
pub const SHADOW_REDRAW_STEP: f64 = 0.012;

fn normalized(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / len, v[1] / len, v[2] / len]
}

fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The light direction at a daylight level (0 night, DAYLIGHT_DUSK dusk, 1 day).
pub fn light_direction(daylight: f64) -> [f64; 3] {
    let night = normalized(DIRECTION_NIGHT);
    let dusk = normalized(DIRECTION_DUSK);
    let day = normalized(DIRECTION_DAY);
    let d = daylight.clamp(0.0, 1.0);
    let mixed = if d <= DAYLIGHT_DUSK {
        lerp(night, dusk, d / DAYLIGHT_DUSK)
    } else {
        lerp(dusk, day, (d - DAYLIGHT_DUSK) / (1.0 - DAYLIGHT_DUSK))
    };
    normalized(mixed)
}

/// The directional light's position.
pub fn light_position(daylight: f64) -> [f64; 3] {
    let d = light_direction(daylight);
    [d[0] * LIGHT_DISTANCE, d[1] * LIGHT_DISTANCE, d[2] * LIGHT_DISTANCE]
}

/// Intensities with the lightning flash swelling them.
pub fn hemi_intensity(base: f64, flash: f64) -> f64 {
    base * (1.0 + 1.5 * flash)
}

pub fn sun_intensity(base: f64, flash: f64) -> f64 {
    base * (1.0 + 1.2 * flash)
}

/// Whether the sun turned enough to warrant a shadow redraw.
pub fn shadow_needs_redraw(current: [f64; 3], last_drawn: [f64; 3]) -> bool {
    let d = [current[0] - last_drawn[0], current[1] - last_drawn[1], current[2] - last_drawn[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > SHADOW_REDRAW_STEP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_direction_is_high() {
        let d = light_direction(0.0);
        assert!(d[1] > 0.8, "the moon is high: {d:?}");
    }

    #[test]
    fn dusk_sun_sits_low() {
        let d = light_direction(DAYLIGHT_DUSK);
        assert!(d[1] < 0.45, "low over the rooftops: {d:?}");
    }

    #[test]
    fn direction_interpolation_is_continuous() {
        let mut previous = light_direction(0.0);
        for step in 1..=100 {
            let d = light_direction(step as f64 / 100.0);
            let jump =
                ((d[0] - previous[0]).powi(2) + (d[1] - previous[1]).powi(2) + (d[2] - previous[2]).powi(2)).sqrt();
            assert!(jump < 0.05, "no leaps: {jump}");
            previous = d;
        }
    }

    #[test]
    fn lightning_swells_the_lights() {
        assert!(hemi_intensity(1.0, 1.0) > hemi_intensity(1.0, 0.0));
        assert!(sun_intensity(1.0, 1.0) > sun_intensity(1.0, 0.0));
        assert!(hemi_intensity(1.0, 1.0) > sun_intensity(1.0, 1.0), "the sky flash outruns the sun");
    }

    #[test]
    fn shadow_redraw_hysteresis() {
        let drawn = light_direction(0.0);
        assert!(!shadow_needs_redraw(drawn, drawn), "same direction: nothing to do");
        let turned = light_direction(1.0);
        assert!(shadow_needs_redraw(turned, drawn), "the sun moved");
    }
}
