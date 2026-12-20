// Port of machi/scenes/kowloon/street.ts — the walled-city alley: the plinth and ground (one
// wet surface, an open drain along the left row's feet, a steaming manhole), the shopfronts
// (shutters, the lit cafe, stairwell doors, a half-open shutter leaking warm light, the dark
// passage deeper into the city with its fluorescent tube), the hanging sign boxes and their
// tension rods, the roof billboard rack, the dai pai dong (green tin kiosk, red-white tarp,
// a bulb, wok and soup pot, folding table and plastic stools), the utility pole (crossarms,
// transformer, street lamp), the crisscrossing wires, the vending machine, the hologram
// projector's base, and the scatter of props. Sign faces hang separately — only placements
// come back from here.

use crate::seed_hash::Rng;
use crate::styles::machi::camera::Vec3;
use crate::styles::machi::mesh_ir::{
    MaterialRef, Node, Primitive, box_at, box_span, cylinder_at, sag_wire, tube_between,
};
use crate::styles::machi::plinth::{MACHI_BASE_DEPTH, MACHI_BASE_HALF, build_plinth};

use super::blocks::Aabb;
use super::layout::{
    BLOCKS, Block, HANGING_SIGNS, HOLOGRAM, LEVEL_GROUND, POLE, POLE_HEIGHT, POLE_LAMP_ARM, POLE_LAMP_Y,
    ROOF_BILLBOARD, SCREEN, SIGN_DEPTH, STALL, STALL_BACK, STALL_CANOPY, STALL_COUNTER, STALL_TABLE, VENDING,
    left_face_at,
};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(key: &str) -> MaterialRef {
    MaterialRef::Glow(key.to_string())
}

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

/// A sign face: centre, y-rotation, width/height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignPlacement {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub width: f64,
    pub height: f64,
    pub vertical: bool,
    pub role: &'static str,
}

pub struct StreetParts {
    pub nodes: Vec<Node>,
    pub signs: Vec<SignPlacement>,
    /// The lamp head, the stall bulb, the wok mouth (steam), the manhole.
    pub lamp_head: [f64; 3],
    pub stall_bulb: [f64; 3],
    pub wok: [f64; 3],
    pub manhole: [f64; 3],
    /// Where the signs sit (the facades' ACs and cages yield to them).
    pub sign_boxes: Vec<Aabb>,
    /// The shops, vending machines and clutter at the blocks' feet (drainpipes over them
    /// stop at the first-floor slab).
    pub footing: Vec<Aabb>,
}

/// The box a hanging sign occupies (with a little margin).
pub fn hanging_sign_box(sign: &super::layout::HangingSign, margin: f64) -> Aabb {
    let a = sign.wall.min(sign.tip);
    let b = sign.wall.max(sign.tip);
    let half = SIGN_DEPTH / 2.0 + margin;
    if sign.axis == 'x' {
        Aabb {
            min: [a - margin, sign.y0 - margin, sign.at - half],
            max: [b + margin, sign.y1 + margin, sign.at + half],
        }
    } else {
        Aabb {
            min: [sign.at - half, sign.y0 - margin, a - margin],
            max: [sign.at + half, sign.y1 + margin, b + margin],
        }
    }
}

/// Where windows never go: the lyric screen (with its frame) and the roof billboard rack.
pub fn window_avoid() -> Vec<Aabb> {
    vec![
        Aabb {
            min: [SCREEN.0 - SCREEN.3 / 2.0 - 0.25, SCREEN.1 - SCREEN.4 / 2.0 - 0.25, -1.9],
            max: [SCREEN.0 + SCREEN.3 / 2.0 + 0.25, SCREEN.1 + SCREEN.4 / 2.0 + 0.1, -1.0],
        },
        Aabb {
            min: [ROOF_BILLBOARD.0 - 0.3, ROOF_BILLBOARD.3 - 0.5, ROOF_BILLBOARD.2 - 0.6],
            max: [ROOF_BILLBOARD.1 + 0.3, ROOF_BILLBOARD.4 + 0.3, ROOF_BILLBOARD.2 + 0.6],
        },
    ]
}

/// The volume in front of and above the lyric screen: no ACs or laundry poles reach in here,
/// they would block the words.
pub fn screen_front() -> Aabb {
    Aabb {
        min: [SCREEN.0 - SCREEN.3 / 2.0 - 0.4, SCREEN.1 - SCREEN.4 / 2.0 - 0.3, SCREEN.2 - 0.2],
        max: [SCREEN.0 + SCREEN.3 / 2.0 + 0.4, SCREEN.1 + SCREEN.4 / 2.0 + 1.2, SCREEN.2 + 1.6],
    }
}

/// The plinth, the alley surface, the open drain along the left row, the manhole.
fn build_ground(parts: &mut Vec<Node>) -> [f64; 3] {
    parts.push(build_plinth());
    // The alley surface itself is dynamic — the wetness shader drives it.
    let h = MACHI_BASE_HALF;
    parts.push(
        crate::styles::machi::mesh_ir::surface(toon("concrete"), -h, h, -h, h, LEVEL_GROUND, "Surface/alley").dynamic(),
    );
    // The open drain: following the left row's feet wherever the facades step; a low curb on
    // its outer edge.
    for block in BLOCKS.iter().filter(|b| b.name.starts_with('L')) {
        let z0 = block.z0.max(-1.8);
        if block.z1 <= z0 {
            continue;
        }
        parts.push(box_span(
            toon("drain"),
            block.x1,
            block.x1 + 0.22,
            0.0,
            LEVEL_GROUND + 0.004,
            z0,
            block.z1,
            0.0,
            "Drain",
        ));
        parts.push(box_span(
            toon("curb"),
            block.x1 + 0.22,
            block.x1 + 0.28,
            0.0,
            LEVEL_GROUND + 0.05,
            z0,
            block.z1,
            0.01,
            "Curb",
        ));
    }
    let manhole = [1.6, LEVEL_GROUND + 0.01, 4.1];
    parts.push(
        Node::mesh(
            Primitive::Cylinder { radius_top: 0.32, radius_bottom: 0.32, height: 0.02, segments: 20 },
            toon("darkMetal"),
            "Manhole",
        )
        .at(manhole[0], manhole[1], manhole[2])
        .no_cast_shadow(),
    );
    manhole
}

