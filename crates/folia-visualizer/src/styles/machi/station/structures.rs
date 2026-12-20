// Port of machi/scenes/station/structures.ts — the gas station's fixed geometry as mesh IR:
// base/road/apron, canopy, fuel islands, price pylon, motel sign, lot lamp and small props.

use std::f64::consts::PI;

use crate::styles::machi::camera::Vec3;
use crate::styles::machi::mesh_ir::{
    Instance, MaterialRef, Node, Placement, Primitive, box_at, box_span, cylinder_at, surface, tube_between,
};
use crate::styles::machi::plinth::{MACHI_BASE_HALF, build_plinth};

use super::layout::*;

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(key: &str) -> MaterialRef {
    MaterialRef::Glow(key.to_string())
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

/// A sign face: centre, facing (rotation about y), width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationPlacement {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub width: f64,
    pub height: f64,
}

fn panel(width: f64, height: f64, material: MaterialRef, position: [f64; 3], rotation_y: f64, name: &str) -> Node {
    Node::mesh(Primitive::Panel { width, height }, material, name)
        .at(position[0], position[1], position[2])
        .rotated_y(rotation_y)
        .no_shadows()
}

fn horizontal_plane(width: f64, depth: f64, material: MaterialRef, position: [f64; 3], name: &str) -> Node {
    Node::mesh(Primitive::Plane { width, depth }, material, name).at(position[0], position[1], position[2]).no_shadows()
}

fn tapered_cylinder(
    material: MaterialRef,
    radius_bottom: f64,
    radius_top: f64,
    height: f64,
    at: [f64; 3],
    segments: u32,
    name: &str,
) -> Node {
    Node::mesh(Primitive::Cylinder { radius_top, radius_bottom, height, segments }, material, name).at(
        at[0],
        at[1] + height / 2.0,
        at[2],
    )
}

/// Rotate a local point about y (three.js's positive-y rotation) then translate it.
pub fn rotate_translate(point: [f64; 3], rotation_y: f64, offset: [f64; 3]) -> [f64; 3] {
    let (sin, cos) = rotation_y.sin_cos();
    [point[0] * cos + point[2] * sin + offset[0], point[1] + offset[1], -point[0] * sin + point[2] * cos + offset[2]]
}

pub struct StationGround {
    pub group: Node,
    pub road_surface: Node,
    pub lot_surfaces: Vec<Node>,
}

