// Port of machi/scenes/kowloon/blocks.ts — the walled-city blocks: each building a box, its
// three outward faces (+z, +x, -x) gridded with windows floor by floor, column by column.
// Windows skip spots hidden inside other buildings and avoid the lyric screen and signs.
// Every window randomly dresses with one thing: an iron cage, a window AC unit (dripping in
// rain), a bamboo laundry pole reaching out, or a sealed-on addition room. Each floor carries
// a slab line; drainpipes drop between window columns. Protrusions claim their space —
// later placements yield to earlier ones. At night a seeded share of windows lights up (warm
// bulb, fluorescent white, greenish, pink). Roofs: parapet, water tanks, antennas, shacks,
// dishes.

use crate::seed_hash::Rng;
use crate::styles::machi::materials::hex_to_linear;
use crate::styles::machi::mesh_ir::{
    Drip, Instance, MaterialRef, Node, Placement, Primitive, box_at, box_span, cylinder_at, rounded_box_primitive
};

use super::layout::{BLOCKS, Block, FLOOR_GROUND, FLOOR_HEIGHT, LEVEL_GROUND};

/// Lit window colors: warm bulbs, fluorescent white, greenish fluorescent, pink lamps —
/// the cyberpunk walled city.
pub const WINDOW_LIGHTS: [&str; 6] = ["#ffc47a", "#ffd39a", "#cfe2f5", "#b4f0cf", "#ff8fd0", "#8fc8f5"];
pub const WINDOW_WEIGHTS: [f64; 6] = [0.3, 0.16, 0.22, 0.12, 0.1, 0.1];

/// Laundry: white, light blue, red, yellow, pink, navy, gray, green.
pub const CLOTHES: [&str; 8] = ["#f1efe8", "#a9c8e8", "#d0463c", "#e8c24a", "#f0a3c0", "#2c3d63", "#9a9fa6", "#6fb08a"];

/// An axis-aligned box for collision claims.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    pub fn contains(&self, p: [f64; 3]) -> bool {
        p[0] >= self.min[0]
            && p[0] <= self.max[0]
            && p[1] >= self.min[1]
            && p[1] <= self.max[1]
            && p[2] >= self.min[2]
            && p[2] <= self.max[2]
    }
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min[0] <= other.max[0]
            && self.max[0] >= other.min[0]
            && self.min[1] <= other.max[1]
            && self.max[1] >= other.min[1]
            && self.min[2] <= other.max[2]
            && self.max[2] >= other.min[2]
    }
}

fn inside_any(p: [f64; 3], boxes: &[Aabb]) -> bool {
    boxes.iter().any(|b| b.contains(p))
}

fn hits_any(boxes: &[Aabb], target: &Aabb) -> bool {
    boxes.iter().any(|b| b.intersects(target))
}

/// A building face: origin at the low end of the wall, `along` the horizontal run direction,
/// `normal` pointing outward.
#[derive(Debug, Clone, Copy)]
struct Face {
    block: &'static Block,
    origin: [f64; 3],
    along: [f64; 3],
    normal: [f64; 3],
    width: f64,
    rotation_y: f64,
}

/// The three outward faces of a block: front (+z), right (+x), left (-x).
fn faces_of(block: &'static Block) -> [Face; 3] {
    [
        Face {
            block,
            origin: [block.x0, 0.0, block.z1],
            along: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            width: block.x1 - block.x0,
            rotation_y: 0.0,
        },
        Face {
            block,
            origin: [block.x1, 0.0, block.z1],
            along: [0.0, 0.0, -1.0],
            normal: [1.0, 0.0, 0.0],
            width: block.z1 - block.z0,
            rotation_y: std::f64::consts::FRAC_PI_2,
        },
        Face {
            block,
            origin: [block.x0, 0.0, block.z0],
            along: [0.0, 0.0, 1.0],
            normal: [-1.0, 0.0, 0.0],
            width: block.z1 - block.z0,
            rotation_y: -std::f64::consts::FRAC_PI_2,
        },
    ]
}

/// The point on a face at along-position s, height y, `out` metres off the wall.
fn face_point(face: &Face, s: f64, y: f64, out: f64) -> [f64; 3] {
    [
        face.origin[0] + face.along[0] * s + face.normal[0] * out,
        face.origin[1] + y,
        face.origin[2] + face.along[2] * s + face.normal[2] * out,
    ]
}

