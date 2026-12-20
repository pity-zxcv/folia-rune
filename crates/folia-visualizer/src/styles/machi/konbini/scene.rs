// Port of machi/scenes/konbini/konbiniScene.ts — the convenience-store street corner as data
// and pure update logic: the scene's own colors, glow levels, traffic lanes, camera framing
// points, the DOF focus point (on the board face, not the tower's centre — the in-focus slice
// is only a metre thick at wide apertures), rain drips, steam/flag/light-cone positions, and
// the per-frame direction: door panels slide, fans spin, lights follow chorus and flicker.

use super::super::director::resolve_flicker;
use super::super::palette::seed_index;
use super::base::build_base;
use super::door::{build_door_events, resolve_door_openness};
use super::interior::build_interior;
use super::layout::{
    BASE_DEPTH, BASE_HALF, LEVEL_LOT, LEVEL_ROAD, ROAD_INNER, ROAD_OUTER, board, fascia, props as props_layout, store,
};
use super::lights::{LightDesc, PoolDesc, konbini_lights, konbini_pools};
use super::props::{PropFace, build_props, build_song_props};
use super::seed::{KonbiniVariation, resolve_variation};
use super::store::{DoorPanelInfo, SignFace, build_store};
use crate::color_math::mix_hex_colors;
use crate::seed_hash::{Rng, hash_seed};
use crate::styles::machi::mesh_ir::Node;
use folia_core::Line;

/// The konbini's own colors: the building, the interior, the AC units, the mirror; the bicycle
/// and umbrella pick from fixed sets by seed.
pub const KONBINI_ART: &[(&str, &str)] = &[
    ("wall", "#cfc9bd"),
    ("trim", "#7f8898"),
    ("roof", "#3a404d"),
    ("frame", "#272c35"),
    ("interiorFloor", "#d6d0c3"),
    ("interiorWall", "#ece6d9"),
    ("shelf", "#c6ccd4"),
    ("counter", "#e6dfcf"),
    ("fridgeBody", "#d3d8de"),
    ("acUnit", "#d4d6d0"),
    ("mirrorPole", "#e5702a"),
    ("spillLight", "#ffcf92"),
];

pub const BIKE_COLORS: &[&str] = &["#c8423a", "#2f6db0", "#e7c64a", "#3f8f5a", "#e9e6dc", "#2a2d34"];
pub const UMBRELLA_COLORS: &[&str] = &["#e8ecf2", "#2f6db0", "#d24d6e", "#3e4655", "#f0b23e"];

/// The scene's color resolution: fixed art plus the spill light (half interior warm, half
/// fixed amber) and the seed-picked bike and umbrella.
pub fn resolve_konbini_art(seed: &str, interior_light: &str) -> Vec<(String, String)> {
    let mut art: Vec<(String, String)> = KONBINI_ART.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let spill = mix_hex_colors(KONBINI_ART.iter().find(|(k, _)| *k == "spillLight").unwrap().1, interior_light, 0.5);
    for entry in art.iter_mut() {
        if entry.0 == "spillLight" {
            entry.1 = spill.clone();
        }
    }
    art.push(("bike".to_string(), BIKE_COLORS[seed_index(seed, "bike", BIKE_COLORS.len())].to_string()));
    art.push((
        "umbrella".to_string(),
        UMBRELLA_COLORS[seed_index(seed, "umbrella", UMBRELLA_COLORS.len())].to_string(),
    ));
    art
}

/// Emissive pieces: palette key and brightness multiplier (linear space; above 1 the bloom
/// picks up a gentle halo).
pub const KONBINI_GLOWS: &[(&str, &str, f64)] = &[
    ("ceilingLight", "interiorLight", 2.4),
    ("fridgeGlow", "vendingLight", 1.5),
    ("vendingGlow", "vendingLight", 1.7),
    ("lampHead", "streetLight", 3.2),
    ("warmWindow", "interiorLight", 0.42),
    ("snackCase", "spillLight", 1.6),
    ("screen", "led", 1.3),
    ("redLamp", "brand0", 1.0),
    ("neonRim", "neon", 1.4),
];

/// The four lanes (left-hand traffic): front road east/west, right road north/south, reaching
/// past the plinth so cars drive in from beyond the base edge.
pub const LANE_REACH: f64 = 8.0;