/// The shopfronts: shutters, glass, lightboxes stuck to the facades.
fn build_shopfronts(parts: &mut Vec<Node>) {
    let shutter = toon("shutter");
    let shutter_dark = toon("shutterDark");
    let frame = toon("windowFrame");
    let dark = toon("windowDark");
    let face = |name: &str| -> f64 {
        let block = BLOCKS.iter().find(|b| b.name == name).unwrap();
        if name.starts_with('L') { block.x1 } else { block.z1 }
    };
    // A roller shutter along x on the wall at z: striped slats, the roller box up top; `open`
    // is how far it has rolled up.
    let shutter_x = |parts: &mut Vec<Node>, x0: f64, x1: f64, z: f64, top: f64, open: f64| {
        parts.push(box_span(
            shutter_dark.clone(),
            x0 - 0.05,
            x1 + 0.05,
            top,
            top + 0.28,
            z,
            z + 0.2,
            0.02,
            "ShutterBox",
        ));
        let mut y = open;
        while y < top - 0.05 {
            let material = if y % 0.32 < 0.16 { shutter.clone() } else { shutter_dark.clone() };
            parts.push(box_span(material, x0, x1, y, top.min(y + 0.15), z, z + 0.04, 0.0, "Shutter"));
            y += 0.16;
        }
    };
    // The same along z on the left row's walls (at x).
    let shutter_z = |parts: &mut Vec<Node>, z0: f64, z1: f64, x: f64, top: f64, open: f64| {
        parts.push(box_span(
            shutter_dark.clone(),
            x,
            x + 0.2,
            top,
            top + 0.28,
            z0 - 0.05,
            z1 + 0.05,
            0.02,
            "ShutterBox",
        ));
        let mut y = open;
        while y < top - 0.05 {
            let material = if y % 0.32 < 0.16 { shutter.clone() } else { shutter_dark.clone() };
            parts.push(box_span(material, x, x + 0.04, y, top.min(y + 0.15), z0, z1, 0.0, "Shutter"));
            y += 0.16;
        }
    };
    // A dark doorway (with jambs) in the left row's facade.
    let door_z = |parts: &mut Vec<Node>, z0: f64, z1: f64, x: f64, top: f64| {
        parts.push(box_span(dark.clone(), x, x + 0.03, 0.0, top, z0, z1, 0.0, "Door"));
        parts.push(box_span(frame.clone(), x, x + 0.08, 0.0, top + 0.1, z0 - 0.07, z0, 0.01, "Jamb"));
        parts.push(box_span(frame.clone(), x, x + 0.08, 0.0, top + 0.1, z1, z1 + 0.07, 0.01, "Jamb"));
        parts.push(box_span(frame.clone(), x, x + 0.08, top, top + 0.12, z0 - 0.07, z1 + 0.07, 0.01, "Jamb"));
    };
    // A lit shop window in the left row's facade: the glowing interior, mullions, the kick.
    let window_z = |parts: &mut Vec<Node>, z0: f64, z1: f64, x: f64, glow_key: &str| {
        parts.push(box_span(glow(glow_key), x, x + 0.02, 0.45, 2.3, z0, z1, 0.0, "ShopGlow"));
        let count = ((z1 - z0) / 0.65).round().max(1.0) as usize;
        for index in 0..=count {
            let z = z0 + (z1 - z0) * index as f64 / count as f64;
            parts.push(box_span(frame.clone(), x, x + 0.07, 0.45, 2.3, z - 0.03, z + 0.03, 0.01, "Mullion"));
        }
        parts.push(box_span(frame.clone(), x, x + 0.08, 0.0, 0.45, z0 - 0.03, z1 + 0.03, 0.01, "Kick"));
        parts.push(box_span(frame.clone(), x, x + 0.08, 2.3, 2.42, z0 - 0.03, z1 + 0.03, 0.01, "Head"));
    };
    // B0: a shutter rolled down. B0b (recessed a little): a lit cafe — warm light, mullions,
    // the silhouettes of two booths.
    shutter_x(parts, -2.9, -1.7, face("B0"), 2.45, 0.0);
    let cafe = face("B0b");
    parts.push(box_span(glow("cafe"), -1.5, -0.42, 0.4, 2.4, cafe, cafe + 0.02, 0.0, "ShopGlow"));
    parts.push(box_span(frame.clone(), -1.56, -0.36, 0.0, 0.4, cafe, cafe + 0.08, 0.01, "Kick"));
    parts.push(box_span(frame.clone(), -1.56, -0.36, 2.4, 2.55, cafe, cafe + 0.08, 0.01, "Head"));
    for x in [-1.53, -0.96, -0.39] {
        parts.push(box_span(frame.clone(), x - 0.03, x + 0.03, 0.4, 2.4, cafe, cafe + 0.07, 0.01, "Mullion"));
    }
    parts.push(box_span(dark.clone(), -1.42, -1.04, 0.4, 0.95, cafe + 0.02, cafe + 0.035, 0.0, "Booth"));
    parts.push(box_span(dark.clone(), -0.88, -0.5, 0.4, 0.95, cafe + 0.02, cafe + 0.035, 0.0, "Booth"));
    // L1: the stairwell door and the mailboxes. L2: a lit pharmacy. L3: a shutter half open,
    // warm light leaking underneath. L4: a dark door and a little noodle shop's window. L5: a
    // dark door.
    let l1 = face("L1");
    door_z(parts, -1.55, -0.85, l1, 2.3);
    parts.push(box_span(toon("rust"), l1, l1 + 0.1, 1.1, 1.6, -0.65, -0.32, 0.01, "Mailbox"));
    window_z(parts, 0.0, 1.15, face("L2"), "pharmacy");
    let l3 = face("L3");
    parts.push(box_span(glow("shopWarm"), l3, l3 + 0.02, 0.02, 0.95, 1.45, 2.75, 0.0, "ShopGlow"));
    shutter_z(parts, 1.45, 2.75, l3, 2.5, 0.95);
    let l4 = face("L4");
    door_z(parts, 3.05, 3.7, l4, 2.3);
    window_z(parts, 3.9, 4.4, l4, "shopGlow");
    door_z(parts, 4.8, 5.5, face("L5"), 2.2);
    // B2: the dark passage deeper into the city, a fluorescent tube above the opening.
    let b2 = face("B2");
    parts.push(box_span(dark.clone(), 5.3, 5.95, 0.0, 2.4, b2, b2 + 0.03, 0.0, "Passage"));
    parts.push(box_span(frame.clone(), 5.22, 5.3, 0.0, 2.5, b2, b2 + 0.08, 0.01, "Jamb"));
    parts.push(box_span(glow("tube"), 5.35, 5.9, 2.55, 2.59, b2, b2 + 0.06, 0.01, "Tube"));
    // Wires running along the walls at the blocks' feet, and the meter boxes.
    let wire = toon("wire");
    for block in BLOCKS.iter().filter(|b| b.name.starts_with('L') && b.z1 > -1.8) {
        let mut z = block.z0 + 0.1;
        while z < block.z1 - 0.3 {
            parts.push(sag_wire(
                wire.clone(),
                v(block.x1 + 0.05, 2.8, z),
                v(block.x1 + 0.05, 2.8, (block.z1 - 0.05).min(z + 0.7)),
                0.06,
                0.018,
                "Wire",
            ));
            z += 0.7;
        }
    }
    parts.push(box_span(toon("ac"), l1, l1 + 0.12, 1.6, 2.1, -0.3, -0.18, 0.01, "Meter"));
    parts.push(box_span(toon("ac"), -2.95, -2.6, 2.55, 2.85, face("B0"), face("B0") + 0.12, 0.01, "Meter"));
}

