// Port of machi/scenes/konbini/store.ts — the "Store" group: floor slab, solid walls (outer
// plus lining), the floor-to-ceiling glazing on the front and right, the parting automatic
// door (two animated panels), roof and parapet, the fascia band (lightbox base + tri-colour
// stripes), downspout, and the rooftop triangular ad tower with its neon rims. Sign faces are
// only positioned here — the sign module hangs textures on them. Scene art colours (wall,
// interiorWall, frame…) resolve through the palette keys like the original.

use super::super::camera::Vec3;
use super::layout::{LEVEL_FLOOR, LEVEL_LOT, board, door, fascia, store};
use crate::styles::machi::mesh_ir::{
    Instance, MaterialRef, Node, Placement, Primitive, box_at, box_span, cylinder_at, tube_between, rounded_box_primitive
};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(role: &str) -> MaterialRef {
    MaterialRef::Glow(role.to_string())
}

/// What an animation driver needs about a door panel: where it sits closed and which way it slides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorPanelInfo {
    pub closed_x: f64,
    pub direction: i32,
}

/// A positioned sign face for the sign module to hang text on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SignFace {
    pub position: [f64; 3],
    pub rotation_y: f64,
    pub width: f64,
    pub height: f64,
}

/// Everything the rest of the scene needs from the store build.
pub struct StoreParts {
    pub group: Node,
    pub door_panels: Vec<DoorPanelInfo>,
    pub board_faces: Vec<SignFace>,
    pub fascia_faces: Vec<SignFace>,
    /// The tower lid: centre, footprint polygon (shape coords), top surface height.
    pub board_lid: ([f64; 3], Vec<[f64; 2]>, f64),
}

const X0: f64 = store::X0;
const X1: f64 = store::X1;
const Z0: f64 = store::Z0;
const Z1: f64 = store::Z1;
const WALL: f64 = store::WALL;

/// Floor slab and the solid walls — one outer layer, one lining (the glass shows the lining).
fn build_shell() -> Node {
    let outer = toon("wall");
    let lining = toon("interiorWall");
    let floor = toon("interiorFloor");
    let frame = toon("frame");
    let h = store::WALL_HEIGHT;
    let parts = vec![
        box_span(floor.clone(), X0, X1, LEVEL_LOT - 0.02, LEVEL_FLOOR, Z0, Z1, 0.01, "Floor"),
        box_span(outer.clone(), X0, X1, LEVEL_FLOOR, h, Z0, Z0 + WALL, 0.03, "Wall/back"),
        box_span(outer.clone(), X0, X0 + WALL, LEVEL_FLOOR, h, Z0, Z1, 0.03, "Wall/left"),
        box_span(outer.clone(), X1 - WALL, X1, LEVEL_FLOOR, h, Z0, store::RIGHT_GLASS_END, 0.03, "Wall/rightSolid"),
        box_span(outer.clone(), X0, store::FRONT_PILLAR_END, LEVEL_FLOOR, h, Z1 - WALL, Z1, 0.03, "Wall/frontPillar"),
        box_span(outer.clone(), X0, X1, store::GLASS_TOP, h, Z1 - WALL, Z1, 0.03, "Wall/frontTransom"),
        box_span(
            outer.clone(),
            X1 - WALL,
            X1,
            store::GLASS_TOP,
            h,
            store::RIGHT_GLASS_END,
            Z1,
            0.03,
            "Wall/rightTransom",
        ),
        box_span(
            lining.clone(),
            X0 + WALL,
            X1 - WALL,
            LEVEL_FLOOR,
            h - 0.05,
            Z0 + WALL,
            Z0 + WALL + 0.02,
            0.005,
            "Lining/back",
        ),
        box_span(
            lining.clone(),
            X0 + WALL,
            X0 + WALL + 0.02,
            LEVEL_FLOOR,
            h - 0.05,
            Z0 + WALL,
            Z1 - WALL,
            0.005,
            "Lining/left",
        ),
        box_span(
            lining.clone(),
            X1 - WALL - 0.02,
            X1 - WALL,
            LEVEL_FLOOR,
            h - 0.05,
            Z0 + WALL,
            store::RIGHT_GLASS_END,
            0.005,
            "Lining/right",
        ),
        box_span(frame.clone(), X1 - 0.12, X1, LEVEL_FLOOR, store::GLASS_TOP, Z1 - 0.12, Z1, 0.015, "CornerPost"),
        box_span(
            frame.clone(),
            store::FRONT_PILLAR_END,
            X1,
            LEVEL_FLOOR,
            store::GLASS_BOTTOM,
            Z1 - 0.1,
            Z1,
            0.01,
            "Kick/front",
        ),
        box_span(
            frame.clone(),
            X1 - 0.1,
            X1,
            LEVEL_FLOOR,
            store::GLASS_BOTTOM,
            store::RIGHT_GLASS_END,
            Z1,
            0.01,
            "Kick/right",
        ),
        box_span(
            frame.clone(),
            store::FRONT_PILLAR_END,
            X1,
            store::GLASS_TOP - 0.05,
            store::GLASS_TOP + 0.02,
            Z1 - 0.1,
            Z1,
            0.01,
            "Head/front",
        ),
        box_span(
            frame.clone(),
            X1 - 0.1,
            X1,
            store::GLASS_TOP - 0.05,
            store::GLASS_TOP + 0.02,
            store::RIGHT_GLASS_END,
            Z1,
            0.01,
            "Head/right",
        ),
    ];
    Node::group("Store/Shell", parts)
}

