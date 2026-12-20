// Port of machi/scenes/konbini/interior.ts — the "Store/Interior" group: two double-sided
// gondola shelf rows with their products, the back wall's drink fridge with bottles, the
// counter (register, hot-snack case), the window-side magazine rack, copier and ATM, staff
// door, ceiling lights. Products, bottles and ceiling lights are instanced; product colors
// ride the palette's product array with a shade jitter so a theme change re-colors the shelf.
// Customer flow: entrance → counter right → two shelf rows → fridge along the back wall.

use super::layout::{LEVEL_FLOOR, store};
use crate::seed_hash::Rng;
use crate::styles::machi::mesh_ir::{Instance, MaterialRef, Node, Placement, Primitive, box_span, rounded_box_primitive};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(role: &str) -> MaterialRef {
    MaterialRef::Glow(role.to_string())
}

const SHELF_ROWS: [f64; 2] = [-1.75, -3.15];
const SHELF_X: [f64; 2] = [-4.5, -1.4];
const SHELF_DEPTH: f64 = 0.86;
const SHELF_HEIGHT: f64 = 1.45;
const SHELF_LEVELS: [f64; 4] = [0.12, 0.45, 0.78, 1.1];
const FRIDGE: Fridge = Fridge { x0: -4.92, x1: -1.32, z0: -5.2, z1: -4.58, height: 2.05, doors: 5 };

struct Fridge {
    x0: f64,
    x1: f64,
    z0: f64,
    z1: f64,
    height: f64,
    doors: usize,
}

#[derive(Debug, Clone, Copy)]
struct ProductSlot {
    x: f64,
    y: f64,
    z: f64,
    w: f64,
    h: f64,
    d: f64,
    color: u8,
    shade: f32,
}

/// One double-sided gondola's skeleton: base kick, the spine board, level boards, end panels.
fn build_gondola(z: f64, index: usize) -> Node {
    let shelf = toon("shelf");
    let dark = toon("darkMetal");
    let [xa, xb] = SHELF_X;
    let y = LEVEL_FLOOR;
    let half = SHELF_DEPTH / 2.0;
    let mut parts = vec![
        box_span(dark, xa, xb, y, y + 0.1, z - half, z + half, 0.015, "Kick"),
        box_span(shelf.clone(), xa, xb, y + 0.1, y + SHELF_HEIGHT, z - 0.03, z + 0.03, 0.01, "Spine"),
        box_span(shelf.clone(), xa - 0.04, xa, y, y + SHELF_HEIGHT + 0.05, z - half, z + half, 0.015, "End"),
        box_span(shelf.clone(), xb, xb + 0.04, y, y + SHELF_HEIGHT + 0.05, z - half, z + half, 0.015, "End"),
        box_span(
            toon("brand0"),
            xb + 0.04,
            xb + 0.06,
            y + SHELF_HEIGHT - 0.3,
            y + SHELF_HEIGHT,
            z - half + 0.05,
            z + half - 0.05,
            0.005,
            "EndCapSign",
        ),
    ];
    for level in SHELF_LEVELS.iter().skip(1) {
        parts.push(box_span(shelf.clone(), xa, xb, y + level - 0.025, y + level, z - half, z + half, 0.008, "Board"));
    }
    Node::group(&format!("Shelf{index}"), parts)
}

/// Product slots on a gondola: a run of variably-sized boxes along x per level, both sides.
fn fill_gondola(z: f64, random: &mut Rng, into: &mut Vec<ProductSlot>) {
    let [xa, xb] = SHELF_X;
    for side in [-1.0f64, 1.0] {
        for level in SHELF_LEVELS {
            let mut x = xa + 0.06;
            while x < xb - 0.12 {
                let w = 0.1 + random.next() * 0.14;
                let h = 0.12 + random.next() * 0.16;
                let d = 0.18 + random.next() * 0.14;
                if random.next() > 0.08 {
                    into.push(ProductSlot {
                        x: x + w / 2.0,
                        y: LEVEL_FLOOR + level,
                        z: z + side * (SHELF_DEPTH / 2.0 - d / 2.0 - 0.04),
                        w,
                        h,
                        d,
                        color: (random.next() * 8.0).floor() as u8,
                        shade: (0.82 + random.next() * 0.3) as f32,
                    });
                }
                x += w + 0.015 + random.next() * 0.03;
            }
        }
    }
}

