// Port of machi/scenes/station/layout.ts — the gas station lot's dimension table (metres,
// origin at the base centre, y up, +z front, +x right). The camera looks from front-right
// 25° so tall things (the canopy, the ad truck) live in the back row; the front row holds
// only cars and thin tall signs. The truck's side screen and the taxi roof lamps face +z,
// 25° off the camera axis.

use std::f64::consts::PI;

pub const DEG: f64 = PI / 180.0;

/// Ground heights: the road and lot share a level, the fueling apron is raised concrete.
pub const LEVEL_ROAD: f64 = 0.0;
pub const LEVEL_LOT: f64 = 0.02;
pub const LEVEL_APRON: f64 = 0.1;

/// The road across the front (along x), running to the base edges; the lot behind it with a
/// curb line and two entrances. Width follows the passing car: lanes about 1.6m each (cars
/// are 1.46m wide), the outer lane keeping clear of the base's clipping planes.
pub const ROAD_Z0: f64 = 2.35;
pub const ROAD_Z1: f64 = 6.0;
pub const ROAD_CURB: f64 = 0.16;
/// The two lanes' centrelines (left-hand traffic): the near lane drives toward +x, the far
/// one toward -x.
pub const ROAD_LANES: [f64; 2] = [3.36, 4.99];
/// The curb breaks at these two entrance spans.
pub const ROAD_GAPS: [[f64; 2]; 2] = [[-1.2, 0.8], [1.8, 3.6]];

/// The canopy: back row right, four columns, brand strips along the front and right edges.
pub const CANOPY_X0: f64 = 1.4;
pub const CANOPY_X1: f64 = 5.9;
pub const CANOPY_Z0: f64 = -5.6;
pub const CANOPY_Z1: f64 = -1.4;
pub const CANOPY_UNDER: f64 = 3.85;
pub const CANOPY_TOP: f64 = 4.3;
pub const CANOPY_COLUMNS: [[f64; 2]; 4] = [[2.05, -2.1], [5.25, -2.1], [2.05, -4.9], [5.25, -4.9]];

/// The fueling islands: two, along x, two pumps each.
pub const ISLAND_X0: f64 = 2.45;
pub const ISLAND_X1: f64 = 4.85;
pub const ISLAND_Z: [f64; 2] = [-4.35, -2.75];
pub const ISLAND_WIDTH: f64 = 0.5;
pub const ISLAND_HEIGHT: f64 = 0.16;
pub const ISLAND_PUMPS: [f64; 2] = [3.05, 4.25];

/// The raised concrete apron: under the canopy and the stretch in front of it.
pub const APRON_X0: f64 = 1.2;
pub const APRON_X1: f64 = 6.0;
pub const APRON_Z0: f64 = -6.0;
pub const APRON_Z1: f64 = 0.4;

/// The ad truck: back row left, parked along x, the box's side facing +z carrying an LED
/// screen. The cab points +x.
pub const TRUCK_REAR: f64 = -5.85;
pub const TRUCK_FRONT: f64 = 1.1;
pub const TRUCK_Z0: f64 = -5.7;
pub const TRUCK_Z1: f64 = -3.6;
pub const TRUCK_DECK: f64 = 1.0;
pub const TRUCK_BOX_TOP: f64 = 3.4;
pub const TRUCK_BOX_FRONT: f64 = -0.7;
pub const TRUCK_CAB_BACK: f64 = -0.55;
pub const TRUCK_CAB_TOP: f64 = 2.75;

/// The box-side screen centre and size.
pub fn truck_screen() -> (f64, f64, f64, f64, f64) {
    (
        (TRUCK_REAR + TRUCK_BOX_FRONT) / 2.0,
        (TRUCK_DECK + 0.22 + TRUCK_BOX_TOP - 0.16) / 2.0,
        TRUCK_Z1 + 0.03,
        TRUCK_BOX_FRONT - TRUCK_REAR - 0.36,
        TRUCK_BOX_TOP - 0.16 - (TRUCK_DECK + 0.22),
    )
}