/// The floor-to-ceiling glass: front panes flanking the door, the right-side front span,
/// mullions about every 1.25m, plus the reflection-only window glow stand-ins.
fn build_glazing() -> Node {
    let glass = MaterialRef::Glass;
    let frame = toon("frame");
    let bottom = store::GLASS_BOTTOM;
    let top = store::GLASS_TOP - 0.05;
    let height = top - bottom;
    let mut parts: Vec<Node> = Vec::new();
    let pane = |width: f64, x: f64, z: f64, rotation_y: f64, name: &str| {
        Node::mesh(Primitive::Panel { width, height }, glass.clone(), name)
            .at(x, bottom + height / 2.0, z)
            .rotated_y(rotation_y)
            .no_shadows()
    };
    let front_spans: [[f64; 2]; 2] = [[store::FRONT_PILLAR_END, door::X0 - 0.08], [door::X1 + 0.08, X1 - 0.12]];
    for (index, [a, b]) in front_spans.iter().enumerate() {
        parts.push(pane(b - a, (a + b) / 2.0, Z1 - 0.05, 0.0, &format!("Glass/front{index}")));
        let count = ((b - a) / 1.25).round().max(1.0) as usize;
        for i in 0..=count {
            let x = a + (b - a) * i as f64 / count as f64;
            parts.push(box_span(frame.clone(), x - 0.03, x + 0.03, bottom, top, Z1 - 0.09, Z1 - 0.01, 0.01, "Mullion"));
        }
    }
    // Reflection-only window glow: the lit interior's stand-in so reflections needn't render
    // the whole inside. (Layer filtering is a GPU-side concern; the node carries the role.)
    let window_glow = glow("warmWindow");
    let stand_in = |width: f64, x: f64, z: f64, rotation_y: f64, parts: &mut Vec<Node>| {
        parts.push(
            Node::mesh(Primitive::Panel { width, height: height * 0.92 }, window_glow.clone(), "ReflectionWindow")
                .at(x, bottom + height * 0.5, z)
                .rotated_y(rotation_y)
                .no_shadows(),
        );
    };
    stand_in(X1 - store::FRONT_PILLAR_END - 0.2, (store::FRONT_PILLAR_END + X1) / 2.0, Z1 - 0.2, 0.0, &mut parts);
    stand_in(
        Z1 - store::RIGHT_GLASS_END - 0.2,
        X1 - 0.2,
        (Z1 + store::RIGHT_GLASS_END) / 2.0,
        std::f64::consts::FRAC_PI_2,
        &mut parts,
    );
    let right_span = [store::RIGHT_GLASS_END, Z1 - 0.12];
    parts.push(pane(
        right_span[1] - right_span[0],
        X1 - 0.05,
        (right_span[0] + right_span[1]) / 2.0,
        std::f64::consts::FRAC_PI_2,
        "Glass/right",
    ));
    let right_count = ((right_span[1] - right_span[0]) / 1.25).round().max(1.0) as usize;
    for i in 0..=right_count {
        let z = right_span[0] + (right_span[1] - right_span[0]) * i as f64 / right_count as f64;
        parts.push(box_span(frame.clone(), X1 - 0.09, X1 - 0.01, bottom, top, z - 0.03, z + 0.03, 0.01, "Mullion"));
    }
    Node::group("Store/Glazing", parts)
}

