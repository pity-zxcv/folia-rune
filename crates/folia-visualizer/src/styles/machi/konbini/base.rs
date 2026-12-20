// Port of machi/scenes/konbini/base.ts — the "Base" group: the layered miniature plinth
// (asphalt top, gravel, soil, dark trim), the two roads, curbs, the store's concrete lot and
// the far sidewalks, the zebra crossings and edge lines as one instanced mesh, the manhole
// and drainage grates. Road and lot top surfaces are separate thin plates (dynamic — the wet
// material swaps onto them).

use super::layout::{
    BASE_HALF, LEVEL_LOT, LEVEL_ROAD, ROAD_CURB_WIDTH, ROAD_EDGE_LINE_INSET, ROAD_INNER, ROAD_OUTER, ground_height_at,
};
use crate::styles::machi::mesh_ir::{
    Instance, MaterialRef, Node, Placement, Primitive, box_span, cylinder_at, surface, rounded_box_primitive
};

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

/// The shared plinth: three strata plus the dark trim frame, corners rounded.
pub fn build_plinth() -> Node {
    let size = BASE_HALF * 2.0;
    let layers = [("plinthTop", -0.1, 0.0, 0.0), ("plinthMid", -0.3, -0.1, 0.012), ("plinthLow", -0.52, -0.3, 0.006)];
    let mut parts: Vec<Node> = layers
        .iter()
        .map(|(role, y0, y1, inset)| {
            let width = size - inset * 2.0;
            // Upstream builds the strata with mesh(roundedBox(w, h, w, radius, 3))
            // at the layer midpoint — three corner segments, not box_at's two.
            Node::mesh(
                rounded_box_primitive(width, y1 - y0, width, 0.12, 3),
                toon(role),
                &format!("Plinth/{role}"),
            )
            .at(0.0, (y0 + y1) / 2.0, 0.0)
        })
        .collect();
    parts.push(
        Node::mesh(rounded_box_primitive(size + 0.08, 0.1, size + 0.08, 0.12 + 0.04, 3), toon("plinthTrim"), "Plinth/trim")
            .at(0.0, -0.6 + 0.05, 0.0),
    );
    Node::group("Base/Plinth", parts)
}

/// The store-side lot and the far sidewalks: raised concrete slabs edged with curbstones.
fn build_lots() -> Node {
    let h = BASE_HALF;
    let slabs: [[f64; 4]; 4] = [
        [-h, ROAD_INNER, -h, ROAD_INNER],
        [ROAD_OUTER, h, -h, ROAD_INNER],
        [-h, ROAD_INNER, ROAD_OUTER, h],
        [ROAD_OUTER, h, ROAD_OUTER, h],
    ];
    let mut parts: Vec<Node> = Vec::new();
    for (index, [x0, x1, z0, z1]) in slabs.iter().enumerate() {
        parts.push(box_span(
            toon("concrete"),
            x0 + 0.002,
            x1 - 0.002,
            LEVEL_ROAD,
            LEVEL_LOT - 0.004,
            z0 + 0.002,
            z1 - 0.002,
            0.01,
            &format!("Lot/slab{index}"),
        ));
    }
    // Curbs: along the road-facing edges, a touch higher than the lot.
    let c = ROAD_CURB_WIDTH;
    let curb_top = LEVEL_LOT + 0.012;
    let curbs: [[f64; 4]; 8] = [
        [-h, ROAD_INNER, ROAD_INNER - c, ROAD_INNER],
        [ROAD_INNER - c, ROAD_INNER, -h, ROAD_INNER],
        [ROAD_OUTER, h, ROAD_INNER - c, ROAD_INNER],
        [ROAD_OUTER, ROAD_OUTER + c, -h, ROAD_INNER],
        [-h, ROAD_INNER, ROAD_OUTER, ROAD_OUTER + c],
        [ROAD_INNER - c, ROAD_INNER, ROAD_OUTER, h],
        [ROAD_OUTER, h, ROAD_OUTER, ROAD_OUTER + c],
        [ROAD_OUTER, ROAD_OUTER + c, ROAD_OUTER, h],
    ];
    for (index, [x0, x1, z0, z1]) in curbs.iter().enumerate() {
        parts.push(box_span(toon("curb"), *x0, *x1, LEVEL_ROAD, curb_top, *z0, *z1, 0.02, &format!("Lot/curb{index}")));
    }
    Node::group("Base/Lots", parts)
}

