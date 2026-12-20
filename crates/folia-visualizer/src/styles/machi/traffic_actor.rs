// Port of machi/engine/actors/traffic.ts — the car that occasionally drives through: a light
// kei car, sometimes a taxi with a lit roof lamp. Scheduling comes from traffic.rs; this
// module is the per-frame placement math (position along the lane, heading, wheel spin,
// paint choice) and the soft ellipse textures the shadow and headlight pool share.

use super::mesh_ir::{MaterialRef, Node, Primitive};
use super::traffic::{Lane, resolve_car};

pub const WHEEL_RADIUS: f64 = 0.27;
/// The passing car's footprint (length along its travel, width across) — the scenes size
/// their lanes from it.
pub const CAR_LENGTH: f64 = 3.3;
pub const CAR_WIDTH: f64 = 1.46;

/// Paint: white, silver, black, navy, red — the last one is the taxi (yellow, roof lamp).
pub const CAR_COLORS: [&str; 6] = ["#e8eaee", "#aeb5bf", "#25292f", "#22385f", "#b8322e", "#f0c23a"];
pub const TAXI_INDEX: usize = CAR_COLORS.len() - 1;

/// A resolved car placement for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarPlacement {
    pub x: f64,
    pub z: f64,
    /// Heading, y rotation in radians.
    pub rotation_y: f64,
    /// Wheel spin in radians.
    pub wheel_rotation: f64,
    pub color_index: usize,
    pub is_taxi: bool,
}

/// Resolve the car's pose at an ambient time, or None when no car is passing. `road_y` is
/// added by the renderer; this is planar math.
pub fn car_pose(time: f64, seed: &str, lanes: &[Lane], chance: f64) -> Option<CarPlacement> {
    let pass = resolve_car(time, seed, lanes, chance)?;
    let lane = lanes.get(pass.lane)?;
    let dx = lane.to[0] - lane.from[0];
    let dz = lane.to[1] - lane.from[1];
    let length = dx.hypot(dz);
    if length <= 1e-6 {
        return None;
    }
    let t = pass.distance / length;
    let color_index = (pass.color_index as usize) % CAR_COLORS.len();
    Some(CarPlacement {
        x: lane.from[0] + dx * t,
        z: lane.from[1] + dz * t,
        rotation_y: (-dz).atan2(dx),
        wheel_rotation: -pass.distance / WHEEL_RADIUS,
        color_index,
        is_taxi: color_index == TAXI_INDEX,
    })
}

