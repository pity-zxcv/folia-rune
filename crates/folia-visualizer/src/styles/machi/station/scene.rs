// Port of machi/scenes/station/stationScene.ts — the capstone: complete art and glow tables,
// world assembly, weather/light actor configuration, per-frame direction math, and next-car scan.

use std::f64::consts::PI;

use crate::seed_hash::{Rng, hash_seed};
use crate::styles::machi::beat_fx::{BeatFrame, neon_group};
use crate::styles::machi::director::resolve_flicker;
use crate::styles::machi::mesh_ir::{Drip, Node};
use crate::styles::machi::palette::{seed_index, vivid};
use crate::styles::machi::traffic::{Lane, resolve_car};

use super::layout::*;
use super::seed::{Stall, StationVariation, resolve_variation};
use super::signs::hazard_on;
use super::structures::*;
use super::vehicles::{ParkedCarKind, build_ad_truck, build_parked_car};

/// Car body colors (white, silver, black, navy, red, deep green, beige).
pub const CAR_COLORS: [&str; 7] = ["#e8eaee", "#aeb5bf", "#25292f", "#22385f", "#b8322e", "#2f5a48", "#d8cdb4"];

/// Taxi liveries: body and stripe/andon trim.
pub const TAXI_LIVERIES: [[&str; 2]; 4] =
    [["#f1c232", "#2b2f36"], ["#2a2d33", "#e8a23a"], ["#e9ecef", "#2f8a4f"], ["#2f6fb0", "#f1f1ec"]];

/// Fixed station art colors.
pub const STATION_ART: [(&str, &str); 11] = [
    ("canopyFascia", "#f3f1eb"),
    ("canopyTop", "#aeb4bc"),
    ("canopyUnder", "#d4d7dd"),
    ("canopyColumn", "#e5e3dd"),
    ("canopyLight", "#eef4ff"),
    ("pumpBody", "#ecebe6"),
    ("truckBox", "#e9ecef"),
    ("carGlass", "#1b2230"),
    ("motelBack", "#1b333d"),
    ("motelPole", "#bdb6a8"),
    ("marker", "#ffae42"),
];

/// Complete emissive table: glow role → (color key, base level).
pub const STATION_GLOWS: [(&str, &str, f64); 10] = [
    ("canopyLight", "canopyLight", 2.4),
    ("pumpScreen", "led", 1.1),
    ("marker", "marker", 1.8),
    ("carHead", "streetLight", 2.2),
    ("carTail", "stopRed", 1.6),
    ("hazard", "marker", 2.4),
    ("hazardIdle", "marker", 0.12),
    ("vacant", "stopRed", 1.8),
    ("lampHead", "streetLight", 3.2),
    ("motelNeon", "neon", 1.6),
];