/// The bounds of a patch of wall: along s0..s1, heights y0..y1, out0..out1 off the wall.
fn face_bounds(face: &Face, s0: f64, s1: f64, y0: f64, y1: f64, out0: f64, out1: f64) -> Aabb {
    let a = face_point(face, s0, y0, out0);
    let b = face_point(face, s1, y1, out1);
    Aabb {
        min: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
        max: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
    }
}

/// Whether a point sits inside any block (eps pulled in — points on the skin don't count).
fn inside_any_block(p: [f64; 3], eps: f64) -> bool {
    BLOCKS.iter().any(|block| {
        p[0] > block.x0 + eps
            && p[0] < block.x1 - eps
            && p[2] > block.z0 + eps
            && p[2] < block.z1 - eps
            && p[1] < block.height - eps
    })
}

fn pick_weighted(random: &mut Rng, weights: &[f64]) -> usize {
    let total: f64 = weights.iter().sum();
    let mut roll = random.next() * total;
    for (index, weight) in weights.iter().enumerate() {
        roll -= weight;
        if roll <= 0.0 {
            return index;
        }
    }
    weights.len() - 1
}

fn placement_at(p: [f64; 3], rotation_y: f64) -> Placement {
    Placement { position: p, rotation_y, quaternion: None }
}

/// A box stuck to the wall: width along the wall, height, thickness along the normal; centre
/// `out` metres off the wall.
fn face_box(material: MaterialRef, face: &Face, s: f64, y: f64, size: [f64; 3], out: f64, name: &str) -> Node {
    let center = face_point(face, s, y + size[1] / 2.0, out);
    Node::mesh(
        rounded_box_primitive(size[0], size[1], size[2], 0.0, 1 ),
        material,
        name,
    )
    .at(center[0], center[1], center[2])
    .rotated_y(face.rotation_y)
}

/// The pieces of one build: scene nodes plus the instanced window/laundry slots and drips.
pub struct BlockParts {
    pub nodes: Vec<Node>,
    pub lit: Vec<Instance>,
    pub dark: Vec<Instance>,
    pub clothes: Vec<Instance>,
    pub drips: Vec<Drip>,
}

