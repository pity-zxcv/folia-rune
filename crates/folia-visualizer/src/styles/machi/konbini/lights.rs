// Port of machi/scenes/konbini/konbiniLights.ts — the konbini's lights as pure data and pure
// pixel math: two warm interior points, two spill lights washing the lot outside the glass,
// one street spotlight, one cold vending light (sky and moon live in the engine's skyLights).
// Ground light pools are additive decals, not cast light. The pool texture generation is exact
// pixel math, ported testably; light positions/levels are the data table the GPU layer reads.

use super::layout::{LEVEL_LOT, LEVEL_ROAD, door, props::*, store};

/// The pool glow texture: a soft-edged rectangle (brighter toward the store side) or a round
/// one. Returns size×size grayscale pixels — the falloff squared, exactly as the original.
pub fn pool_texture(size: usize, round: bool) -> Vec<u8> {
    let mut pixels = vec![0u8; size * size];
    for y in 0..size {
        for x in 0..size {
            let u = (x as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let d = if round { u.hypot(v) } else { (u.abs() * 0.9).max(v.abs()) };
            let falloff = (1.0 - d).max(0.0);
            let bias = if round { 1.0 } else { 0.55 + 0.45 * (1.0 - (v + 1.0) / 2.0) };
            pixels[y * size + x] = (255.0 * falloff * falloff * bias).round() as u8;
        }
    }
    pixels
}

/// A point or spot light's static description.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightDesc {
    pub name: &'static str,
    pub position: [f64; 3],
    /// Base intensity before the level multiplier.
    pub intensity: f64,
    pub distance: f64,
    /// Palette key for the light's color.
    pub color_key: &'static str,
    /// Which level channel modulates it.
    pub channel: LightChannel,
    /// Spot lights aim at a target.
    pub target: Option<[f64; 3]>,
    /// Spot outer cone half-angle in radians (meaningful when `target` is set).
    pub angle: f64,
    /// Spot penumbra fraction (meaningful when `target` is set).
    pub penumbra: f64,
    /// Physical decay exponent; all original machi lights use inverse-square decay.
    pub decay: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightChannel {
    Interior,
    Street,
    Vending,
}

/// The level knobs the runtime drives: interior brightens in the chorus and when the door
/// opens, street flickers occasionally, pools wash out in daylight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightLevels {
    pub interior: f64,
    pub street: f64,
    pub pools: f64,
}

/// The static light layout. `street_lamp_head` comes from the props build.
pub fn konbini_lights(street_lamp_head: [f64; 3]) -> Vec<LightDesc> {
    let vending_x = VENDING_X + VENDING_SIZE.1 + 0.5;
    let vending_z = (VENDING_Z[0] + VENDING_Z[1]) / 2.0;
    vec![
        LightDesc {
            name: "Lights/interior0",
            position: [-3.2, store::WALL_HEIGHT - 0.45, -1.6],
            intensity: 9.0,
            distance: 9.0,
            color_key: "interiorLight",
            channel: LightChannel::Interior,
            target: None,
            angle: 0.0,
            penumbra: 0.0,
            decay: 2.0,
        },
        LightDesc {
            name: "Lights/interior1",
            position: [-1.0, store::WALL_HEIGHT - 0.45, -3.6],
            intensity: 8.0,
            distance: 9.0,
            color_key: "interiorLight",
            channel: LightChannel::Interior,
            target: None,
            angle: 0.0,
            penumbra: 0.0,
            decay: 2.0,
        },
        LightDesc {
            name: "Lights/spill0",
            position: [-2.8, 1.9, store::Z1 + 0.9],
            intensity: 4.2,
            distance: 6.0,
            color_key: "spillLight",
            channel: LightChannel::Interior,
            target: None,
            angle: 0.0,
            penumbra: 0.0,
            decay: 2.0,
        },
        LightDesc {
            name: "Lights/spill1",
            position: [store::X1 + 0.9, 1.9, -0.9],
            intensity: 3.6,
            distance: 6.0,
            color_key: "spillLight",
            channel: LightChannel::Interior,
            target: None,
            angle: 0.0,
            penumbra: 0.0,
            decay: 2.0,
        },
        LightDesc {
            name: "Lights/street",
            position: street_lamp_head,
            intensity: 26.0,
            distance: 9.0,
            color_key: "streetLight",
            channel: LightChannel::Street,
            target: Some([street_lamp_head[0] - 0.3, 0.0, street_lamp_head[2]]),
            angle: 0.95,
            penumbra: 0.65,
            decay: 2.0,
        },
        LightDesc {
            name: "Lights/vending",
            position: [vending_x, 1.3, vending_z],
            intensity: 2.4,
            distance: 3.2,
            color_key: "vendingLight",
            channel: LightChannel::Vending,
            target: None,
            angle: 0.0,
            penumbra: 0.0,
            decay: 2.0,
        },
    ]
}

/// A ground light pool: additive, no depth write. The round vs strip texture choice and the
/// exact positions come straight from the original — including the street pool raised above
/// the zebra paint (+6mm) and grates (+12mm) so turning the camera doesn't stripe-flicker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoolDesc {
    pub color_key: &'static str,
    pub level: f64,
    pub size: [f64; 2],
    pub position: [f64; 3],
    pub round: bool,
    pub rotation_y: f64,
    /// Which level channel scales it (street light pools dim with the lamp).
    pub channel: LightChannel,
}