/// The hanging sign boxes: the box itself and the tension rods; the face placements come back
/// (left row faces +z, back row faces +x).
fn build_hanging_signs(parts: &mut Vec<Node>, placements: &mut Vec<SignPlacement>) {
    let rod = toon("antenna");
    for (index, sign) in HANGING_SIGNS.iter().enumerate() {
        let bounds = hanging_sign_box(sign, 0.0);
        parts.push(box_span(
            toon("signBox"),
            bounds.min[0],
            bounds.max[0],
            bounds.min[1],
            bounds.max[1],
            bounds.min[2],
            bounds.max[2],
            0.02,
            &format!("Sign{index}"),
        ));
        let length = (sign.tip - sign.wall).abs();
        let direction = (sign.tip - sign.wall).signum();
        // The tension rod: slanting from high on the wall to the outer end's top edge.
        let along = |offset: f64, y: f64| {
            if sign.axis == 'x' {
                v(sign.wall + direction * offset, y, sign.at)
            } else {
                v(sign.at, y, sign.wall + direction * offset)
            }
        };
        parts.push(
            tube_between(
                rod.clone(),
                along(0.0, sign.y1 + 0.45),
                along(length * 0.85, sign.y1 + 0.02),
                0.015,
                8,
                "Rod",
            )
            .no_cast_shadow(),
        );
        parts.push(
            tube_between(rod.clone(), along(0.0, sign.y1 + 0.02), along(0.06, sign.y1 + 0.02), 0.03, 8, "Rod")
                .no_cast_shadow(),
        );
        let width = length - 0.08;
        let height = sign.y1 - sign.y0 - 0.08;
        let mid = (sign.wall + sign.tip) / 2.0;
        let face_off = SIGN_DEPTH / 2.0 + 0.004;
        placements.push(if sign.axis == 'x' {
            SignPlacement {
                position: [mid, (sign.y0 + sign.y1) / 2.0, sign.at + face_off],
                rotation_y: 0.0,
                width,
                height,
                vertical: sign.vertical,
                role: if sign.role_artist { "artist" } else { "shop" },
            }
        } else {
            SignPlacement {
                position: [sign.at + face_off, (sign.y0 + sign.y1) / 2.0, mid],
                rotation_y: std::f64::consts::FRAC_PI_2,
                width,
                height,
                vertical: sign.vertical,
                role: if sign.role_artist { "artist" } else { "shop" },
            }
        });
    }
}