pub fn konbini_lanes() -> [[f64; 2]; 8] {
    [
        [-LANE_REACH, ROAD_INNER + 0.92],
        [LANE_REACH, ROAD_INNER + 0.92],
        [LANE_REACH, ROAD_OUTER - 1.12],
        [-LANE_REACH, ROAD_OUTER - 1.12],
        [ROAD_INNER + 0.92, LANE_REACH],
        [ROAD_INNER + 0.92, -LANE_REACH],
        [ROAD_OUTER - 1.12, -LANE_REACH],
        [ROAD_OUTER - 1.12, LANE_REACH],
    ]
}

/// The default framing's points: the plinth's top corners plus the thickness on two sides
/// (the nearest corner hides behind the subtitle, no need to frame it), the ad tower top,
/// the pylon top, the store's back corner.
pub fn framing_points() -> Vec<[f64; 3]> {
    let h = BASE_HALF;
    let mut points: Vec<[f64; 3]> = Vec::new();
    for x in [-h, h] {
        for z in [-h, h] {
            points.push([x, 0.0, z]);
            if x != z || x < 0.0 {
                points.push([x, -BASE_DEPTH, z]);
            }
        }
    }
    let board_top = board::Y0 + board::FACE_HEIGHT + 0.6;
    let r = board::FACE_WIDTH / 3.0f64.sqrt();
    for k in 0..3 {
        let a = board::AZIMUTH + std::f64::consts::FRAC_PI_3 + k as f64 * 2.0 * std::f64::consts::PI / 3.0;
        points.push([board::CX + a.sin() * r, board_top, board::CZ + a.cos() * r]);
    }
    points.push([props_layout::PYLON.0, props_layout::PYLON.2 + 0.3, props_layout::PYLON.1]);
    points.push([store::X0, store::PARAPET_TOP, store::Z0]);
    points
}

/// The centre of the tower face that looks at the default camera: focus targets the glyphs,
/// not the tower's centre.
pub fn focus_point() -> [f64; 3] {
    [
        board::CX + board::AZIMUTH.sin() * board::FACE_WIDTH / (2.0 * 3.0f64.sqrt()),
        board::Y0 + board::FACE_HEIGHT / 2.0,
        board::CZ + board::AZIMUTH.cos() * board::FACE_WIDTH / (2.0 * 3.0f64.sqrt()),
    ]
}

pub use crate::styles::machi::mesh_ir::Drip;

/// One roof rectangle shared by rain landing and snow-cover injection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roof {
    pub x0: f64,
    pub z0: f64,
    pub x1: f64,
    pub z1: f64,
    pub y: f64,
}

/// The store roof, exactly the rectangle the original scene publishes as weather data.
pub fn konbini_roofs() -> [Roof; 1] {
    [Roof {
        x0: store::X0 - store::OVERHANG,
        z0: store::Z0 - store::OVERHANG,
        x1: store::X1 + store::OVERHANG,
        z1: store::Z1 + store::OVERHANG,
        y: store::ROOF_TOP,
    }]
}

/// Rain glints: the street lamp cone, the storefront spill, and the lyric board's front.
pub fn rain_glints(street_lamp_head: [f64; 3]) -> [([f64; 3], f64); 3] {
    let reach = board::FACE_WIDTH / (2.0 * 3.0f64.sqrt()) + 0.8;
    [
        ([street_lamp_head[0] - 0.2, 2.4, street_lamp_head[2]], 1.7),
        ([(store::FRONT_PILLAR_END + store::X1) / 2.0, 1.5, store::Z1 + 0.9], 2.0),
        (
            [
                board::CX + board::AZIMUTH.sin() * reach,
                board::Y0 + board::FACE_HEIGHT * 0.55,
                board::CZ + board::AZIMUTH.cos() * reach,
            ],
            2.1,
        ),
    ]
}

/// Drips under the fascia edges (front and right) every span, plus a run off the downspout.
/// The original used unseeded Math.random; here the song's variation RNG decides instead, so
/// a song always drips the same way.
pub fn konbini_drips(variation: &KonbiniVariation) -> Vec<Drip> {
    let mut rng = Rng::new(hash_seed(&format!("drips:{}", variation.shelf_seed)));
    let mut drips: Vec<Drip> = Vec::new();
    let front_z = store::Z1 + fascia::DEPTH + 0.07;
    let right_x = store::X1 + fascia::DEPTH + 0.07;
    let mut x = store::X0 + 0.3;
    while x < store::X1 {
        drips.push(Drip {
            x: x + (rng.next() - 0.5) * 0.12,
            z: front_z,
            from: fascia::Y0 - 0.02,
            to: LEVEL_LOT,
            period: 1.1 + rng.next() * 1.8,
            phase: rng.next(),
        });
        x += 0.42;
    }
    let mut z = store::Z1;
    while z > store::Z0 + 0.5 {
        drips.push(Drip {
            x: right_x,
            z: z + (rng.next() - 0.5) * 0.12,
            from: fascia::Y0 - 0.02,
            to: LEVEL_LOT,
            period: 1.1 + rng.next() * 1.8,
            phase: rng.next(),
        });
        z -= 0.45;
    }
    for index in 0..4 {
        drips.push(Drip {
            x: store::X0 - 0.12 + (rng.next() - 0.5) * 0.04,
            z: store::Z1 + 0.06,
            from: LEVEL_LOT + 0.08,
            to: LEVEL_LOT,
            period: 0.32 + rng.next() * 0.12,
            phase: index as f64 / 4.0,
        });
    }
    drips
}