/// The parting automatic door: frame, sensor, two framed glass panels as animated groups.
fn build_door() -> (Node, Vec<DoorPanelInfo>) {
    let frame = toon("frame");
    let dark_metal = toon("darkMetal");
    let glass = MaterialRef::Glass;
    let panel_height = door::HEIGHT - LEVEL_FLOOR - 0.02;
    let mid = (door::X0 + door::X1) / 2.0;
    let z = Z1 + 0.035;
    let mut parts: Vec<Node> = vec![
        box_span(
            frame.clone(),
            door::X0 - 0.08,
            door::X0,
            LEVEL_FLOOR,
            store::GLASS_TOP,
            Z1 - 0.1,
            Z1 + 0.08,
            0.01,
            "Jamb/left",
        ),
        box_span(
            frame.clone(),
            door::X1,
            door::X1 + 0.08,
            LEVEL_FLOOR,
            store::GLASS_TOP,
            Z1 - 0.1,
            Z1 + 0.08,
            0.01,
            "Jamb/right",
        ),
        box_span(
            frame.clone(),
            door::X0 - 0.9,
            door::X1 + 0.9,
            door::HEIGHT,
            door::HEIGHT + 0.16,
            Z1 - 0.02,
            Z1 + 0.1,
            0.015,
            "Header",
        ),
        box_span(
            dark_metal.clone(),
            mid - 0.18,
            mid + 0.18,
            door::HEIGHT - 0.07,
            door::HEIGHT,
            Z1 + 0.04,
            Z1 + 0.11,
            0.012,
            "Sensor",
        ),
        box_span(
            toon("rubber"),
            door::X0 - 0.1,
            door::X1 + 0.1,
            LEVEL_LOT,
            LEVEL_LOT + 0.012,
            Z1 + 0.12,
            Z1 + 0.85,
            0.006,
            "Mat/out",
        ),
        box_span(
            toon("rubber"),
            door::X0,
            door::X1,
            LEVEL_FLOOR,
            LEVEL_FLOOR + 0.01,
            Z1 - 0.9,
            Z1 - 0.12,
            0.006,
            "Mat/in",
        ),
    ];
    // Fixed transom glass above the door.
    parts.push(
        Node::mesh(
            Primitive::Panel { width: door::X1 - door::X0, height: store::GLASS_TOP - door::HEIGHT - 0.16 },
            glass.clone(),
            "Glass/transom",
        )
        .at(mid, (door::HEIGHT + 0.16 + store::GLASS_TOP) / 2.0, Z1 - 0.05)
        .no_shadows(),
    );

    let mut panels: Vec<DoorPanelInfo> = Vec::new();
    for direction in [-1i32, 1i32] {
        let w = door::PANEL_WIDTH;
        let panel_glass =
            Node::mesh(Primitive::Panel { width: w - 0.1, height: panel_height - 0.14 }, glass.clone(), "Glass")
                .at(0.0, panel_height / 2.0 + 0.02, 0.0)
                .no_shadows();
        let rails = vec![
            box_span(frame.clone(), -w / 2.0, -w / 2.0 + 0.05, 0.0, panel_height, -0.025, 0.025, 0.01, "Stile"),
            box_span(frame.clone(), w / 2.0 - 0.05, w / 2.0, 0.0, panel_height, -0.025, 0.025, 0.01, "Stile"),
            box_span(frame.clone(), -w / 2.0, w / 2.0, 0.0, 0.09, -0.025, 0.025, 0.01, "Rail"),
            box_span(frame.clone(), -w / 2.0, w / 2.0, panel_height - 0.05, panel_height, -0.025, 0.025, 0.01, "Rail"),
            box_span(dark_metal.clone(), -0.02, 0.02, 0.9, 1.25, 0.025, 0.045, 0.008, "Pull"),
        ];
        let mut children = rails;
        children.push(panel_glass);
        let mut panel = Node::group(if direction < 0 { "Door/left" } else { "Door/right" }, children);
        if let Node::Group { placement, .. } = &mut panel {
            let closed_x = mid + direction as f64 * (w / 2.0 - 0.02);
            placement.position = [closed_x, LEVEL_FLOOR + 0.01, z];
            panels.push(DoorPanelInfo { closed_x, direction });
        }
        parts.push(panel);
    }
    (Node::group("Store/Door", parts), panels)
}