pub fn konbini_pools(street_lamp_head: [f64; 3]) -> Vec<PoolDesc> {
    let door_mid = (door::X0 + door::X1) / 2.0;
    let vending_x = VENDING_X + VENDING_SIZE.1 + 0.6;
    let vending_z = (VENDING_Z[0] + VENDING_Z[1]) / 2.0;
    let y = LEVEL_LOT + 0.006;
    vec![
        PoolDesc {
            color_key: "spillLight",
            level: 0.5,
            size: [store::X1 - store::FRONT_PILLAR_END + 0.6, 2.0],
            position: [(store::FRONT_PILLAR_END + store::X1) / 2.0, y, store::Z1 + 1.0],
            round: false,
            rotation_y: 0.0,
            channel: LightChannel::Interior,
        },
        PoolDesc {
            color_key: "spillLight",
            level: 0.42,
            size: [2.2, 1.7],
            position: [door_mid, y, store::Z1 + 0.95],
            round: true,
            rotation_y: 0.0,
            channel: LightChannel::Interior,
        },
        PoolDesc {
            color_key: "spillLight",
            level: 0.42,
            size: [3.6, 1.6],
            position: [store::X1 + 0.85, y, (store::RIGHT_GLASS_END + store::Z1) / 2.0],
            round: false,
            rotation_y: std::f64::consts::FRAC_PI_2,
            channel: LightChannel::Interior,
        },
        PoolDesc {
            color_key: "streetLight",
            level: 0.55,
            size: [3.4, 3.4],
            position: [street_lamp_head[0] - 0.3, LEVEL_ROAD + 0.016, street_lamp_head[2]],
            round: true,
            rotation_y: 0.0,
            channel: LightChannel::Street,
        },
        PoolDesc {
            color_key: "vendingLight",
            level: 0.32,
            size: [1.4, 2.4],
            position: [vending_x, y, vending_z],
            round: true,
            rotation_y: 0.0,
            channel: LightChannel::Vending,
        },
    ]
}

/// A pool's final brightness multiplier: its own level × channel level × the pools master.
pub fn pool_scale(pool: &PoolDesc, levels: LightLevels) -> f64 {
    let channel = match pool.channel {
        LightChannel::Interior => levels.interior,
        LightChannel::Street => levels.street,
        LightChannel::Vending => 1.0,
    };
    pool.level * channel * levels.pools
}

/// A light's effective intensity: base × its channel's level.
pub fn light_intensity(light: &LightDesc, levels: LightLevels) -> f64 {
    let channel = match light.channel {
        LightChannel::Interior => levels.interior,
        LightChannel::Street => levels.street,
        LightChannel::Vending => 1.0,
    };
    light.intensity * channel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_pool_texture_falls_off_radially() {
        let texture = pool_texture(64, true);
        let center = texture[32 * 64 + 32];
        let corner = texture[0];
        assert!(center > 200, "bright center: {center}");
        assert_eq!(corner, 0, "dark corners");
        // Radially symmetric.
        assert_eq!(texture[32 * 64 + 40], texture[40 * 64 + 32], "symmetric");
    }

    #[test]
    fn strip_pool_texture_is_brighter_on_one_side() {
        let texture = pool_texture(64, false);
        // The store side (low v, the top rows) reads brighter than the far side.
        let near = texture[10 * 64 + 32];
        let far = texture[54 * 64 + 32];
        assert!(near > far, "biased toward the store: {near} vs {far}");
    }

    #[test]
    fn street_pool_clears_the_road_paint() {
        let pools = konbini_pools([5.0, 5.0, -1.0]);
        let street = pools.iter().find(|p| p.color_key == "streetLight").unwrap();
        assert!(street.position[1] > LEVEL_ROAD + 0.012, "above paint and grates, no stripe flicker");
    }

    #[test]
    fn street_spot_descriptor_matches_the_original_cone() {
        let lights = konbini_lights([5.0, 5.0, -1.0]);
        let street = lights.iter().find(|l| l.name == "Lights/street").unwrap();
        assert_eq!(street.angle, 0.95);
        assert_eq!(street.penumbra, 0.65);
        assert_eq!(street.decay, 2.0);
        assert!(street.target.is_some());
    }

    #[test]
    fn levels_scale_channels_independently() {
        let levels = LightLevels { interior: 1.5, street: 0.8, pools: 0.5 };
        let lights = konbini_lights([5.0, 5.0, -1.0]);
        let interior = lights.iter().find(|l| l.name == "Lights/interior0").unwrap();
        let street = lights.iter().find(|l| l.name == "Lights/street").unwrap();
        assert!((light_intensity(interior, levels) - 13.5).abs() < 1e-9);
        assert!((light_intensity(street, levels) - 20.8).abs() < 1e-9);
    }

    #[test]
    fn pool_scale_composes() {
        let pools = konbini_pools([5.0, 5.0, -1.0]);
        let street = pools.iter().find(|p| p.color_key == "streetLight").unwrap();
        let levels = LightLevels { interior: 1.0, street: 0.5, pools: 0.8 };
        assert!((pool_scale(street, levels) - 0.55 * 0.5 * 0.8).abs() < 1e-9);
    }

    #[test]
    fn all_five_pools_and_six_lights_exist() {
        assert_eq!(konbini_pools([0.0, 0.0, 0.0]).len(), 5);
        assert_eq!(konbini_lights([0.0, 0.0, 0.0]).len(), 6);
    }
}
