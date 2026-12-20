// Port of machi/scenes/konbini/props.ts — the street furniture "Props" group: two vending
// machines (lit display window with sample cans), air-conditioner units (roof pair, wall pair
// — fans spin), the street lamp, the utility pole with its sagging wires, the pylon lightbox,
// curve mirror, stop sign, trash bins, the A-frame sign. Per-song pieces (mamachari bicycles,
// umbrellas) live in "SongProps" — swapped wholesale when the song changes, everything else stays.

use super::super::camera::{DEG, Vec3};
use super::layout::{BASE_HALF, LEVEL_LOT, props::*, store};
use super::seed::KonbiniVariation;
use crate::styles::machi::mesh_ir::{
    Instance, MaterialRef, Node, Placement, Primitive, box_at, box_span, cylinder_at, quat_from_euler, sag_wire,
    tube_between, rounded_box_primitive
};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(role: &str) -> MaterialRef {
    MaterialRef::Glow(role.to_string())
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

fn quat_multiply(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (bx, by, bz, bw) = (b[0], b[1], b[2], b[3]);
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn rotated_y_then_x(mut node: Node, y: f64, x: f64) -> Node {
    let qy = quat_from_euler(0.0, y, 0.0);
    let qx = quat_from_euler(x, 0.0, 0.0);
    let quaternion = quat_multiply(qy, qx);
    match &mut node {
        Node::Mesh { placement, .. } | Node::Group { placement, .. } => placement.quaternion = Some(quaternion),
        Node::Instanced { .. } => {}
    }
    node
}

/// A positioned sign face for the sign module (position, facing, size).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PropFace {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub width: f64,
    pub height: f64,
    pub lean: f64,
}

/// Everything the rest of the scene needs from the props build.
pub struct PropsParts {
    pub group: Node,
    /// The spinning fan node names (animation looks them up).
    pub fans: Vec<String>,
    /// Sign faces: pylon, A-frame, vending panels.
    pub pylon_faces: Vec<PropFace>,
    pub a_frame_faces: Vec<PropFace>,
    pub vending_panels: Vec<PropFace>,
    /// The street lamp head in world coordinates (light placement).
    pub street_lamp_head: [f64; 3],
}

/// A vending machine: body, the lit display window up top (with sample cans inside), the
/// button strip, coin panel, dispenser. Faces +z locally, bottom-centre at the origin.
fn build_vending_machine(name: &str, cans: &mut Vec<(f64, f64, f64, u8)>) -> Node {
    let (w, d, h) = VENDING_SIZE;
    let mut parts = vec![
        box_at(toon("vendingBody"), [w, h, d], [0.0, 0.0, 0.0], 0.05, "Body"),
        box_at(toon("darkMetal"), [w + 0.04, 0.08, d + 0.04], [0.0, 0.0, 0.0], 0.02, "Plinth"),
        box_at(toon("vendingAccent"), [w - 0.08, 0.06, 0.02], [0.0, h - 0.12, d / 2.0], 0.01, "TopStripe"),
        box_at(toon("darkMetal"), [w - 0.3, 0.2, 0.04], [-0.08, 0.16, d / 2.0 - 0.01], 0.02, "Dispenser"),
        box_at(toon("metal"), [0.18, 0.42, 0.03], [w / 2.0 - 0.17, 0.62, d / 2.0], 0.02, "CoinPanel"),
    ];
    let window_height = 0.86;
    parts.push(
        Node::mesh(Primitive::Panel { width: w - 0.12, height: window_height }, glow("vendingGlow"), "Display")
            .at(0.0, h - 0.2 - window_height / 2.0, d / 2.0 - 0.05)
            .no_shadows(),
    );
    // Buttons: two rows of little red lamps.
    let buttons: Vec<Instance> = (0..16)
        .map(|index| {
            let row = index / 8;
            Instance {
                placement: Placement {
                    position: [
                        -w / 2.0 + 0.1 + (index % 8) as f64 * ((w - 0.2) / 7.0),
                        h - 0.2 - if row == 0 { 0.42 } else { window_height + 0.05 },
                        d / 2.0 - 0.02,
                    ],
                    rotation_y: 0.0,
                    quaternion: None,
                },
                scale: [1.0; 3],
                color: None,
                product_color: None,
            }
        })
        .collect();
    parts.push(Node::Instanced {
        primitive: rounded_box_primitive(0.05, 0.022, 0.02, 0.006, 2 ),
        material: glow("redLamp"),
        instances: buttons,
        name: "Buttons".to_string(),
        cast_shadow: false,
        receive_shadow: false,
    });
    // Sample cans in the window: two rows of eight.
    for row in 0..2 {
        for column in 0..8 {
            cans.push((
                -w / 2.0 + 0.1 + column as f64 * ((w - 0.2) / 7.0),
                h - 0.2 - window_height + 0.08 + row as f64 * 0.44,
                d / 2.0 - 0.12,
                ((column + row * 3) % 8) as u8,
            ));
        }
    }
    Node::group(name, parts)
}

/// The mamachari: low-step frame, basket, carrier, chain guard. Locally the head is +x.
fn build_bicycle(name: &str) -> Node {
    let frame = toon("bike");
    let metal = toon("metal");
    let rubber = toon("rubber");
    let wheel_radius = 0.33;
    let mut parts: Vec<Node> = Vec::new();
    let mut wheel = |x: f64, parts: &mut Vec<Node>| {
        let wy = wheel_radius + 0.03;
        parts.push(
            Node::mesh(
                Primitive::Torus { radius: wheel_radius, tube: 0.028, radial_segments: 6, tubular_segments: 28 },
                rubber.clone(),
                "Tire",
            )
            .at(x, wy, 0.0),
        );
        parts.push(
            Node::mesh(
                Primitive::Torus { radius: wheel_radius - 0.03, tube: 0.01, radial_segments: 4, tubular_segments: 24 },
                metal.clone(),
                "Rim",
            )
            .at(x, wy, 0.0),
        );
        parts.push(
            Node::mesh(
                Primitive::Cylinder { radius_top: 0.03, radius_bottom: 0.03, height: 0.09, segments: 8 },
                metal.clone(),
                "Hub",
            )
            .at(x, wy, 0.0)
            .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0),
        );
        for index in 0..6 {
            let angle = index as f64 * std::f64::consts::PI / 6.0;
            let a = v(x + angle.cos() * (wheel_radius - 0.03), wy + angle.sin() * (wheel_radius - 0.03), 0.0);
            let b = v(x - angle.cos() * (wheel_radius - 0.03), wy - angle.sin() * (wheel_radius - 0.03), 0.0);
            parts.push(tube_between(metal.clone(), a, b, 0.004, 3, "Spoke").no_cast_shadow());
        }
    };
    let rear_x = -0.55;
    let front_x = 0.58;
    wheel(rear_x, &mut parts);
    wheel(front_x, &mut parts);
    let axle_y = wheel_radius + 0.03;
    let bottom_bracket = v(-0.05, 0.3, 0.0);
    let seat_top = v(-0.25, 0.86, 0.0);
    let head_top = v(0.42, 0.95, 0.0);
    let head_low = v(0.48, 0.66, 0.0);
    // The low-step women's frame: the down tube bends way low.
    parts.extend([
        tube_between(frame.clone(), bottom_bracket, seat_top, 0.022, 8, "SeatTube"),
        tube_between(frame.clone(), bottom_bracket, head_low, 0.026, 8, "DownTube"),
        tube_between(frame.clone(), head_low, head_top, 0.024, 8, "HeadTube"),
        tube_between(frame.clone(), bottom_bracket, v(rear_x, axle_y, 0.05), 0.014, 8, "ChainStay"),
        tube_between(frame.clone(), v(-0.22, 0.78, 0.0), v(rear_x, axle_y, 0.05), 0.014, 8, "SeatStay"),
        tube_between(metal.clone(), head_low, v(front_x, axle_y, 0.0), 0.016, 8, "Fork"),
    ]);
    parts.push(box_at(rubber.clone(), [0.24, 0.06, 0.13], [seat_top.x - 0.02, seat_top.y, 0.0], 0.025, "Saddle"));
    parts.push(tube_between(
        metal.clone(),
        v(head_top.x - 0.12, head_top.y + 0.08, -0.26),
        v(head_top.x - 0.12, head_top.y + 0.08, 0.26),
        0.014,
        8,
        "Handlebar",
    ));
    parts.push(tube_between(metal.clone(), head_top, v(head_top.x - 0.1, head_top.y + 0.08, 0.0), 0.016, 8, "Stem"));
    parts.push(box_at(frame.clone(), [0.42, 0.09, 0.025], [-0.28, 0.28, 0.07], 0.02, "ChainGuard"));
    parts.push(box_at(metal.clone(), [0.38, 0.02, 0.2], [rear_x - 0.02, axle_y + 0.36, 0.0], 0.006, "Carrier"));
    parts.push(box_at(metal.clone(), [0.32, 0.22, 0.3], [front_x + 0.04, 0.82, 0.0], 0.02, "Basket"));
    // Kickstand: one slanted strut by the rear wheel.
    parts.push(tube_between(
        metal.clone(),
        v(rear_x + 0.1, axle_y - 0.05, 0.04),
        v(rear_x + 0.25, 0.01, 0.14),
        0.01,
        8,
        "Kickstand",
    ));
    // Leaning on the stand: the sideways tilt composes with the parking yaw at placement
    // time (both are components of one euler rotation — see build_song_props).
    Node::group(name, parts)
}