/// The back-wall drink fridge: cabinet, five glass doors, the glow panel and racks inside.
fn build_fridge() -> Node {
    let body = toon("fridgeBody");
    let frame = toon("frame");
    let Fridge { x0, x1, z0, z1, height, doors } = FRIDGE;
    let y = LEVEL_FLOOR;
    let mut parts = vec![
        box_span(body.clone(), x0, x1, y, y + height, z0, z0 + 0.06, 0.01, "Back"),
        box_span(body.clone(), x0, x0 + 0.06, y, y + height, z0, z1, 0.01, "Side"),
        box_span(body.clone(), x1 - 0.06, x1, y, y + height, z0, z1, 0.01, "Side"),
        box_span(body.clone(), x0, x1, y + height - 0.22, y + height, z0, z1, 0.015, "Header"),
        box_span(body.clone(), x0, x1, y, y + 0.16, z0, z1, 0.015, "Base"),
    ];
    // The light panel inside: a sheet of emissive against the back board.
    parts.push(
        Node::mesh(Primitive::Panel { width: x1 - x0 - 0.14, height: height - 0.42 }, glow("fridgeGlow"), "Glow")
            .at((x0 + x1) / 2.0, y + 0.16 + (height - 0.38) / 2.0, z0 + 0.065)
            .no_shadows(),
    );
    for level in 1..=4 {
        let ly = y + 0.16 + level as f64 * 0.33;
        parts.push(box_span(toon("metal"), x0 + 0.06, x1 - 0.06, ly - 0.012, ly, z0 + 0.06, z1 - 0.05, 0.004, "Rack"));
    }
    // Glass doors: frames and handles; the pane is one sheet.
    let door_width = (x1 - x0) / doors as f64;
    for index in 0..=doors {
        let x = x0 + door_width * index as f64;
        parts.push(box_span(
            frame.clone(),
            x - 0.025,
            x + 0.025,
            y + 0.16,
            y + height - 0.22,
            z1 - 0.03,
            z1 + 0.01,
            0.008,
            "Mullion",
        ));
        if index < doors {
            parts.push(box_span(
                frame.clone(),
                x + door_width - 0.1,
                x + door_width - 0.08,
                y + 0.8,
                y + 1.3,
                z1 + 0.01,
                z1 + 0.04,
                0.006,
                "Handle",
            ));
        }
    }
    parts.push(
        Node::mesh(Primitive::Panel { width: x1 - x0 - 0.08, height: height - 0.4 }, MaterialRef::Glass, "Glass")
            .at((x0 + x1) / 2.0, y + 0.16 + (height - 0.38) / 2.0, z1 - 0.005)
            .no_shadows(),
    );
    Node::group("Fridge", parts)
}

/// Bottle slots inside the fridge.
fn fill_fridge(random: &mut Rng, into: &mut Vec<ProductSlot>) {
    let Fridge { x0, x1, z0, .. } = FRIDGE;
    for level in 0..5 {
        let ly = LEVEL_FLOOR + 0.16 + level as f64 * 0.33;
        let mut x = x0 + 0.1;
        while x < x1 - 0.14 {
            let tall = 0.18 + random.next() * 0.07;
            into.push(ProductSlot {
                x: x + 0.04,
                y: ly,
                z: z0 + 0.32,
                w: 0.075,
                h: tall,
                d: 0.075,
                color: (random.next() * 8.0).floor() as u8,
                shade: (0.85 + random.next() * 0.3) as f32,
            });
            x += 0.11 + random.next() * 0.02;
        }
    }
}