/// The billboard rack on B1's roof, right above the lyric screen: two legs, braces, the back
/// panel.
fn build_roof_billboard(parts: &mut Vec<Node>, placements: &mut Vec<SignPlacement>) {
    let steel = toon("antenna");
    let (x0, x1, z, y0, y1) = ROOF_BILLBOARD;
    let roof = BLOCKS.iter().find(|b| b.name == "B1").unwrap().height + 0.03;
    parts.push(box_span(toon("signBox"), x0, x1, y0, y1, z - 0.1, z, 0.02, "Board"));
    for x in [x0 + 0.25, x1 - 0.25] {
        parts.push(box_span(steel.clone(), x - 0.04, x + 0.04, roof, y0 + 0.2, z - 0.14, z - 0.1, 0.0, "Leg"));
        parts.push(
            tube_between(steel.clone(), v(x, roof, z - 0.7), v(x, y0 + 0.1, z - 0.12), 0.02, 8, "Brace")
                .no_cast_shadow(),
        );
    }
    parts.push(box_span(steel.clone(), x0, x1, y0 + 0.05, y0 + 0.1, z - 0.16, z - 0.1, 0.0, "Rail"));
    placements.push(SignPlacement {
        position: [(x0 + x1) / 2.0, (y0 + y1) / 2.0, z + 0.004],
        rotation_y: 0.0,
        width: x1 - x0 - 0.06,
        height: y1 - y0 - 0.06,
        vertical: false,
        role: "billboard",
    });
}

/// The dai pai dong: the kiosk, the tarp, the bulb, the wok and soup pot, the folding table
/// and plastic stools.
fn build_stall(parts: &mut Vec<Node>, placements: &mut Vec<SignPlacement>) -> ([f64; 3], [f64; 3]) {
    let green = toon("stallGreen");
    let steel = toon("chrome");
    let (x0, x1, z0, z1) = STALL;
    let counter = STALL_COUNTER;
    let back = STALL_BACK;
    let canopy = STALL_CANOPY;
    parts.push(box_span(green.clone(), x0, x1, 0.0, counter, z0, z1, 0.03, "Kiosk"));
    parts.push(box_span(
        steel.clone(),
        x0 - 0.04,
        x1 + 0.04,
        counter,
        counter + 0.04,
        z0 - 0.04,
        z1 + 0.08,
        0.01,
        "Top",
    ));
    parts.push(box_span(green.clone(), x0, x1, counter, back, z0, z0 + 0.06, 0.01, "Back"));
    parts.push(box_span(green.clone(), x0, x0 + 0.05, counter, back, z0, z1, 0.01, "Side"));
    parts.push(box_span(green.clone(), x1 - 0.05, x1, counter, back, z0, z1, 0.01, "Side"));
    parts.push(box_span(toon("slab"), x0 + 0.1, x1 - 0.1, 1.55, 1.58, z0 + 0.06, z0 + 0.3, 0.0, "Shelf"));
    // The signboard: standing above the tarp's rear edge on two short posts.
    let board = (x0 + 0.2, x1 - 0.2, canopy + 0.12, canopy + 0.52);
    parts.push(box_span(toon("signBox"), board.0, board.1, board.2, board.3, z0 - 0.1, z0 - 0.02, 0.015, "Board"));
    for x in [board.0 + 0.15, board.1 - 0.15] {
        parts.push(box_span(steel.clone(), x - 0.02, x + 0.02, back, board.2, z0 - 0.08, z0 - 0.04, 0.0, "BoardPost"));
    }
    // The tarp: red and white stripes sloping from the back panel's top out over the front,
    // two poles propping the front edge.
    let stripes = 8;
    let width = x1 - x0 + 0.3;
    let depth = z1 - z0 + 0.9;
    let mut tarp_children = Vec::new();
    for index in 0..stripes {
        let key = if index % 2 == 1 { "tarpWhite" } else { "tarpRed" };
        tarp_children.push(
            Node::mesh(
                Primitive::RoundedBox { width: width / stripes as f64, height: 0.025, depth, radius: 0.0, segments: 1 },
                toon(key),
                "Tarp",
            )
            .at(-width / 2.0 + (index as f64 + 0.5) * (width / stripes as f64), 0.0, depth / 2.0),
        );
    }
    let tarp = Node::group("Tarp", tarp_children).at((x0 + x1) / 2.0, canopy, z0 - 0.1).rotated_euler(0.2, 0.0, 0.0);
    parts.push(tarp);
    let front = z0 - 0.1 + depth * 0.2f64.cos() - 0.06;
    let front_y = canopy - depth * 0.2f64.sin();
    for x in [x0 - 0.1, x1 + 0.1] {
        parts.push(cylinder_at(steel.clone(), 0.025, front_y, [x, 0.0, front], 6, "Pole"));
    }
    // The bulb: hanging under the tarp.
    let bulb = [(x0 + x1) / 2.0 + 0.2, front_y - 0.35, (z1 + front) / 2.0];
    parts.push(cylinder_at(toon("wire"), 0.006, 0.3, [bulb[0], bulb[1] + 0.05, bulb[2]], 4, "Cord"));
    parts.push(
        Node::mesh(Primitive::Sphere { radius: 0.07, segments: 10 }, glow("stallBulb"), "Bulb")
            .at(bulb[0], bulb[1], bulb[2])
            .no_cast_shadow(),
    );
    // The wok (a black pan on its burner) and the soup pot.
    let wok = [x0 + 0.5, counter + 0.04, (z0 + z1) / 2.0 + 0.1];
    parts.push(cylinder_at(toon("darkMetal"), 0.2, 0.08, [wok[0], wok[1], wok[2]], 12, "Burner"));
    parts.push(
        Node::mesh(
            Primitive::SphereCap {
                radius: 0.24,
                segments: 14,
                theta_start: std::f64::consts::PI * 0.62,
                theta_length: std::f64::consts::PI * 0.38,
            },
            toon("darkMetal"),
            "Wok",
        )
        .at(wok[0], wok[1] + 0.32, wok[2]),
    );
    parts.push(cylinder_at(steel.clone(), 0.2, 0.36, [x1 - 0.45, counter + 0.04, (z0 + z1) / 2.0], 14, "Pot"));
    // The folding table and four plastic stools.
    let (tx, tz) = STALL_TABLE;
    parts.push(box_at(toon("table"), [0.85, 0.04, 0.85], [tx, 0.7, tz], 0.01, "Table"));
    for [dx, dz] in [[-0.36, -0.36], [0.36, -0.36], [-0.36, 0.36], [0.36, 0.36]] {
        parts.push(box_at(steel.clone(), [0.03, 0.7, 0.03], [tx + dx, 0.0, tz + dz], 0.0, "TableLeg"));
    }
    for (index, [dx, dz]) in [[-0.68, 0.1], [0.68, -0.05], [0.05, 0.7], [-0.1, -0.68]].iter().enumerate() {
        let key = if index % 3 == 2 { "stoolBlue" } else { "plastic" };
        parts.push(
            Node::mesh(
                Primitive::Cylinder { radius_top: 0.13, radius_bottom: 0.15, height: 0.42, segments: 10 },
                toon(key),
                "Stool",
            )
            .at(tx + dx, 0.0, tz + dz),
        );
    }
    placements.push(SignPlacement {
        position: [(board.0 + board.1) / 2.0, (board.2 + board.3) / 2.0, z0 - 0.016],
        rotation_y: 0.0,
        width: board.1 - board.0 - 0.06,
        height: board.3 - board.2 - 0.06,
        vertical: false,
        role: "stall",
    });
    (bulb, [wok[0], counter + 0.45, wok[2]])
}