/// An air-conditioner outdoor unit: body, circular grille, the spinning fan blades, coolant pipe.
fn build_ac_unit(name: &str, fans: &mut Vec<String>) -> Node {
    let body = toon("acUnit");
    let dark = toon("darkMetal");
    let mut parts = vec![
        box_at(body, [0.82, 0.62, 0.3], [0.0, 0.04, 0.0], 0.04, "Body"),
        box_at(dark.clone(), [0.86, 0.04, 0.34], [0.0, 0.0, 0.0], 0.01, "Feet"),
    ];
    parts.push(
        Node::mesh(
            Primitive::Cylinder { radius_top: 0.22, radius_bottom: 0.22, height: 0.02, segments: 20 },
            dark.clone(),
            "Grille",
        )
        .at(-0.12, 0.36, 0.15)
        .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0),
    );
    let blades: Vec<Node> = (0..3)
        .map(|index| {
            let angle = index as f64 * 2.0 * std::f64::consts::PI / 3.0;
            Node::mesh(
                rounded_box_primitive(0.18, 0.07, 0.01, 0.004, 1 ),
                toon("metal"),
                "Blade",
            )
            .at(angle.cos() * 0.09, angle.sin() * 0.09, 0.0)
            .rotated_euler(0.0, 0.0, angle)
            .no_cast_shadow()
        })
        .collect();
    let fan_name = format!("{name}/Fan");
    parts.push(Node::group(&fan_name, blades).at(-0.12, 0.36, 0.165));
    fans.push(fan_name);
    parts.push(box_at(dark, [0.04, 0.3, 0.04], [0.32, 0.1, -0.14], 0.01, "Pipe"));
    Node::group(name, parts)
}

