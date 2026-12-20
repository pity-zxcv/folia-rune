// Port of machi/scenes/station/vehicles.ts — parked cars, taxis, the kei truck and the ad
// truck as mesh IR. Vehicles are built in local coordinates (nose +z, except the ad truck
// whose nose is +x); the scene places and rotates the returned groups.

use std::f64::consts::PI;

use crate::styles::machi::camera::Vec3;
use crate::styles::machi::mesh_ir::{MaterialRef, Node, Primitive, box_at, box_span, cylinder_at, tube_between};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParkedCarKind {
    Sedan,
    Taxi,
    Kei,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParkedCarParts {
    pub group: Node,
    /// Taxi roof LED face in the car's local coordinates (facing +z).
    pub andon: Option<StationAndon>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StationAndon {
    pub position: [f64; 3],
    pub width: f64,
    pub height: f64,
}

pub const WHEEL_RADIUS: f64 = 0.27;

fn wheel(x: f64, z: f64, radius: f64, width: f64, axis_z: bool) -> Node {
    let rotation = if axis_z { (PI / 2.0, 0.0, 0.0) } else { (0.0, 0.0, PI / 2.0) };
    Node::mesh(
        Primitive::Cylinder { radius_top: radius, radius_bottom: radius, height: width, segments: 14 },
        toon("rubber"),
        "Wheel",
    )
    .at(x, radius, z)
    .rotated_euler(rotation.0, rotation.1, rotation.2)
}

fn glow_box(role: &str, size: [f64; 3], at: [f64; 3], radius: f64, name: &str) -> Node {
    box_at(glow(role), size, at, radius, name).no_cast_shadow()
}

fn shadow(width: f64, depth: f64, position: [f64; 3], name: &str) -> Node {
    Node::mesh(Primitive::Plane { width, depth }, MaterialRef::Shadow, name)
        .at(position[0], position[1], position[2])
        .no_shadows()
}

/// A parked sedan/taxi/kei truck. `body_key` is the palette key resolving the paint colour.
pub fn build_parked_car(kind: ParkedCarKind, body_key: &str, name: &str, hazard: bool) -> ParkedCarParts {
    let hazard_role = if hazard { "hazard" } else { "hazardIdle" };
    let length = if kind == ParkedCarKind::Kei { 3.0 } else { CAR_LENGTH };
    let width = if kind == ParkedCarKind::Kei { 1.36 } else { CAR_WIDTH };
    let half = length / 2.0;
    let body = toon(body_key);
    let glass = toon("carGlass");
    let dark = toon("darkMetal");
    let mut parts: Vec<Node> = Vec::new();
    let mut andon = None;

    if kind == ParkedCarKind::Kei {
        parts.push(box_span(body.clone(), -width / 2.0, width / 2.0, 0.3, 0.72, -half, half, 0.06, "Kei/chassis"));
        parts.push(box_span(
            body.clone(),
            -width / 2.0 + 0.02,
            width / 2.0 - 0.02,
            0.72,
            1.42,
            half - 1.05,
            half,
            0.1,
            "Kei/cab",
        ));
        parts.push(box_span(
            glass.clone(),
            -width / 2.0 + 0.06,
            width / 2.0 - 0.06,
            0.95,
            1.36,
            half - 0.06,
            half + 0.005,
            0.03,
            "Kei/windshield",
        ));
        parts.push(box_span(
            glass.clone(),
            -width / 2.0 - 0.005,
            width / 2.0 + 0.005,
            0.98,
            1.34,
            half - 0.95,
            half - 0.2,
            0.02,
            "Kei/sideWindow",
        ));
        let bed_back = -half + 0.04;
        let bed_front = half - 1.12;
        for side in [-1.0, 1.0] {
            parts.push(box_span(
                body.clone(),
                side * width / 2.0 - 0.03,
                side * width / 2.0 + 0.03,
                0.72,
                1.0,
                bed_back,
                bed_front,
                0.01,
                "Kei/sideGate",
            ));
        }
        parts.push(box_span(
            body.clone(),
            -width / 2.0,
            width / 2.0,
            0.72,
            1.0,
            bed_back - 0.03,
            bed_back + 0.03,
            0.01,
            "Kei/tailGate",
        ));
        parts.push(box_span(
            dark.clone(),
            -width / 2.0 + 0.06,
            width / 2.0 - 0.06,
            1.42,
            1.48,
            bed_front - 0.02,
            bed_front + 0.04,
            0.01,
            "Kei/guard",
        ));
    } else {
        parts.push(box_span(body.clone(), -width / 2.0, width / 2.0, 0.25, 0.8, -half, half, 0.14, "Car/body"));
        parts.push(box_span(
            glass.clone(),
            -width / 2.0 + 0.07,
            width / 2.0 - 0.07,
            0.78,
            1.3,
            -half * 0.62,
            half * 0.42,
            0.12,
            "Car/cabin",
        ));
        parts.push(box_span(
            body.clone(),
            -width / 2.0 + 0.08,
            width / 2.0 - 0.08,
            1.27,
            1.35,
            -half * 0.55,
            half * 0.32,
            0.04,
            "Car/roof",
        ));
        parts.push(box_span(
            dark.clone(),
            -width / 2.0 - 0.004,
            width / 2.0 + 0.004,
            0.52,
            0.54,
            -half + 0.3,
            half - 0.3,
            0.005,
            "Car/beltline",
        ));
        if kind == ParkedCarKind::Taxi {
            let andon_y = 1.35;
            parts.push(box_span(dark.clone(), -0.5, 0.5, andon_y, andon_y + 0.05, -0.2, 0.12, 0.01, "Taxi/andonBase"));
            parts.push(box_span(
                toon("taxiTrim"),
                -0.6,
                0.6,
                andon_y + 0.05,
                andon_y + 0.43,
                -0.18,
                0.1,
                0.04,
                "Taxi/andon",
            ));
            andon = Some(StationAndon { position: [0.0, andon_y + 0.24, 0.106], width: 1.08, height: 0.32 });
            parts.push(
                Node::mesh(Primitive::Panel { width: 0.34, height: 0.11 }, glow("vacant"), "Taxi/vacant")
                    .at(width / 2.0 - 0.42, 0.9, half * 0.42 + 0.004)
                    .no_shadows(),
            );
            for side in [-1.0, 1.0] {
                parts.push(box_span(
                    toon("taxiTrim"),
                    side * (width / 2.0 + 0.004) - 0.004,
                    side * (width / 2.0 + 0.004) + 0.004,
                    0.56,
                    0.66,
                    -half + 0.25,
                    half - 0.25,
                    0.003,
                    "Taxi/stripe",
                ));
            }
        }
    }

    parts.push(box_span(
        dark.clone(),
        -width / 2.0 + 0.04,
        width / 2.0 - 0.04,
        0.22,
        0.38,
        half - 0.04,
        half + 0.04,
        0.03,
        "Bumper/front",
    ));
    parts.push(box_span(
        dark.clone(),
        -width / 2.0 + 0.04,
        width / 2.0 - 0.04,
        0.22,
        0.38,
        -half - 0.04,
        -half + 0.04,
        0.03,
        "Bumper/rear",
    ));
    for side in [-1.0, 1.0] {
        parts.push(glow_box(
            "carHead",
            [0.3, 0.1, 0.04],
            [side * (width / 2.0 - 0.26), 0.58, half + 0.005],
            0.02,
            "Headlight",
        ));
        parts.push(glow_box(
            "carTail",
            [0.26, 0.1, 0.04],
            [side * (width / 2.0 - 0.22), 0.62, -half - 0.005],
            0.02,
            "Taillight",
        ));
        parts.push(glow_box(
            hazard_role,
            [0.1, 0.06, 0.03],
            [side * (width / 2.0 - 0.06), 0.5, half + 0.012],
            0.01,
            "Hazard",
        ));
        parts.push(glow_box(
            hazard_role,
            [0.1, 0.06, 0.03],
            [side * (width / 2.0 - 0.06), 0.5, -half - 0.012],
            0.01,
            "Hazard",
        ));
        if kind != ParkedCarKind::Kei {
            parts.push(box_at(
                body.clone(),
                [0.14, 0.08, 0.06],
                [side * (width / 2.0 + 0.05), 0.92, half * 0.36],
                0.02,
                "Mirror",
            ));
        }
    }
    let axle = half - if kind == ParkedCarKind::Kei { 0.5 } else { 0.62 };
    for (side, z) in [(-1.0, axle), (1.0, axle), (-1.0, -axle), (1.0, -axle)] {
        parts.push(wheel(side * (width / 2.0 - 0.085), z, WHEEL_RADIUS, 0.2, false));
    }
    parts.push(shadow(width + 0.5, length + 0.5, [0.0, 0.004, 0.0], "Shadow"));
    ParkedCarParts { group: Node::group(name, parts), andon }
}

pub struct AdTruckParts {
    pub group: Node,
    pub exhaust: [f64; 3],
}

/// The rear-row ad truck: nose +x, box side (+z) carries the lyric screen.
pub fn build_ad_truck() -> AdTruckParts {
    let zc = (TRUCK_Z0 + TRUCK_Z1) / 2.0;
    let width = TRUCK_Z1 - TRUCK_Z0;
    let dark = toon("darkMetal");
    let box_material = toon("truckBox");
    let cab = toon("truckCab");
    let glass = toon("carGlass");
    let mut parts: Vec<Node> = Vec::new();
    parts.push(box_span(
        dark.clone(),
        TRUCK_REAR + 0.1,
        TRUCK_FRONT - 0.2,
        0.55,
        TRUCK_DECK,
        zc - 0.7,
        zc + 0.7,
        0.04,
        "Truck/frame",
    ));
    parts.push(box_span(
        box_material,
        TRUCK_REAR,
        TRUCK_BOX_FRONT,
        TRUCK_DECK,
        TRUCK_BOX_TOP,
        TRUCK_Z0,
        TRUCK_Z1,
        0.07,
        "Truck/box",
    ));
    parts.push(box_span(
        dark.clone(),
        TRUCK_REAR + 0.12,
        TRUCK_BOX_FRONT - 0.12,
        TRUCK_DECK + 0.14,
        TRUCK_BOX_TOP - 0.08,
        TRUCK_Z1 - 0.02,
        TRUCK_Z1 + 0.02,
        0.02,
        "Truck/bezel",
    ));
    let marker_spacing = (TRUCK_BOX_FRONT - TRUCK_REAR - 0.4) / 7.0;
    for index in 0..=7 {
        let x = TRUCK_REAR + 0.2 + index as f64 * marker_spacing;
        parts.push(glow_box("marker", [0.1, 0.05, 0.03], [x, TRUCK_BOX_TOP - 0.05, TRUCK_Z1 + 0.02], 0.01, "Marker"));
        parts.push(glow_box("marker", [0.1, 0.05, 0.03], [x, TRUCK_DECK + 0.02, TRUCK_Z1 + 0.02], 0.01, "Marker"));
    }
    parts.push(box_span(
        cab,
        TRUCK_CAB_BACK,
        TRUCK_FRONT,
        0.75,
        TRUCK_CAB_TOP,
        TRUCK_Z0 + 0.05,
        TRUCK_Z1 - 0.05,
        0.12,
        "Truck/cab",
    ));
    parts.push(box_span(
        glass.clone(),
        TRUCK_FRONT - 0.03,
        TRUCK_FRONT + 0.005,
        1.55,
        TRUCK_CAB_TOP - 0.25,
        TRUCK_Z0 + 0.18,
        TRUCK_Z1 - 0.18,
        0.03,
        "Truck/windshield",
    ));
    for z in [TRUCK_Z0 + 0.045, TRUCK_Z1 - 0.045] {
        parts.push(box_span(
            glass.clone(),
            TRUCK_FRONT - 0.75,
            TRUCK_FRONT - 0.12,
            1.6,
            TRUCK_CAB_TOP - 0.3,
            z - 0.01,
            z + 0.01,
            0.02,
            "Truck/sideWindow",
        ));
    }
    parts.push(box_span(
        dark.clone(),
        TRUCK_FRONT - 0.05,
        TRUCK_FRONT + 0.06,
        TRUCK_CAB_TOP - 0.2,
        TRUCK_CAB_TOP - 0.12,
        TRUCK_Z0 + 0.1,
        TRUCK_Z1 - 0.1,
        0.02,
        "Truck/visor",
    ));
    parts.push(box_span(
        dark.clone(),
        TRUCK_FRONT - 0.1,
        TRUCK_FRONT + 0.08,
        0.45,
        0.85,
        TRUCK_Z0 + 0.04,
        TRUCK_Z1 - 0.04,
        0.04,
        "Truck/bumper",
    ));
    for z in [TRUCK_Z0 + 0.32, TRUCK_Z1 - 0.32] {
        parts.push(glow_box("carHead", [0.04, 0.14, 0.3], [TRUCK_FRONT + 0.085, 0.86, z], 0.02, "Truck/headlight"));
    }
    parts.push(box_span(
        dark.clone(),
        TRUCK_FRONT - 0.03,
        TRUCK_FRONT + 0.01,
        0.95,
        1.45,
        zc - 0.45,
        zc + 0.45,
        0.02,
        "Truck/grille",
    ));
    for z in [TRUCK_Z0 - 0.08, TRUCK_Z1 + 0.08] {
        let inner_z = if z > zc { TRUCK_Z1 - 0.05 } else { TRUCK_Z0 + 0.05 };
        parts.push(tube_between(
            dark.clone(),
            v(TRUCK_FRONT - 0.2, 2.05, inner_z),
            v(TRUCK_FRONT - 0.05, 2.05, z),
            0.02,
            8,
            "Truck/mirrorArm",
        ));
        parts.push(box_at(dark.clone(), [0.06, 0.38, 0.14], [TRUCK_FRONT - 0.03, 1.86, z], 0.02, "Truck/mirror"));
    }
    let stack = v(TRUCK_CAB_BACK - 0.1, TRUCK_CAB_TOP + 0.35, TRUCK_Z1 - 0.18);
    parts.push(cylinder_at(toon("metal"), 0.07, stack.y - 1.0, [stack.x, 1.0, stack.z], 10, "Truck/stack"));
    parts.push(
        Node::mesh(
            Primitive::Cylinder { radius_top: 0.22, radius_bottom: 0.22, height: 0.9, segments: 14 },
            toon("metal"),
            "Truck/tank",
        )
        .at(TRUCK_CAB_BACK + 0.55, 0.12 + 0.45, TRUCK_Z1 - 0.3)
        .rotated_euler(0.0, 0.0, PI / 2.0),
    );
    let wheel_z = width / 2.0 - 0.22;
    for x in [TRUCK_REAR + 0.95, TRUCK_REAR + 1.95, TRUCK_FRONT - 0.9] {
        for side in [-1.0, 1.0] {
            parts.push(wheel(x, zc + side * wheel_z, 0.45, 0.32, true));
        }
    }
    parts.push(shadow(
        TRUCK_FRONT - TRUCK_REAR + 0.6,
        width + 0.6,
        [(TRUCK_FRONT + TRUCK_REAR) / 2.0, 0.004, zc],
        "Truck/shadow",
    ));
    AdTruckParts { group: Node::group("Truck", parts), exhaust: [stack.x, stack.y + 0.05, stack.z] }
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
    fn sedan_has_body_lights_wheels_and_shadow() {
        let car = build_parked_car(ParkedCarKind::Sedan, "car0", "Test", false);
        assert_eq!(count_named(&car.group, "Wheel"), 4);
        assert_eq!(count_named(&car.group, "Headlight"), 2);
        assert_eq!(count_named(&car.group, "Taillight"), 2);
        assert_eq!(count_named(&car.group, "Hazard"), 4);
        assert!(car.group.find("Shadow").is_some());
        assert!(car.andon.is_none());
    }

    #[test]
    fn taxi_roof_andon_faces_forward_at_the_exact_local_position() {
        let taxi = build_parked_car(ParkedCarKind::Taxi, "taxiBody", "Taxi", false);
        let andon = taxi.andon.unwrap();
        assert_eq!(andon.position, [0.0, 1.59, 0.106]);
        assert_eq!([andon.width, andon.height], [1.08, 0.32]);
        assert_eq!(count_named(&taxi.group, "Taxi/stripe"), 2);
        assert!(taxi.group.find("Taxi/vacant").is_some());
    }

    #[test]
    fn hazard_material_switches_role() {
        let normal = build_parked_car(ParkedCarKind::Sedan, "car0", "A", false);
        let blinking = build_parked_car(ParkedCarKind::Sedan, "car0", "B", true);
        let hazard_role = |node: &Node| match node.find("Hazard").unwrap() {
            Node::Mesh { material: MaterialRef::Glow(role), .. } => role.clone(),
            _ => panic!("glow hazard"),
        };
        assert_eq!(hazard_role(&normal.group), "hazardIdle");
        assert_eq!(hazard_role(&blinking.group), "hazard");
    }

    #[test]
    fn kei_uses_shorter_narrower_body() {
        let kei = build_parked_car(ParkedCarKind::Kei, "carKei", "K", false);
        assert!(kei.group.find("Kei/chassis").is_some());
        assert_eq!(count_named(&kei.group, "Kei/sideGate"), 2);
        assert_eq!(count_named(&kei.group, "Mirror"), 0, "the original omits kei mirrors");
    }

    #[test]
    fn ad_truck_has_screen_bezel_markers_stack_and_six_wheels() {
        let truck = build_ad_truck();
        assert_eq!(count_named(&truck.group, "Marker"), 16);
        assert_eq!(count_named(&truck.group, "Wheel"), 6);
        assert!(truck.group.find("Truck/bezel").is_some());
        assert!((truck.exhaust[1] - (TRUCK_CAB_TOP + 0.4)).abs() < 1e-9);
    }

    #[test]
    fn truck_wheels_are_aligned_across_the_body() {
        let truck = build_ad_truck();
        let wheel_node = truck.group.find("Wheel").unwrap();
        match wheel_node {
            Node::Mesh { placement, .. } => {
                let q = placement.quaternion.unwrap();
                assert!(q[0].abs() > 0.7, "x rotation turns the cylinder axis across z: {q:?}");
            }
            _ => panic!("wheel mesh"),
        }
    }
}
