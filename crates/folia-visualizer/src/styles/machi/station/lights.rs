// Port of machi/scenes/station/stationLights.ts — canopy/lamp/neon/screen lights and the
// additive ground pools as pure data, plus their per-frame level propagation.

use crate::styles::machi::traffic_actor::soft_ellipse_texture;

use super::layout::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StationLightChannel {
    Canopy,
    Lamp,
    Neon,
    Screen,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StationLightKind {
    Spot { angle: f64, penumbra: f64 },
    Point,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StationLight {
    pub name: &'static str,
    pub kind: StationLightKind,
    pub color_key: &'static str,
    pub channel: StationLightChannel,
    pub position: [f64; 3],
    pub target: Option<[f64; 3]>,
    pub base_intensity: f64,
    pub distance: f64,
    pub decay: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationLightLevels {
    pub canopy: f64,
    pub lamp: f64,
    pub neon: f64,
    pub screen: f64,
    pub pools: f64,
}

impl Default for StationLightLevels {
    fn default() -> Self {
        Self { canopy: 1.0, lamp: 1.0, neon: 1.0, screen: 1.0, pools: 1.0 }
    }
}

/// The station light rig. `lamp_head` and `neon_at` come from the structure builders.
pub fn station_lights(lamp_head: [f64; 3], neon_at: [f64; 3]) -> Vec<StationLight> {
    let canopy_mid_z = (CANOPY_Z0 + CANOPY_Z1) / 2.0;
    let screen = truck_screen();
    let canopy = |x: f64| StationLight {
        name: "Canopy",
        kind: StationLightKind::Spot { angle: 1.15, penumbra: 0.7 },
        color_key: "canopyLight",
        channel: StationLightChannel::Canopy,
        position: [x, CANOPY_UNDER - 0.06, canopy_mid_z],
        target: Some([x, 0.0, canopy_mid_z + 0.4]),
        base_intensity: 16.0,
        distance: 9.0,
        decay: 2.0,
    };
    vec![
        canopy(CANOPY_X0 + 1.3),
        canopy(CANOPY_X1 - 1.3),
        StationLight {
            name: "LotLamp",
            kind: StationLightKind::Spot { angle: 0.9, penumbra: 0.6 },
            color_key: "streetLight",
            channel: StationLightChannel::Lamp,
            position: lamp_head,
            target: Some([lamp_head[0] - 0.4, 0.0, lamp_head[2] - 0.6]),
            base_intensity: 24.0,
            distance: 9.0,
            decay: 2.0,
        },
        StationLight {
            name: "MotelNeon",
            kind: StationLightKind::Point,
            color_key: "neon",
            channel: StationLightChannel::Neon,
            position: neon_at,
            target: None,
            base_intensity: 3.0,
            distance: 5.0,
            decay: 2.0,
        },
        StationLight {
            name: "Screen",
            kind: StationLightKind::Point,
            color_key: "boardLit",
            channel: StationLightChannel::Screen,
            position: [screen.0, screen.1 - 0.4, screen.2 + 1.4],
            target: None,
            base_intensity: 2.4,
            distance: 5.5,
            decay: 2.0,
        },
    ]
}

/// Effective intensity after channel scaling: the original multiplies base intensity linearly.
pub fn sync_light_intensity(light: &StationLight, levels: StationLightLevels) -> f64 {
    let level = match light.channel {
        StationLightChannel::Canopy => levels.canopy,
        StationLightChannel::Lamp => levels.lamp,
        StationLightChannel::Neon => levels.neon,
        StationLightChannel::Screen => levels.screen,
    };
    light.base_intensity * level
}

#[derive(Debug, Clone, PartialEq)]
pub struct LightPool {
    pub color_key: &'static str,
    pub channel: StationLightChannel,
    pub level: f64,
    pub position: [f64; 3],
    pub width: f64,
    pub depth: f64,
    pub render_order: i32,
}

/// Additive soft ellipse pools, already lifted 0.016 above their ground plane.
pub fn light_pools(lamp_head: [f64; 3]) -> Vec<LightPool> {
    let screen = truck_screen();
    vec![
        LightPool {
            color_key: "canopyLight",
            channel: StationLightChannel::Canopy,
            level: 0.34,
            position: [(CANOPY_X0 + CANOPY_X1) / 2.0, LEVEL_APRON + 0.016, (CANOPY_Z0 + CANOPY_Z1) / 2.0],
            width: CANOPY_X1 - CANOPY_X0 + 1.2,
            depth: CANOPY_Z1 - CANOPY_Z0 + 1.4,
            render_order: 1,
        },
        LightPool {
            color_key: "streetLight",
            channel: StationLightChannel::Lamp,
            level: 0.5,
            position: [lamp_head[0] - 0.4, LEVEL_ROAD + 0.016, lamp_head[2] - 0.6],
            width: 3.4,
            depth: 3.4,
            render_order: 1,
        },
        LightPool {
            color_key: "boardLit",
            channel: StationLightChannel::Screen,
            level: 0.16,
            position: [screen.0, LEVEL_ROAD + 0.016, screen.2 + 1.5],
            width: 5.2,
            depth: 2.6,
            render_order: 1,
        },
    ]
}

/// Pool multiplier exactly as the original sync: pool's own level × source channel × pools level.
pub fn pool_brightness(pool: &LightPool, levels: StationLightLevels) -> f64 {
    let source = match pool.channel {
        StationLightChannel::Canopy => levels.canopy,
        StationLightChannel::Lamp => levels.lamp,
        StationLightChannel::Neon => levels.neon,
        StationLightChannel::Screen => levels.screen,
    };
    pool.level * source * levels.pools
}

/// The additive pools sample the forward variant of the soft ellipse texture.
pub fn light_pool_texture() -> (usize, usize, Vec<u8>) {
    soft_ellipse_texture(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig() -> Vec<StationLight> {
        station_lights([-0.4, 4.94, 1.4], [4.4, 4.0, -5.0])
    }

    #[test]
    fn canopy_spots_match_the_original_parameters() {
        let lights = rig();
        let canopy: Vec<_> = lights.iter().filter(|l| l.channel == StationLightChannel::Canopy).collect();
        assert_eq!(canopy.len(), 2);
        assert_eq!(canopy[0].base_intensity, 16.0);
        assert_eq!(canopy[0].distance, 9.0);
        match canopy[0].kind {
            StationLightKind::Spot { angle, penumbra } => assert_eq!((angle, penumbra), (1.15, 0.7)),
            _ => panic!("canopy is a spot"),
        }
        assert_eq!(canopy[0].position[0], CANOPY_X0 + 1.3);
        assert!((canopy[0].target.unwrap()[2] - canopy[0].position[2] - 0.4).abs() < 1e-9);
    }

    #[test]
    fn lamp_neon_and_screen_positions_follow_layout() {
        let lights = rig();
        let lamp = lights.iter().find(|l| l.channel == StationLightChannel::Lamp).unwrap();
        assert_eq!(lamp.position, [-0.4, 4.94, 1.4]);
        for (got, want) in lamp.target.unwrap().iter().zip([-0.8, 0.0, 0.8]) {
            assert!((got - want).abs() < 1e-9);
        }
        let screen = lights.iter().find(|l| l.channel == StationLightChannel::Screen).unwrap();
        let ts = truck_screen();
        assert_eq!(screen.position, [ts.0, ts.1 - 0.4, ts.2 + 1.4]);
        assert_eq!(screen.base_intensity, 2.4);
    }

    #[test]
    fn intensity_scales_linearly_by_channel() {
        let lights = rig();
        let canopy = &lights[0];
        assert_eq!(sync_light_intensity(canopy, StationLightLevels { canopy: 0.25, ..Default::default() }), 4.0);
        let lamp = lights.iter().find(|l| l.channel == StationLightChannel::Lamp).unwrap();
        assert_eq!(sync_light_intensity(lamp, StationLightLevels { lamp: 0.5, ..Default::default() }), 12.0);
    }

    #[test]
    fn pools_are_lifted_and_combine_three_levels() {
        let pools = light_pools([-0.4, 4.94, 1.4]);
        assert_eq!(pools.len(), 3);
        assert!((pools[0].position[1] - (LEVEL_APRON + 0.016)).abs() < 1e-9);
        for (got, want) in pools[1].position.iter().zip([-0.8, LEVEL_ROAD + 0.016, 0.8]) {
            assert!((got - want).abs() < 1e-9);
        }
        let levels = StationLightLevels { canopy: 0.5, lamp: 0.25, screen: 0.8, pools: 0.4, neon: 1.0 };
        assert_eq!(pool_brightness(&pools[0], levels), 0.34 * 0.5 * 0.4);
        assert_eq!(pool_brightness(&pools[1], levels), 0.5 * 0.25 * 0.4);
        assert_eq!(pool_brightness(&pools[2], levels), 0.16 * 0.8 * 0.4);
    }

    #[test]
    fn pool_texture_is_forward_biased_with_solid_alpha() {
        let (_, _, pixels) = light_pool_texture();
        let car_side = (64 * 128 + 48) * 4;
        assert_eq!(pixels[car_side + 3], 255);
        assert!(pixels[car_side] > 0);
    }
}