/// The street lamp: tapered pole, reaching arm, head with a glowing lens on its underside.
fn build_street_lamp() -> (Node, [f64; 3]) {
    let (x, z, height, arm) = STREET_LAMP;
    let metal = toon("metal");
    let mut parts = vec![
        {
            let mut pole = cylinder_at(metal.clone(), 0.085, height, [0.0, LEVEL_LOT, 0.0], 10, "Pole");
            if let Node::Mesh { primitive, .. } = &mut pole {
                *primitive = Primitive::Cylinder { radius_top: 0.055, radius_bottom: 0.085, height, segments: 10 };
            }
            pole
        },
        cylinder_at(toon("darkMetal"), 0.12, 0.3, [0.0, LEVEL_LOT, 0.0], 10, "Foot"),
        tube_between(
            metal.clone(),
            v(0.0, LEVEL_LOT + height - 0.15, 0.0),
            v(-arm * 0.55, LEVEL_LOT + height + 0.12, 0.0),
            0.04,
            8,
            "Arm",
        ),
        tube_between(
            metal.clone(),
            v(-arm * 0.55, LEVEL_LOT + height + 0.12, 0.0),
            v(-arm, LEVEL_LOT + height + 0.08, 0.0),
            0.04,
            8,
            "Arm",
        ),
        box_at(toon("darkMetal"), [0.56, 0.1, 0.24], [-arm - 0.12, LEVEL_LOT + height, 0.0], 0.04, "Head"),
    ];
    parts.push(
        Node::mesh(Primitive::Panel { width: 0.46, height: 0.16 }, glow("lampHead"), "Lens")
            .at(-arm - 0.12, LEVEL_LOT + height - 0.003, 0.0)
            .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0)
            .no_shadows(),
    );
    let lamp = Node::group("StreetLamp", parts).at(x, 0.0, z);
    (lamp, [x - arm - 0.12, LEVEL_LOT + height - 0.02, z])
}

