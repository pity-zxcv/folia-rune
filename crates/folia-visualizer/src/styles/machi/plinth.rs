// Port of machi/engine/geometry/plinth.ts — the base all three scenes share: the layered
// miniature plinth (gravel, soil, dark trim frame, corners rounded) and the thin top-surface
// plates the wet-ground material swaps onto. NOTE: konbini/base.rs currently carries an inlined
// copy of build_plinth from its own port — new consumers (station, kowloon) should use this
// shared module; the konbini copy can be deduped later.

use crate::styles::machi::mesh_ir::{MaterialRef, Node, rounded_box_primitive, surface};

/// The plinth: 12m square, 0.6m deep, its top the road plane (y = 0).
pub const MACHI_BASE_HALF: f64 = 6.0;
pub const MACHI_BASE_DEPTH: f64 = 0.6;
pub const MACHI_BASE_RADIUS: f64 = 0.12;

/// The surface plates hover a hair above their plane to avoid z-fighting the paint.
pub const SURFACE_LIFT: f64 = 0.002;

fn toon(key: &str) -> MaterialRef {
    MaterialRef::Toon(key.to_string())
}

/// The plinth: three strata plus the dark trim frame, corners rounded.
pub fn build_plinth() -> Node {
    let size = MACHI_BASE_HALF * 2.0;
    let layers = [("plinthTop", -0.1, 0.0, 0.0), ("plinthMid", -0.3, -0.1, 0.012), ("plinthLow", -0.52, -0.3, 0.006)];
    let mut parts: Vec<Node> = layers
        .iter()
        .map(|(role, y0, y1, inset)| {
            let width = size - inset * 2.0;
            Node::mesh(
                rounded_box_primitive(width, y1 - y0, width, MACHI_BASE_RADIUS, 3),
                toon(role),
                &format!("Plinth/{role}"),
            )
            .at(0.0, (y0 + y1) / 2.0, 0.0)
        })
        .collect();
    // The trim ring sticks out 4cm and rounds a little wider than the strata.
    parts.push(
        Node::mesh(
            rounded_box_primitive(size + 0.08, 0.1, size + 0.08, MACHI_BASE_RADIUS + 0.04, 3),
            toon("plinthTrim"),
            "Plinth/trim",
        )
        .at(0.0, -MACHI_BASE_DEPTH + 0.05, 0.0),
    );
    Node::group("Base/Plinth", parts)
}

/// A flat top-surface plate along x/z (x0..x1, z0..z1 at height y): the wet-ground material
/// swaps onto these, so they are dynamic pieces and never batch. Lifted SURFACE_LIFT above the
/// nominal plane — the mesh_ir `surface` helper already applies the lift.
pub fn ground_surface(material: MaterialRef, x0: f64, x1: f64, z0: f64, z1: f64, y: f64, name: &str) -> Node {
    surface(material, x0, x1, z0, z1, y, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plinth_layers_match_original_strata() {
        let plinth = build_plinth();
        assert_eq!(plinth.name(), "Base/Plinth");
        // Three strata plus the trim.
        assert_eq!(plinth.mesh_count(), 4);
        let top = plinth.find("Plinth/plinthTop").expect("top stratum");
        let _ = top;
        assert!(plinth.find("Plinth/plinthMid").is_some());
        assert!(plinth.find("Plinth/plinthLow").is_some());
        assert!(plinth.find("Plinth/trim").is_some());
    }

    #[test]
    fn base_constants_match_original() {
        assert_eq!(MACHI_BASE_HALF, 6.0);
        assert_eq!(MACHI_BASE_DEPTH, 0.6);
        assert_eq!(MACHI_BASE_RADIUS, 0.12);
        assert_eq!(SURFACE_LIFT, 0.002);
    }
}
