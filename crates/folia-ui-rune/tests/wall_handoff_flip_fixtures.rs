//! Fixtures for the flip-wave rendering evaluation: per-tile rotateY angle as
//! a pure function of time, exactly upstream's framer keyframes
//! (`LatticePoster.tsx` flipRotate/flipTransition + wallHandoff.ts timetable).

use folia_ui_rune::wall_handoff::*;

const DEG: f64 = std::f64::consts::PI / 180.0;

#[test]
fn out_flip_zero_before_delay_then_turns_to_ninety() {
    // direction +1, delay 100ms: angle is 0 until the delay, 90deg at the end.
    assert_eq!(flip_out_angle(1, 99.9, 100.0), 0.0);
    let end = flip_out_angle(1, 100.0 + WALL_HANDOFF_FLIP_OUT_MS, 100.0);
    assert!((end - 90.0 * DEG).abs() < 1e-9, "end {end}");
    // Monotonic increase through the window.
    let mut prev = 0.0;
    for step in 0..=10 {
        let a = flip_out_angle(1, 100.0 + step as f64 * 15.0, 100.0);
        assert!(a >= prev, "monotonic at {step}: {a} < {prev}");
        prev = a;
    }
}

#[test]
fn out_flip_direction_negates() {
    let a = flip_out_angle(-1, 100.0 + WALL_HANDOFF_FLIP_OUT_MS, 100.0);
    assert!((a + 90.0 * DEG).abs() < 1e-9);
}

#[test]
fn in_flip_holds_edge_on_then_lands_upright() {
    // Before the delay the card sits edge-on at -90*direction.
    let held = flip_in_angle(1, 50.0, 100.0);
    assert!((held + 90.0 * DEG).abs() < 1e-9, "held {held}");
    // At delay+duration it lands exactly upright.
    let end = flip_in_angle(1, 100.0 + WALL_HANDOFF_FLIP_IN_MS, 100.0);
    assert!(end.abs() < 1e-9, "end {end}");
    // Direction -1 mirrors.
    let held_m = flip_in_angle(-1, 50.0, 100.0);
    assert!((held_m - 90.0 * DEG).abs() < 1e-9);
}

#[test]
fn eases_match_upstream_endpoints() {
    // OUT_EASE [0.55,0,0.9,0.45] / IN_EASE [0.2,0.7,0.25,1] hit exactly 0 and 1.
    assert_eq!(flip_out_angle(1, 0.0, 0.0), 0.0);
    assert!((flip_in_angle(1, 0.0, 0.0) + 90.0 * DEG).abs() < 1e-9);
    // cubic-bezier(0.55,0,0.9,0.45) is strongly ease-in weighted: at x=0.5
    // the eased value is ≈0.15, far below linear — the card visibly hesitates
    // then whips edge-on.
    let mid = flip_out_angle(1, WALL_HANDOFF_FLIP_OUT_MS / 2.0, 0.0) / DEG;
    assert!(mid > 5.0 && mid < 45.0, "mid {mid}");
}

#[test]
fn spot_delay_chains_in_after_out() {
    let rect = WallHandoffRect { x: 100.0, y: 100.0, width: 200.0, height: 200.0 };
    let spot = get_wall_handoff_spot(&rect, (200.0, 200.0), 220.0);
    assert!((spot.in_at - spot.out_at - WALL_HANDOFF_FLIP_OUT_MS).abs() < 1e-9);
    assert_eq!(spot.direction, 1);
}