/// The utility pole: concrete pole, two crossarm levels with insulators, the transformer, the
/// yellow-black guard sleeve; wires run off the plinth edges and one drops to the store corner.
fn build_utility_pole() -> Node {
    let (x, z, height) = UTILITY_POLE;
    let top = LEVEL_LOT + height;
    let mut parts = vec![
        {
            let mut pole = cylinder_at(toon("pole"), 0.15, height, [x, LEVEL_LOT, z], 14, "Pole");
            if let Node::Mesh { primitive, .. } = &mut pole {
                *primitive = Primitive::Cylinder { radius_top: 0.11, radius_bottom: 0.15, height, segments: 14 };
            }
            pole
        },
        cylinder_at(toon("caution"), 0.165, 1.6, [x, LEVEL_LOT, z], 14, "Guard"),
        cylinder_at(toon("acUnit"), 0.2, 0.62, [x + 0.32, top - 2.2, z], 12, "Transformer"),
        tube_between(toon("darkMetal"), v(x, top - 1.9, z), v(x + 0.32, top - 1.9, z), 0.03, 8, "TransformerBracket"),
    ];
    let mut insulators: Vec<Vec3> = Vec::new();
    for (level, y) in [top - 0.7, top - 0.25].iter().enumerate() {
        let span = if level == 0 { 0.9 } else { 1.2 };
        parts.push(box_span(
            toon("darkMetal"),
            x - span / 2.0,
            x + span / 2.0,
            y - 0.05,
            y + 0.05,
            z - 0.06,
            z + 0.06,
            0.015,
            "Crossarm",
        ));
        for offset in [-span / 2.0 + 0.08, 0.0, span / 2.0 - 0.08] {
            if offset == 0.0 && level == 1 {
                continue;
            }
            insulators.push(v(x + offset, y + 0.05, z));
        }
    }
    let wire = toon("wire");
    let mut wire_ends: Vec<Vec3> = Vec::new();
    for point in &insulators {
        let mut insulator = cylinder_at(toon("white"), 0.04, 0.1, [point.x, point.y, point.z], 8, "Insulator");
        if let Node::Mesh { primitive, .. } = &mut insulator {
            *primitive = Primitive::Cylinder { radius_top: 0.025, radius_bottom: 0.04, height: 0.1, segments: 8 };
        }
        parts.push(insulator);
        wire_ends.push(v(point.x, point.y + 0.09, point.z));
    }
    // Wires: backward off the plinth's left edge, forward across the front road to the far edge.
    for (index, end) in wire_ends.iter().enumerate() {
        let spread = (index as f64 - 2.0) * 0.03;
        parts.push(sag_wire(
            wire.clone(),
            *end,
            v(end.x + spread, end.y - 0.3, -BASE_HALF),
            0.55 + index as f64 * 0.04,
            0.012,
            "Wire/back",
        ));
        parts.push(sag_wire(
            wire.clone(),
            *end,
            v(end.x + spread, end.y - 0.2, BASE_HALF),
            0.35 + index as f64 * 0.03,
            0.012,
            "Wire/front",
        ));
    }
    parts.push(sag_wire(
        wire.clone(),
        v(x + 0.1, top - 2.6, z),
        v(store::X0 + 0.1, store::PARAPET_TOP - 0.1, store::Z1 - 0.1),
        0.35,
        0.01,
        "Wire/store",
    ));
    // The address plate on the pole.
    parts.push(box_at(toon("brand2"), [0.03, 0.42, 0.14], [x + 0.15, LEVEL_LOT + 1.9, z], 0.01, "AddressPlate"));
    Node::group("UtilityPole", parts)
}

