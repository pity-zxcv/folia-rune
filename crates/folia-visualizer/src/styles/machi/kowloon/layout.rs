// Port of machi/scenes/kowloon/layout.ts — the walled-city bar street's dimension table
// (metres, origin at the base centre, y up, +z front, +x right). An L of tall narrow blocks
// on the left and back; a wet alley front-right. The bar hollows the first floor of B1 with
// the lyric screen on its face; neon signs reach out over the alley. Tall things stay left
// and back so nothing blocks the bar from the default front-right camera.

use std::f64::consts::PI;

pub const DEG: f64 = PI / 180.0;

/// The alley ground and the bar floor.
pub const LEVEL_GROUND: f64 = 0.02;
pub const LEVEL_FLOOR: f64 = 0.06;

/// Storeys: the ground floor is shops, every floor above is 1m — squashed a little in the
/// miniature so the buildings read dense.
pub const FLOOR_GROUND: f64 = 3.0;
pub const FLOOR_HEIGHT: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub name: &'static str,
    pub x0: f64,
    pub x1: f64,
    pub z0: f64,
    pub z1: f64,
    pub height: f64,
    /// The outer wall color key.
    pub wall: &'static str,
    /// The hollowed first-floor piece (the bar): x0..x1, from the rear z0 to the front, up
    /// to y1.
    pub hollow: Option<(f64, f64, f64, f64)>,
}

/// The blocks: the left row (L0–L5, narrow, stepping back and down toward the front) and the
/// back row (B0–B2; B1 hosts the bar and the screen).
pub const BLOCKS: &[Block] = &[
    Block { name: "L0", x0: -6.0, x1: -3.0, z0: -6.0, z1: -1.8, height: 6.9, wall: "wallA", hollow: None },
    Block { name: "L1", x0: -6.0, x1: -3.35, z0: -1.8, z1: -0.2, height: 7.3, wall: "wallB", hollow: None },
    Block { name: "L2", x0: -6.0, x1: -3.6, z0: -0.2, z1: 1.3, height: 6.6, wall: "wallD", hollow: None },
    Block { name: "L3", x0: -6.0, x1: -3.2, z0: 1.3, z1: 2.9, height: 6.2, wall: "wallC", hollow: None },
    Block { name: "L4", x0: -6.0, x1: -3.45, z0: 2.9, z1: 4.5, height: 5.2, wall: "wallE", hollow: None },
    Block { name: "L5", x0: -6.0, x1: -3.75, z0: 4.5, z1: 6.0, height: 4.0, wall: "wallD", hollow: None },
    Block { name: "B0", x0: -3.0, x1: -1.6, z0: -6.0, z1: -1.8, height: 6.4, wall: "wallE", hollow: None },
    Block { name: "B0b", x0: -1.6, x1: -0.3, z0: -6.0, z1: -2.05, height: 7.0, wall: "wallC", hollow: None },
    Block {
        name: "B1",
        x0: -0.3,
        x1: 4.5,
        z0: -6.0,
        z1: -1.5,
        height: 6.2,
        wall: "wallA",
        hollow: Some((-0.1, 4.3, -4.2, 2.95)),
    },
    Block { name: "B2", x0: 4.5, x1: 6.0, z0: -6.0, z1: -2.3, height: 5.4, wall: "wallB", hollow: None },
];

/// The left row's facade x at a z position.
pub fn left_face_at(z: f64) -> f64 {
    BLOCKS
        .iter()
        .find(|block| block.name.starts_with('L') && z >= block.z0 && z < block.z1)
        .map(|block| block.x1)
        .unwrap_or(-3.4)
}

/// The bar: B1's first floor. The glass front recesses slightly; a door on the right.
pub const BAR_X0: f64 = -0.1;
pub const BAR_X1: f64 = 4.3;
pub const BAR_FRONT: f64 = -1.5;
pub const BAR_GLASS: f64 = -1.62;
pub const BAR_BACK: f64 = -4.2;
pub const BAR_CEILING: f64 = 2.95;
pub const BAR_DOOR: [f64; 2] = [3.3, 4.2];
pub const COUNTER: (f64, f64, f64, f64, f64) = (0.2, 3.0, -3.4, -2.85, 1.05);

/// The bar's neon shop sign (the song title), the LED ticker under the screen, and the big
/// lyric screen itself — face centres and sizes, facing +z.
pub const BAR_SIGN: (f64, f64, f64, f64, f64) = (2.1, 2.68, -1.38, 3.9, 0.46);
pub const TICKER: (f64, f64, f64, f64, f64) = (2.1, 3.09, -1.41, 4.2, 0.17);
pub const SCREEN: (f64, f64, f64, f64, f64) = (2.1, 4.22, -1.38, 4.2, 1.8);

/// A hanging sign reaching out from a wall: from `wall` to `tip`, bottom y0, top y1, the
/// plate centred at `at` along the wall (+z-facing for the left row, +x-facing for the back
/// row). Vertical ones stack their characters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HangingSign {
    pub axis: char,
    pub wall: f64,
    pub tip: f64,
    pub y0: f64,
    pub y1: f64,
    pub at: f64,
    pub vertical: bool,
    /// What it says: `artist` writes the singer, the rest are shop names.
    pub role_artist: bool,
}