/// The utility pole: the shaft, two crossarms with insulators, the transformer, the street
/// lamp leaning over the alley. Returns the lamp head and the crossarm wire anchors.
fn build_pole(parts: &mut Vec<Node>) -> ([f64; 3], Vec<Vec3>) {
    let (x, z) = POLE;
    let height = POLE_HEIGHT;
    let steel = toon("antenna");
    parts.push(
        Node::mesh(
            Primitive::Cylinder { radius_top: 0.085, radius_bottom: 0.12, height, segments: 10 },
            toon("pole"),
            "Pole",
        )
        .at(x, 0.0, z),
    );
    let arms = [height - 0.35, height - 0.8];
    let mut anchors: Vec<Vec3> = Vec::new();
    for y in arms {
        parts.push(box_span(
            steel.clone(),
            x - 0.05,
            x + 0.05,
            y - 0.05,
            y + 0.05,
            z - 0.65,
            z + 0.65,
            0.0,
            "Crossarm",
        ));
        for dz in [-0.55, -0.2, 0.2, 0.55] {
            parts.push(cylinder_at(toon("ac"), 0.03, 0.09, [x, y + 0.05, z + dz], 6, "Insulator"));
            anchors.push(v(x, y + 0.12, z + dz));
        }
    }
    parts.push(cylinder_at(toon("tank"), 0.24, 0.62, [x + 0.3, height - 2.2, z], 12, "Transformer"));
    parts.push(box_span(
        steel.clone(),
        x + 0.05,
        x + 0.1,
        height - 2.0,
        height - 1.9,
        z - 0.04,
        z + 0.04,
        0.0,
        "Bracket",
    ));
    // The street lamp: the arm reaches forward (+z), the head aims down, lighting the alley
    // right of the bar door, its cone clear of the lyric screen.
    let head = [x - 0.05, POLE_LAMP_Y + 0.12, z + POLE_LAMP_ARM];
    parts.push(tube_between(
        steel.clone(),
        v(x, POLE_LAMP_Y - 0.15, z + 0.1),
        v(head[0], head[1] + 0.08, head[2] - 0.2),
        0.03,
        8,
        "LampArm",
    ));
    parts.push(box_span(
        toon("darkMetal"),
        head[0] - 0.13,
        head[0] + 0.13,
        head[1],
        head[1] + 0.1,
        head[2] - 0.26,
        head[2] + 0.26,
        0.03,
        "LampHead",
    ));
    parts.push(box_span(
        glow("lampHead"),
        head[0] - 0.09,
        head[0] + 0.09,
        head[1] - 0.02,
        head[1],
        head[2] - 0.2,
        head[2] + 0.2,
        0.0,
        "LampLens",
    ));
    ([head[0], head[1] - 0.04, head[2]], anchors)
}

