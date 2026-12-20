//! Slice 6: cinema hall math — Electron cinemaLayout/cinemaAnchors/cinemaCamera
//! truth, constant-for-constant. Reference values computed with Python f64
//! (same IEEE-754 doubles as JavaScript).

use folia_ui_rune::cinema::*;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn layout_constants_match_electron() {
    assert_eq!(HALL_HALF_WIDTH, 9.5);
    assert_eq!(HALL_CEILING, 10.6);
    assert_eq!(HALL_BACK, 30.0);
    assert_eq!(SCREEN_WIDTH, 14.0);
    assert_eq!(SCREEN_HEIGHT, 7.57);
    assert_eq!(SCREEN_CENTER_Y, 4.885);
    assert_eq!(ROWS_COUNT, 14);
    assert_eq!(BLOCKS_CENTER_SEATS, 7);
    assert_eq!(BLOCKS_SIDE_SEATS, 6);
    assert_eq!(PROJECTOR_Z, 31.0, "behind the back wall");
}

#[test]
fn row_geometry_matches_python_reference() {
    assert!(close(row_z(0, 0.0), 5.600000000000001));
    assert!(close(row_z(13, 3.0), 19.166057349780743));
    assert!(close(row_yaw(0, 1.96), 0.04901962938263772));
    // Flat rows: 0,1,2 sit at 0; stadium rise after.
    assert_eq!(row_floor(0), 0.0);
    assert_eq!(row_floor(2), 0.0);
    assert!(close(row_floor(3), 0.32));
    assert!(close(row_floor(13), 3.52));
}

#[test]
fn seat_positions_cover_blocks_symmetrically() {
    let xs = seat_xs();
    // 7 centre seats mirrored + 6 side seats mirrored = 26 per row.
    assert_eq!(xs.len(), 26);
    assert!(close(xs[0], -8.16));
    assert!(close(xs[25], 8.16));
    // Symmetric about the axis.
    for (i, x) in xs.iter().enumerate() {
        assert!(close(*x, -xs[25 - i]));
    }
    // Centre block outermost seat at 3.64, inside the aisle inner edge 3.92.
    assert!(xs.iter().any(|x| close(*x, 3.64)));
    // Nothing inside the aisle gap (3.64, 5.08+0.28).
    assert!(!xs.iter().any(|x| *x > 3.65 && *x < 5.35));
}

#[test]
fn seat_hash_matches_python_reference() {
    assert!(close(seat_hash(0, 0.28), 0.5267753926418663));
    assert!(close(seat_hash(5, -1.4), 0.6741024262446444));
}

#[test]
fn seat_occupancy_rules() {
    // Rows 6 and 7 (camera pass-through) and the last row never seat anyone.
    for &x in seat_xs().iter() {
        assert!(!is_seat_taken(6, x));
        assert!(!is_seat_taken(7, x));
        assert!(!is_seat_taken(13, x));
    }
    // About a third of the remaining seats are taken.
    let xs = seat_xs();
    let mut taken = 0;
    let mut total = 0;
    for row in 0..13 {
        if row == 6 || row == 7 { continue; }
        for &x in &xs {
            total += 1;
            if is_seat_taken(row, x) { taken += 1; }
        }
    }
    let share = taken as f64 / total as f64;
    assert!((0.25..0.45).contains(&share), "about a third: {share}");
}

#[test]
fn seats_anchor_rows_and_preferred() {
    let seats = cinema_seats();
    assert_eq!(seats.len(), 364, "26 seats × 14 rows");
    assert_eq!(seats[0].id, "R1-1");
    // Preferred: exactly one, in the row two thirds back (index 9 → row 10),
    // free, nearest the middle.
    let preferred: Vec<_> = seats.iter().filter(|s| s.preferred).collect();
    assert_eq!(preferred.len(), 1);
    assert_eq!(preferred[0].row, 10, "two thirds back rounds to row index 9 (label 10)");
    assert!(!preferred[0].occupied);
    // Eye height: floor + 1.15; eye z: rowZ − 0.3.
    let seat = &seats[0];
    assert!(close(seat.eye[1], row_floor(0) + 1.15));
}

#[test]
fn screen_corners_frame_the_picture_area() {
    let corners = screen_corners();
    // Top-left first, winding TL TR BR BL.
    assert!(close(corners[0][0], -7.0));
    assert!(close(corners[0][1], SCREEN_CENTER_Y + SCREEN_HEIGHT / 2.0));
    assert!(close(corners[2][0], 7.0));
    assert!(close(corners[2][1], SCREEN_CENTER_Y - SCREEN_HEIGHT / 2.0));
    assert!(corners.iter().all(|c| close(c[2], 0.02)));
}

#[test]
fn camera_fit_view_matches_reference() {
    // Wide window: horizontal half-tan dominates.
    assert!(close(fit_view_fov(1.78, SEAT_HALF_TAN), 42.93530287819797));
    // Tall window: the 0.78 cap kicks in.
    assert!(close(fit_view_fov(0.5, SEAT_HALF_TAN), 75.90846175026503));
}

#[test]
fn box_out_bows_sinusoidally() {
    assert!(close(box_out(0.0), 0.35));
    assert!(close(box_out(0.5), 1.1));
    assert!(close(box_out(1.0), 0.35 + 0.75 * (std::f64::consts::PI).sin()));
    let lamps = box_lamp_positions();
    assert_eq!(lamps.len(), 4, "two lamps per box, two boxes");
}

// --- cinema intermission + reel (Electron cinemaIntermission.ts / cinemaReel.ts) ---