/// The assembled static scene: the world IR plus everything the runtime needs to animate it.
pub struct KonbiniAssembly {
    pub world: Node,
    pub variation: KonbiniVariation,
    pub door_events: Vec<f64>,
    /// Fan node names, in build order (rotation speed varies per index).
    pub fans: Vec<String>,
    /// Door panels in left/right build order, with their closed centres and slide directions.
    pub door_panels: Vec<DoorPanelInfo>,
    pub board_faces: Vec<SignFace>,
    pub fascia_faces: Vec<SignFace>,
    pub pylon_faces: Vec<PropFace>,
    pub a_frame_faces: Vec<PropFace>,
    pub vending_panels: Vec<PropFace>,
    pub street_lamp_head: [f64; 3],
    pub lights: Vec<LightDesc>,
    pub pools: Vec<PoolDesc>,
    pub drips: Vec<Drip>,
    /// Weather roof rectangles published for rain/snow landing.
    pub roofs: Vec<Roof>,
    /// Rain glint positions and radii published for the weather shader.
    pub rain_glints: Vec<([f64; 3], f64)>,
}

/// Build the whole static konbini corner: base, store shell (with interior inside), props and
/// the per-song props.
pub fn build_konbini(lines: &[Line], seed: &str) -> KonbiniAssembly {
    let variation = resolve_variation(seed);
    let door_events = build_door_events(lines, variation.door_interval, variation.door_phase);
    let base = build_base();
    let interior = build_interior(variation.shelf_seed);
    let store_parts = build_store(interior);
    let props = build_props();
    let song_props = build_song_props(&variation);
    let street_lamp_head = props.street_lamp_head;
    let lights = konbini_lights(street_lamp_head);
    let pools = konbini_pools(street_lamp_head);
    let drips = konbini_drips(&variation);
    let roofs = konbini_roofs().to_vec();
    let rain_glints = rain_glints(street_lamp_head).to_vec();
    let world = Node::group("Konbini/world", vec![base, store_parts.group, props.group, song_props]);
    KonbiniAssembly {
        world,
        variation,
        door_events,
        fans: props.fans,
        door_panels: store_parts.door_panels,
        board_faces: store_parts.board_faces,
        fascia_faces: store_parts.fascia_faces,
        pylon_faces: props.pylon_faces,
        a_frame_faces: props.a_frame_faces,
        vending_panels: props.vending_panels,
        street_lamp_head,
        lights,
        pools,
        drips,
        roofs,
        rain_glints,
    }
}

/// Everything the per-frame direction computes, pure functions of the frame state.
pub struct FrameInput<'a> {
    pub song_time: f64,
    pub ambient_time: f64,
    pub chorus: f64,
    pub daylight: f64,
    /// Look scalars: street lamps on at night, artificial light weight.
    pub street_lamps: f64,
    pub artificial: f64,
    /// Beat frame scalars: the warm envelope, the thump, and neon group 1.
    pub beat_warm: f64,
    pub beat_thump: f64,
    pub beat_neon1: f64,
    /// Sign flicker master (0.5..1).
    pub flicker: f64,
    pub static_mode: bool,
    pub instrumental: bool,
    /// The raw song seed text — upstream interpolates it un-hashed into the flicker keys.
    pub seed: &'a str,
    pub _marker: std::marker::PhantomData<&'a ()>,
}

/// The per-frame dynamic state of the scene.
pub struct FrameOutput {
    /// 0 closed, 1 open.
    pub door_openness: f64,
    /// Fan rotation angles (radians), in the assembly's fan order.
    pub fan_angles: Vec<f64>,
    /// Light levels for the three channels.
    pub interior_level: f64,
    pub street_level: f64,
    pub pools_level: f64,
    /// Glow overrides: neon rim and lamp head levels.
    pub neon_rim_level: f64,
    pub lamp_head_level: f64,
    /// Fog glow scalars: how bright the two glow patches read in fog.
    pub glow_a_scale: f64,
    pub glow_b_scale: f64,
}