pub const HANGING_SIGNS: &[HangingSign] = &[
    HangingSign { axis: 'x', wall: -3.45, tip: -2.65, y0: 2.95, y1: 4.75, at: 3.65, vertical: true, role_artist: true },
    HangingSign {
        axis: 'x',
        wall: -3.6,
        tip: -1.35,
        y0: 5.15,
        y1: 5.95,
        at: 0.55,
        vertical: false,
        role_artist: false,
    },
    HangingSign { axis: 'x', wall: -3.35, tip: -2.67, y0: 3.3, y1: 5.5, at: -0.85, vertical: true, role_artist: false },
    HangingSign { axis: 'x', wall: -3.2, tip: -1.45, y0: 3.45, y1: 4.2, at: 2.25, vertical: false, role_artist: false },
    HangingSign { axis: 'x', wall: -3.2, tip: -1.95, y0: 4.45, y1: 5.05, at: 1.5, vertical: false, role_artist: false },
    HangingSign { axis: 'x', wall: -3.75, tip: -3.1, y0: 2.6, y1: 3.75, at: 5.25, vertical: true, role_artist: false },
    HangingSign { axis: 'z', wall: -2.05, tip: -1.3, y0: 3.4, y1: 5.7, at: -0.72, vertical: true, role_artist: false },
    HangingSign { axis: 'z', wall: -1.8, tip: -1.25, y0: 4.0, y1: 5.5, at: -2.2, vertical: true, role_artist: false },
];

/// The sign plate thickness.
pub const SIGN_DEPTH: f64 = 0.16;

/// The big neon billboard rack on B1's roof (「九龍城寨」), right above the lyric screen.
pub const ROOF_BILLBOARD: (f64, f64, f64, f64, f64) = (-0.05, 2.45, -2.15, 6.6, 7.5);

/// The hologram: a ground projector in the alley throwing a panel up toward the camera
/// (the next line).
pub const HOLOGRAM: (f64, f64, f64, f64, f64, f64) = (0.9, 2.3, 3.0, 3.0, 1.1, 30.0 * DEG);

/// The dai pai dong: a green tin stall front-right, its counter facing +z, a folding table
/// and plastic stools in front.
pub const STALL: (f64, f64, f64, f64) = (4.1, 5.85, 1.3, 2.25);
pub const STALL_COUNTER: f64 = 1.0;
pub const STALL_BACK: f64 = 2.1;
pub const STALL_CANOPY: f64 = 2.35;
pub const STALL_TABLE: (f64, f64) = (4.85, 3.25);

/// The utility pole in front of B2: a crossarm up top pulling wires out, and a street lamp
/// leaning over the alley.
pub const POLE: (f64, f64) = (5.55, -1.15);
pub const POLE_HEIGHT: f64 = 7.0;
pub const POLE_LAMP_ARM: f64 = 1.25;
pub const POLE_LAMP_Y: f64 = 5.05;

/// The vending machine in front of B2.
pub const VENDING: (f64, f64) = (4.95, -1.95);

/// The default view: from the front right, looking down.
pub const VIEW_AZIMUTH: f64 = 30.0 * DEG;
pub const VIEW_ELEVATION: f64 = 30.0 * DEG;
pub const VIEW_ZOOM: f64 = 1.55;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_stay_inside_the_base() {
        for block in BLOCKS {
            assert!(block.x0 >= -6.0 && block.x1 <= 6.0, "{} inside x", block.name);
            assert!(block.z0 >= -6.0 && block.z1 <= 6.0, "{} inside z", block.name);
        }
    }

    #[test]
    fn left_row_steps_down_toward_the_front() {
        let heights: Vec<f64> = BLOCKS.iter().filter(|b| b.name.starts_with('L')).map(|b| b.height).collect();
        assert_eq!(heights.len(), 6);
        assert!(heights[0] > heights[5], "tall at the back, short at the front");
    }

    #[test]
    fn only_b1_is_hollowed() {
        let hollowed: Vec<_> = BLOCKS.iter().filter(|b| b.hollow.is_some()).collect();
        assert_eq!(hollowed.len(), 1);
        assert_eq!(hollowed[0].name, "B1");
    }

    #[test]
    fn left_face_steps_back_toward_the_front() {
        let back = left_face_at(-3.0);
        let front = left_face_at(5.0);
        assert!(back > front, "the facade recedes toward the front: {back} vs {front}");
    }

    #[test]
    fn exactly_one_artist_sign() {
        let artists = HANGING_SIGNS.iter().filter(|s| s.role_artist).count();
        assert_eq!(artists, 1, "the singer gets exactly one board");
    }

    #[test]
    fn hanging_signs_clear_the_alley() {
        for sign in HANGING_SIGNS {
            assert!(sign.y0 >= 2.5, "signs hang above head height: {}", sign.y0);
            assert!(sign.tip > sign.wall, "reaching out from the wall");
        }
    }
}