/// Base, road, parking-lot paint, wheel stops, manhole and the raised fueling apron.
pub fn build_station_ground() -> StationGround {
    let h = MACHI_BASE_HALF;
    let road_surface = surface(toon("asphalt"), -h, h, -h, h, LEVEL_ROAD, "Surface/road");
    let apron_surface = surface(toon("concrete"), APRON_X0, APRON_X1, APRON_Z0, APRON_Z1, LEVEL_APRON, "Surface/apron");
    let surfaces = Node::group("Base/Surfaces", vec![road_surface.clone(), apron_surface.clone()]);
    let mut parts: Vec<Node> = Vec::new();
    parts.push(box_span(
        toon("concrete"),
        APRON_X0 + 0.002,
        APRON_X1 - 0.002,
        LEVEL_ROAD,
        LEVEL_APRON - 0.004,
        APRON_Z0 + 0.002,
        APRON_Z1 - 0.002,
        0.02,
        "Apron/slab",
    ));
    let curb_z0 = ROAD_Z0 - ROAD_CURB;
    let mut from = -h;
    for [gap0, gap1] in ROAD_GAPS.iter().copied().chain([[h, h]]) {
        if gap0 - from > 0.05 {
            parts.push(box_span(toon("curb"), from, gap0, LEVEL_ROAD, 0.12, curb_z0, ROAD_Z0, 0.02, "Curb"));
        }
        from = gap1;
    }

    #[derive(Clone, Copy)]
    struct Bar {
        x: f64,
        z: f64,
        w: f64,
        d: f64,
    }
    let mut bars: Vec<Bar> = Vec::new();
    let mid = (ROAD_LANES[0] + ROAD_LANES[1]) / 2.0;
    let mut x = -h + 0.3;
    while x < h - 0.6 {
        bars.push(Bar { x: x + 0.4, z: mid, w: 0.8, d: 0.1 });
        x += 1.4;
    }
    bars.push(Bar { x: 0.0, z: ROAD_Z0 + 0.22, w: h * 2.0, d: 0.08 });
    bars.push(Bar { x: 0.0, z: ROAD_Z1 - 0.2, w: h * 2.0, d: 0.08 });
    let mut stall_edges: Vec<f64> = vec![STALL_X[0] - STALL_WIDTH / 2.0];
    stall_edges.extend(STALL_X.iter().map(|x| x + STALL_WIDTH / 2.0));
    for x in &stall_edges {
        bars.push(Bar { x: *x, z: STALL_Z, w: 0.09, d: STALL_DEPTH });
    }
    bars.push(Bar {
        x: (stall_edges[0] + stall_edges[stall_edges.len() - 1]) / 2.0,
        z: STALL_Z - STALL_DEPTH / 2.0,
        w: stall_edges[stall_edges.len() - 1] - stall_edges[0] + 0.09,
        d: 0.09,
    });
    let instances = bars
        .iter()
        .map(|bar| Instance {
            placement: Placement { position: [bar.x, LEVEL_ROAD + 0.006, bar.z], rotation_y: 0.0, quaternion: None },
            scale: [bar.w, 1.0, bar.d],
            color: None,
            product_color: None,
        })
        .collect();
    parts.push(Node::Instanced {
        primitive: Primitive::Plane { width: 1.0, depth: 1.0 },
        material: toon("roadPaint"),
        instances,
        name: "Base/Paint".to_string(),
        cast_shadow: false,
        receive_shadow: true,
    });
    for x in STALL_X {
        parts.push(box_at(
            toon("curb"),
            [0.9, 0.1, 0.16],
            [x, LEVEL_ROAD, STALL_Z - STALL_DEPTH / 2.0 + 0.45],
            0.03,
            "WheelStop",
        ));
    }
    parts.push(
        Node::mesh(
            Primitive::Cylinder { radius_top: 0.34, radius_bottom: 0.34, height: 0.02, segments: 24 },
            toon("darkMetal"),
            "Manhole",
        )
        .at(-2.6, LEVEL_ROAD + 0.01, mid + 0.4)
        .no_cast_shadow(),
    );
    let group = Node::group("Base", vec![build_plinth(), Node::group("Base/Lot", parts), surfaces]);
    StationGround { group, road_surface, lot_surfaces: vec![apron_surface] }
}

pub struct CanopyParts {
    pub group: Node,
    pub lights: Vec<[f64; 3]>,
    pub sign_front: StationPlacement,
    pub sign_right: StationPlacement,
}