/// How far the door shadow refresh steps before a redraw is warranted (the shadow map is
/// expensive; the door panels themselves move every frame regardless).
pub const DOOR_SHADOW_STEP: f64 = 0.06;

/// Compute the frame's dynamic state. Mirrors KonbiniScene.direct's math exactly: interior
/// brightens with chorus and an open door, pools wash out in daylight, neon follows the beat.
pub fn direct_frame(assembly: &KonbiniAssembly, frame: &FrameInput) -> FrameOutput {
    let street_flicker = if frame.static_mode {
        1.0
    } else {
        resolve_flicker(frame.ambient_time + 3.1, &format!("{}:street", frame.seed), 0.45)
    };
    let street = frame.street_lamps * (0.75 + 0.25 * street_flicker);
    let openness = resolve_door_openness(
        &assembly.door_events,
        frame.song_time,
        assembly.variation.door_interval,
        assembly.variation.door_phase,
        frame.instrumental,
    );
    let interior_level = (1.0 + 0.1 * frame.chorus + 0.06 * openness) * frame.artificial * frame.beat_warm;
    let pools_level = (1.0 - 0.85 * frame.daylight) * (1.0 + frame.beat_thump);
    let neon_rim_level =
        (0.75 + 0.25 * frame.flicker) * (1.0 + 0.4 * frame.chorus) * frame.artificial * frame.beat_neon1;
    let lamp_head_level = 0.15 + 0.85 * frame.street_lamps;
    let fan_angles = assembly
        .fans
        .iter()
        .enumerate()
        .map(|(index, _)| {
            -frame.ambient_time * (assembly.variation.fan_speed + index as f64 * 0.37) * std::f64::consts::PI * 2.0
        })
        .collect();
    let night = 1.0 - 0.85 * frame.daylight;
    FrameOutput {
        door_openness: openness,
        fan_angles,
        interior_level,
        street_level: street,
        pools_level,
        neon_rim_level,
        lamp_head_level,
        glow_a_scale: 0.55 * interior_level * night,
        glow_b_scale: 0.42 * street * night,
    }
}

/// A door panel's per-frame position: its closed x plus direction × 0.86 × openness.
pub fn door_panel_x(closed_x: f64, direction: f64, openness: f64) -> f64 {
    closed_x + direction * 0.86 * openness
}

/// The nobori flags by the door: three positions on the lot edge, cloth facing front-right.
pub const NOBORI: &[(f64, f64, f64)] = &[(-3.25, LEVEL_LOT, 1.9), (-2.5, LEVEL_LOT, 1.9), (-1.78, LEVEL_LOT, 1.9)];
pub const NOBORI_ROTATION_Y: f64 = 0.35;