use folia_ui_rune::cinema::{Intermission, as_light, third_colors, SAMPLE_WIDTH, SAMPLE_HEIGHT,
    SHUTTER_AFTER, CURTAINS_AFTER, INTERMISSION_LIGHTS};

#[test]
fn short_pause_flashes_nothing() {
    let mut intermission = Intermission::new();
    // Pause for less than SHUTTER_AFTER, then play: nothing should have moved.
    for _ in 0..20 {
        intermission.step(0.1, false, false, false, true);
    }
    assert_eq!(intermission.step(0.1, true, false, false, true).shutter, 1.0);
}

#[test]
fn long_pause_closes_shutter_then_curtains_then_lights() {
    let mut intermission = Intermission::new();
    // First step snaps nothing (first-frame target is lights 0 anyway).
    intermission.step(1.0 / 60.0, true, false, false, true);
    // Pause for 20 seconds in small steps — the curtains alone travel about
    // 6 s after starting at 3.8 s, and the lights ease up slowly after that.
    let mut state = intermission.step(0.0, true, false, false, true);
    for _ in 0..1200 {
        state = intermission.step(1.0 / 60.0, false, false, false, true);
    }
    assert_eq!(state.shutter, 0.0, "shutter fully closed after {}s pause", SHUTTER_AFTER);
    assert!(state.left.top > 0.9, "curtains nearly closed: {}", state.left.top);
    assert!(state.lights >= INTERMISSION_LIGHTS - 0.05, "lights latched at half: {}", state.lights);
    // The hem trails the carriage but settles near it.
    assert!((state.left.bottom - state.left.top).abs() < 0.2, "hem settled: {}", state.left.bottom);
}

#[test]
fn curtains_open_on_play_and_lights_drop_fast() {
    let mut intermission = Intermission::new();
    for _ in 0..600 {
        intermission.step(1.0 / 60.0, false, false, false, true);
    }
    // Resume play: curtains target open, pausedFor resets.
    let mut state = intermission.step(1.0 / 60.0, true, false, false, true);
    for _ in 0..600 {
        state = intermission.step(1.0 / 60.0, true, false, false, true);
    }
    assert!(state.left.top < 0.05, "curtains reopened: {}", state.left.top);
    assert!(state.lights < 0.05, "lights back down: {}", state.lights);
    assert_eq!(state.shutter, 1.0, "shutter reopened");
}

#[test]
fn on_pause_false_means_no_ceremony() {
    let mut intermission = Intermission::new();
    let mut state = intermission.step(0.0, true, false, false, false);
    for _ in 0..600 {
        state = intermission.step(1.0 / 60.0, false, false, false, false);
    }
    assert_eq!(state.shutter, 1.0, "onPause false: picture stays");
    assert_eq!(state.left.top, 0.0, "curtains never close");
}

#[test]
fn still_mode_snaps_everything() {
    let mut intermission = Intermission::new();
    for _ in 0..300 {
        intermission.step(1.0 / 60.0, false, false, false, true);
    }
    let state = intermission.step(1.0 / 60.0, false, true, true, true);
    assert_eq!(state.shutter, 1.0);
    assert_eq!(state.lights, 1.0, "hand-held lights snap up in still mode");
    assert_eq!(state.left.top, 0.0);
}

#[test]
fn as_light_vivid_and_dark_floor() {
    // Mid grey stays near itself (linear-converted).
    let mid = as_light(128.0, 128.0, 128.0);
    assert!((mid[0] - mid[1]).abs() < 1e-12 && (mid[1] - mid[2]).abs() < 1e-12);
    // Saturated red gets MORE saturated: red channel above luminance scaled by 1.3.
    let red = as_light(255.0, 0.0, 0.0);
    assert!(red[0] > 0.9, "pure red stays hot: {red:?}");
    // Very dark covers are lifted, not extinguished.
    let dark = as_light(10.0, 8.0, 6.0);
    let darker = as_light(1.0, 1.0, 1.0);
    assert!(dark[0] > 0.0);
    // The floor scales near-black by sqrt(0.05/0.004) ≈ 3.54, not to a fixed
    // floor value — linear 1/255 grey lands at ≈0.00107 after the lift.
    assert!((darker[0] - 0.00107).abs() < 0.0002, "darkness floor scales near-black: {darker:?}");
}

#[test]
fn third_colors_average_horizontal_thirds() {
    // Left half red, right half blue: left third red, right third blue,
    // middle mixed — bucket boundary at x/8 (third = 24/3 = 8 wide).
    let mut pixels = vec![0u8; SAMPLE_WIDTH * SAMPLE_HEIGHT * 4];
    for y in 0..SAMPLE_HEIGHT {
        for x in 0..SAMPLE_WIDTH {
            let i = (y * SAMPLE_WIDTH + x) * 4;
            if x < 12 {
                pixels[i] = 255;
            } else {
                pixels[i + 2] = 255;
            }
            pixels[i + 3] = 255;
        }
    }
    let [left, middle, right] = third_colors(&pixels).expect("enough pixels");
    assert!(left[0] > left[2], "left third red-dominant: {left:?}");
    assert!(right[2] > right[0], "right third blue-dominant: {right:?}");
    // The middle third (x 8..16) spans the seam at x=12: half red half blue.
    assert!(middle[0] > 0.05 && middle[2] > 0.05, "middle mixed: {middle:?}");
    assert!(third_colors(&pixels[..10]).is_none(), "short buffer reads as null");
}