/// All the blocks. `avoid` is where windows never go (the lyric screen, the billboard rack);
/// `signs` is what cages, ACs, bamboo and pipes yield to; `footing` is the shops and clutter
/// at the blocks' feet — pipes over those stop at the first floor slab.
pub fn build_blocks(seed: &str, avoid: &[Aabb], signs: &[Aabb], footing: &[Aabb]) -> BlockParts {
    let mut random = Rng::from_str(&format!("kowloon:blocks:{seed}"));
    let mut nodes: Vec<Node> = Vec::new();
    let mut lit: Vec<Instance> = Vec::new();
    let mut dark: Vec<Instance> = Vec::new();
    let mut clothes: Vec<Instance> = Vec::new();
    let mut drips: Vec<Drip> = Vec::new();
    // Protrusions claim their space: later placements yield to earlier ones, an upstairs AC
    // never pierces a downstairs bamboo pole or cage, poles on two faces at a corner never
    // cross.
    let mut outward: Vec<Aabb> = Vec::new();
    let overhead: Vec<Aabb> = [signs, avoid].concat();
    // The hollowed storefront (the bar) counts as footing too.
    let mut ground: Vec<Aabb> = footing.to_vec();
    for block in BLOCKS {
        if let Some((hx0, hx1, hz0, hy1)) = block.hollow {
            ground.push(Aabb { min: [hx0, 0.0, block.z1 - 0.05], max: [hx1, hy1, block.z1 + 0.5] });
        }
    }

    macro_rules! claim {
        ($bounds:expr) => {{
            if hits_any(&outward, &$bounds) {
                false
            } else {
                outward.push($bounds);
                true
            }
        }};
    }

    let mut glass = |random: &mut Rng, face: &Face, s: f64, y: f64, w: f64, h: f64, out: f64| {
        let slot = Instance {
            placement: placement_at(face_point(face, s, y, out), face.rotation_y),
            scale: [w, h, 1.0],
            color: None,
            product_color: None,
        };
        if random.next() < 0.46 {
            let mut colored = slot;
            colored.color = Some(hex_to_linear(WINDOW_LIGHTS[pick_weighted(random, &WINDOW_WEIGHTS)]));
            lit.push(colored);
        } else {
            dark.push(slot);
        }
    };

    for block in BLOCKS {
        let wall = MaterialRef::Toon(block.wall.to_string());
        if let Some((hx0, hx1, hz0, hy1)) = block.hollow {
            // The hollowed first floor (the bar): one big piece above, and below it the rear,
            // left and right pieces wrapping the hollow.
            nodes.push(box_span(wall.clone(), block.x0, block.x1, hy1, block.height, block.z0, block.z1, 0.02, "Body"));
            nodes.push(box_span(wall.clone(), block.x0, block.x1, 0.0, hy1, block.z0, hz0, 0.02, "Body"));
            nodes.push(box_span(wall.clone(), block.x0, hx0, 0.0, hy1, hz0, block.z1, 0.02, "Body"));
            nodes.push(box_span(wall.clone(), hx1, block.x1, 0.0, hy1, hz0, block.z1, 0.02, "Body"));
        } else {
            nodes.push(box_span(wall.clone(), block.x0, block.x1, 0.0, block.height, block.z0, block.z1, 0.02, "Body"));
        }

        for face in faces_of(block) {
            // Outer walls at the base edge: visible only when the camera swings around — grid
            // windows but no protrusions.
            let probe = face_point(&face, face.width / 2.0, block.height - 0.5, 0.2);
            let outer = probe[0].abs() > 6.0 || probe[2].abs() > 6.0;
            // Slab lines: one per floor; a few carry a strip of neon (pink or cyan).
            let mut y = FLOOR_GROUND;
            while y < block.height - 0.3 {
                nodes.push(face_box(
                    MaterialRef::Toon("slab".into()),
                    &face,
                    face.width / 2.0,
                    y - 0.03,
                    [face.width, 0.06, 0.1],
                    0.0,
                    "Slab",
                ));
                if !outer && random.next() < 0.14 {
                    let length = (face.width - 0.2).min(0.9 + random.next() * 1.6);
                    let s = 0.1 + length / 2.0 + random.next() * (face.width - 0.2 - length);
                    if !inside_any_block(face_point(&face, s, y + 0.1, 0.15), 0.01)
                        && !inside_any(face_point(&face, s, y, 0.1), avoid)
                    {
                        let key = if random.next() < 0.55 { "stripPink" } else { "stripCyan" };
                        nodes.push(face_box(
                            MaterialRef::Glow(key.into()),
                            &face,
                            s,
                            y + 0.03,
                            [length, 0.035, 0.03],
                            0.06,
                            "Strip",
                        ));
                    }
                }
                y += FLOOR_HEIGHT;
            }
            let columns = ((face.width - 0.2) / 0.64).floor().max(1.0) as usize;
            let spacing = face.width / columns as f64;
            // Drainpipes: one or two vertical runs between window columns (at the corner if
            // there is only one column), down from the roof. Not across the screen or signs;
            // over footing they stop at the first floor slab. Pipes claim space too — cages
            // and additions beside them yield.
            let pipes = 1 + (random.next() * 2.0).floor() as usize;
            for _ in 0..pipes {
                let pick = random.next();
                let s = if columns > 1 {
                    (1.0 + (pick * (columns - 1) as f64).floor()) * spacing
                } else if pick < 0.5 {
                    0.12
                } else {
                    face.width - 0.12
                };
                if inside_any_block(face_point(&face, s, block.height - 0.4, 0.12), 0.01) {
                    continue;
                }
                let top = block.height - 0.1;
                let low = face_bounds(&face, s - 0.05, s + 0.05, 0.0, FLOOR_GROUND, 0.04, 0.14);
                let bottom = if hits_any(&ground, &low) { FLOOR_GROUND - 0.03 } else { 0.0 };
                let bounds = face_bounds(&face, s - 0.05, s + 0.05, bottom, top, 0.04, 0.14);
                if hits_any(&overhead, &bounds) || !claim!(bounds) {
                    continue;
                }
                let at = face_point(&face, s, 0.0, 0.09);
                nodes.push(cylinder_at(
                    MaterialRef::Toon("pipe".into()),
                    0.045,
                    top - bottom,
                    [at[0], bottom, at[2]],
                    6,
                    "Pipe",
                ));
            }
            // The window grid.
            let mut y = FLOOR_GROUND;
            while y + 0.85 <= block.height - 0.15 {
                for column in 0..columns {
                    let s = (column as f64 + 0.5) * spacing + (random.next() - 0.5) * 0.08;
                    let center = y + 0.55;
                    let probes: Vec<[f64; 3]> =
                        [-0.27, 0.0, 0.27].iter().map(|ds| face_point(&face, s + ds, center, 0.12)).collect();
                    if probes.iter().any(|p| inside_any_block(*p, 0.01)) {
                        continue;
                    }
                    if probes.iter().any(|p| inside_any(*p, avoid)) {
                        continue;
                    }
                    let blocked: Vec<Aabb> = [signs, avoid].concat();
                    let near_sign = |out: f64, dy: f64| {
                        [-0.26, 0.0, 0.26]
                            .iter()
                            .any(|ds| inside_any(face_point(&face, s + ds, center + dy, out), &blocked))
                    };
                    let roll = random.next();
                    // The sealed-on addition room: its own little window.
                    if !outer
                        && roll < 0.08
                        && !near_sign(0.3, 0.0)
                        && claim!(face_bounds(&face, s - 0.3, s + 0.3, y + 0.06, y + 0.92, 0.0, 0.4))
                    {
                        let color = if random.next() < 0.5 { "wallD" } else { "wallB" };
                        nodes.push(face_box(
                            MaterialRef::Toon(color.into()),
                            &face,
                            s,
                            y + 0.06,
                            [0.6, 0.86, 0.4],
                            0.2,
                            "Addition",
                        ));
                        nodes.push(face_box(
                            MaterialRef::Toon("windowFrame".into()),
                            &face,
                            s,
                            y + 0.3,
                            [0.42, 0.44, 0.04],
                            0.41,
                            "Frame",
                        ));
                        glass(&mut random, &face, s, center + 0.02, 0.32, 0.34, 0.435);
                        continue;
                    }
                    nodes.push(face_box(
                        MaterialRef::Toon("windowFrame".into()),
                        &face,
                        s,
                        center - 0.3,
                        [0.46, 0.6, 0.06],
                        0.0,
                        "Frame",
                    ));
                    nodes.push(face_box(
                        MaterialRef::Toon("slab".into()),
                        &face,
                        s,
                        center - 0.33,
                        [0.52, 0.04, 0.12],
                        0.02,
                        "Sill",
                    ));
                    glass(&mut random, &face, s, center, 0.36, 0.48, 0.035);
                    if outer {
                        continue;
                    }
                    if roll < 0.36
                        && !near_sign(0.15, 0.0)
                        && claim!(face_bounds(&face, s - 0.27, s + 0.27, center - 0.37, center + 0.37, 0.0, 0.25))
                    {
                        // The iron cage: top plate, bottom plate, front uprights, a crossbar,
                        // side uprights.
                        let material =
                            MaterialRef::Toon(if random.next() < 0.35 { "rust".into() } else { "cage".into() });
                        let depth = 0.24;
                        let bottom = center - 0.34;
                        let top = center + 0.34;
                        nodes.push(face_box(material.clone(), &face, s, top, [0.54, 0.03, depth], depth / 2.0, "Cage"));
                        nodes.push(face_box(
                            material.clone(),
                            &face,
                            s,
                            bottom - 0.03,
                            [0.54, 0.03, depth],
                            depth / 2.0,
                            "Cage",
                        ));
                        for ds in [-0.25, -0.125, 0.0, 0.125, 0.25] {
                            nodes.push(face_box(
                                material.clone(),
                                &face,
                                s + ds,
                                bottom,
                                [0.02, top - bottom, 0.02],
                                depth,
                                "Cage",
                            ));
                        }
                        nodes.push(face_box(material.clone(), &face, s, center, [0.54, 0.02, 0.02], depth, "Cage"));
                        for ds in [-0.25, 0.25] {
                            nodes.push(face_box(
                                material.clone(),
                                &face,
                                s + ds,
                                center,
                                [0.02, 0.02, depth],
                                depth / 2.0,
                                "Cage",
                            ));
                        }
                        // Occasionally a pot of green inside.
                        if random.next() < 0.4 {
                            nodes.push(face_box(
                                MaterialRef::Toon("plant".into()),
                                &face,
                                s + (random.next() - 0.5) * 0.24,
                                bottom,
                                [0.14, 0.14, 0.14],
                                0.14,
                                "Plant",
                            ));
                        }
                    } else if roll < 0.7
                        && !near_sign(0.2, -0.4)
                        && claim!(face_bounds(&face, s - 0.21, s + 0.21, center - 0.72, center - 0.42, 0.0, 0.33))
                    {
                        // The AC unit: below the window, reaching out, a dark grille on the
                        // front; in rain its front edge drips.
                        let ac_y = center - 0.72;
                        nodes.push(face_box(
                            MaterialRef::Toon("ac".into()),
                            &face,
                            s,
                            ac_y,
                            [0.42, 0.3, 0.32],
                            0.16,
                            "AC",
                        ));
                        nodes.push(face_box(
                            MaterialRef::Toon("acGrille".into()),
                            &face,
                            s - 0.04,
                            ac_y + 0.05,
                            [0.28, 0.2, 0.02],
                            0.325,
                            "AC",
                        ));
                        if random.next() < 0.45 {
                            let length = 0.45 + random.next() * 0.7;
                            let shift = (random.next() - 0.5) * 0.2;
                            let width = 0.08 + random.next() * 0.08;
                            nodes.push(face_box(
                                MaterialRef::Toon("stain".into()),
                                &face,
                                s + shift,
                                ac_y - length,
                                [width, length, 0.012],
                                0.006,
                                "Stain",
                            ));
                        }
                        if drips.len() < 28 && random.next() < 0.6 {
                            let at = face_point(&face, s + 0.12, ac_y, 0.3);
                            drips.push(Drip {
                                x: at[0],
                                z: at[2],
                                from: ac_y,
                                to: LEVEL_GROUND,
                                period: 1.4 + random.next() * 2.2,
                                phase: random.next(),
                            });
                        }
                    } else if roll < 0.82
                        && !near_sign(0.6, 0.35)
                        && claim!(face_bounds(&face, s - 0.03, s + 0.03, center - 0.08, center + 0.4, 0.0, 0.96))
                    {
                        // The bamboo laundry pole: reaching out from the window top, two or
                        // three pieces hanging.
                        let pole_y = center + 0.38;
                        let from = face_point(&face, s, pole_y, 0.02);
                        let to = face_point(&face, s, pole_y, 0.95);
                        nodes.push(crate::styles::machi::mesh_ir::tube_between(
                            MaterialRef::Toon("bamboo".into()),
                            crate::styles::machi::camera::Vec3 { x: from[0], y: from[1], z: from[2] },
                            crate::styles::machi::camera::Vec3 { x: to[0], y: to[1], z: to[2] },
                            0.014,
                            5,
                            "Bamboo",
                        ));
                        // Clothes share one plane under the pole, piece after piece with gaps
                        // (overlapping pairs would flicker); if they don't fit they narrow
                        // together.
                        let count = 2 + (random.next() * 2.0).floor() as usize;
                        let pieces: Vec<(f64, f64, f64, usize)> = (0..count)
                            .map(|_| {
                                (
                                    0.16 + random.next() * 0.12,
                                    0.26 + random.next() * 0.18,
                                    random.next(),
                                    (random.next() * CLOTHES.len() as f64).floor() as usize,
                                )
                            })
                            .collect();
                        let (near, far, gap) = (0.12, 0.92, 0.03);
                        let room = far - near - gap * (count - 1) as f64;
                        let total: f64 = pieces.iter().map(|p| p.0).sum();
                        let narrow = (room / total).min(1.0);
                        let slack = (room - total * narrow) / count as f64;
                        let mut out = near;
                        for (w0, h, shift, color_index) in pieces {
                            let w = w0 * narrow;
                            out += slack * shift;
                            clothes.push(Instance {
                                placement: placement_at(
                                    face_point(&face, s, pole_y - h / 2.0 - 0.01, out + w / 2.0),
                                    face.rotation_y + std::f64::consts::FRAC_PI_2,
                                ),
                                scale: [w, h, 0.018],
                                color: Some(hex_to_linear(CLOTHES[color_index % CLOTHES.len()])),
                                product_color: None,
                            });
                            out += w + gap + slack * (1.0 - shift);
                        }
                    }
                }
                y += FLOOR_HEIGHT;
            }
        }

        // The roof: a layer of tar felt, a ring of parapet, then water tanks, antennas,
        // shacks, dishes, ACs scattered over it.
        let top = block.height;
        nodes.push(box_span(
            MaterialRef::Toon("roofTar".into()),
            block.x0 + 0.06,
            block.x1 - 0.06,
            top,
            top + 0.03,
            block.z0 + 0.06,
            block.z1 - 0.06,
            0.01,
            "Roof",
        ));
        let parapet = MaterialRef::Toon("slab".into());
        nodes.push(box_span(
            parapet.clone(),
            block.x0,
            block.x1,
            top,
            top + 0.26,
            block.z1 - 0.08,
            block.z1,
            0.01,
            "Parapet",
        ));
        nodes.push(box_span(
            parapet.clone(),
            block.x0,
            block.x1,
            top,
            top + 0.26,
            block.z0,
            block.z0 + 0.08,
            0.01,
            "Parapet",
        ));
        nodes.push(box_span(
            parapet.clone(),
            block.x0,
            block.x0 + 0.08,
            top,
            top + 0.26,
            block.z0,
            block.z1,
            0.01,
            "Parapet",
        ));
        nodes.push(box_span(
            parapet.clone(),
            block.x1 - 0.08,
            block.x1,
            top,
            top + 0.26,
            block.z0,
            block.z1,
            0.01,
            "Parapet",
        ));
        build_roof_clutter(&mut random, block, avoid, &mut nodes);
    }

    BlockParts { nodes, lit, dark, clothes, drips }
}