/// The pylon lightbox: two posts carrying a double-faced lit box.
fn build_pylon() -> (Node, Vec<PropFace>) {
    let (x, z, height) = PYLON;
    let (bw, bh, bd) = (1.35, 1.25, 0.32);
    let rotation_y = 45.0 * DEG;
    let parts = vec![
        box_at(toon("darkMetal"), [0.12, height - bh, 0.12], [-0.42, LEVEL_LOT, 0.0], 0.02, "Post"),
        box_at(toon("darkMetal"), [0.12, height - bh, 0.12], [0.42, LEVEL_LOT, 0.0], 0.02, "Post"),
        box_at(toon("signBase"), [bw, bh, bd], [0.0, LEVEL_LOT + height - bh, 0.0], 0.05, "Box"),
        box_at(toon("brand0"), [bw + 0.04, 0.1, bd + 0.04], [0.0, LEVEL_LOT + height - 0.04, 0.0], 0.03, "Cap"),
        box_at(toon("brand2"), [bw + 0.02, 0.07, bd + 0.02], [0.0, LEVEL_LOT + height - bh, 0.0], 0.02, "Base"),
        box_at(toon("concrete"), [1.0, 0.18, 0.4], [0.0, LEVEL_LOT, 0.0], 0.03, "Footing"),
    ];
    let pylon = Node::group("Pylon", parts).at(x, 0.0, z).rotated_y(rotation_y);
    let center = v(x, LEVEL_LOT + height - bh / 2.0 - 0.02, z);
    let normal = v(rotation_y.sin(), 0.0, rotation_y.cos());
    let faces = [0.0, std::f64::consts::PI]
        .iter()
        .map(|turn| {
            let side = if *turn == 0.0 { 1.0 } else { -1.0 };
            let pos = center.add(normal.scale(side * (bd / 2.0 + 0.006)));
            PropFace {
                position: [pos.x, pos.y, pos.z],
                rotation_y: rotation_y + turn,
                width: bw - 0.12,
                height: bh - 0.22,
                lean: 0.0,
            }
        })
        .collect();
    (pylon, faces)
}

/// The curve mirror at the intersection: orange pole, round mirror.
fn build_curve_mirror() -> Node {
    let (x, z, height) = CURVE_MIRROR;
    let pole = toon("mirrorPole");
    let mut parts = vec![
        cylinder_at(pole.clone(), 0.035, height, [0.0, LEVEL_LOT, 0.0], 8, "Pole"),
        tube_between(
            pole.clone(),
            v(0.0, LEVEL_LOT + height - 0.1, 0.0),
            v(0.2, LEVEL_LOT + height - 0.1, -0.14),
            0.025,
            8,
            "Bracket",
        ),
    ];
    parts.push(rotated_y_then_x(
        Node::mesh(
            Primitive::Torus { radius: 0.3, tube: 0.035, radial_segments: 6, tubular_segments: 24 },
            pole.clone(),
            "Rim",
        )
        .at(0.26, LEVEL_LOT + height - 0.1, -0.18),
        125.0 * DEG,
        -12.0 * DEG,
    ));
    parts.push(
        rotated_y_then_x(
            Node::mesh(Primitive::Disc { radius: 0.29, segments: 24 }, toon("metal"), "Mirror").at(
                0.26,
                LEVEL_LOT + height - 0.1,
                -0.18,
            ),
            125.0 * DEG,
            -12.0 * DEG,
        )
        .no_cast_shadow(),
    );
    Node::group("CurveMirror", parts).at(x, 0.0, z)
}