/// The wires: from the crossarms to the rooftops, and a crisscrossing bunch between the left
/// row and the back row over the alley corner (never across the lyric screen).
fn build_cables(parts: &mut Vec<Node>, anchors: &[Vec3], random: &mut Rng) {
    let wire = toon("wire");
    let b1 = BLOCKS.iter().find(|b| b.name == "B1").unwrap();
    let b2 = BLOCKS.iter().find(|b| b.name == "B2").unwrap();
    let l1 = BLOCKS.iter().find(|b| b.name == "L1").unwrap();
    for (index, anchor) in anchors.iter().take(4).enumerate() {
        let to = if index < 2 {
            v(3.4 + index as f64 * 0.5, b1.height + 0.2, b1.z1 - 0.3 - index as f64 * 0.4)
        } else {
            v(b2.x0 + 0.4 + index as f64 * 0.2, b2.height + 0.15, b2.z1 - 0.2)
        };
        parts.push(sag_wire(wire.clone(), *anchor, to, 0.15 + random.next() * 0.15, 0.013, "Cable"));
    }
    for (index, anchor) in anchors.iter().skip(4).enumerate() {
        let to = v(l1.x1, l1.height - 0.25 - index as f64 * 0.12, l1.z0 + 0.4 + index as f64 * 0.25);
        parts.push(sag_wire(wire.clone(), *anchor, to, 0.3 + random.next() * 0.2, 0.013, "Cable"));
    }
    // Left row facades to back row facades: crisscrossing over the alley corner.
    for _ in 0..11 {
        let z = -1.6 + random.next() * 4.4;
        let from = v(left_face_at(z), 3.3 + random.next() * 2.8, z);
        let to_x = -2.9 + random.next() * 2.5;
        let to = v(to_x, 3.3 + random.next() * 2.7, if to_x < -1.6 { -1.8 } else { -2.05 });
        parts.push(sag_wire(wire.clone(), from, to, 0.12 + random.next() * 0.35, 0.011, "Cable"));
    }
}

/// A parked scooter: body, floorboard, seat, leg shield, headstock and bars, two wheels; the
/// head points along +x rotated by rotation_y.
fn build_scooter(color: &str, at: [f64; 3], rotation_y: f64) -> Node {
    let body = toon(color);
    let dark = toon("rubber");
    let mut parts: Vec<Node> = vec![
        box_span(body.clone(), -0.42, 0.05, 0.22, 0.55, -0.16, 0.16, 0.05, "Body"),
        box_span(body.clone(), 0.05, 0.42, 0.18, 0.26, -0.13, 0.13, 0.02, "Floor"),
        box_span(body.clone(), 0.38, 0.48, 0.2, 0.85, -0.17, 0.17, 0.04, "Shield"),
        box_span(dark.clone(), -0.4, 0.02, 0.55, 0.64, -0.13, 0.13, 0.04, "Seat"),
        box_span(toon("chrome"), 0.45, 0.5, 0.85, 0.9, -0.24, 0.24, 0.01, "Bar"),
    ];
    for x in [-0.38, 0.5] {
        parts.push(
            Node::mesh(
                Primitive::Cylinder { radius_top: 0.16, radius_bottom: 0.16, height: 0.08, segments: 14 },
                dark.clone(),
                "Wheel",
            )
            .at(x, 0.16, 0.0)
            .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0),
        );
    }
    Node::group("Scooter", parts).at(at[0], at[1], at[2]).rotated_y(rotation_y)
}

/// The vending machine (glowing face), the clutter (crates, garbage bags, gas canisters), the
/// hologram projector's base, the scooters and the cart.
fn build_props(parts: &mut Vec<Node>, random: &mut Rng) {
    let (x, z) = VENDING;
    parts.push(box_span(toon("vendingBody"), x - 0.34, x + 0.34, 0.0, 1.8, z - 0.32, z + 0.28, 0.03, "Vending"));
    parts.push(box_span(glow("vending"), x - 0.27, x + 0.27, 0.75, 1.65, z + 0.28, z + 0.3, 0.0, "Vending/face"));
    parts.push(box_span(toon("windowDark"), x - 0.24, x + 0.24, 0.18, 0.4, z + 0.28, z + 0.31, 0.01, "Vending"));
    // Crates in a stack, a few garbage bags, two gas canisters: at L3's door and L1's feet.
    let crate_mat = toon("crate");
    for [cx, cz, cy] in [[-3.45, 5.75, 0.0], [-3.45, 5.75, 0.36], [-3.0, 5.6, 0.0]] {
        parts.push(box_at(crate_mat.clone(), [0.5, 0.36, 0.42], [cx, cy, cz], 0.02, "Crate"));
    }
    for index in 0..4 {
        let bag_y_scale = 0.75 + random.next() * 0.2;
        let bx = -3.05 + random.next() * 0.25;
        let bz = -0.75 + index as f64 * 0.24 + random.next() * 0.1;
        parts.push(
            Node::mesh(Primitive::Sphere { radius: 0.22, segments: 10 }, toon("bag"), "Bag").at(bx, 0.16, bz).scaled(
                1.0,
                bag_y_scale,
                0.9,
            ),
        );
    }
    for [cx, cz] in [[-3.1, 4.25], [-3.1, 3.95]] {
        parts.push(cylinder_at(toon("gas"), 0.13, 0.62, [cx, LEVEL_GROUND, cz], 10, "Gas"));
    }
    // The hologram projector: a low iron box with a ring of glowing lens on top.
    parts.push(box_at(toon("holoBase"), [0.46, 0.24, 0.46], [HOLOGRAM.0, 0.0, HOLOGRAM.1], 0.04, "Projector"));
    parts.push(cylinder_at(glow("holoLens"), 0.13, 0.03, [HOLOGRAM.0, 0.24, HOLOGRAM.1], 14, "Projector/lens"));
    // Two scooters parked along the left row's feet; a wooden pushcart and a stack of plastic
    // crates by the stall.
    for (sx, sz, color) in [(-2.75, 4.75, "scooterA"), (-2.75, 5.35, "scooterB")] {
        parts.push(build_scooter(
            color,
            [sx, LEVEL_GROUND, sz],
            std::f64::consts::FRAC_PI_2 + (random.next() - 0.5) * 0.3,
        ));
    }
    let cart = toon("crate");
    parts.push(box_at(cart.clone(), [1.0, 0.06, 0.6], [3.25, 0.55, 3.55], 0.01, "Cart"));
    parts.push(box_at(cart.clone(), [1.0, 0.18, 0.04], [3.25, 0.61, 3.27], 0.01, "Cart"));
    parts.push(box_at(cart.clone(), [1.0, 0.18, 0.04], [3.25, 0.61, 3.83], 0.01, "Cart"));
    parts.push(tube_between(cart.clone(), v(2.75, 0.62, 3.3), v(2.35, 0.8, 3.3), 0.025, 8, "Cart"));
    parts.push(tube_between(cart.clone(), v(2.75, 0.62, 3.8), v(2.35, 0.8, 3.8), 0.025, 8, "Cart"));
    for z in [3.27, 3.83] {
        parts.push(
            Node::mesh(
                Primitive::Cylinder { radius_top: 0.22, radius_bottom: 0.22, height: 0.05, segments: 14 },
                toon("rubber"),
                "CartWheel",
            )
            .at(3.45, 0.24, z + if z < 3.5 { -0.05 } else { 0.05 })
            .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0),
        );
    }
    parts.push(box_at(cart.clone(), [0.04, 0.32, 0.04], [2.85, 0.24, 3.55], 0.0, "Cart"));
    for [cx, cz, cy] in [[5.55, 2.8, 0.0], [5.55, 2.8, 0.3], [5.15, 2.75, 0.0]] {
        parts.push(box_at(toon("crateBlue"), [0.42, 0.3, 0.32], [cx, cy, cz], 0.02, "Crate"));
    }
}