/// Roof slab, parapet, downspout with its elbow.
fn build_roof() -> Node {
    let roof = toon("roof");
    let trim = toon("trim");
    let o = store::OVERHANG;
    let top = store::ROOF_TOP;
    let p = store::PARAPET_TOP;
    let t = 0.1;
    let mut parts = vec![
        box_span(roof, X0 - o, X1 + o, store::WALL_HEIGHT, top, Z0 - o, Z1 + o, 0.025, "Slab"),
        box_span(trim.clone(), X0 - o, X1 + o, top, p, Z0 - o, Z0 - o + t, 0.02, "Parapet/back"),
        box_span(trim.clone(), X0 - o, X1 + o, top, p, Z1 + o - t, Z1 + o, 0.02, "Parapet/front"),
        box_span(trim.clone(), X0 - o, X0 - o + t, top, p, Z0 - o, Z1 + o, 0.02, "Parapet/left"),
        box_span(trim.clone(), X1 + o - t, X1 + o, top, p, Z0 - o, Z1 + o, 0.02, "Parapet/right"),
    ];
    // Downspout: front-left corner, parapet to ground, elbowed outward at the bottom.
    let pipe = toon("metal");
    let px = X0 - 0.06;
    let pz = Z1 - 0.12;
    parts.push(cylinder_at(pipe.clone(), 0.045, top - LEVEL_LOT - 0.2, [px, LEVEL_LOT + 0.2, pz], 10, "Downspout"));
    parts.push(tube_between(
        pipe.clone(),
        Vec3 { x: px, y: LEVEL_LOT + 0.22, z: pz },
        Vec3 { x: px - 0.05, y: LEVEL_LOT + 0.06, z: pz + 0.2 },
        0.045,
        8,
        "Downspout/elbow",
    ));
    parts.push(tube_between(
        pipe.clone(),
        Vec3 { x: px, y: top - 0.02, z: pz },
        Vec3 { x: px + 0.18, y: top - 0.02, z: pz + 0.2 },
        0.04,
        8,
        "Downspout/head",
    ));
    Node::group("Store/Roof", parts)
}

/// The fascia band: lightbox base panels on front and right, the tri-colour stripes along the
/// top and bottom edges. The text itself is hung by the sign module onto the returned faces.
fn build_fascia() -> (Node, Vec<SignFace>) {
    let base = toon("signBase");
    let d = fascia::DEPTH;
    let mut parts = vec![
        box_span(base.clone(), X0 - 0.02, X1 + d, fascia::Y0, fascia::Y1, Z1, Z1 + d, 0.03, "Board/front"),
        box_span(base.clone(), X1, X1 + d, fascia::Y0, fascia::Y1, Z0 + 0.4, Z1 + d - 0.01, 0.03, "Board/right"),
    ];
    let stripes: [(&str, f64, f64); 3] = [
        ("brand0", fascia::Y1 - 0.07, fascia::Y1 - 0.01),
        ("brand2", fascia::Y0 + 0.1, fascia::Y0 + 0.15),
        ("brand0", fascia::Y0 + 0.03, fascia::Y0 + 0.08),
    ];
    for (index, (role, y0, y1)) in stripes.iter().enumerate() {
        let material = toon(role);
        parts.push(box_span(
            material.clone(),
            X0 - 0.01,
            X1 + d + 0.01,
            *y0,
            *y1,
            Z1 + d - 0.02,
            Z1 + d + 0.008,
            0.006,
            &format!("Stripe/front{index}"),
        ));
        parts.push(box_span(
            material.clone(),
            X1 + d - 0.02,
            X1 + d + 0.008,
            *y0,
            *y1,
            Z0 + 0.41,
            Z1 + d,
            0.006,
            &format!("Stripe/right{index}"),
        ));
    }
    let text_height = (fascia::Y1 - 0.08) - (fascia::Y0 + 0.16);
    let text_y = (fascia::Y1 - 0.08 + fascia::Y0 + 0.16) / 2.0;
    let faces = vec![
        SignFace {
            position: [(X0 + X1) / 2.0, text_y, Z1 + d + 0.006],
            rotation_y: 0.0,
            width: X1 - X0 - 0.2,
            height: text_height,
        },
        SignFace {
            position: [X1 + d + 0.006, text_y, (Z0 + 0.4 + Z1) / 2.0],
            rotation_y: std::f64::consts::FRAC_PI_2,
            width: Z1 - Z0 - 0.6,
            height: text_height,
        },
    ];
    (Node::group("Store/Fascia", parts), faces)
}