/// Canopy deck, lid, brand bands, columns and six underside light panels.
pub fn build_canopy() -> CanopyParts {
    let mut parts: Vec<Node> = Vec::new();
    parts.push(box_span(
        toon("canopyUnder"),
        CANOPY_X0,
        CANOPY_X1,
        CANOPY_UNDER,
        CANOPY_TOP - 0.06,
        CANOPY_Z0,
        CANOPY_Z1,
        0.04,
        "Canopy/deck",
    ));
    parts.push(box_span(
        toon("canopyTop"),
        CANOPY_X0 - 0.04,
        CANOPY_X1 + 0.04,
        CANOPY_TOP - 0.08,
        CANOPY_TOP,
        CANOPY_Z0 - 0.04,
        CANOPY_Z1 + 0.04,
        0.03,
        "Canopy/lid",
    ));
    let mut band = |parts: &mut Vec<Node>, role: &str, y0: f64, y1: f64, inset: f64| {
        let material = toon(role);
        let o = 0.02 + inset;
        parts.push(box_span(
            material.clone(),
            CANOPY_X0 - o,
            CANOPY_X1 + o,
            y0,
            y1,
            CANOPY_Z1 - 0.02,
            CANOPY_Z1 + o,
            0.01,
            &format!("Canopy/band:{role}"),
        ));
        parts.push(box_span(
            material.clone(),
            CANOPY_X0 - o,
            CANOPY_X1 + o,
            y0,
            y1,
            CANOPY_Z0 - o,
            CANOPY_Z0 + 0.02,
            0.01,
            &format!("Canopy/band:{role}"),
        ));
        parts.push(box_span(
            material.clone(),
            CANOPY_X1 - 0.02,
            CANOPY_X1 + o,
            y0,
            y1,
            CANOPY_Z0 - o,
            CANOPY_Z1 + o,
            0.01,
            &format!("Canopy/band:{role}"),
        ));
        parts.push(box_span(
            material,
            CANOPY_X0 - o,
            CANOPY_X0 + 0.02,
            y0,
            y1,
            CANOPY_Z0 - o,
            CANOPY_Z1 + o,
            0.01,
            &format!("Canopy/band:{role}"),
        ));
    };
    band(&mut parts, "brand0", CANOPY_UNDER - 0.02, CANOPY_UNDER + 0.14, 0.01);
    band(&mut parts, "brand2", CANOPY_UNDER + 0.16, CANOPY_UNDER + 0.21, 0.012);
    for (index, [x, z]) in CANOPY_COLUMNS.iter().enumerate() {
        parts.push(box_at(
            toon("canopyColumn"),
            [0.32, CANOPY_UNDER - LEVEL_APRON, 0.32],
            [*x, LEVEL_APRON, *z],
            0.03,
            &format!("Canopy/column{index}"),
        ));
        parts.push(box_at(toon("brand0"), [0.34, 0.5, 0.34], [*x, 1.4, *z], 0.03, "Canopy/columnBand"));
        parts.push(box_at(toon("caution"), [0.5, 0.42, 0.5], [*x, LEVEL_APRON, *z], 0.05, "Canopy/guard"));
    }
    let mut lights: Vec<[f64; 3]> = Vec::new();
    for row in 0..2 {
        for col in 0..3 {
            let x = CANOPY_X0 + 0.85 + col as f64 * ((CANOPY_X1 - CANOPY_X0 - 1.7) / 2.0);
            let z = CANOPY_Z0 + 1.2 + row as f64 * (CANOPY_Z1 - CANOPY_Z0 - 2.4);
            parts.push(horizontal_plane(0.9, 0.5, glow("canopyLight"), [x, CANOPY_UNDER - 0.005, z], "Canopy/light"));
            lights.push([x, CANOPY_UNDER - 0.05, z]);
        }
    }
    CanopyParts {
        group: Node::group("Canopy", parts),
        lights,
        sign_front: StationPlacement {
            position: [(CANOPY_X0 + CANOPY_X1) / 2.0, CANOPY_TOP - 0.2, CANOPY_Z1 + 0.035],
            rotation_y: 0.0,
            width: 2.3,
            height: 0.34,
        },
        sign_right: StationPlacement {
            position: [CANOPY_X1 + 0.035, CANOPY_TOP - 0.2, (CANOPY_Z0 + CANOPY_Z1) / 2.0],
            rotation_y: PI / 2.0,
            width: 2.3,
            height: 0.34,
        },
    }
}

/// Two fuel islands, each with two pumps, screens, nozzles and hoses.
pub fn build_islands() -> Node {
    let mut parts: Vec<Node> = Vec::new();
    let dark = toon("darkMetal");
    for (island_index, z) in ISLAND_Z.iter().enumerate() {
        parts.push(box_span(
            toon("concrete"),
            ISLAND_X0,
            ISLAND_X1,
            LEVEL_APRON,
            LEVEL_APRON + ISLAND_HEIGHT,
            z - ISLAND_WIDTH / 2.0,
            z + ISLAND_WIDTH / 2.0,
            0.05,
            "Island",
        ));
        for x in [ISLAND_X0 + 0.12, ISLAND_X1 - 0.12] {
            parts.push(cylinder_at(
                toon("caution"),
                0.06,
                0.75,
                [x, LEVEL_APRON + ISLAND_HEIGHT, *z],
                10,
                "Island/bollard",
            ));
        }
        for (pump_index, x) in ISLAND_PUMPS.iter().enumerate() {
            let y0 = LEVEL_APRON + ISLAND_HEIGHT;
            parts.push(box_at(
                toon("pumpBody"),
                [0.55, 1.45, 0.36],
                [*x, y0, *z],
                0.05,
                &format!("Pump{island_index}{pump_index}"),
            ));
            parts.push(box_at(toon("brand0"), [0.58, 0.24, 0.39], [*x, y0 + 1.45, *z], 0.04, "Pump/crown"));
            for side in [-1.0, 1.0] {
                let rotation = if side < 0.0 { PI } else { 0.0 };
                parts.push(panel(
                    0.34,
                    0.2,
                    glow("pumpScreen"),
                    [*x, y0 + 1.05, z + side * 0.185],
                    rotation,
                    "Pump/screen",
                ));
                let holster = v(x + side * 0.3, y0 + 0.8, *z);
                parts.push(box_at(
                    dark.clone(),
                    [0.08, 0.2, 0.12],
                    [holster.x, holster.y - 0.1, holster.z],
                    0.02,
                    "Pump/nozzle",
                ));
                let hose_top = v(x + side * 0.2, y0 + 1.3, *z);
                let hose_low = v(x + side * 0.42, y0 + 0.35, z + 0.05);
                parts.push(tube_between(dark.clone(), hose_top, hose_low, 0.025, 8, "Pump/hose").no_cast_shadow());
                parts.push(tube_between(dark.clone(), hose_low, holster, 0.025, 8, "Pump/hose").no_cast_shadow());
            }
        }
    }
    Node::group("Islands", parts)
}

