// Port of machi/scenes/konbini/layout.ts — the convenience-store street corner's dimensions
// in metres. Origin at the plinth centre, y up, +z forward, +x right. Geometry, lights,
// weather, signage and the camera all hang off this table — one change never needs a hunt.
// Human scale is real (door 2.1m, shelves 1.5m, freezer 2m, vending machine 1.8m), the
// storefront compressed for the miniature.

use crate::styles::machi::camera::DEG;

/// The plinth: 12m square, 0.6m thick, its top is the road surface.
pub const BASE_HALF: f64 = 6.0;
pub const BASE_DEPTH: f64 = 0.6;
pub const BASE_RADIUS: f64 = 0.12;

/// Ground heights per level.
pub const LEVEL_ROAD: f64 = 0.0;
pub const LEVEL_LOT: f64 = 0.12;
pub const LEVEL_FLOOR: f64 = 0.16;

/// The two roads: one along x in front (+z), one along z on the right (+x), meeting at the
/// front-right corner; a narrow sidewalk each outside them to the plinth edge.
pub const ROAD_INNER: f64 = 2.2;
pub const ROAD_OUTER: f64 = 5.5;
pub const ROAD_CURB_WIDTH: f64 = 0.16;
pub const ROAD_EDGE_LINE_INSET: f64 = 0.24;

/// The store fills the back-left quadrant: front and right-front are floor glass, right-back
/// plus the back and left walls are solid.
pub mod store {
    pub const X0: f64 = -5.4;
    pub const X1: f64 = 0.8;
    pub const Z0: f64 = -5.4;
    pub const Z1: f64 = 0.4;
    pub const WALL: f64 = 0.18;
    pub const WALL_HEIGHT: f64 = 3.2;
    pub const ROOF_TOP: f64 = 3.42;
    pub const PARAPET_TOP: f64 = 3.62;
    pub const OVERHANG: f64 = 0.12;
    /// The right-side glass ends here; solid wall behind it (back room, vending machines lean).
    pub const RIGHT_GLASS_END: f64 = -2.6;
    /// The solid pillar at the front's left end.
    pub const FRONT_PILLAR_END: f64 = -4.6;
    pub const GLASS_BOTTOM: f64 = 0.24;
    pub const GLASS_TOP: f64 = 2.5;
}

/// The automatic door (front, right of centre, two panels parting).
pub mod door {
    pub const X0: f64 = -1.3;
    pub const X1: f64 = 0.5;
    pub const HEIGHT: f64 = 2.2;
    pub const PANEL_WIDTH: f64 = 0.92;
    pub const SLIDE: f64 = 0.86;
}

/// The fascia band: around the front and right, hung between the glass top and the roof.
pub mod fascia {
    pub const Y0: f64 = 2.6;
    pub const Y1: f64 = 3.28;
    pub const DEPTH: f64 = 0.16;
}

/// The rooftop ad tower: a triangular prism, one face square to the default sight line, the
/// other two at ±120°; at the drag limit the side faces take over.
pub mod board {
    use super::DEG;
    pub const CX: f64 = -2.2;
    pub const CZ: f64 = -2.65;
    pub const FACE_WIDTH: f64 = 5.6;
    pub const FACE_HEIGHT: f64 = 2.3;
    pub const Y0: f64 = 4.0;
    /// The front face normal's azimuth (matches the default camera).
    pub const AZIMUTH: f64 = 45.0 * DEG;
}

/// The default view: tilted down from front-right (azimuth in three.js spherical, +z toward +x).
/// Zoom 1 frames the whole plinth; the default pulls in closer.
pub const VIEW_AZIMUTH: f64 = 45.0 * DEG;
pub const VIEW_ELEVATION: f64 = 31.0 * DEG;
pub const VIEW_ZOOM: f64 = 1.58;

/// Prop placements.
pub mod props {
    pub const UTILITY_POLE: (f64, f64, f64) = (-5.3, 1.96, 7.6);
    pub const STREET_LAMP: (f64, f64, f64, f64) = (5.74, -1.2, 5.2, 1.3);
    pub const PYLON: (f64, f64, f64) = (1.62, -5.4, 4.6);
    pub const CURVE_MIRROR: (f64, f64, f64) = (-1.2, 5.74, 2.7);
    pub const STOP_SIGN: (f64, f64, f64) = (1.95, 5.74, 2.4);
    /// Vending machines: x fixed, two z slots, then width/depth/height.
    pub const VENDING_X: f64 = 0.82;
    pub const VENDING_Z: [f64; 2] = [-3.25, -4.3];
    pub const VENDING_SIZE: (f64, f64, f64) = (1.0, 0.74, 1.83);
    pub const BIKE_SLOTS: [(f64, f64); 2] = [(-4.5, 1.32), (-2.85, 1.36)];
    pub const TRASH: (f64, f64) = (-3.55, 0.68);
    pub const UMBRELLA_STAND: (f64, f64) = (-1.62, 0.68);
    pub const A_FRAME: (f64, f64) = (0.95, 1.15);
    pub const GROUND_AC_X: f64 = -5.7;
    pub const GROUND_AC_Z: [f64; 2] = [-2.0, -3.1];
    pub const ROOF_AC: [(f64, f64); 2] = [(-0.1, -4.75), (-4.85, -0.35)];
}

/// Where the rain lands on the plinth's top surface: the store's roof inside its footprint
/// (plus overhang), the road or lot level outside it.
pub fn ground_height_at(x: f64, z: f64) -> f64 {
    use store::*;
    if x >= X0 - OVERHANG && x <= X1 + OVERHANG && z >= Z0 - OVERHANG && z <= Z1 + OVERHANG {
        return ROOF_TOP;
    }
    let on_road = (x > ROAD_INNER && x < ROAD_OUTER) || (z > ROAD_INNER && z < ROAD_OUTER);
    if on_road { LEVEL_ROAD } else { LEVEL_LOT }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_height_follows_the_layout() {
        assert_eq!(ground_height_at(-2.0, -2.0), store::ROOF_TOP, "inside the store footprint");
        assert_eq!(ground_height_at(3.5, 3.5), LEVEL_ROAD, "on the road");
        assert_eq!(ground_height_at(0.5, 5.9), LEVEL_LOT, "the lot corner");
    }

    #[test]
    fn human_scale_holds() {
        assert!((door::HEIGHT - 2.2).abs() < 1e-9);
        assert!(store::WALL_HEIGHT > door::HEIGHT, "the door fits the wall");
        assert!(board::Y0 > store::ROOF_TOP, "the ad tower clears the roof");
    }
}
