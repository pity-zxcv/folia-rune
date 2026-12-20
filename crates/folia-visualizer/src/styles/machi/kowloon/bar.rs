// Port of machi/scenes/kowloon/bar.ts — the bar (B1's first floor): dark floor tiles, the
// glass storefront (mullions, the kick, a glass door on the right), the counter inside with a
// neon strip under its top, five bar stools, the whole back wall a backlit bottle shelf (the
// bottles instanced), three pendant lamps, and a jukebox in the corner whose arch light
// breathes with the music. Above the storefront: the sign's lightbox, the ticker's backing
// plate, and the lyric screen's outer frame with its brackets.

use crate::seed_hash::Rng;
use crate::styles::machi::materials::hex_to_linear;
use crate::styles::machi::mesh_ir::{Instance, MaterialRef, Node, Placement, Primitive, box_span, cylinder_at};

use super::layout::{
    BAR_BACK, BAR_CEILING, BAR_DOOR, BAR_FRONT, BAR_GLASS, BAR_SIGN, BAR_X0, BAR_X1, COUNTER, LEVEL_FLOOR, SCREEN,
    TICKER,
};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

fn glow(key: &str) -> MaterialRef {
    MaterialRef::Glow(key.to_string())
}

/// The bottles: amber, deep green, clear, blue, red, gold, brown.
pub const BOTTLE_COLORS: [&str; 7] = ["#c98a3a", "#2f6b45", "#d9e4e8", "#3d6fb6", "#a8323a", "#e0b84f", "#7a4a2a"];

pub struct BarParts {
    pub nodes: Vec<Node>,
    pub bottles: Vec<Instance>,
}