/// A paint bar: centre, footprint.
struct Bar {
    x: f64,
    z: f64,
    w: f64,
    d: f64,
}

/// Zebra crossings, edge lines and stop lines: one white paint, one instanced mesh.
fn build_road_paint() -> Node {
    let h = BASE_HALF;
    let mut bars: Vec<Bar> = Vec::new();
    // The front road's zebra crossing: stripes along x, stepping along z.
    let cross_a = (0.15, 1.95);
    let mut z = ROAD_INNER + 0.42;
    while z < ROAD_OUTER - 0.3 {
        bars.push(Bar { x: (cross_a.0 + cross_a.1) / 2.0, z: z + 0.2, w: cross_a.1 - cross_a.0, d: 0.4 });
        z += 0.8;
    }
    // The right road's zebra crossing.
    let cross_b = (-0.95, 0.85);
    let mut x = ROAD_INNER + 0.42;
    while x < ROAD_OUTER - 0.3 {
        bars.push(Bar { x: x + 0.2, z: (cross_b.0 + cross_b.1) / 2.0, w: 0.4, d: cross_b.1 - cross_b.0 });
        x += 0.8;
    }
    // Edge lines, broken at the crossings.
    let inset = ROAD_EDGE_LINE_INSET;
    let line_width = 0.1;
    for (x0, x1) in [(-h, cross_a.0 - 0.3), (cross_a.1 + 0.3, ROAD_INNER - 0.1)] {
        bars.push(Bar { x: (x0 + x1) / 2.0, z: ROAD_INNER + inset, w: x1 - x0, d: line_width });
        bars.push(Bar { x: (x0 + x1) / 2.0, z: ROAD_OUTER - inset, w: x1 - x0, d: line_width });
    }
    for (z0, z1) in [(-h, cross_b.0 - 0.3), (cross_b.1 + 0.3, ROAD_INNER - 0.1)] {
        bars.push(Bar { x: ROAD_INNER + inset, z: (z0 + z1) / 2.0, w: line_width, d: z1 - z0 });
        bars.push(Bar { x: ROAD_OUTER - inset, z: (z0 + z1) / 2.0, w: line_width, d: z1 - z0 });
    }
    // Stop lines: a thick bar ahead of each crossing.
    bars.push(Bar {
        x: cross_a.0 - 0.45,
        z: (ROAD_INNER + ROAD_OUTER) / 2.0 + 0.85,
        w: 0.3,
        d: (ROAD_OUTER - ROAD_INNER) / 2.0 - 0.2,
    });
    bars.push(Bar {
        x: (ROAD_INNER + ROAD_OUTER) / 2.0 - 0.85,
        z: cross_b.0 - 0.45,
        w: (ROAD_OUTER - ROAD_INNER) / 2.0 - 0.2,
        d: 0.3,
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
    Node::Instanced {
        primitive: Primitive::Plane { width: 1.0, depth: 1.0 },
        material: toon("roadPaint"),
        instances,
        name: "Base/RoadPaint".to_string(),
        cast_shadow: false,
        receive_shadow: true,
    }
}

/// The manhole and the drainage grates along the store-side curbs.
fn build_fixtures() -> Node {
    let mut parts: Vec<Node> = Vec::new();
    parts.push(
        cylinder_at(
            toon("darkMetal"),
            0.36,
            0.02,
            [-2.4, LEVEL_ROAD, (ROAD_INNER + ROAD_OUTER) / 2.0 + 0.3],
            24,
            "Manhole",
        )
        .no_cast_shadow(),
    );
    // Grates: one every metre along the store-front curb, then along the right-side curb.
    let mut instances: Vec<Instance> = Vec::new();
    let mut x = -5.4;
    while x < ROAD_INNER - 0.6 && instances.len() < 7 {
        instances.push(Instance {
            placement: Placement {
                position: [x, LEVEL_ROAD + 0.006, ROAD_INNER + 0.13],
                rotation_y: 0.0,
                quaternion: None,
            },
            scale: [1.0; 3],
            color: None,
            product_color: None,
        });
        x += 1.1;
    }
    let mut z = -5.4;
    while z < ROAD_INNER - 0.6 && instances.len() < 14 {
        instances.push(Instance {
            placement: Placement {
                position: [ROAD_INNER + 0.13, LEVEL_ROAD + 0.006, z],
                rotation_y: std::f64::consts::FRAC_PI_2,
                quaternion: None,
            },
            scale: [1.0; 3],
            color: None,
            product_color: None,
        });
        z += 1.1;
    }
    parts.push(Node::Instanced {
        primitive: rounded_box_primitive(0.7, 0.012, 0.22, 0.004, 1 ),
        material: toon("darkMetal"),
        instances,
        name: "Grates".to_string(),
        cast_shadow: false,
        receive_shadow: true,
    });
    Node::group("Base/Fixtures", parts)
}

/// The base group: plinth, lots, paint, fixtures, and the dynamic top surfaces.
pub fn build_base() -> Node {
    let h = BASE_HALF;
    let road_surface = surface(toon("asphalt"), -h, h, -h, h, LEVEL_ROAD, "Surface/road");
    let lot_surfaces = vec![
        surface(
            toon("concrete"),
            -h,
            ROAD_INNER - ROAD_CURB_WIDTH,
            -h,
            ROAD_INNER - ROAD_CURB_WIDTH,
            LEVEL_LOT,
            "Surface/lot",
        ),
        surface(toon("concrete"), ROAD_OUTER + ROAD_CURB_WIDTH, h, -h, ROAD_INNER, LEVEL_LOT, "Surface/farRight"),
        surface(toon("concrete"), -h, ROAD_INNER, ROAD_OUTER + ROAD_CURB_WIDTH, h, LEVEL_LOT, "Surface/farFront"),
        surface(
            toon("concrete"),
            ROAD_OUTER + ROAD_CURB_WIDTH,
            h,
            ROAD_OUTER + ROAD_CURB_WIDTH,
            h,
            LEVEL_LOT,
            "Surface/farCorner",
        ),
    ];
    let mut surface_nodes = vec![road_surface];
    surface_nodes.extend(lot_surfaces);
    Node::group(
        "Base",
        vec![
            build_plinth(),
            build_lots(),
            build_road_paint(),
            build_fixtures(),
            Node::group("Base/Surfaces", surface_nodes),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_has_all_sections() {
        let base = build_base();
        for section in ["Base/Plinth", "Base/Lots", "Base/RoadPaint", "Base/Fixtures", "Base/Surfaces"] {
            assert!(base.find(section).is_some(), "missing {section}");
        }
    }

    #[test]
    fn zebra_crossings_break_the_edge_lines() {
        let base = build_base();
        let paint = base.find("Base/RoadPaint").unwrap();
        match paint {
            Node::Instanced { instances, .. } => {
                // 4+4 zebra stripes, 4+4 edge-line segments, 2 stop lines.
                assert_eq!(instances.len(), 18, "paint bars exactly as the original");
                // All paint sits just above the road.
                for instance in instances {
                    assert!((instance.placement.position[1] - (LEVEL_ROAD + 0.006)).abs() < 1e-9);
                }
            }
            _ => panic!("road paint is instanced"),
        }
    }

    #[test]
    fn grates_follow_the_store_curb() {
        let base = build_base();
        let grates = base.find("Grates").unwrap();
        match grates {
            Node::Instanced { instances, .. } => {
                assert!(instances.len() >= 10, "grates line both curbs: {}", instances.len());
                // The second run rotates 90°.
                assert!(instances.iter().any(|i| i.placement.rotation_y != 0.0));
            }
            _ => panic!("grates instanced"),
        }
    }

    #[test]
    fn surfaces_are_dynamic() {
        let base = build_base();
        let road = base.find("Surface/road").unwrap();
        match road {
            Node::Mesh { dynamic, .. } => assert!(*dynamic, "the wet-material swap target stays dynamic"),
            _ => panic!("surface mesh"),
        }
    }

    #[test]
    fn ground_height_uses_layout() {
        // Sanity: the module's ground height matches the layout table used elsewhere.
        assert!(ground_height_at(-2.0, -2.0) > 3.0);
    }
}