/// The front-row parking stalls: noses toward +z (the road), bodies along z.
pub const STALL_X: [f64; 3] = [-4.75, -2.85, -0.95];
pub const STALL_Z: f64 = -0.3;
pub const STALL_WIDTH: f64 = 1.9;
pub const STALL_DEPTH: f64 = 3.6;

/// Car dimensions (length along, width across, height).
pub const CAR_LENGTH: f64 = 3.2;
pub const CAR_WIDTH: f64 = 1.42;
pub const CAR_HEIGHT: f64 = 1.38;

/// One car parked in the apron along x, nose +x, and a kei truck on the open ground in
/// front of the canopy, clear of the price pylon. The front canopy columns span only 2.7m —
// a car (3.2m) does not fit between them, so the pump car parks ahead of the column row,
/// under the canopy's front edge.
pub const PUMP_CAR: (f64, f64) = (3.65, -0.95);
pub const KEI_TRUCK: (f64, f64) = (3.1, 1.1);

/// The apron's small props (base centres): the air pump and two bin cells outside the
/// front-left column, a tire stack at the right island's end, all clear of the pump car.
pub const AIR_PUMP: (f64, f64, f64, f64) = (1.6, -0.75, 0.36, 0.3);
pub const BINS_X: f64 = 1.6;
pub const BINS_Z: [f64; 2] = [-1.2, -1.57];
pub const BINS_SIZE: f64 = 0.34;
pub const TIRES: (f64, f64, f64) = (5.6, -2.9, 0.37);

/// The curb-side back row: the price pylon, the motel's tall sign, the lot lamp.
pub const PYLON: (f64, f64, f64, f64) = (5.35, 1.75, 4.1, 1.0);
pub const MOTEL_SIGN: (f64, f64, f64) = (-5.25, 1.85, 6.4);
pub const LOT_LAMP: (f64, f64, f64, f64) = (0.9, 1.85, 5.0, 1.2);

/// The default view: from straight-front-right 25°, looking down.
pub const VIEW_AZIMUTH: f64 = 25.0 * DEG;
pub const VIEW_ELEVATION: f64 = 30.0 * DEG;
pub const VIEW_ZOOM: f64 = 1.48;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lanes_fit_the_car() {
        let lane_width = (ROAD_Z1 - ROAD_Z0) / 2.0;
        assert!(lane_width > CAR_WIDTH, "the lane is wider than the car");
        assert!(lane_width < CAR_WIDTH * 1.5, "but close — a miniature street");
    }

    #[test]
    fn canopy_columns_hold_four_corners() {
        assert_eq!(CANOPY_COLUMNS.len(), 4);
        for [x, z] in CANOPY_COLUMNS {
            assert!(x > CANOPY_X0 && x < CANOPY_X1);
            assert!(z > CANOPY_Z0 && z < CANOPY_Z1);
        }
    }

    #[test]
    fn pump_car_clears_the_column_gap() {
        // The pump car sits ahead of the front column row, under the canopy edge.
        assert!(PUMP_CAR.1 > CANOPY_Z1 - 0.5 && PUMP_CAR.1 < 0.0, "in front of the columns");
    }

    #[test]
    fn truck_screen_sits_on_the_box_side() {
        let (x, y, z, width, height) = truck_screen();
        assert!(z > TRUCK_Z1, "proud of the box side");
        assert!(width > 4.0, "a big ad face: {width}");
        assert!(height > 1.5 && height < 2.5, "screen proportions");
        assert!(x < 0.0 && x > TRUCK_REAR, "centred on the box");
        assert!(y > TRUCK_DECK && y < TRUCK_BOX_TOP);
    }

    #[test]
    fn tall_things_stay_back() {
        assert!(MOTEL_SIGN.1 > 1.0, "the motel sign stands at the curb line");
        assert!(TRUCK_Z1 < 0.0, "the truck parks in the back half");
        assert!(CANOPY_Z1 < 0.0, "the canopy too");
    }
}
