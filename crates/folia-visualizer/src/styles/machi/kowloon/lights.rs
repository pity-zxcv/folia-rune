// Port of machi/scenes/kowloon/kowloonLights.ts — the walled city's lights as data: a warm
// pink point light inside the bar, a weak light in front of the lyric screen tinted by its
// text colors, a pink and a cyan point light at the sign corner dyeing the left row facades
// and the alley in neon, a weak cyan at the hologram, a warm bulb at the stall, and the
// pole's street lamp as a cold white downward spot. Ground pools are additive patches. At
// night the neon colors mirror in the wet ground.

use super::layout::{BAR_BACK, BAR_FRONT, BAR_GLASS, BAR_X0, BAR_X1, HOLOGRAM, LEVEL_GROUND, SCREEN, STALL};

/// Per-source brightness levels; `pools` additionally scales every ground patch (daylight
/// washes them out).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightLevels {
    pub bar: f64,
    pub screen: f64,
    pub neon: f64,
    pub holo: f64,
    pub stall: f64,
    pub lamp: f64,
    pub pools: f64,
}

impl Default for LightLevels {
    fn default() -> Self {
        LightLevels { bar: 1.0, screen: 1.0, neon: 1.0, holo: 1.0, stall: 1.0, lamp: 1.0, pools: 1.0 }
    }
}

/// A point light placement: palette color key, base intensity, falloff distance, position,
/// and which level scales it.
pub struct PointLightDef {
    pub key: &'static str,
    pub intensity: f64,
    pub distance: f64,
    pub position: [f64; 3],
    pub source: &'static str,
}

/// A ground pool: palette key, brightness level, size, position, scaling source.
pub struct PoolDef {
    pub key: &'static str,
    pub level: f64,
    pub size: [f64; 2],
    pub at: [f64; 2],
    pub source: &'static str,
}

/// The six point lights. The stall bulb position is scene-derived and handed in.
pub fn point_lights(stall_bulb: [f64; 3]) -> Vec<PointLightDef> {
    vec![
        PointLightDef {
            key: "barLight",
            intensity: 4.2,
            distance: 6.0,
            position: [(BAR_X0 + BAR_X1) / 2.0, 2.3, (BAR_BACK + BAR_GLASS) / 2.0 + 0.3],
            source: "bar",
        },
        PointLightDef {
            key: "boardLit",
            intensity: 2.2,
            distance: 6.0,
            position: [SCREEN.0, SCREEN.1 - 0.6, SCREEN.2 + 1.6],
            source: "screen",
        },
        PointLightDef { key: "neonPink", intensity: 3.6, distance: 6.5, position: [-2.4, 4.3, 1.4], source: "neon" },
        PointLightDef { key: "neonCyan", intensity: 2.6, distance: 5.5, position: [-1.7, 4.9, -0.9], source: "neon" },
        PointLightDef {
            key: "holo",
            intensity: 1.6,
            distance: 4.0,
            position: [HOLOGRAM.0, HOLOGRAM.2 - 0.3, HOLOGRAM.1 + 0.3],
            source: "holo",
        },
        PointLightDef {
            key: "interiorLight",
            intensity: 3.0,
            distance: 4.5,
            position: [stall_bulb[0], stall_bulb[1] - 0.1, stall_bulb[2]],
            source: "stall",
        },
    ]
}

/// The street lamp spot: intensity 20, angle 0.85, penumbra 0.6, range 9; aims slightly
/// inboard and forward of the head.
pub const LAMP_INTENSITY: f64 = 20.0;
pub const LAMP_ANGLE: f64 = 0.85;
pub const LAMP_PENUMBRA: f64 = 0.6;
pub const LAMP_RANGE: f64 = 9.0;

pub fn lamp_target(lamp_head: [f64; 3]) -> [f64; 3] {
    [lamp_head[0] - 0.25, 0.0, lamp_head[2] + 0.1]
}

/// The ambient city glow: neon mirrored on walls and wet ground, nights only.
pub fn city_glow_intensity(levels: &LightLevels) -> f64 {
    1.1 * levels.neon * levels.pools
}

/// The six ground pools. `lamp_head` locates the lamp pool.
pub fn pools(lamp_head: [f64; 3]) -> Vec<PoolDef> {
    vec![
        PoolDef {
            key: "barLight",
            level: 0.34,
            size: [4.8, 2.4],
            at: [(BAR_X0 + BAR_X1) / 2.0, BAR_FRONT + 1.0],
            source: "bar",
        },
        PoolDef { key: "neonPink", level: 0.3, size: [3.6, 4.2], at: [-2.3, 1.4], source: "neon" },
        PoolDef { key: "neonCyan", level: 0.22, size: [2.6, 2.4], at: [-1.6, -0.6], source: "neon" },
        PoolDef { key: "holo", level: 0.26, size: [2.4, 1.8], at: [HOLOGRAM.0, HOLOGRAM.1 + 0.2], source: "holo" },
        PoolDef {
            key: "interiorLight",
            level: 0.32,
            size: [2.6, 2.4],
            at: [(STALL.0 + STALL.1) / 2.0, STALL.3 + 0.7],
            source: "stall",
        },
        PoolDef {
            key: "lampCool",
            level: 0.4,
            size: [3.0, 3.0],
            at: [lamp_head[0] - 0.25, lamp_head[2] + 0.1],
            source: "lamp",
        },
    ]
}

/// Pools hover just above the alley ground.
pub const POOL_Y: f64 = LEVEL_GROUND + 0.008;

/// A pool's final brightness multiplier: its own level, its source level, and the pools level.
pub fn pool_brightness(pool: &PoolDef, levels: &LightLevels) -> f64 {
    let source = match pool.source {
        "bar" => levels.bar,
        "screen" => levels.screen,
        "neon" => levels.neon,
        "holo" => levels.holo,
        "stall" => levels.stall,
        _ => levels.lamp,
    };
    pool.level * source * levels.pools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_light_sits_inside_the_hollow() {
        let lights = point_lights([4.9, 2.2, 1.7]);
        let bar = &lights[0];
        assert!(bar.position[0] > BAR_X0 && bar.position[0] < BAR_X1, "within the bar span");
        assert!(bar.position[2] > BAR_BACK && bar.position[2] < BAR_GLASS + 0.5, "inside the depth");
    }

    #[test]
    fn neon_lights_flank_the_sign_corner() {
        let lights = point_lights([0.0; 3]);
        let pink = lights.iter().find(|l| l.key == "neonPink").unwrap();
        let cyan = lights.iter().find(|l| l.key == "neonCyan").unwrap();
        assert!(pink.intensity > cyan.intensity, "pink dominates the alley");
        assert_ne!(pink.position, cyan.position, "spread apart");
    }

    #[test]
    fn pools_scale_with_daylight() {
        let defs = pools([5.55, 5.05, -1.15]);
        let mut day = LightLevels::default();
        day.pools = 0.1;
        let night = LightLevels::default();
        let pool = &defs[0];
        assert!(pool_brightness(pool, &night) > pool_brightness(pool, &day) * 5.0, "daylight washes the pools");
    }

    #[test]
    fn glow_follows_neon_and_pools() {
        let mut levels = LightLevels::default();
        assert!(city_glow_intensity(&levels) > 1.0);
        levels.neon = 0.0;
        assert_eq!(city_glow_intensity(&levels), 0.0, "no neon, no city glow");
    }
}