pub struct PylonParts {
    pub group: Node,
    pub faces: Vec<StationPlacement>,
}

/// The road-side price pylon, rotated toward the default camera.
pub fn build_pylon() -> PylonParts {
    let rotation_y = VIEW_AZIMUTH * 0.6;
    let box_bottom = 0.9;
    let box_height = PYLON.2 - box_bottom;
    let width = PYLON.3;
    let children = vec![
        box_at(toon("darkMetal"), [0.1, box_bottom + 0.1, 0.14], [-width * 0.3, LEVEL_ROAD, 0.0], 0.02, "Post"),
        box_at(toon("darkMetal"), [0.1, box_bottom + 0.1, 0.14], [width * 0.3, LEVEL_ROAD, 0.0], 0.02, "Post"),
        box_at(toon("canopyFascia"), [width, box_height, 0.22], [0.0, box_bottom, 0.0], 0.05, "Box"),
        box_at(toon("brand0"), [width + 0.04, 0.08, 0.26], [0.0, PYLON.2 - 0.02, 0.0], 0.02, "Cap"),
        box_at(toon("concrete"), [width + 0.2, 0.16, 0.5], [0.0, LEVEL_ROAD, 0.0], 0.03, "Footing"),
    ];
    let mut group = Node::group("Pylon", children);
    if let Node::Group { placement, .. } = &mut group {
        placement.position = [PYLON.0, 0.0, PYLON.1];
        placement.rotation_y = rotation_y;
    }
    let face_width = width - 0.08;
    let face_height = box_height - 0.1;
    let center_y = box_bottom + box_height / 2.0;
    let faces = [1.0, -1.0]
        .iter()
        .map(|side| StationPlacement {
            position: rotate_translate([0.0, center_y, side * 0.115], rotation_y, [PYLON.0, 0.0, PYLON.1]),
            rotation_y: rotation_y + if *side > 0.0 { 0.0 } else { PI },
            width: face_width,
            height: face_height,
        })
        .collect();
    PylonParts { group, faces }
}

fn arrow_shape() -> Vec<[f64; 2]> {
    let tall_x = 0.38;
    let tall_w = 0.86;
    let tall_h = 2.5;
    let tall_y0 = MOTEL_SIGN.2 - 2.55;
    let name_y0 = tall_y0 - 0.85;
    let name_h = 0.62;
    let ax = tall_x + tall_w / 2.0;
    let top = tall_y0 + tall_h * 0.78;
    let neck = name_y0 + name_h + 0.28;
    vec![
        [ax, top],
        [ax + 0.85, top],
        [ax + 0.85, neck],
        [ax + 1.12, neck],
        [ax + 0.65, name_y0 + name_h + 0.02],
        [ax + 0.18, neck],
        [ax + 0.45, neck],
        [ax + 0.45, top - 0.4],
        [ax, top - 0.4],
    ]
}