/// The register counter: body, brand stripe, register with its little screen, the hot-snack
/// case (warm glow), coffee machine.
fn build_counter() -> Node {
    let counter = toon("counter");
    let dark = toon("darkMetal");
    let xa = -0.38;
    let xb = 0.18;
    let za = -2.55;
    let zb = -1.05;
    let y = LEVEL_FLOOR;
    let mut parts = vec![
        box_span(counter, xa, xb, y, y + 0.95, za, zb, 0.03, "Body"),
        box_span(toon("brand2"), xa - 0.01, xa + 0.01, y + 0.62, y + 0.72, za + 0.05, zb - 0.05, 0.004, "Stripe"),
        box_span(toon("trim"), xa - 0.04, xb + 0.02, y + 0.95, y + 0.99, za - 0.02, zb + 0.02, 0.015, "Top"),
        box_span(dark.clone(), xa + 0.12, xa + 0.42, y + 0.99, y + 1.13, zb - 0.42, zb - 0.12, 0.02, "Register"),
        box_span(dark.clone(), xa + 0.4, xa + 0.43, y + 1.1, y + 1.34, zb - 0.38, zb - 0.16, 0.01, "Display"),
        box_span(dark.clone(), xa + 0.08, xa + 0.38, y + 0.99, y + 1.36, za + 0.12, za + 0.42, 0.02, "CoffeeMachine"),
    ];
    parts.push(
        Node::mesh(Primitive::Panel { width: 0.2, height: 0.14 }, glow("screen"), "Screen")
            .at(xa + 0.395, y + 1.22, zb - 0.27)
            .rotated_y(-std::f64::consts::FRAC_PI_2)
            .no_shadows(),
    );
    // The hot-snack case: a warm-glowing glass box.
    parts.push(
        box_span(glow("snackCase"), xa + 0.06, xa + 0.5, y + 0.99, y + 1.3, za + 0.58, za + 1.02, 0.03, "SnackCase")
            .no_cast_shadow(),
    );
    parts.push(box_span(dark, xa + 0.04, xa + 0.52, y + 1.3, y + 1.34, za + 0.56, za + 1.04, 0.012, "SnackLid"));
    Node::group("Counter", parts)
}

/// Magazine rack by the window, copier, ATM, staff door.
fn build_fixtures(slots: &mut Vec<ProductSlot>, random: &mut Rng) -> Node {
    let shelf = toon("shelf");
    let dark = toon("darkMetal");
    let y = LEVEL_FLOOR;
    let mut parts = vec![
        box_span(shelf, -4.45, -1.65, y, y + 0.9, 0.02, 0.28, 0.02, "MagazineRack"),
        box_span(toon("acUnit"), -5.18, -4.62, y, y + 1.12, -0.72, -0.08, 0.04, "Copier"),
        box_span(dark, -5.2, -4.72, y, y + 1.5, -1.72, -1.02, 0.04, "Atm"),
        box_span(
            toon("frame"),
            -0.92,
            -0.08,
            y,
            y + 2.05,
            store::Z0 + store::WALL,
            store::Z0 + store::WALL + 0.04,
            0.01,
            "StaffDoor",
        ),
    ];
    parts.push(
        Node::mesh(Primitive::Panel { width: 0.3, height: 0.22 }, glow("screen"), "AtmScreen")
            .at(-4.715, y + 1.12, -1.37)
            .rotated_y(std::f64::consts::FRAC_PI_2)
            .no_shadows(),
    );
    // Magazines: a row of thin boards leaning on the rack's top edge.
    let mut x = -4.38;
    while x < -1.75 {
        slots.push(ProductSlot {
            x,
            y: y + 0.9,
            z: 0.15,
            w: 0.17,
            h: 0.24,
            d: 0.02,
            color: (random.next() * 8.0).floor() as u8,
            shade: (0.9 + random.next() * 0.2) as f32,
        });
        x += 0.2 + random.next() * 0.04;
    }
    Node::group("Fixtures", parts)
}

/// Ceiling lights: three rows of strips.
fn build_ceiling_lights() -> Node {
    let mut positions: Vec<[f64; 2]> = Vec::new();
    for z in [-0.7, -2.45, -4.0] {
        for x in [-3.9, -2.2, -0.5] {
            positions.push([x, z]);
        }
    }
    let instances = positions
        .iter()
        .map(|[x, z]| Instance {
            placement: Placement { position: [*x, store::WALL_HEIGHT - 0.06, *z], rotation_y: 0.0, quaternion: None },
            scale: [1.0; 3],
            color: None,
            product_color: None,
        })
        .collect();
    Node::Instanced {
        primitive: rounded_box_primitive(1.25, 0.05, 0.22, 0.02, 2 ),
        material: glow("ceilingLight"),
        instances,
        name: "CeilingLights".to_string(),
        cast_shadow: false,
        receive_shadow: false,
    }
}