/// The stop sign: inverted red triangle with a white rim.
fn build_stop_sign() -> Node {
    let (x, z, height) = STOP_SIGN;
    let r = 0.36;
    let mut shape: Vec<[f64; 2]> = Vec::new();
    for index in 0..3 {
        let angle = -std::f64::consts::FRAC_PI_2 + index as f64 * 2.0 * std::f64::consts::PI / 3.0;
        shape.push([angle.cos() * r, angle.sin() * r]);
    }
    let face_shape: Vec<[f64; 2]> = shape.iter().map(|[x, y]| [x * 0.86, y * 0.86]).collect();
    let parts = vec![
        cylinder_at(toon("metal"), 0.03, height, [0.0, LEVEL_LOT, 0.0], 8, "Pole"),
        Node::mesh(Primitive::Extrude { shape: shape.clone(), depth: 0.02 }, toon("white"), "Rim").at(
            0.0,
            LEVEL_LOT + height - 0.15,
            0.03,
        ),
        Node::mesh(Primitive::Extrude { shape: face_shape, depth: 0.005 }, toon("stopRed"), "Face").at(
            0.0,
            LEVEL_LOT + height - 0.15 - 0.012,
            0.08,
        ),
    ];
    Node::group("StopSign", parts).at(x, 0.0, z).rotated_y(60.0 * DEG)
}

/// Sorted trash bins in front of the store: three, lids in brand colours.
fn build_trash() -> Node {
    let (x, z) = TRASH;
    let lids = ["brand0", "brand2", "trim"];
    let mut parts: Vec<Node> = Vec::new();
    for (index, lid) in lids.iter().enumerate() {
        let offset = (index as f64 - 1.0) * 0.37;
        parts.push(box_at(toon("acUnit"), [0.34, 0.82, 0.36], [offset, LEVEL_LOT, 0.0], 0.03, "Bin"));
        parts.push(box_at(toon(lid), [0.36, 0.08, 0.38], [offset, LEVEL_LOT + 0.82, 0.0], 0.03, "Lid"));
    }
    Node::group("TrashBins", parts).at(x, 0.0, z)
}

/// The umbrella stand (furled umbrellas) and the one open umbrella drying on the ground.
fn build_umbrellas(variation: &KonbiniVariation) -> Vec<Node> {
    let (x, z) = UMBRELLA_STAND;
    let umbrella = toon("umbrella");
    let mut parts = vec![box_at(toon("metal"), [0.36, 0.5, 0.22], [0.0, LEVEL_LOT, 0.0], 0.02, "Stand")];
    if variation.umbrella_in_stand {
        for (index, offset) in [-0.09, 0.04, 0.11].iter().enumerate() {
            let material = if index == 1 { toon("trim") } else { umbrella.clone() };
            parts.push(
                Node::mesh(
                    Primitive::Cone { radius: 0.05, height: 0.72, segments: 8, open: false },
                    material,
                    "Closed",
                )
                .at(*offset, LEVEL_LOT + 0.4, (index as f64 - 1.0) * 0.04)
                .rotated_euler(std::f64::consts::PI, 0.0, (index as f64 - 1.0) * 0.12),
            );
        }
    }
    let stand = Node::group("UmbrellaStand", parts).at(x, 0.0, z);
    let mut result = vec![stand];
    if variation.open_umbrella {
        let canopy = Node::mesh(
            Primitive::Cone { radius: 0.48, height: 0.28, segments: 8, open: true },
            umbrella.clone(),
            "Canopy",
        )
        .at(0.0, 0.0, 0.0);
        let shaft = tube_between(toon("darkMetal"), v(0.0, 0.14, 0.0), v(0.0, -0.45, 0.0), 0.01, 8, "Shaft");
        result.push(
            Node::group("OpenUmbrella", vec![canopy, shaft])
                .at(x - 0.75, LEVEL_LOT + 0.32, z + 0.55)
                .rotated_euler(0.9, 0.6, 0.4),
        );
    }
    result
}