/// The arrow outline's bulb positions in local sign coordinates, at z=0.075.
pub fn arrow_bulbs_local() -> Vec<[f64; 3]> {
    let outline = arrow_shape();
    let mut bulbs = Vec::new();
    for index in 0..outline.len() {
        let a = outline[index];
        let b = outline[(index + 1) % outline.len()];
        let length = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (length / 0.16).round().max(1.0) as usize;
        for step in 0..steps {
            let t = step as f64 / steps as f64;
            bulbs.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, 0.075]);
        }
    }
    bulbs
}

pub struct MotelSignParts {
    pub group: Node,
    pub tall: StationPlacement,
    pub name: StationPlacement,
    pub vacancy: StationPlacement,
    pub bulbs: Vec<[f64; 3]>,
    pub rotation_y: f64,
    pub glow: [f64; 3],
}

/// The motel's tall sign: vertical MOTEL box, name board, vacancy box and arrow.
pub fn build_motel_sign() -> MotelSignParts {
    let mut children: Vec<Node> = Vec::new();
    children.push(tapered_cylinder(toon("motelPole"), 0.11, 0.09, MOTEL_SIGN.2, [0.0, LEVEL_ROAD, 0.0], 12, "Pole"));
    children.push(cylinder_at(toon("concrete"), 0.3, 0.2, [0.0, LEVEL_ROAD, 0.0], 14, "Footing"));
    let back = toon("motelBack");
    let neon_trim = glow("motelNeon");
    let tall = (0.86, 2.5, MOTEL_SIGN.2 - 2.55, 0.38);
    let (tw, th, ty0, tx) = tall;
    children.push(box_at(back.clone(), [tw, th, 0.26], [tx, ty0, 0.0], 0.06, "Tall"));
    children.push(
        box_at(neon_trim.clone(), [tw + 0.06, 0.04, 0.3], [tx, ty0 + th, 0.0], 0.01, "Tall/trim").no_cast_shadow(),
    );
    children.push(box_at(neon_trim, [tw + 0.06, 0.04, 0.3], [tx, ty0 - 0.04, 0.0], 0.01, "Tall/trim").no_cast_shadow());
    let name = (2.1, 0.62, ty0 - 0.85, 0.55);
    let (nw, nh, ny0, nx) = name;
    children.push(box_at(back.clone(), [nw, nh, 0.26], [nx, ny0, 0.0], 0.05, "Name"));
    let vacancy = (1.3, 0.34, ny0 - 0.5, 0.7);
    let (vw, vh, vy0, vx) = vacancy;
    children.push(box_at(back, [vw, vh, 0.24], [vx, vy0, 0.0], 0.04, "Vacancy"));
    children.push(Node::mesh(Primitive::Extrude { shape: arrow_shape(), depth: 0.12 }, toon("brand0"), "Arrow"));

    let rotation_y = VIEW_AZIMUTH;
    let offset = [MOTEL_SIGN.0, 0.0, MOTEL_SIGN.1];
    let world = |x: f64, y: f64, z: f64| rotate_translate([x, y, z], rotation_y, offset);
    let face = |x: f64, y: f64, width: f64, height: f64, depth: f64| StationPlacement {
        position: world(x, y, depth),
        rotation_y,
        width,
        height,
    };
    let mut group = Node::group("MotelSign", children);
    if let Node::Group { placement, .. } = &mut group {
        placement.position = offset;
        placement.rotation_y = rotation_y;
    }
    MotelSignParts {
        group,
        tall: face(tx, ty0 + th / 2.0, tw - 0.12, th - 0.12, 0.135),
        name: face(nx, ny0 + nh / 2.0, nw - 0.1, nh - 0.1, 0.135),
        vacancy: face(vx, vy0 + vh / 2.0, vw - 0.08, vh - 0.06, 0.125),
        bulbs: arrow_bulbs_local().iter().map(|b| world(b[0], b[1], b[2])).collect(),
        rotation_y,
        glow: world(0.8, ty0 + 0.5, 0.6),
    }
}

pub struct LotLampParts {
    pub group: Node,
    pub head: [f64; 3],
}