pub fn build_bar(seed: &str) -> BarParts {
    let mut random = Rng::from_str(&format!("kowloon:bar:{seed}"));
    let (x0, x1) = (BAR_X0, BAR_X1);
    let glass_z = BAR_GLASS;
    let back = BAR_BACK;
    let ceiling = BAR_CEILING;
    let frame = toon("barFrame");
    let mut parts: Vec<Node> = vec![
        // The floor tiles, the ceiling, the two side walls, the back wall.
        box_span(toon("barFloor"), x0, x1, 0.0, LEVEL_FLOOR, back, glass_z, 0.005, "Floor"),
        box_span(toon("barWall"), x0, x1, ceiling - 0.05, ceiling, back, glass_z, 0.0, "Ceiling"),
        box_span(toon("barWall"), x0, x0 + 0.04, LEVEL_FLOOR, ceiling, back, glass_z, 0.0, "Wall"),
        box_span(toon("barWall"), x1 - 0.04, x1, LEVEL_FLOOR, ceiling, back, glass_z, 0.0, "Wall"),
        box_span(toon("barWall"), x0, x1, LEVEL_FLOOR, ceiling, back, back + 0.04, 0.0, "Wall"),
        // The storefront: side piers, the kick under the glass, the beam along its top. The
        // piers wrap the building's corners — proud of the facade in front and outside, and
        // reaching into the opening a little: flush with the wall the two colors would
        // z-fight each other.
        box_span(frame.clone(), x0 - 0.22, x0 + 0.01, 0.0, ceiling, glass_z - 0.02, BAR_FRONT + 0.03, 0.01, "Pier"),
        box_span(frame.clone(), x1 - 0.01, x1 + 0.22, 0.0, ceiling, glass_z - 0.02, BAR_FRONT + 0.03, 0.01, "Pier"),
        box_span(frame.clone(), x0, BAR_DOOR[0], 0.0, 0.36, glass_z - 0.06, glass_z + 0.04, 0.01, "Kick"),
        box_span(frame.clone(), x0, x1, 2.32, 2.4, glass_z - 0.06, glass_z + 0.04, 0.01, "Head"),
        // A step at the door.
        box_span(
            toon("slab"),
            BAR_DOOR[0] - 0.1,
            BAR_DOOR[1] + 0.1,
            0.0,
            LEVEL_FLOOR,
            glass_z,
            BAR_FRONT + 0.3,
            0.01,
            "Step",
        ),
    ];
    // The glass: the window left of the door, mullions about every 1.1m; the door itself a
    // framed glass door.
    let pane = |a: f64, b: f64, bottom: f64, top: f64, name: &str| {
        Node::mesh(Primitive::Panel { width: b - a, height: top - bottom }, MaterialRef::Glass, name)
            .at((a + b) / 2.0, (bottom + top) / 2.0, glass_z)
            .no_shadows()
    };
    parts.push(pane(x0, BAR_DOOR[0], 0.36, 2.32, "Glass/window"));
    let mullions = ((BAR_DOOR[0] - x0) / 1.1).round().max(1.0) as usize;
    for index in 0..=mullions {
        let x = x0 + (BAR_DOOR[0] - x0) * index as f64 / mullions as f64;
        parts.push(box_span(
            frame.clone(),
            x - 0.03,
            x + 0.03,
            0.36,
            2.32,
            glass_z - 0.04,
            glass_z + 0.03,
            0.01,
            "Mullion",
        ));
    }
    let [d0, d1] = BAR_DOOR;
    parts.push(box_span(frame.clone(), d0, d0 + 0.07, LEVEL_FLOOR, 2.32, glass_z - 0.04, glass_z + 0.04, 0.01, "Door"));
    parts.push(box_span(frame.clone(), d1 - 0.07, d1, LEVEL_FLOOR, 2.32, glass_z - 0.04, glass_z + 0.04, 0.01, "Door"));
    parts.push(box_span(
        frame.clone(),
        d0,
        d1,
        LEVEL_FLOOR,
        LEVEL_FLOOR + 0.12,
        glass_z - 0.04,
        glass_z + 0.04,
        0.01,
        "Door",
    ));
    parts.push(box_span(
        toon("chrome"),
        d1 - 0.2,
        d1 - 0.16,
        0.9,
        1.4,
        glass_z + 0.03,
        glass_z + 0.07,
        0.01,
        "DoorHandle",
    ));
    parts.push(pane(d0 + 0.07, d1 - 0.07, LEVEL_FLOOR + 0.12, 2.32, "Glass/door"));
    parts.push(box_span(frame.clone(), x1 - 0.2, x1, 0.36, 2.32, glass_z - 0.04, glass_z + 0.04, 0.01, "Pier"));
    // The back wall's bottle shelf: the whole face backlit (a glow panel), three shelf
    // boards, bottles standing on them.
    let shelf_x0 = x0 + 0.35;
    let shelf_x1 = COUNTER.1 + 0.15;
    parts.push(box_span(
        glow("barBacklight"),
        shelf_x0,
        shelf_x1,
        1.0,
        2.55,
        back + 0.04,
        back + 0.06,
        0.0,
        "Backlight",
    ));
    let shelf_levels = [1.05, 1.55, 2.05];
    for level in shelf_levels {
        parts.push(box_span(
            toon("counterTop"),
            shelf_x0,
            shelf_x1,
            level - 0.03,
            level,
            back + 0.06,
            back + 0.3,
            0.005,
            "Shelf",
        ));
    }
    let mut bottles: Vec<Instance> = Vec::new();
    for level in shelf_levels {
        let mut x = shelf_x0 + 0.08;
        while x < shelf_x1 - 0.08 {
            if random.next() > 0.12 {
                let z = back + 0.17 + (random.next() - 0.5) * 0.06;
                let h = 0.2 + random.next() * 0.14;
                let color =
                    BOTTLE_COLORS[(random.next() * BOTTLE_COLORS.len() as f64).floor() as usize % BOTTLE_COLORS.len()];
                bottles.push(Instance {
                    placement: Placement { position: [x, level, z], rotation_y: 0.0, quaternion: None },
                    scale: [1.0, h, 1.0],
                    color: Some(hex_to_linear(color)),
                    product_color: None,
                });
            }
            x += 0.1 + random.next() * 0.05;
        }
    }
    // The counter: the body, the top (overhanging a little), a neon strip under it, the foot
    // rail.
    let (cx0, cx1, cz0, cz1, cheight) = COUNTER;
    parts.push(box_span(toon("counter"), cx0, cx1, LEVEL_FLOOR, cheight - 0.05, cz0, cz1, 0.02, "Counter"));
    parts.push(box_span(
        toon("counterTop"),
        cx0 - 0.06,
        cx1 + 0.06,
        cheight - 0.05,
        cheight,
        cz0 - 0.04,
        cz1 + 0.1,
        0.015,
        "CounterTop",
    ));
    parts.push(box_span(
        glow("barStrip"),
        cx0,
        cx1,
        cheight - 0.11,
        cheight - 0.08,
        cz1 + 0.005,
        cz1 + 0.03,
        0.0,
        "Strip",
    ));
    parts.push(box_span(toon("chrome"), cx0 + 0.05, cx1 - 0.05, 0.22, 0.25, cz1 + 0.08, cz1 + 0.11, 0.01, "FootRail"));
    // The bar stools: red seats, chrome stems and bases.
    let stools = 5;
    for index in 0..stools {
        let x = cx0 + 0.3 + (cx1 - cx0 - 0.6) * index as f64 / (stools - 1) as f64;
        let z = cz1 + 0.42;
        parts.push(cylinder_at(toon("chrome"), 0.15, 0.03, [x, LEVEL_FLOOR, z], 12, "Stool"));
        parts.push(cylinder_at(toon("chrome"), 0.025, 0.7, [x, LEVEL_FLOOR, z], 6, "Stool"));
        parts.push(cylinder_at(toon("stool"), 0.17, 0.08, [x, 0.74, z], 14, "Stool"));
    }
    // The pendants: a wire dropping from the ceiling and a glowing shade.
    for t in [0.25, 0.5, 0.75] {
        let x = cx0 + (cx1 - cx0) * t;
        let z = (cz0 + cz1) / 2.0 + 0.25;
        parts.push(cylinder_at(toon("wire"), 0.008, ceiling - 2.25, [x, 2.25, z], 4, "Pendant"));
        parts.push(
            Node::mesh(Primitive::Sphere { radius: 0.09, segments: 12 }, glow("pendant"), "PendantShade")
                .at(x, 2.2, z)
                .no_cast_shadow(),
        );
    }
    // The jukebox: right rear corner — the body, the arch light on top (breathing with the
    // music), a dark panel on the front.
    let jx = (cx1 + x1) / 2.0 + 0.15;
    let jz = back + 0.32;
    parts.push(box_span(
        toon("jukebox"),
        jx - 0.32,
        jx + 0.32,
        LEVEL_FLOOR,
        1.05,
        jz - 0.22,
        jz + 0.22,
        0.04,
        "Jukebox",
    ));
    parts.push(box_span(
        toon("windowDark"),
        jx - 0.22,
        jx + 0.22,
        0.55,
        0.95,
        jz + 0.2,
        jz + 0.235,
        0.01,
        "JukeboxPanel",
    ));
    parts.push(
        Node::mesh(
            Primitive::CylinderArc {
                radius: 0.32,
                height: 0.44,
                segments: 16,
                theta_start: -std::f64::consts::FRAC_PI_2,
                theta_length: std::f64::consts::PI,
            },
            glow("jukebox"),
            "Jukebox/arch",
        )
        .at(jx, 1.05, jz)
        .rotated_euler(std::f64::consts::FRAC_PI_2, 0.0, 0.0)
        .no_cast_shadow(),
    );
    // Above the storefront: the sign's lightbox, the ticker's backing plate, the lyric
    // screen's outer frame.
    let sign_box = toon("signBox");
    parts.push(box_span(
        sign_box.clone(),
        BAR_SIGN.0 - BAR_SIGN.3 / 2.0 - 0.08,
        BAR_SIGN.0 + BAR_SIGN.3 / 2.0 + 0.08,
        BAR_SIGN.1 - BAR_SIGN.4 / 2.0 - 0.06,
        BAR_SIGN.1 + BAR_SIGN.4 / 2.0 + 0.06,
        BAR_FRONT,
        BAR_SIGN.2 - 0.005,
        0.02,
        "SignBox",
    ));
    parts.push(box_span(
        sign_box.clone(),
        TICKER.0 - TICKER.3 / 2.0 - 0.05,
        TICKER.0 + TICKER.3 / 2.0 + 0.05,
        TICKER.1 - TICKER.4 / 2.0 - 0.04,
        TICKER.1 + TICKER.4 / 2.0 + 0.04,
        BAR_FRONT,
        TICKER.2 - 0.005,
        0.01,
        "TickerBox",
    ));
    parts.push(box_span(
        toon("screenFrame"),
        SCREEN.0 - SCREEN.3 / 2.0 - 0.1,
        SCREEN.0 + SCREEN.3 / 2.0 + 0.1,
        SCREEN.1 - SCREEN.4 / 2.0 - 0.08,
        SCREEN.1 + SCREEN.4 / 2.0 + 0.08,
        BAR_FRONT,
        SCREEN.2 - 0.005,
        0.03,
        "ScreenFrame",
    ));
    // The window glow visible only in reflections (the lit stretch of the interior).
    parts.push(
        Node::mesh(
            Primitive::Panel { width: BAR_DOOR[1] - x0 - 0.2, height: 1.8 },
            glow("barWindow"),
            "ReflectionWindow",
        )
        .at((x0 + BAR_DOOR[1]) / 2.0, 1.3, glass_z - 0.15)
        .no_shadows(),
    );
    BarParts { nodes: parts, bottles }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_per_seed() {
        assert_eq!(build_bar("曲").bottles.len(), build_bar("曲").bottles.len());
    }

    #[test]
    fn bottles_stand_on_the_shelves() {
        let parts = build_bar("夜の歌");
        assert!(parts.bottles.len() > 20, "a stocked bar: {}", parts.bottles.len());
        for bottle in &parts.bottles {
            let y = bottle.placement.position[1];
            assert!([1.05, 1.55, 2.05].iter().any(|level| (y - level).abs() < 1e-9), "on a shelf: {y}");
            assert!(bottle.color.is_some(), "every bottle tinted");
        }
    }

    #[test]
    fn bottles_stay_inside_the_shelf_span() {
        let parts = build_bar("夜の歌");
        let shelf_x0 = BAR_X0 + 0.35;
        let shelf_x1 = COUNTER.1 + 0.15;
        for bottle in &parts.bottles {
            let x = bottle.placement.position[0];
            assert!(x >= shelf_x0 && x <= shelf_x1, "within the shelf: {x}");
        }
    }

    #[test]
    fn door_pieces_frame_the_doorway() {
        let parts = build_bar("夜の歌");
        let doors = parts.nodes.iter().filter(|n| n.name() == "Door").count();
        assert!(doors >= 3, "jambs and threshold");
    }
}