/// World-space bounding box of one node for footing purposes: the primitive's local extents
/// rotated into place. Exact for boxes; curved primitives use their radius extents (the
/// footing only gates pipe bottoms, never consumes randomness). Tubes are excluded — the
/// original skips them (the wall-hugging cables don't bother the pipes).
fn footing_aabb(node: &Node) -> Option<Aabb> {
    use crate::styles::machi::mesh_ir::{Node as N, Primitive};
    match node {
        N::Mesh { primitive, placement, scale, .. } => {
            if matches!(primitive, Primitive::Tube { .. }) {
                return None;
            }
            let (hx, hy, hz) = match primitive {
                Primitive::RoundedBox { width, height, depth, .. } => (width / 2.0, height / 2.0, depth / 2.0),
                Primitive::Cylinder { radius_top, radius_bottom, height, .. } => {
                    let r = radius_top.max(*radius_bottom);
                    (r, height / 2.0, r)
                }
                Primitive::CylinderArc { radius, height, .. } => (*radius, height / 2.0, *radius),
                Primitive::Plane { width, depth } => (width / 2.0, 0.0, depth / 2.0),
                Primitive::Panel { width, height } => (width / 2.0, height / 2.0, 0.0),
                Primitive::Sphere { radius, .. } => (*radius, *radius, *radius),
                Primitive::SphereCap { radius, .. } => (*radius, *radius, *radius),
                Primitive::Cone { radius, height, .. } => (*radius, height / 2.0, *radius),
                Primitive::Disc { radius, .. } => (*radius, *radius, 0.0),
                Primitive::Torus { radius, tube, .. } => (radius + tube, radius + tube, radius + tube),
                Primitive::Prism { shape, depth } => {
                    let mx = shape.iter().map(|p| p[0].abs()).fold(0.0, f64::max);
                    let mz = shape.iter().map(|p| p[1].abs()).fold(0.0, f64::max);
                    (mx, depth / 2.0, mz)
                }
                Primitive::Extrude { shape, depth } => {
                    let mx = shape.iter().map(|p| p[0].abs()).fold(0.0, f64::max);
                    let my = shape.iter().map(|p| p[1].abs()).fold(0.0, f64::max);
                    (mx, my, depth / 2.0)
                }
                Primitive::Tube { .. } => unreachable!(),
            };
            let (hx, hy, hz) = (hx * scale[0], hy * scale[1], hz * scale[2]);
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            for cx in [-hx, hx] {
                for cy in [-hy, hy] {
                    for cz in [-hz, hz] {
                        let mut p = [cx, cy, cz];
                        if let Some(q) = placement.quaternion {
                            p = quat_rotate(q, p);
                        } else if placement.rotation_y != 0.0 {
                            let (sn, cs) = placement.rotation_y.sin_cos();
                            p = [p[0] * cs + p[2] * sn, p[1], -p[0] * sn + p[2] * cs];
                        }
                        for k in 0..3 {
                            let w = p[k] + placement.position[k];
                            min[k] = min[k].min(w);
                            max[k] = max[k].max(w);
                        }
                    }
                }
            }
            Some(Aabb { min, max })
        }
        N::Group { children, placement, .. } => {
            if placement.position == [0.0; 3] && placement.rotation_y == 0.0 && placement.quaternion.is_none() {
                let mut out: Option<Aabb> = None;
                for child in children {
                    if let Some(b) = footing_aabb(child) {
                        out = Some(match out {
                            None => b,
                            Some(acc) => Aabb {
                                min: [acc.min[0].min(b.min[0]), acc.min[1].min(b.min[1]), acc.min[2].min(b.min[2])],
                                max: [acc.max[0].max(b.max[0]), acc.max[1].max(b.max[1]), acc.max[2].max(b.max[2])],
                            },
                        });
                    }
                }
                out
            } else {
                None
            }
        }
        N::Instanced { .. } => None,
    }
}