/// The rooftop triangular ad tower: three screen cabinets at ±120°, top and bottom beams, a
/// neon rim along each top edge (the tower reads as a lit sign, not a dark rooftop), the
/// triangular lid, posts and diagonal braces.
fn build_board_tower() -> (Node, Vec<SignFace>, ([f64; 3], Vec<[f64; 2]>, f64)) {
    let steel = toon("darkMetal");
    let trim = toon("trim");
    let w = board::FACE_WIDTH;
    let h = board::FACE_HEIGHT;
    let inradius = w / (2.0 * 3.0f64.sqrt());
    let circumradius = w / 3.0f64.sqrt();
    let center = Vec3 { x: board::CX, y: 0.0, z: board::CZ };
    let mut parts: Vec<Node> = Vec::new();
    let mut faces: Vec<SignFace> = Vec::new();
    let mut vertices: Vec<Vec3> = Vec::new();
    for k in 0..3 {
        let a = board::AZIMUTH + (k as f64) * 2.0 * std::f64::consts::PI / 3.0;
        let normal = Vec3 { x: a.sin(), y: 0.0, z: a.cos() };
        let position = center.add(normal.scale(inradius + 0.012));
        faces.push(SignFace {
            position: [position.x, board::Y0 + h / 2.0, position.z],
            rotation_y: a,
            width: w,
            height: h,
        });
        let va = a + std::f64::consts::PI / 3.0;
        vertices.push(center.add(Vec3 { x: va.sin() * circumradius, y: 0.0, z: va.cos() * circumradius }));
    }
    for k in 0..3 {
        let a = board::AZIMUTH + (k as f64) * 2.0 * std::f64::consts::PI / 3.0;
        let normal = Vec3 { x: a.sin(), y: 0.0, z: a.cos() };
        let panel_center = center.add(normal.scale(inradius - 0.07));
        parts.push(
            Node::mesh(
                rounded_box_primitive(w + 0.06, h + 0.16, 0.14, 0.03, 2 ),
                steel.clone(),
                &format!("Panel{k}"),
            )
            .at(panel_center.x, board::Y0 + h / 2.0, panel_center.z)
            .rotated_y(a),
        );
        for (y, beam_name) in [(board::Y0 + h + 0.1, "TopBeam"), (board::Y0 - 0.1, "BottomBeam")] {
            let beam_center = center.add(normal.scale(inradius - 0.04));
            parts.push(
                Node::mesh(
                    rounded_box_primitive(w + 0.14, 0.09, 0.2, 0.02, 2 ),
                    trim.clone(),
                    beam_name,
                )
                .at(beam_center.x, y, beam_center.z)
                .rotated_y(a),
            );
        }
        let rim_center = center.add(normal.scale(inradius + 0.075));
        parts.push(
            Node::mesh(
                rounded_box_primitive(w + 0.1, 0.04, 0.04, 0.012, 2 ),
                glow("neonRim"),
                "NeonRim",
            )
            .at(rim_center.x, board::Y0 + h + 0.1, rim_center.z)
            .rotated_y(a)
            .no_shadows(),
        );
    }
    // The lid: a thin triangular plate over the cabinets — from above a flat cap, not a hollow.
    let shape: Vec<[f64; 2]> = vertices
        .iter()
        .map(|vertex| {
            let local = vertex.sub(center).scale(1.01);
            [local.x, -local.z]
        })
        .collect();
    let footprint: Vec<[f64; 2]> = vertices
        .iter()
        .map(|vertex| {
            let local = vertex.sub(center).scale(1.01);
            [local.x, local.z]
        })
        .collect();
    parts.push(Node::mesh(Primitive::Prism { shape: footprint, depth: 0.06 }, toon("metal"), "Lid").at(
        center.x,
        board::Y0 + h + 0.08 + 0.03,
        center.z,
    ));
    // Posts at the vertices roof-to-lid, with diagonal braces and their foot pads.
    for (index, vertex) in vertices.iter().enumerate() {
        let inward = center.sub(*vertex);
        let inward = Vec3 { x: inward.x, y: 0.0, z: inward.z }.normalized();
        let foot = vertex.add(inward.scale(0.18));
        parts.push(cylinder_at(
            steel.clone(),
            0.06,
            board::Y0 + h + 0.1 - store::ROOF_TOP,
            [foot.x, store::ROOF_TOP, foot.z],
            8,
            &format!("Post{index}"),
        ));
        let brace = foot.add(inward.scale(0.9));
        parts.push(tube_between(
            steel.clone(),
            Vec3 { x: brace.x, y: store::ROOF_TOP, z: brace.z },
            Vec3 { x: foot.x, y: board::Y0 - 0.1, z: foot.z },
            0.03,
            8,
            "Brace",
        ));
        parts.push(box_span(
            trim.clone(),
            brace.x - 0.14,
            brace.x + 0.14,
            store::ROOF_TOP,
            store::ROOF_TOP + 0.06,
            brace.z - 0.14,
            brace.z + 0.14,
            0.01,
            "BracePad",
        ));
    }
    let lid_top = board::Y0 + h + 0.08 + 0.06 + 0.015;
    (Node::group("Store/BoardTower", parts), faces, ([center.x, 0.0, center.z], shape, lid_top))
}