/// The A-frame sign at the door: two leaning panels, the front face carries the theme name.
fn build_a_frame() -> (Node, Vec<PropFace>) {
    let (x, z) = A_FRAME;
    let lean = 12.0 * DEG;
    let (bw, bh) = (0.56, 0.82);
    let rotation_y = 30.0 * DEG;
    let mut parts: Vec<Node> = Vec::new();
    for side in [1.0f64, -1.0] {
        parts.push(
            Node::mesh(
                rounded_box_primitive(bw, bh, 0.03, 0.012, 2 ),
                toon("darkMetal"),
                "Panel",
            )
            .at(0.0, LEVEL_LOT + lean.cos() * bh / 2.0, side * lean.sin() * bh / 2.0)
            .rotated_euler(side * -lean, 0.0, 0.0),
        );
    }
    let frame = Node::group("AFrame", parts).at(x, 0.0, z).rotated_y(rotation_y);
    let normal = v(rotation_y.sin(), 0.0, rotation_y.cos());
    let face_center = v(x, LEVEL_LOT + lean.cos() * bh / 2.0, z).add(normal.scale(lean.sin() * bh / 2.0 + 0.02));
    (
        frame,
        vec![PropFace {
            position: [face_center.x, face_center.y, face_center.z],
            rotation_y,
            width: bw - 0.06,
            height: bh - 0.08,
            lean,
        }],
    )
}

/// The per-song props: one or two bicycles (slot and count vary), the umbrellas. The whole
/// group rebuilds on a song change; the rest of the props stay.
pub fn build_song_props(variation: &KonbiniVariation) -> Node {
    let mut parts: Vec<Node> = Vec::new();
    let first_slot = BIKE_SLOTS[variation.bike_slot as usize];
    parts.push(build_bicycle("Bicycle0").at(first_slot.0, LEVEL_LOT, first_slot.1).rotated_euler(
        -4.0 * DEG,
        std::f64::consts::PI + variation.bike_yaw,
        0.0,
    ));
    if variation.second_bike {
        let other_slot = BIKE_SLOTS[if variation.bike_slot == 0 { 1 } else { 0 }];
        parts.push(build_bicycle("Bicycle1").at(other_slot.0, LEVEL_LOT, other_slot.1 + 0.05).rotated_euler(
            -4.0 * DEG,
            std::f64::consts::PI - variation.bike_yaw * 0.7,
            0.0,
        ));
    }
    parts.extend(build_umbrellas(variation));
    Node::group("SongProps", parts)
}