/// The soft ellipse texture: a radial falloff raised to 1.6, optionally biased brighter on
/// the car side (small u) for the headlight pool. In the shadow texture the value is also
/// the alpha; in the pool the alpha is solid and the value is additive light. Returns RGBA.
pub fn soft_ellipse_texture(forward: bool) -> (usize, usize, Vec<u8>) {
    let size = 128usize;
    let mut pixels = vec![0u8; size * size * 4];
    for y in 0..size {
        for x in 0..size {
            let u = (x as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / size as f64 * 2.0 - 1.0;
            let d = u.hypot(v);
            let bias = if forward { 0.45 + 0.55 * (1.0 - (u + 1.0) / 2.0) } else { 1.0 };
            let value = (255.0 * (1.0 - d).max(0.0).powf(1.6) * bias).round() as u8;
            let index = (y * size + x) * 4;
            pixels[index] = value;
            pixels[index + 1] = value;
            pixels[index + 2] = value;
            pixels[index + 3] = if forward { 255 } else { value };
        }
    }
    (size, size, pixels)
}

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(key: &str) -> MaterialRef {
    MaterialRef::Glow(key.to_string())
}

fn rounded(
    width: f64,
    height: f64,
    depth: f64,
    radius: f64,
    material: MaterialRef,
    name: &str,
    x: f64,
    y: f64,
    z: f64,
) -> Node {
    Node::mesh(Primitive::RoundedBox { width, height, depth, radius, segments: 2 }, material, name).at(x, y, z)
}

fn clear_shadow_flags(node: &mut Node) {
    match node {
        Node::Mesh { cast_shadow, receive_shadow, .. } | Node::Instanced { cast_shadow, receive_shadow, .. } => {
            *cast_shadow = false;
            *receive_shadow = false;
        }
        Node::Group { children, .. } => {
            for child in children {
                clear_shadow_flags(child);
            }
        }
    }
}

/// The purpose-built x-forward moving car from `actors/traffic.ts`. Positions are primitive
/// centres, matching three.js directly; parked cars are built around bottom-grounded boxes and
/// are deliberately not reused here. Wheels live in named groups so per-frame TransformUpdate
/// entries can spin them by `wheel_rotation` without rebuilding the mesh.
pub fn build_traffic_car(body_key: &str, name: &str, taxi: bool) -> Node {
    let mut parts = vec![
        rounded(CAR_LENGTH, 0.56, CAR_WIDTH, 0.15, toon(body_key), "Body", 0.0, 0.5, 0.0),
        rounded(1.92, 0.5, 1.32, 0.13, toon("trafficGlass"), "Cabin", -0.22, 1.02, 0.0),
        rounded(1.78, 0.08, 1.36, 0.04, toon("trafficGlass"), "Roof", -0.22, 1.3, 0.0),
    ];
    if taxi {
        parts.push(rounded(0.36, 0.14, 0.2, 0.03, glow("trafficTaxiLamp"), "TaxiLamp", -0.2, 1.41, 0.0));
    }
    for z in [-0.48, 0.48] {
        parts.push(rounded(0.06, 0.13, 0.32, 0.02, glow("trafficHead"), "Headlight", 1.64, 0.6, z));
    }
    for z in [-0.52, 0.52] {
        parts.push(rounded(0.06, 0.12, 0.26, 0.02, glow("trafficTail"), "Taillight", -1.64, 0.64, z));
    }
    for (index, (x, z)) in [(1.05, -0.66), (1.05, 0.66), (-1.05, -0.66), (-1.05, 0.66)].iter().enumerate() {
        let tire = Node::mesh(
            Primitive::Cylinder { radius_top: WHEEL_RADIUS, radius_bottom: WHEEL_RADIUS, height: 0.2, segments: 14 },
            toon("trafficRubber"),
            "Tire",
        )
        .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0);
        parts.push(Node::group(&format!("{name}/wheel{index}"), vec![tire]).at(*x, WHEEL_RADIUS, *z));
    }
    // The original explicitly exempts every moving-car part from the static shadow map
    // (the painted soft ellipse is its contact shadow); otherwise a passing car would be
    // baked into the on-demand depth texture whenever an unrelated redraw happened.
    let mut car = Node::group(name, parts);
    clear_shadow_flags(&mut car);
    car
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lanes() -> Vec<Lane> {
        vec![Lane { from: [-8.0, 2.0], to: [8.0, 2.0] }, Lane { from: [8.0, 5.0], to: [-8.0, 5.0] }]
    }

    #[test]
    fn car_stays_inside_the_lane_reach() {
        let lanes = lanes();
        for tick in 0..600 {
            let t = tick as f64 * 0.37;
            if let Some(pose) = car_pose(t, "42", &lanes, 0.3) {
                assert!(pose.x.abs() <= 8.0 + 0.01, "inside the base edges: {}", pose.x);
                assert!((pose.z - 2.0).abs() < 0.01 || (pose.z - 5.0).abs() < 0.01, "on a lane: {}", pose.z);
            }
        }
    }

    #[test]
    fn wheels_spin_with_distance() {
        let lanes = lanes();
        let mut spins = vec![];
        for tick in 0..400 {
            if let Some(pose) = car_pose(tick as f64 * 0.21, "7", &lanes, 0.6) {
                spins.push(pose.wheel_rotation);
            }
        }
        assert!(spins.len() > 10, "cars pass sometimes");
        assert!(spins.iter().any(|a| spins.iter().any(|b| (a - b).abs() > 3.0)), "wheels actually turn");
    }

    #[test]
    fn taxi_is_exactly_the_yellow_paint() {
        for color in 0..CAR_COLORS.len() {
            assert_eq!(color == TAXI_INDEX, color == CAR_COLORS.len() - 1);
        }
    }

    #[test]
    fn ellipse_texture_falls_off_radially() {
        let (_, _, pixels) = soft_ellipse_texture(false);
        let center = (64 * 128 + 64) * 4;
        let corner = 0;
        assert!(pixels[center] > pixels[corner + 0].max(1), "bright center, dark edge");
        assert_eq!(pixels[corner + 3], 0, "fully transparent at the corner");
    }

    #[test]
    fn forward_pool_is_brighter_on_the_car_side() {
        let (_, _, pixels) = soft_ellipse_texture(true);
        // u small = left edge of the texture = the car side.
        let car_side = (64 * 128 + 48) * 4;
        let far_side = (64 * 128 + 80) * 4;
        assert!(pixels[car_side] >= pixels[far_side], "biased toward the car");
        assert_eq!(pixels[car_side + 3], 255, "additive pools use solid alpha");
    }

    #[test]
    fn traffic_car_uses_actor_dimensions_and_named_wheels() {
        let car = build_traffic_car("traffic0", "Traffic/car0", false);
        assert!(car.find("Traffic/car0/wheel0").is_some());
        assert!(car.find("Traffic/car0/wheel3").is_some());
        assert!(car.find("TaxiLamp").is_none());
        let body = car.find("Body").expect("body");
        match body {
            crate::styles::machi::mesh_ir::Node::Mesh {
                primitive: crate::styles::machi::mesh_ir::Primitive::RoundedBox { width, height, depth, radius, .. },
                placement,
                ..
            } => {
                assert_eq!((*width, *height, *depth, *radius), (CAR_LENGTH, 0.56, CAR_WIDTH, 0.15));
                assert_eq!(placement.position, [0.0, 0.5, 0.0]);
            }
            _ => panic!("rounded body"),
        }
        let taxi = build_traffic_car("traffic6", "Traffic/car6", true);
        assert!(taxi.find("TaxiLamp").is_some());
        let body_flags = match taxi.find("Body").expect("taxi body") {
            crate::styles::machi::mesh_ir::Node::Mesh { cast_shadow, receive_shadow, .. } => {
                (*cast_shadow, *receive_shadow)
            }
            _ => panic!("mesh body"),
        };
        assert_eq!(body_flags, (false, false), "moving traffic stays out of the static shadow map");
    }
}