/// Resolve the full station art map. `seed_key` feeds the variation; `seed_num` feeds the
/// palette seedIndex fallback exactly as the numeric runtime seed does.
pub fn resolve_station_art(seed_key: &str, brand2: &str) -> Vec<(&'static str, String)> {
    let variation = resolve_variation(seed_key, CAR_COLORS.len() as u32, TAXI_LIVERIES.len() as u32);
    let livery = TAXI_LIVERIES[variation.taxi_livery as usize % TAXI_LIVERIES.len()];
    let mut art: Vec<(&'static str, String)> = STATION_ART.iter().map(|(k, v)| (*k, v.to_string())).collect();
    art.extend([
        ("truckCab", vivid(brand2, 0.5, 0.38, 0.5)),
        ("taxiBody", livery[0].to_string()),
        ("taxiTrim", livery[1].to_string()),
        ("car0", CAR_COLORS[variation.car_colors[0] as usize % CAR_COLORS.len()].to_string()),
        ("car1", CAR_COLORS[variation.car_colors[1] as usize % CAR_COLORS.len()].to_string()),
        ("car2", CAR_COLORS[variation.car_colors[2] as usize % CAR_COLORS.len()].to_string()),
        ("carPump", CAR_COLORS[variation.pump_color as usize % CAR_COLORS.len()].to_string()),
        (
            "carKei",
            CAR_COLORS[(variation.kei_color as usize + seed_index(seed_key, "kei", 2)) % CAR_COLORS.len()].to_string(),
        ),
    ]);
    art
}

pub const LANE_REACH: f64 = 8.0;

pub fn station_lanes() -> [Lane; 2] {
    [
        Lane { from: [-LANE_REACH, ROAD_LANES[0]], to: [LANE_REACH, ROAD_LANES[0]] },
        Lane { from: [LANE_REACH, ROAD_LANES[1]], to: [-LANE_REACH, ROAD_LANES[1]] },
    ]
}

/// Canopy-front and canopy-right rain drips. The original used Math.random once at scene
/// construction; the port uses a seeded stream keyed by the song seed, preserving positions,
/// periods and phases deterministically.
pub fn station_drips(seed: &str) -> Vec<Drip> {
    let mut random = Rng::from_str(&format!("station-drips:{seed}"));
    let mut drips = Vec::new();
    let mut x = CANOPY_X0 + 0.2;
    while x < CANOPY_X1 {
        drips.push(Drip {
            x: x + (random.next() - 0.5) * 0.1,
            z: CANOPY_Z1 + 0.06,
            from: CANOPY_UNDER - 0.02,
            to: LEVEL_APRON,
            period: 1.0 + random.next() * 1.6,
            phase: random.next(),
        });
        x += 0.45;
    }
    let mut z = CANOPY_Z1;
    while z > CANOPY_Z0 + 0.3 {
        drips.push(Drip {
            x: CANOPY_X1 + 0.06,
            z: z + (random.next() - 0.5) * 0.1,
            from: CANOPY_UNDER - 0.02,
            to: LEVEL_APRON,
            period: 1.0 + random.next() * 1.6,
            phase: random.next(),
        });
        z -= 0.5;
    }
    drips
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roof {
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
    pub y: f64,
}

pub fn station_roofs() -> [Roof; 3] {
    [
        Roof { x0: CANOPY_X0 - 0.05, z0: CANOPY_Z0 - 0.05, x1: CANOPY_X1 + 0.05, z1: CANOPY_Z1 + 0.05, y: CANOPY_TOP },
        Roof { x0: TRUCK_REAR, z0: TRUCK_Z0, x1: TRUCK_BOX_FRONT, z1: TRUCK_Z1, y: TRUCK_BOX_TOP },
        Roof { x0: TRUCK_CAB_BACK, z0: TRUCK_Z0, x1: TRUCK_FRONT, z1: TRUCK_Z1, y: TRUCK_CAB_TOP },
    ]
}

pub fn rain_glints(lamp_head: [f64; 3], motel_glow: [f64; 3]) -> [([f64; 3], f64); 3] {
    [
        ([lamp_head[0] - 0.3, 2.4, lamp_head[2] - 0.5], 1.7),
        ([(CANOPY_X0 + CANOPY_X1) / 2.0, 2.0, CANOPY_Z1 + 0.6], 2.2),
        (motel_glow, 1.6),
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct AndonWorld {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub width: f64,
    pub height: f64,
    pub role: super::signs::TaxiStripRole,
}

pub struct StationWorld {
    pub world: Node,
    pub ground: StationGround,
    pub canopy: CanopyParts,
    pub pylon: PylonParts,
    pub motel: MotelSignParts,
    pub lamp: LotLampParts,
    pub truck_exhaust: [f64; 3],
    pub andons: Vec<AndonWorld>,
}

/// Compose the station's static world. Car placement and taxi-andon extraction follow the
/// constructor exactly; sign panels and animated actor meshes are orchestrated separately.
pub fn build_station_world(variation: &StationVariation) -> StationWorld {
    let ground = build_station_ground();
    let canopy = build_canopy();
    let pylon = build_pylon();
    let motel = build_motel_sign();
    let lamp = build_lot_lamp();
    let truck = build_ad_truck();
    let mut cars: Vec<Node> = Vec::new();
    let mut andons: Vec<AndonWorld> = Vec::new();
    for (index, kind) in variation.stalls.iter().enumerate() {
        if *kind == Stall::Empty {
            continue;
        }
        let car_kind = if *kind == Stall::Taxi { ParkedCarKind::Taxi } else { ParkedCarKind::Sedan };
        let body_key = if *kind == Stall::Taxi { "taxiBody".to_string() } else { format!("car{index}") };
        let mut car =
            build_parked_car(car_kind, &body_key, &format!("Stall{index}"), index as i32 == variation.hazard_stall);
        let position = [STALL_X[index], LEVEL_ROAD, STALL_Z + 0.15];
        if let Node::Group { placement, .. } = &mut car.group {
            placement.position = position;
        }
        if let Some(andon) = car.andon {
            andons.push(AndonWorld {
                position: [
                    andon.position[0] + position[0],
                    andon.position[1] + position[1],
                    andon.position[2] + position[2],
                ],
                rotation_y: 0.0,
                width: andon.width,
                height: andon.height,
                role: if andons.is_empty() {
                    super::signs::TaxiStripRole::Ticker
                } else {
                    super::signs::TaxiStripRole::Credits
                },
            });
        }
        cars.push(car.group);
    }
    if variation.pump_car {
        let mut car = build_parked_car(ParkedCarKind::Sedan, "carPump", "PumpCar", false);
        if let Node::Group { placement, .. } = &mut car.group {
            placement.position = [PUMP_CAR.0, LEVEL_APRON, PUMP_CAR.1];
            placement.rotation_y = PI / 2.0;
        }
        cars.push(car.group);
    }
    if variation.kei_truck {
        let mut car = build_parked_car(ParkedCarKind::Kei, "carKei", "KeiTruck", false);
        if let Node::Group { placement, .. } = &mut car.group {
            placement.position = [KEI_TRUCK.0, LEVEL_ROAD, KEI_TRUCK.1];
            placement.rotation_y = -PI / 2.0;
        }
        cars.push(car.group);
    }
    let world = Node::group(
        "Station/world",
        vec![
            ground.group.clone(),
            canopy.group.clone(),
            build_islands(),
            pylon.group.clone(),
            motel.group.clone(),
            lamp.group.clone(),
            truck.group,
            Node::group("Cars", cars),
            build_station_props(),
        ],
    );
    StationWorld { world, ground, canopy, pylon, motel, lamp, truck_exhaust: truck.exhaust, andons }
}

pub fn focus_point() -> [f64; 3] {
    let (x, y, z, _, _) = truck_screen();
    [x, y, z]
}

pub fn glow_a() -> [f64; 4] {
    [(CANOPY_X0 + CANOPY_X1) / 2.0, 0.0, (CANOPY_Z0 + CANOPY_Z1) / 2.0 + 1.0, 3.6]
}

pub fn glow_b(lamp_head: [f64; 3]) -> [f64; 4] {
    [lamp_head[0] - 0.4, 0.0, lamp_head[2] - 0.6, 2.3]
}

/// Nobori flags at the apron edge: セルフ, 洗車, 灯油.
pub const NOBORI: [(f64, f64, f64, f64); 3] =
    [(1.45, LEVEL_APRON, 0.15, 0.4), (1.95, LEVEL_APRON, 0.15, 0.4), (2.45, LEVEL_APRON, 0.15, 0.4)];

/// Steam actor sources: truck exhaust and the road manhole.
pub fn steam_sources(truck_exhaust: [f64; 3]) -> [([f64; 3], u32, f64, f64); 2] {
    [
        (truck_exhaust, 5, 3.2, 0.55),
        ([-2.6, LEVEL_ROAD + 0.02, (ROAD_LANES[0] + ROAD_LANES[1]) / 2.0 + 0.4], 6, 4.6, 0.9),
    ]
}

/// Inputs needed by the station's per-frame direction.
pub struct StationFrameInput<'a> {
    pub ambient_time: f64,
    pub chorus: f64,
    pub flicker: f64,
    pub daylight: f64,
    pub street_lamps: f64,
    pub artificial: f64,
    pub static_mode: bool,
    pub seed: &'a str,
    pub hazard_stall: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationFrameLevels {
    pub canopy: f64,
    pub lamp: f64,
    pub neon: f64,
    pub screen: f64,
    pub pools: f64,
    pub glow_canopy_light: f64,
    pub glow_lamp_head: f64,
    pub glow_motel_neon: f64,
    pub glow_marker: f64,
    pub glow_car_head: f64,
    pub glow_car_tail: f64,
    pub glow_hazard: f64,
    pub traffic_visible: bool,
    pub nobori_wind: f64,
    pub light_cone_level: f64,
    pub glow_a_strength: f64,
    pub glow_b_strength: f64,
}

/// The exact direct() brightness choreography.
pub fn direct_frame(input: &StationFrameInput, beat: &BeatFrame, rain: f64) -> StationFrameLevels {
    let canopy_flicker = if input.static_mode {
        1.0
    } else {
        resolve_flicker(input.ambient_time + 1.7, &format!("{}:canopy", input.seed), 0.4)
    };
    let lamp_flicker = if input.static_mode {
        1.0
    } else {
        resolve_flicker(input.ambient_time + 4.2, &format!("{}:lamp", input.seed), 0.45)
    };
    let lamp = input.street_lamps * (0.75 + 0.25 * lamp_flicker);
    let canopy = (0.85 + 0.15 * canopy_flicker) * (1.0 + 0.08 * input.chorus) * input.artificial * beat.warm;
    let motel_neon = input.artificial * (0.8 + 0.2 * input.flicker);
    let night = 1.0 - 0.85 * input.daylight;
    StationFrameLevels {
        canopy,
        lamp,
        neon: motel_neon * beat.neon,
        screen: (1.0 - 0.8 * input.daylight) * (1.0 + 0.2 * input.chorus),
        pools: (1.0 - 0.85 * input.daylight) * (1.0 + beat.thump),
        glow_canopy_light: 0.4 + 0.6 * canopy,
        glow_lamp_head: 0.15 + 0.85 * input.street_lamps,
        glow_motel_neon: motel_neon * neon_group(beat, 2),
        glow_marker: 0.5 + 0.5 * input.artificial,
        glow_car_head: 0.12 + 0.88 * (1.0 - input.daylight),
        glow_car_tail: 0.3 + 0.7 * (1.0 - input.daylight),
        glow_hazard: if !input.static_mode && input.hazard_stall >= 0 && hazard_on(input.ambient_time, input.seed) {
            1.0
        } else {
            0.06
        },
        traffic_visible: !input.static_mode,
        nobori_wind: 0.35 + 0.65 * rain.min(1.0),
        light_cone_level: lamp * (1.0 - 0.6 * input.daylight),
        glow_a_strength: 0.5 * canopy * night,
        glow_b_strength: 0.42 * lamp * night,
    }
}

/// The scheduler preview: first time after `from` when a passing car is at the base edge.
pub fn next_car(from: f64, seed: u32, chance: f64) -> Option<f64> {
    let lanes = station_lanes();
    let mut t = from;
    while t < from + 120.0 {
        if let Some(car) = resolve_car(t, &seed.to_string(), &lanes, chance) {
            if (car.distance - LANE_REACH).abs() < 0.3 {
                return Some(t);
            }
        }
        t += 0.04;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variation() -> StationVariation {
        resolve_variation("test-song", CAR_COLORS.len() as u32, TAXI_LIVERIES.len() as u32)
    }

    fn input<'a>() -> StationFrameInput<'a> {
        StationFrameInput {
            ambient_time: 20.0,
            chorus: 0.0,
            flicker: 1.0,
            daylight: 0.0,
            street_lamps: 1.0,
            artificial: 1.0,
            static_mode: false,
            seed: "42",
            hazard_stall: -1,
        }
    }

    #[test]
    fn tables_are_complete() {
        assert_eq!(CAR_COLORS.len(), 7);
        assert_eq!(TAXI_LIVERIES.len(), 4);
        assert_eq!(STATION_ART.len(), 11);
        assert_eq!(STATION_GLOWS.len(), 10);
        assert!(STATION_GLOWS.iter().any(|g| g.0 == "hazardIdle" && g.2 == 0.12));
    }

    #[test]
    fn art_resolution_uses_variation_and_vivid_cab() {
        let art = resolve_station_art("test-song", "#3355ff");
        assert_eq!(art.len(), 19);
        assert!(art.iter().any(|(key, value)| *key == "taxiBody" && TAXI_LIVERIES.iter().any(|l| l[0] == value)));
        assert!(art.iter().any(|(key, value)| *key == "carPump" && CAR_COLORS.contains(&value.as_str())));
        assert_ne!(
            art.iter().find(|(key, _)| *key == "truckCab").unwrap().1,
            "#3355ff",
            "vivid transforms the brand color"
        );
    }

    #[test]
    fn lanes_drive_left_and_reach_past_the_plinth() {
        let lanes = station_lanes();
        assert_eq!(lanes[0].from, [-8.0, ROAD_LANES[0]]);
        assert_eq!(lanes[0].to, [8.0, ROAD_LANES[0]]);
        assert_eq!(lanes[1].from, [8.0, ROAD_LANES[1]]);
        assert_eq!(lanes[1].to, [-8.0, ROAD_LANES[1]]);
    }

    #[test]
    fn drips_cover_front_and_right_edges_deterministically() {
        let a = station_drips("seed");
        let b = station_drips("seed");
        assert_eq!(format!("{:?}", a), format!("{:?}", b));
        assert!(a.iter().any(|d| (d.z - (CANOPY_Z1 + 0.06)).abs() < 0.01));
        assert!(a.iter().any(|d| (d.x - (CANOPY_X1 + 0.06)).abs() < 0.01));
        assert!(a.len() >= 15, "front and side runs: {}", a.len());
    }

    #[test]
    fn world_assembles_all_static_parts_and_vehicle_flags() {
        let v = variation();
        let world = build_station_world(&v);
        for name in ["Base", "Canopy", "Islands", "Pylon", "MotelSign", "LotLamp", "Truck", "Cars", "StationProps"] {
            assert!(world.world.find(name).is_some(), "missing {name}");
        }
        let expected_cars = v.stalls.iter().filter(|s| **s != Stall::Empty).count()
            + usize::from(v.pump_car)
            + usize::from(v.kei_truck);
        let cars = world.world.find("Cars").unwrap();
        match cars {
            Node::Group { children, .. } => assert_eq!(children.len(), expected_cars),
            _ => panic!("cars group"),
        }
        assert!(world.andons.len() >= 1, "at least one taxi roof sign");
        assert_eq!(world.andons[0].role, super::super::signs::TaxiStripRole::Ticker);
    }

    #[test]
    fn weather_roofs_glints_and_steam_match_layout() {
        assert_eq!(station_roofs().len(), 3);
        let lamp = [-0.4, 4.94, 1.4];
        for (got, want) in rain_glints(lamp, [1.0, 4.0, 2.0])[0].0.iter().zip([-0.7, 2.4, 0.9]) {
            assert!((got - want).abs() < 1e-9);
        }
        assert_eq!(NOBORI[0].0, 1.45);
        assert_eq!(steam_sources([0.0, 3.0, 0.0])[1].1, 6);
    }

    #[test]
    fn direct_frame_daylight_washes_out_screen_pools_and_fog() {
        let beat = BeatFrame::normal();
        let night = direct_frame(&input(), &beat, 0.0);
        let mut day_input = input();
        day_input.daylight = 1.0;
        let day = direct_frame(&day_input, &beat, 0.0);
        assert!(day.screen < night.screen * 0.3);
        assert!(day.pools < night.pools * 0.2);
        assert!(day.glow_a_strength < night.glow_a_strength);
        assert!(day.glow_car_head < night.glow_car_head);
    }

    #[test]
    fn direct_frame_exact_neutral_values() {
        let beat = BeatFrame::normal();
        let frame = direct_frame(&input(), &beat, 1.0);
        assert_eq!(frame.neon, 1.0);
        assert_eq!(frame.screen, 1.0);
        assert_eq!(frame.pools, 1.0);
        assert_eq!(frame.glow_marker, 1.0);
        assert_eq!(frame.glow_car_head, 1.0);
        assert_eq!(frame.glow_hazard, 0.06, "no hazard stall means idle pin");
        assert_eq!(frame.nobori_wind, 1.0);
    }

    #[test]
    fn static_mode_hides_traffic_and_freezes_flicker_at_one() {
        let mut static_input = input();
        static_input.static_mode = true;
        let frame = direct_frame(&static_input, &BeatFrame::normal(), 0.0);
        assert!(!frame.traffic_visible);
        assert!((frame.canopy - 1.0).abs() < 1e-9, "unflickered neutral canopy driver");
    }

    #[test]
    fn next_car_scans_forward_in_steps() {
        let lanes = station_lanes();
        let mut host = None;
        for tick in 0..1000 {
            if resolve_car(tick as f64 * 0.2, "3", &lanes, 0.62).is_some() {
                host = Some(tick as f64 * 0.2);
                break;
            }
        }
        if let Some(t) = host {
            let result = next_car(t, 3, 0.62);
            assert!(result.is_none() || result.unwrap() >= t);
        }
    }
}