/// The static props: everything but the per-song pieces.
pub fn build_props() -> PropsParts {
    let mut fans: Vec<String> = Vec::new();
    let mut cans: Vec<(f64, f64, f64, u8)> = Vec::new();
    let mut vending_panels: Vec<PropFace> = Vec::new();
    let machines: Vec<Node> = VENDING_Z
        .iter()
        .enumerate()
        .map(|(index, z)| {
            let mut local_cans: Vec<(f64, f64, f64, u8)> = Vec::new();
            let machine = build_vending_machine(&format!("Vending{index}"), &mut local_cans);
            let mx = VENDING_X + VENDING_SIZE.1 / 2.0 + 0.02;
            // Local (x, z) rotated 90° about y into the world.
            for can in &local_cans {
                cans.push((mx + can.2, LEVEL_LOT + can.1, z - can.0, can.3));
            }
            vending_panels.push(PropFace {
                position: [mx + VENDING_SIZE.1 / 2.0 + 0.004, LEVEL_LOT + VENDING_SIZE.2 - 0.2 - 0.43, *z],
                rotation_y: std::f64::consts::FRAC_PI_2,
                width: VENDING_SIZE.0 - 0.12,
                height: 0.86,
                lean: 0.0,
            });
            machine.at(mx, LEVEL_LOT, *z).rotated_y(std::f64::consts::FRAC_PI_2)
        })
        .collect();
    // Sample cans: one instanced batch across both machines.
    let can_batch = Node::Instanced {
        primitive: Primitive::Cylinder { radius_top: 0.5, radius_bottom: 0.5, height: 1.0, segments: 8 },
        material: MaterialRef::Product,
        instances: cans
            .iter()
            .map(|can| Instance {
                placement: Placement { position: [can.0, can.1 + 0.07, can.2], rotation_y: 0.0, quaternion: None },
                scale: [0.07, 0.14, 0.07],
                color: None,
                product_color: Some((can.3, 1.1)),
            })
            .collect(),
        name: "SampleCans".to_string(),
        cast_shadow: false,
        receive_shadow: false,
    };

    let mut ac_units: Vec<Node> = Vec::new();
    for (index, at) in ROOF_AC.iter().enumerate() {
        ac_units.push(
            build_ac_unit(&format!("RoofAc{index}"), &mut fans)
                .at(at.0, store::ROOF_TOP, at.1)
                .rotated_y(if index == 0 { 0.0 } else { std::f64::consts::FRAC_PI_2 }),
        );
    }
    for (index, z) in GROUND_AC_Z.iter().enumerate() {
        ac_units.push(
            build_ac_unit(&format!("GroundAc{index}"), &mut fans)
                .at(GROUND_AC_X, LEVEL_LOT, *z)
                .rotated_y(-std::f64::consts::FRAC_PI_2),
        );
    }

    let (lamp, head) = build_street_lamp();
    let (pylon, pylon_faces) = build_pylon();
    let (a_frame, a_frame_faces) = build_a_frame();
    let mut children: Vec<Node> = machines;
    children.push(can_batch);
    children.extend(ac_units);
    children.extend([
        lamp,
        build_utility_pole(),
        pylon,
        build_curve_mirror(),
        build_stop_sign(),
        build_trash(),
        a_frame,
    ]);
    PropsParts {
        group: Node::group("Props", children),
        fans,
        pylon_faces,
        a_frame_faces,
        vending_panels,
        street_lamp_head: head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::machi::konbini::seed::resolve_variation;

    #[test]
    fn props_have_all_furniture() {
        let parts = build_props();
        for piece in [
            "Vending0",
            "Vending1",
            "SampleCans",
            "RoofAc0",
            "RoofAc1",
            "GroundAc0",
            "GroundAc1",
            "StreetLamp",
            "UtilityPole",
            "Pylon",
            "CurveMirror",
            "StopSign",
            "TrashBins",
            "AFrame",
        ] {
            assert!(parts.group.find(piece).is_some(), "missing {piece}");
        }
    }

    #[test]
    fn ac_fans_are_registered_for_animation() {
        let parts = build_props();
        assert_eq!(parts.fans.len(), 4, "two roof units, two ground units");
        assert!(parts.fans.iter().all(|f| f.ends_with("/Fan")));
    }

    #[test]
    fn sample_cans_fill_both_machines() {
        let parts = build_props();
        match parts.group.find("SampleCans") {
            Some(Node::Instanced { instances, .. }) => {
                assert_eq!(instances.len(), 32, "two machines × two rows × eight cans");
                assert!(instances.iter().all(|i| i.product_color.is_some()));
            }
            _ => panic!("cans instanced"),
        }
    }

    #[test]
    fn wires_sag_between_pole_and_edges() {
        let parts = build_props();
        fn count_tubes(node: &Node) -> usize {
            let mut count = match node {
                Node::Mesh { primitive: Primitive::Tube { .. }, .. } => 1,
                _ => 0,
            };
            if let Node::Group { children, .. } = node {
                count += children.iter().map(count_tubes).sum::<usize>();
            }
            count
        }
        let pole = parts.group.find("UtilityPole").unwrap();
        assert!(count_tubes(pole) >= 10, "wires plus insulator runs: {}", count_tubes(pole));
    }

    #[test]
    fn song_props_vary_with_the_seed() {
        let a = resolve_variation("1");
        let b = resolve_variation("4");
        let props_a = build_song_props(&a);
        assert!(props_a.find("Bicycle0").is_some(), "always at least one bike");
        let count_bikes = |node: &Node| {
            let mut count = 0;
            for name in ["Bicycle0", "Bicycle1"] {
                if node.find(name).is_some() {
                    count += 1;
                }
            }
            count
        };
        // Across seeds, sometimes one bike, sometimes two.
        let counts: std::collections::HashSet<usize> =
            (0..12).map(|s| count_bikes(&build_song_props(&resolve_variation(&s.to_string())))).collect();
        assert!(counts.contains(&1) && counts.contains(&2), "seed varies the parking: {counts:?}");
        let _ = b;
    }

    #[test]
    fn bicycle_has_spokes_and_basket() {
        let variation = resolve_variation("0");
        let props = build_song_props(&variation);
        let bike = props.find("Bicycle0").unwrap();
        assert!(bike.mesh_count() > 25, "a real bicycle part count: {}", bike.mesh_count());
    }
}