/// Steam positions: the manhole in the road and the roof AC unit.
pub fn steam_sources() -> [([f64; 3], u32, f64, f64); 2] {
    [
        ([-2.4, LEVEL_ROAD + 0.02, (ROAD_INNER + ROAD_OUTER) / 2.0 + 0.3], 7, 4.4, 1.0),
        ([props_layout::ROOF_AC[0].0 - 0.12, store::ROOF_TOP + 0.68, props_layout::ROOF_AC[0].1 + 0.2], 5, 3.3, 0.6),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::Line;

    fn lines(spec: &[(f64, f64)]) -> Vec<Line> {
        spec.iter()
            .enumerate()
            .map(|(i, (start, end))| Line { text: format!("line{i}"), start: *start, end: *end, ..Default::default() })
            .collect()
    }

    fn frame<'a>(song_time: f64, ambient_time: f64) -> FrameInput<'a> {
        FrameInput {
            song_time,
            ambient_time,
            chorus: 0.0,
            daylight: 0.0,
            street_lamps: 1.0,
            artificial: 1.0,
            beat_warm: 1.0,
            beat_thump: 0.0,
            beat_neon1: 1.0,
            flicker: 1.0,
            static_mode: false,
            instrumental: false,
            seed: "1",
            _marker: std::marker::PhantomData,
        }
    }

    #[test]
    fn assembly_composes_the_whole_corner() {
        let assembly = build_konbini(&lines(&[(2.0, 4.0), (5.0, 7.0)]), "1");
        for piece in ["Base/Plinth", "Store/Shell", "Store/Interior", "Props", "SongProps"] {
            assert!(assembly.world.find(piece).is_some(), "world carries {piece}");
        }
        assert_eq!(assembly.fans.len(), 4);
        assert!(!assembly.drips.is_empty(), "rain has somewhere to drip from");
    }

    #[test]
    fn framing_points_cover_the_plinth_and_tower() {
        let points = framing_points();
        assert!(points.len() >= 10, "corners, tower, pylon, back corner");
        let max_abs = points.iter().map(|p| p[0].abs().max(p[2].abs())).fold(0.0f64, f64::max);
        assert!(max_abs <= BASE_HALF + 0.01, "within the base");
    }

    #[test]
    fn focus_point_sits_on_the_board_face() {
        let focus = focus_point();
        // Off-centre from the tower axis — pushed toward the camera-facing surface.
        let dist = ((focus[0] - board::CX).powi(2) + (focus[2] - board::CZ).powi(2)).sqrt();
        let expected = board::FACE_WIDTH / (2.0 * 3.0f64.sqrt());
        assert!((dist - expected).abs() < 1e-9, "face distance: {dist}");
    }

    #[test]
    fn interior_brightens_in_the_chorus() {
        let assembly = build_konbini(&lines(&[(2.0, 4.0)]), "1");
        let mut verse = frame(3.0, 10.0);
        let mut chorus = frame(3.0, 10.0);
        chorus.chorus = 1.0;
        verse.chorus = 0.0;
        let out_verse = direct_frame(&assembly, &verse);
        let out_chorus = direct_frame(&assembly, &chorus);
        assert!(out_chorus.interior_level > out_verse.interior_level, "chorus glows warmer");
        assert!(out_chorus.neon_rim_level > out_verse.neon_rim_level, "neon follows too");
    }

    #[test]
    fn daylight_washes_out_the_pools() {
        let assembly = build_konbini(&lines(&[(2.0, 4.0)]), "1");
        let mut night = frame(3.0, 10.0);
        let day = FrameInput { daylight: 1.0, ..frame(3.0, 10.0) };
        night.daylight = 0.0;
        assert!(direct_frame(&assembly, &night).pools_level > direct_frame(&assembly, &day).pools_level);
    }

    #[test]
    fn fans_spin_at_staggered_speeds() {
        let assembly = build_konbini(&lines(&[(2.0, 4.0)]), "1");
        let output = direct_frame(&assembly, &frame(3.0, 10.0));
        assert_eq!(output.fan_angles.len(), 4);
        assert!(output.fan_angles.windows(2).all(|w| (w[0] - w[1]).abs() > 0.1), "staggered so they never sync");
    }

    #[test]
    fn door_slides_panels_outward() {
        // Closed: at closed_x. Open: shifted by direction × 0.86.
        assert!((door_panel_x(1.0, 1.0, 1.0) - 1.86).abs() < 1e-9);
        assert!((door_panel_x(1.0, -1.0, 1.0) - 0.14).abs() < 1e-9);
        assert_eq!(door_panel_x(1.0, 1.0, 0.0), 1.0);
    }

    #[test]
    fn weather_roofs_and_glints_are_scene_data() {
        let assembly = build_konbini(&lines(&[(2.0, 4.0)]), "1");
        assert_eq!(assembly.roofs.len(), 1);
        let roof = assembly.roofs[0];
        assert!(roof.x0 < store::X0 && roof.x1 > store::X1 && roof.z0 < store::Z0 && roof.z1 > store::Z1);
        assert_eq!(roof.y, store::ROOF_TOP);
        assert_eq!(assembly.rain_glints.len(), 3);
        let board_glint = assembly.rain_glints[2].0;
        let distance = ((board_glint[0] - board::CX).powi(2) + (board_glint[2] - board::CZ).powi(2)).sqrt();
        let expected = board::FACE_WIDTH / (2.0 * 3.0f64.sqrt()) + 0.8;
        assert!((distance - expected).abs() < 1e-9, "board glint radius centre: {distance}");
    }

    #[test]
    fn art_resolution_picks_seed_colors() {
        let art = resolve_konbini_art("3", "#ffc887");
        let bike = art.iter().find(|(k, _)| k == "bike").unwrap();
        assert!(BIKE_COLORS.contains(&bike.1.as_str()));
        let spill = art.iter().find(|(k, _)| k == "spillLight").unwrap();
        assert_ne!(spill.1, "#ffcf92", "mixed with interior light");
    }
}