/// The whole store: shell, glazing, animated door, roof, fascia, ad tower. `interior` slots
/// inside the glass (shelves, counter — the interior module's build).
pub fn build_store(interior: Node) -> StoreParts {
    let (door_group, door_panels) = build_door();
    let (fascia_group, fascia_faces) = build_fascia();
    let (tower_group, board_faces, board_lid) = build_board_tower();
    let group = Node::group(
        "Store",
        vec![build_shell(), build_glazing(), door_group, build_roof(), fascia_group, tower_group, interior],
    );
    StoreParts { group, door_panels, board_faces, fascia_faces, board_lid }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> StoreParts {
        build_store(Node::group("Store/Interior", vec![]))
    }

    #[test]
    fn store_has_all_sections() {
        let parts = store();
        for section in [
            "Store/Shell",
            "Store/Glazing",
            "Store/Door",
            "Store/Roof",
            "Store/Fascia",
            "Store/BoardTower",
            "Store/Interior",
        ] {
            assert!(parts.group.find(section).is_some(), "missing {section}");
        }
    }

    #[test]
    fn door_panels_are_dynamic_and_mirrored() {
        let parts = store();
        assert_eq!(parts.door_panels.len(), 2);
        let left = parts.door_panels.iter().find(|p| p.direction < 0).unwrap();
        let right = parts.door_panels.iter().find(|p| p.direction > 0).unwrap();
        assert!(left.closed_x < right.closed_x, "left closes left of right");
        // Both panels exist in the tree under their animation names.
        assert!(parts.group.find("Door/left").is_some());
        assert!(parts.group.find("Door/right").is_some());
    }

    #[test]
    fn board_tower_has_three_faces_at_120_degrees() {
        let parts = store();
        assert_eq!(parts.board_faces.len(), 3);
        let angles: Vec<f64> = parts.board_faces.iter().map(|f| f.rotation_y).collect();
        let spread = (angles[1] - angles[0]).abs();
        assert!((spread - std::f64::consts::TAU / 3.0).abs() < 1e-9, "faces 120° apart");
        // The neon rim exists on each face.
        assert_eq!(count_named(&parts.group, "NeonRim"), 3);
    }

    fn count_named(node: &Node, name: &str) -> usize {
        let mut count = if node.name() == name { 1 } else { 0 };
        if let Node::Group { children, .. } = node {
            count += children.iter().map(|c| count_named(c, name)).sum::<usize>();
        }
        count
    }

    #[test]
    fn fascia_faces_span_the_text_band() {
        let parts = store();
        assert_eq!(parts.fascia_faces.len(), 2);
        let front = parts.fascia_faces[0];
        assert!(front.width > 5.0, "the front fascia spans the store width");
        assert!(front.height < fascia::Y1 - fascia::Y0, "text fits inside the band");
    }

    #[test]
    fn glass_never_casts_shadows() {
        let parts = store();
        fn check(node: &Node, failures: &mut usize) {
            if let Node::Mesh { material: MaterialRef::Glass, cast_shadow, .. } = node {
                if *cast_shadow {
                    *failures += 1;
                }
            }
            if let Node::Group { children, .. } = node {
                for child in children {
                    check(child, failures);
                }
            }
        }
        let mut failures = 0;
        check(&parts.group, &mut failures);
        assert_eq!(failures, 0, "glass is shadowless");
    }
}
