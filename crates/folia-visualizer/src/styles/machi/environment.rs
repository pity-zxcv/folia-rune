// Port of machi/engine/environment.ts — time of day and weather as pure functions. Settings
// resolve to an environment target (daylight amount, rain/snow/fog), the state dampens toward
// it in real time so weather changes and sunrises are gradual; the ground's wetness and snow
// cover lag the precipitation itself (roads stay wet after the rain stops, snow takes a while
// to pile up). The look scalars — sun, artificial light, bloom, clouds, stars, mist — derive
// from the state.

use crate::seed_hash::{hash_seed, hash01};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    Rain,
    Snow,
    Fog,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeOfDay {
    Day,
    Dusk,
    Night,
}

pub const DAYLIGHT_NIGHT: f64 = 0.0;
pub const DAYLIGHT_DUSK: f64 = 0.45;
pub const DAYLIGHT_DAY: f64 = 1.0;

pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Local clock hour → daylight amount: 05:00–06:30 dawn, 06:30–16:30 day, 16:30–17:30 falls
/// to dusk, 17:30–18:30 into night. `hour` is fractional (0..24).
pub fn daylight_at(hour: f64) -> f64 {
    let h = ((hour % 24.0) + 24.0) % 24.0;
    if (5.0..6.5).contains(&h) {
        return smoothstep(5.0, 6.5, h);
    }
    if (6.5..16.5).contains(&h) {
        return 1.0;
    }
    if (16.5..17.5).contains(&h) {
        return 1.0 - (1.0 - DAYLIGHT_DUSK) * smoothstep(16.5, 17.5, h);
    }
    if (17.5..18.5).contains(&h) {
        return DAYLIGHT_DUSK * (1.0 - smoothstep(17.5, 18.5, h));
    }
    0.0
}

pub fn resolve_daylight(time_of_day: Option<TimeOfDay>, clock_hour: f64) -> f64 {
    match time_of_day {
        None => daylight_at(clock_hour),
        Some(TimeOfDay::Day) => DAYLIGHT_DAY,
        Some(TimeOfDay::Dusk) => DAYLIGHT_DUSK,
        Some(TimeOfDay::Night) => DAYLIGHT_NIGHT,
    }
}

/// "Auto" weather weights by seed: rain 35%, clear 30%, fog 20%, snow 15%.
pub fn resolve_weather_kind(weather: Option<WeatherKind>, seed: &str) -> WeatherKind {
    if let Some(kind) = weather {
        return kind;
    }
    let mut roll = hash01(hash_seed(&format!("machi-weather:{seed}")), 0, 0x3d);
    for (kind, weight) in
        [(WeatherKind::Rain, 0.35), (WeatherKind::Clear, 0.3), (WeatherKind::Fog, 0.2), (WeatherKind::Snow, 0.15)]
    {
        if roll < weight {
            return kind;
        }
        roll -= weight;
    }
    WeatherKind::Rain
}

/// The target the environment chases.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvironmentTarget {
    pub daylight: f64,
    pub rain: f64,
    pub snow: f64,
    pub fog: f64,
}

pub fn resolve_target(daylight: f64, kind: WeatherKind) -> EnvironmentTarget {
    EnvironmentTarget {
        daylight,
        rain: if kind == WeatherKind::Rain { 1.0 } else { 0.0 },
        snow: if kind == WeatherKind::Snow { 1.0 } else { 0.0 },
        fog: if kind == WeatherKind::Fog { 1.0 } else { 0.0 },
    }
}

/// The environment's live state: the target's terms plus the ground's wetness and snow cover.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvironmentState {
    pub daylight: f64,
    pub rain: f64,
    pub snow: f64,
    pub fog: f64,
    pub wetness: f64,
    pub snow_cover: f64,
}

pub fn create_state(target: EnvironmentTarget) -> EnvironmentState {
    EnvironmentState {
        wetness: if target.rain > 0.5 {
            1.0
        } else if target.fog > 0.5 {
            0.35
        } else {
            0.0
        },
        snow_cover: if target.snow > 0.5 { 1.0 } else { 0.0 },
        daylight: target.daylight,
        rain: target.rain,
        snow: target.snow,
        fog: target.fog,
    }
}

/// Per-term time constants in seconds.
const TAU_DAYLIGHT: f64 = 1.6;
const TAU_PRECIPITATION: f64 = 1.4;
const TAU_FOG: f64 = 2.2;
const TAU_WET_UP: f64 = 3.0;
const TAU_WET_DOWN: f64 = 20.0;
const TAU_SNOW_UP: f64 = 8.0;
const TAU_SNOW_DOWN: f64 = 12.0;

fn approach(value: f64, target: f64, tau: f64, delta: f64) -> f64 {
    let next = value + (target - value) * (1.0 - (-delta / tau).exp());
    if (next - target).abs() < 1e-3 { target } else { next }
}

/// Advance `delta` seconds: precipitation, fog and daylight damp toward the target; rain wets
/// the road which dries slowly once it stops; snow piles up slowly and melts slowly.
pub fn step(state: EnvironmentState, target: EnvironmentTarget, delta: f64) -> EnvironmentState {
    if delta <= 0.0 {
        return state;
    }
    let rain = approach(state.rain, target.rain, TAU_PRECIPITATION, delta);
    let snow = approach(state.snow, target.snow, TAU_PRECIPITATION, delta);
    let fog = approach(state.fog, target.fog, TAU_FOG, delta);
    let wet_target = rain.max(fog * 0.35);
    let wetness =
        approach(state.wetness, wet_target, if wet_target > state.wetness { TAU_WET_UP } else { TAU_WET_DOWN }, delta);
    let snow_cover =
        approach(state.snow_cover, snow, if snow > state.snow_cover { TAU_SNOW_UP } else { TAU_SNOW_DOWN }, delta);
    EnvironmentState {
        daylight: approach(state.daylight, target.daylight, TAU_DAYLIGHT, delta),
        rain,
        snow,
        fog,
        wetness,
        snow_cover,
    }
}