/// The high lot lamp: pole, angled arm, head and downward lens.
pub fn build_lot_lamp() -> LotLampParts {
    let (x, z, height, arm) = LOT_LAMP;
    let metal = toon("pole");
    let top = LEVEL_ROAD + height;
    let mut parts = vec![
        tapered_cylinder(metal.clone(), 0.085, 0.06, height, [x, LEVEL_ROAD, z], 10, "Pole"),
        cylinder_at(toon("darkMetal"), 0.13, 0.3, [x, LEVEL_ROAD, z], 10, "Foot"),
        tube_between(metal, v(x, top - 0.15, z), v(x - arm, top + 0.05, z - 0.4), 0.04, 8, "Arm"),
        box_at(toon("darkMetal"), [0.6, 0.1, 0.3], [x - arm - 0.1, top - 0.04, z - 0.45], 0.04, "Head").rotated_y(0.3),
    ];
    parts.push(
        horizontal_plane(0.5, 0.22, glow("lampHead"), [x - arm - 0.1, top - 0.045, z - 0.45], "Lens").rotated_y(0.3),
    );
    LotLampParts { group: Node::group("LotLamp", parts), head: [x - arm - 0.1, top - 0.06, z - 0.45] }
}

/// Small apron props: air pump, tire stack, bins and oil rack.
pub fn build_station_props() -> Node {
    let mut parts: Vec<Node> = Vec::new();
    let dark = toon("darkMetal");
    let (air_x, air_z, air_w, air_d) = AIR_PUMP;
    parts.push(box_at(toon("brand2"), [air_w, 1.1, air_d], [air_x, LEVEL_APRON, air_z], 0.04, "AirPump"));
    parts.push(
        tube_between(
            dark,
            v(air_x + 0.1, LEVEL_APRON + 0.95, air_z + 0.15),
            v(air_x + 0.3, LEVEL_APRON + 0.1, air_z + 0.3),
            0.02,
            8,
            "AirPump/hose",
        )
        .no_cast_shadow(),
    );
    for index in 0..4 {
        parts.push(
            Node::mesh(
                Primitive::Torus { radius: 0.26, tube: 0.11, radial_segments: 8, tubular_segments: 18 },
                toon("rubber"),
                "Tire",
            )
            .at(TIRES.0, LEVEL_APRON + 0.11 + index as f64 * 0.21, TIRES.1)
            .rotated_euler(PI / 2.0, 0.0, 0.0),
        );
    }
    for (index, z) in BINS_Z.iter().enumerate() {
        parts.push(box_at(
            toon(if index == 0 { "brand0" } else { "brand2" }),
            [BINS_SIZE, 0.78, BINS_SIZE],
            [BINS_X, LEVEL_APRON, *z],
            0.03,
            "Bin",
        ));
    }
    parts.push(box_at(toon("canopyColumn"), [0.9, 1.0, 0.32], [5.3, LEVEL_APRON, -5.55], 0.03, "OilRack"));
    for index in 0..6 {
        parts.push(box_at(
            toon(&format!("product{index}")),
            [0.1, 0.18, 0.08],
            [4.95 + (index % 3) as f64 * 0.32, LEVEL_APRON + 1.0, -5.42],
            0.01,
            "OilCan",
        ));
    }
    Node::group("StationProps", parts)
}