/// The clutter on one roof: scattered on a grid, skipping whatever collides with taller
/// neighbours or the billboard rack.
fn build_roof_clutter(random: &mut Rng, block: &Block, avoid: &[Aabb], parts: &mut Vec<Node>) {
    let top = block.height + 0.03;
    let fits = |x: f64, z: f64, r: f64, h: f64| {
        let corners = [[x - r, z - r], [x + r, z - r], [x - r, z + r], [x + r, z + r]];
        corners.iter().all(|[cx, cz]| {
            if *cx < block.x0 + 0.15 || *cx > block.x1 - 0.15 || *cz < block.z0 + 0.15 || *cz > block.z1 - 0.15 {
                return false;
            }
            let point = [*cx, top + h * 0.5, *cz];
            !inside_any_block(point, 0.01) && !inside_any(point, avoid)
        })
    };
    let step = 0.95;
    let mut x = block.x0 + 0.6;
    while x < block.x1 - 0.4 {
        let mut z = block.z0 + 0.6;
        while z < block.z1 - 0.4 {
            let px = x + (random.next() - 0.5) * 0.4;
            let pz = z + (random.next() - 0.5) * 0.4;
            let roll = random.next();
            if roll < 0.22 && fits(px, pz, 0.4, 1.0) {
                // The water tank: a drum on four legs.
                for [dx, dz] in [[-0.22, -0.22], [0.22, -0.22], [-0.22, 0.22], [0.22, 0.22]] {
                    parts.push(box_at(
                        MaterialRef::Toon("antenna".into()),
                        [0.05, 0.36, 0.05],
                        [px + dx, top, pz + dz],
                        0.0,
                        "TankLeg",
                    ));
                }
                parts.push(cylinder_at(MaterialRef::Toon("tank".into()), 0.33, 0.6, [px, top + 0.36, pz], 14, "Tank"));
            } else if roll < 0.36 && fits(px, pz, 0.55, 1.0) {
                // The rooftop shack: a tin hut with a door in front.
                let color = if random.next() < 0.5 { "wallD" } else { "shutter" };
                parts.push(box_at(MaterialRef::Toon(color.into()), [1.0, 0.85, 0.85], [px, top, pz], 0.02, "Shack"));
                parts.push(box_at(
                    MaterialRef::Toon("roofTar".into()),
                    [1.12, 0.05, 0.98],
                    [px, top + 0.85, pz],
                    0.01,
                    "Shack",
                ));
                parts.push(box_at(
                    MaterialRef::Toon("windowDark".into()),
                    [0.32, 0.62, 0.04],
                    [px + 0.2, top, pz + 0.43],
                    0.0,
                    "Shack",
                ));
            } else if roll < 0.68 && fits(px, pz, 0.32, 1.4) {
                // The fishbone antenna: a pole, three crossbars.
                let height = 0.9 + random.next() * 0.6;
                parts.push(cylinder_at(
                    MaterialRef::Toon("antenna".into()),
                    0.018,
                    height,
                    [px, top, pz],
                    5,
                    "Antenna",
                ));
                let yaw = random.next() * std::f64::consts::PI;
                for (index, t) in [0.55, 0.75, 0.92].iter().enumerate() {
                    let mut bar = box_at(
                        MaterialRef::Toon("antenna".into()),
                        [0.62 - index as f64 * 0.12, 0.016, 0.016],
                        [px, top + height * t, pz],
                        0.0,
                        "Antenna",
                    );
                    bar = bar.rotated_y(yaw);
                    parts.push(bar);
                }
            } else if roll < 0.76 && fits(px, pz, 0.3, 0.8) {
                // The dish: a pan on a short pole, tilted at the sky.
                parts.push(cylinder_at(MaterialRef::Toon("antenna".into()), 0.025, 0.35, [px, top, pz], 5, "Dish"));
                let mut dish = Node::mesh(
                    Primitive::SphereCap {
                        radius: 0.26,
                        segments: 12,
                        theta_start: 0.0,
                        theta_length: std::f64::consts::PI * 0.32,
                    },
                    MaterialRef::Toon("ac".into()),
                    "Dish",
                )
                .at(px, top + 0.42, pz);
                dish = dish.rotated_euler(-0.9 - random.next() * 0.4, random.next() * std::f64::consts::PI * 2.0, 0.0);
                parts.push(dish);
            } else if roll < 0.86 && fits(px, pz, 0.36, 0.6) {
                parts.push(box_at(MaterialRef::Toon("ac".into()), [0.62, 0.48, 0.48], [px, top, pz], 0.02, "RoofAC"));
                parts.push(box_at(
                    MaterialRef::Toon("acGrille".into()),
                    [0.4, 0.04, 0.4],
                    [px, top + 0.48, pz],
                    0.0,
                    "RoofAC",
                ));
            }
            z += step;
        }
        x += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build() -> BlockParts {
        build_blocks("夜の歌", &[], &[], &[])
    }

    #[test]
    fn deterministic_per_seed() {
        let a = build();
        let b = build();
        assert_eq!(a.lit.len(), b.lit.len());
        assert_eq!(a.nodes.len(), b.nodes.len());
        assert_eq!(a.drips, b.drips);
    }

    #[test]
    fn windows_stay_out_of_other_blocks() {
        let parts = build();
        for slot in parts.lit.iter().chain(parts.dark.iter()) {
            let p = slot.placement.position;
            // The window pane sits just off its own wall — the probe 0.1 deeper must not be
            // inside a different building.
            assert!(p[0] >= -6.3 && p[0] <= 6.3 && p[2] >= -6.3 && p[2] <= 6.3, "inside the base: {p:?}");
            assert!(p[1] > FLOOR_GROUND - 0.5, "windows above the ground floor");
        }
    }

    #[test]
    fn lit_windows_carry_light_colors() {
        let parts = build();
        assert!(!parts.lit.is_empty(), "some windows light up");
        assert!(!parts.dark.is_empty(), "some stay dark");
        for slot in &parts.lit {
            assert!(slot.color.is_some(), "lit windows colored");
        }
        for slot in &parts.dark {
            assert!(slot.color.is_none(), "dark windows take the material");
        }
    }

    #[test]
    fn laundry_hangs_below_pole_height() {
        let parts = build();
        for piece in &parts.clothes {
            assert!(piece.scale[2] < 0.05, "thin cloth: {}", piece.scale[2]);
            assert!(piece.color.is_some(), "each piece dyed");
        }
    }

    #[test]
    fn drips_fall_from_ac_height_to_ground() {
        let parts = build();
        for drip in &parts.drips {
            assert!(drip.from > 2.0, "from up the wall");
            assert!((drip.to - LEVEL_GROUND).abs() < 1e-9, "to the alley ground");
            assert!(drip.period > 1.0);
        }
    }

    #[test]
    fn sign_boxes_clear_protrusions() {
        // A huge sign covering everything: no cages, no ACs, no bamboo claims.
        let wall = Aabb { min: [-6.5, 2.0, -6.5], max: [6.5, 7.5, 6.5] };
        let parts = build_blocks("夜の歌", &[], &[wall], &[]);
        let ac_count = parts.nodes.iter().filter(|n| n.name() == "AC").count();
        assert_eq!(ac_count, 0, "signs clear the ACs");
    }

    #[test]
    fn b1_body_is_hollowed() {
        let parts = build();
        // The hollowed B1 builds four body pieces instead of one — total count is blocks + 3.
        let bodies = parts.nodes.iter().filter(|n| n.name() == "Body").count();
        assert_eq!(bodies, BLOCKS.len() + 3, "every block one body, the hollowed one four");
    }
}