/// The lighting and post-processing scalars derived from the environment state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvironmentLook {
    /// Daytime warmth — dusk is warmest.
    pub warmth: f64,
    /// Overcast: rain, fog and snow press the sky grey.
    pub overcast: f64,
    /// Artificial light (interiors, signs, street lamps) brightness multiplier — weaker in day.
    pub artificial: f64,
    /// Street lamps come on at dusk, off in day.
    pub street_lamps: f64,
    /// The directional light (moon at night, sun in day) and hemisphere intensities.
    pub sun_intensity: f64,
    pub hemi_intensity: f64,
    pub bloom: f64,
    pub streaks: f64,
    /// Cloud coverage, stars, ground mist density, overall haze.
    pub clouds: f64,
    pub stars: f64,
    pub mist: f64,
    pub haze: f64,
}

pub fn resolve_look(state: EnvironmentState) -> EnvironmentLook {
    let daylight = state.daylight;
    let warmth = (1.0 - (daylight - DAYLIGHT_DUSK).abs() / 0.38).max(0.0);
    let overcast = state.rain.max(state.fog).max(state.snow * 0.8).min(1.0);
    let night = 1.0 - daylight;
    EnvironmentLook {
        warmth,
        overcast,
        artificial: 0.55 + 0.45 * smoothstep(0.85, 0.2, daylight),
        street_lamps: smoothstep(0.62, 0.3, daylight),
        sun_intensity: (1.35 + (3.0 - 1.35) * daylight) * (1.0 - 0.55 * overcast * daylight) * (1.0 - 0.25 * state.fog),
        hemi_intensity: 2.1 + 0.35 * daylight + 0.25 * overcast * daylight,
        bloom: 0.12 + 0.38 * night,
        streaks: 0.55 * night * night,
        clouds: 0.18 + 0.82 * overcast,
        stars: night * (1.0 - overcast) * smoothstep(0.35, 0.05, daylight),
        mist: 0.16 * (1.0 - 0.4 * daylight) + 0.1 * state.rain + 0.45 * state.fog + 0.06 * state.snow,
        haze: 0.42 * state.fog + 0.08 * state.snow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_curve_walks_the_day() {
        assert_eq!(daylight_at(2.0), 0.0, "deep night");
        assert_eq!(daylight_at(12.0), 1.0, "noon");
        assert!((daylight_at(17.0) - 0.725).abs() < 0.03, "falling toward dusk");
        assert!(daylight_at(18.0) < DAYLIGHT_DUSK && daylight_at(18.0) > 0.1, "dusk fading");
        assert_eq!(daylight_at(22.0), 0.0);
    }

    #[test]
    fn auto_weather_is_deterministic_and_weighted() {
        assert_eq!(resolve_weather_kind(None, "42"), resolve_weather_kind(None, "42"));
        // Across many seeds every kind appears, rain most often.
        let counts = |kind: WeatherKind| (0..200).filter(|seed| resolve_weather_kind(None, &seed.to_string()) == kind).count();
        let rain = counts(WeatherKind::Rain);
        assert!(rain > counts(WeatherKind::Snow), "rain outweighs snow");
        assert!(counts(WeatherKind::Clear) > 0 && counts(WeatherKind::Fog) > 0, "all kinds appear");
    }

    #[test]
    fn wetness_lags_the_rain() {
        let rain_target = resolve_target(0.0, WeatherKind::Rain);
        let clear_target = resolve_target(0.0, WeatherKind::Clear);
        let mut state = create_state(rain_target);
        // Rain stops: the road is still wet immediately after.
        state = step(state, clear_target, 2.0);
        assert!(state.rain < 0.5, "rain itself fades fast");
        assert!(state.wetness > 0.5, "the road stays wet");
        // Twenty seconds of drying constants: eventually dry.
        for _ in 0..60 {
            state = step(state, clear_target, 1.0);
        }
        assert!(state.wetness < 0.05, "eventually dry");
    }

    #[test]
    fn snow_cover_piles_and_melts_slowly() {
        let snow_target = resolve_target(0.0, WeatherKind::Snow);
        let mut state = create_state(resolve_target(0.0, WeatherKind::Clear));
        state = step(state, snow_target, 3.0);
        assert!(state.snow > state.snow_cover, "cover lags the snowfall");
    }

    #[test]
    fn look_derives_the_night() {
        let night = resolve_look(EnvironmentState {
            daylight: 0.0,
            rain: 0.0,
            snow: 0.0,
            fog: 0.0,
            wetness: 0.0,
            snow_cover: 0.0,
        });
        assert!(night.stars > 0.9, "clear night is full of stars");
        assert!(night.bloom > 0.4, "night blooms");
        let noon = resolve_look(EnvironmentState {
            daylight: 1.0,
            rain: 0.0,
            snow: 0.0,
            fog: 0.0,
            wetness: 0.0,
            snow_cover: 0.0,
        });
        assert!(noon.stars == 0.0, "no stars at noon");
        assert!(noon.sun_intensity > night.sun_intensity, "the sun outshines the moon");
    }

    #[test]
    fn dusk_is_the_warmest() {
        let at = |daylight| {
            resolve_look(EnvironmentState { daylight, rain: 0.0, snow: 0.0, fog: 0.0, wetness: 0.0, snow_cover: 0.0 })
                .warmth
        };
        assert!(at(DAYLIGHT_DUSK) > at(0.0) && at(DAYLIGHT_DUSK) > at(1.0), "dusk peaks warmth");
    }
}