fn quat_rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let uvx = qy * v[2] - qz * v[1];
    let uvy = qz * v[0] - qx * v[2];
    let uvz = qx * v[1] - qy * v[0];
    let uuvx = qy * uvz - qz * uvy;
    let uuvy = qz * uvx - qx * uvz;
    let uuvz = qx * uvy - qy * uvx;
    [
        v[0] + 2.0 * (qw * uvx + uuvx),
        v[1] + 2.0 * (qw * uvy + uuvy),
        v[2] + 2.0 * (qw * uvz + uuvz),
    ]
}

/// Everything in the alley except the buildings themselves.
pub fn build_street(seed: &str) -> StreetParts {
    let mut random = Rng::from_str(&format!("kowloon:street:{seed}"));
    let mut nodes: Vec<Node> = Vec::new();
    let mut signs: Vec<SignPlacement> = Vec::new();
    let manhole = build_ground(&mut nodes);
    let shopfront_start = nodes.len();
    build_shopfronts(&mut nodes);
    let shopfront_end = nodes.len();
    build_hanging_signs(&mut nodes, &mut signs);
    build_roof_billboard(&mut nodes, &mut signs);
    let (stall_bulb, wok) = build_stall(&mut nodes, &mut signs);
    let (lamp_head, anchors) = build_pole(&mut nodes);
    build_cables(&mut nodes, &anchors, &mut random);
    let props_start = nodes.len();
    build_props(&mut nodes, &mut random);
    let props_end = nodes.len();
    // The footing: what the shopfronts and props physically occupy, like the original's
    // Box3.setFromObject over their children (minus the tube cables).
    let footing = nodes[shopfront_start..shopfront_end]
        .iter()
        .chain(nodes[props_start..props_end].iter())
        .filter_map(footing_aabb)
        .collect();
    StreetParts {
        nodes,
        signs,
        lamp_head,
        stall_bulb,
        wok,
        manhole,
        sign_boxes: HANGING_SIGNS.iter().map(|sign| hanging_sign_box(sign, 0.08)).collect(),
        footing,
    }
}

/// The points the default framing must take in: the plinth top's corners and side thickness,
/// each block's outer roof corners, the billboard's top, the pole's top.
pub fn framing_points() -> Vec<[f64; 3]> {
    let h = MACHI_BASE_HALF;
    let mut points: Vec<[f64; 3]> = Vec::new();
    for x in [-h, h] {
        for z in [-h, h] {
            points.push([x, 0.0, z]);
            if z < 0.0 || x < 0.0 {
                points.push([x, -MACHI_BASE_DEPTH, z]);
            }
        }
    }
    for block in BLOCKS {
        points.push([block.x0, block.height + 0.3, block.z0]);
        points.push([block.x1, block.height + 0.3, block.z0]);
        points.push([block.x0, block.height + 0.3, block.z1]);
    }
    points.push([ROOF_BILLBOARD.0, ROOF_BILLBOARD.4 + 0.1, ROOF_BILLBOARD.2]);
    points.push([ROOF_BILLBOARD.1, ROOF_BILLBOARD.4 + 0.1, ROOF_BILLBOARD.2]);
    points.push([POLE.0, POLE_HEIGHT + 0.1, POLE.1]);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_per_seed() {
        let a = build_street("夜の歌");
        let b = build_street("夜の歌");
        assert_eq!(a.nodes.len(), b.nodes.len());
        assert_eq!(a.signs, b.signs);
    }

    #[test]
    fn every_hanging_sign_gets_a_face_plus_two_more() {
        let parts = build_street("夜の歌");
        assert_eq!(parts.signs.len(), HANGING_SIGNS.len() + 2, "hanging signs plus billboard and stall");
        assert_eq!(parts.signs.iter().filter(|s| s.role == "artist").count(), 1);
        assert_eq!(parts.signs.iter().filter(|s| s.role == "billboard").count(), 1);
    }

    #[test]
    fn sign_boxes_cover_the_signs_with_margin() {
        let parts = build_street("夜の歌");
        assert_eq!(parts.sign_boxes.len(), HANGING_SIGNS.len());
        for (sign, bbox) in HANGING_SIGNS.iter().zip(parts.sign_boxes.iter()) {
            assert!(bbox.min[1] < sign.y0 && bbox.max[1] > sign.y1, "the box covers the sign vertically");
        }
    }

    #[test]
    fn lamp_head_hangs_over_the_alley() {
        let parts = build_street("夜の歌");
        assert!(parts.lamp_head[1] > 4.5 && parts.lamp_head[1] < 5.5, "at lamp height");
        assert!(parts.lamp_head[2] > POLE.1, "leaning into the alley");
    }

    #[test]
    fn wok_steam_rises_from_the_counter() {
        let parts = build_street("夜の歌");
        assert!((parts.wok[1] - (STALL_COUNTER + 0.45)).abs() < 1e-9, "steam from just above the wok");
    }

    #[test]
    fn framing_covers_roofs_and_pole() {
        let points = framing_points();
        let highest = points.iter().map(|p| p[1]).fold(0.0f64, f64::max);
        assert!(highest >= 7.3 + 0.2, "the tallest roof is in frame: {highest}");
        assert!(points.iter().any(|p| (p[0] - POLE.0).abs() < 0.01), "the pole too");
    }

    #[test]
    fn window_avoid_covers_screen_and_billboard() {
        let avoid = window_avoid();
        assert_eq!(avoid.len(), 2);
        let screen = &avoid[0];
        assert!(screen.min[0] < SCREEN.0 && screen.max[0] > SCREEN.0);
        assert!(screen.min[1] < SCREEN.1 && screen.max[1] > SCREEN.1 - SCREEN.4 / 2.0);
    }
}