/// Slots → an instanced batch: unit geometry scaled per slot, product colors symbolic.
fn product_batch(slots: &[ProductSlot], primitive: Primitive, name: &str, tilt: f64) -> Node {
    let quaternion = if tilt != 0.0 {
        let half = tilt / 2.0;
        Some([half.sin(), 0.0, 0.0, half.cos()])
    } else {
        None
    };
    let instances = slots
        .iter()
        .map(|slot| Instance {
            placement: Placement { position: [slot.x, slot.y + slot.h / 2.0, slot.z], rotation_y: 0.0, quaternion },
            scale: [slot.w, slot.h, slot.d],
            color: None,
            product_color: Some((slot.color, slot.shade)),
        })
        .collect();
    Node::Instanced {
        primitive,
        material: MaterialRef::Product,
        instances,
        name: name.to_string(),
        cast_shadow: false,
        receive_shadow: true,
    }
}

/// The interior build: seeded by the shelf seed so the same song always stocks the same shelf.
pub fn build_interior(shelf_seed: u32) -> Node {
    let mut random = Rng::new(shelf_seed);
    let mut shelf_slots: Vec<ProductSlot> = Vec::new();
    let mut bottle_slots: Vec<ProductSlot> = Vec::new();
    let mut magazine_slots: Vec<ProductSlot> = Vec::new();
    let gondolas: Vec<Node> = SHELF_ROWS
        .iter()
        .enumerate()
        .map(|(index, z)| {
            fill_gondola(*z, &mut random, &mut shelf_slots);
            build_gondola(*z, index)
        })
        .collect();
    fill_fridge(&mut random, &mut bottle_slots);
    let fixtures = build_fixtures(&mut magazine_slots, &mut random);
    let boxes = product_batch(
        &shelf_slots,
        rounded_box_primitive(1.0, 1.0, 1.0, 0.0, 1 ),
        "Products",
        0.0,
    );
    let bottles = product_batch(
        &bottle_slots,
        Primitive::Cylinder { radius_top: 0.5, radius_bottom: 0.5, height: 1.0, segments: 8 },
        "Bottles",
        0.0,
    );
    let magazines = product_batch(
        &magazine_slots,
        rounded_box_primitive(1.0, 1.0, 1.0, 0.0, 1 ),
        "Magazines",
        -0.25,
    );
    let mut children: Vec<Node> = gondolas;
    children.extend([build_fridge(), build_counter(), fixtures, build_ceiling_lights(), boxes, bottles, magazines]);
    Node::group("Store/Interior", children)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_instances(node: &Node, name: &str) -> usize {
        match node.find(name) {
            Some(Node::Instanced { instances, .. }) => instances.len(),
            _ => 0,
        }
    }

    #[test]
    fn interior_has_the_customer_flow() {
        let interior = build_interior(42);
        for section in
            ["Shelf0", "Shelf1", "Fridge", "Counter", "Fixtures", "CeilingLights", "Products", "Bottles", "Magazines"]
        {
            assert!(interior.find(section).is_some(), "missing {section}");
        }
    }

    #[test]
    fn shelf_stocking_is_deterministic_per_seed() {
        let a = count_instances(&build_interior(7), "Products");
        let b = count_instances(&build_interior(7), "Products");
        assert_eq!(a, b, "same seed, same shelf");
        assert!(a > 100, "a real shelf load: {a}");
    }

    #[test]
    fn product_colors_are_symbolic() {
        let interior = build_interior(3);
        if let Some(Node::Instanced { instances, .. }) = interior.find("Products") {
            assert!(instances.iter().all(|i| i.product_color.is_some()), "product instances carry palette indices");
            assert!(
                instances.iter().any(|i| i.product_color.unwrap().0 != instances[0].product_color.unwrap().0),
                "colors vary"
            );
        } else {
            panic!("products instanced");
        }
    }

    #[test]
    fn magazines_lean() {
        let interior = build_interior(5);
        if let Some(Node::Instanced { instances, .. }) = interior.find("Magazines") {
            assert!(instances[0].placement.quaternion.is_some(), "magazines tilt on the rack");
        } else {
            panic!("magazines instanced");
        }
    }

    #[test]
    fn bottles_fill_the_fridge() {
        let interior = build_interior(11);
        let bottles = count_instances(&interior, "Bottles");
        assert!(bottles > 100, "five levels of drinks: {bottles}");
    }
}