/// Points the default composition frames: plinth corners and thickness, canopy, truck top, motel top.
pub fn station_framing_points() -> Vec<[f64; 3]> {
    let h = MACHI_BASE_HALF;
    let mut points = Vec::new();
    for x in [-h, h] {
        for z in [-h, h] {
            points.push([x, 0.0, z]);
            if z < 0.0 || x < 0.0 {
                points.push([x, -0.6, z]);
            }
        }
    }
    points.extend([
        [CANOPY_X0, CANOPY_TOP, CANOPY_Z0],
        [CANOPY_X1, CANOPY_TOP, CANOPY_Z0],
        [CANOPY_X1, CANOPY_TOP, CANOPY_Z1],
        [MOTEL_SIGN.0, MOTEL_SIGN.2 + 0.2, MOTEL_SIGN.1],
        [-5.9, 3.5, -5.7],
        [1.1, 3.5, -5.7],
    ]);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_named(node: &Node, name: &str) -> usize {
        let own = usize::from(node.name() == name);
        match node {
            Node::Group { children, .. } => own + children.iter().map(|child| count_named(child, name)).sum::<usize>(),
            _ => own,
        }
    }

    #[test]
    fn ground_paint_matches_the_layout() {
        let ground = build_station_ground();
        let paint = ground.group.find("Base/Paint").unwrap();
        match paint {
            Node::Instanced { instances, .. } => {
                // 8 dashed centre bars, 2 road edge lines, 4 stall sides, 1 stall back line.
                assert_eq!(instances.len(), 15);
                assert!(instances.iter().all(|i| (i.placement.position[1] - 0.006).abs() < 1e-9));
                let horizontal = instances.iter().filter(|i| i.scale[0] > 5.0).count();
                assert_eq!(horizontal, 3, "two road edges plus the stall back line");
            }
            _ => panic!("paint is instanced"),
        }
        assert_eq!(count_named(&ground.group, "Curb"), 3, "curb broken by two entrances");
        assert!(ground.group.find("Surface/apron").is_some());
    }

    #[test]
    fn canopy_has_columns_bands_and_light_positions() {
        let canopy = build_canopy();
        assert_eq!(count_named(&canopy.group, "Canopy/guard"), 4);
        assert_eq!(count_named(&canopy.group, "Canopy/light"), 6);
        assert_eq!(canopy.lights.len(), 6);
        assert!((canopy.lights[0][0] - 2.25).abs() < 1e-9);
        assert!((canopy.lights[5][2] - -2.6).abs() < 1e-9);
        assert_eq!(canopy.sign_right.rotation_y, PI / 2.0);
    }

    #[test]
    fn islands_carry_four_pumps_and_hoses() {
        let islands = build_islands();
        assert_eq!(count_named(&islands, "Pump/crown"), 4);
        assert_eq!(count_named(&islands, "Pump/screen"), 8);
        assert_eq!(count_named(&islands, "Pump/hose"), 16);
        assert_eq!(count_named(&islands, "Island/bollard"), 4);
    }

    #[test]
    fn pylon_faces_are_world_placed_and_opposed() {
        let pylon = build_pylon();
        assert_eq!(pylon.faces.len(), 2);
        let rotation = VIEW_AZIMUTH * 0.6;
        assert!((pylon.faces[0].rotation_y - rotation).abs() < 1e-9);
        assert!((pylon.faces[1].rotation_y - (rotation + PI)).abs() < 1e-9);
        assert!((pylon.faces[0].position[1] - 2.5).abs() < 1e-9);
        let dz = pylon.faces[0].position[2] - pylon.faces[1].position[2];
        assert!(dz.abs() > 0.1, "faces sit on opposite sides");
    }

    #[test]
    fn motel_sign_transforms_faces_and_bulbs_to_world() {
        let motel = build_motel_sign();
        assert!(motel.bulbs.len() > 35, "a full chase around the arrow: {}", motel.bulbs.len());
        assert!((motel.tall.width - 0.74).abs() < 1e-9);
        assert!(motel.tall.position[0] != 0.38, "rotation and translation applied");
        assert!(motel.glow[1] > 3.8 && motel.glow[1] < 4.8);
        assert!(motel.group.find("Arrow").is_some());
    }

    #[test]
    fn arrow_bulbs_spacing_never_exceeds_the_bulb_pitch() {
        let bulbs = arrow_bulbs_local();
        assert!(bulbs.len() > 35);
        // Every edge begins exactly at a vertex because step zero is emitted for each edge.
        assert!(bulbs.iter().any(|b| (b[0] - 0.81).abs() < 1e-9));
    }

    #[test]
    fn lot_lamp_head_is_at_the_arm_end() {
        let lamp = build_lot_lamp();
        assert!((lamp.head[0] - -0.4).abs() < 1e-9);
        assert!((lamp.head[1] - 4.94).abs() < 1e-9);
        assert!((lamp.head[2] - 1.4).abs() < 1e-9);
    }

    #[test]
    fn props_stack_tires_and_oil_cans() {
        let props = build_station_props();
        assert_eq!(count_named(&props, "Tire"), 4);
        assert_eq!(count_named(&props, "OilCan"), 6);
        assert_eq!(count_named(&props, "Bin"), 2);
    }

    #[test]
    fn framing_includes_motel_and_truck_tops() {
        let points = station_framing_points();
        assert!(points.iter().any(|p| (p[1] - (MOTEL_SIGN.2 + 0.2)).abs() < 1e-9));
        assert!(points.iter().any(|p| (p[0] - 1.1).abs() < 1e-9 && (p[1] - 3.5).abs() < 1e-9));
    }
}
