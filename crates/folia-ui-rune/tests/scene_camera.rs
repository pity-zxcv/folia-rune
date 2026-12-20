//! Scene camera math against the Electron semantics (scenes/kit/camera.ts).

use folia_ui_rune::scene_camera::*;

#[test]
fn head_yaw_clamps_at_80_degrees() {
    let mut head = Head::default();
    turn_head(&mut head, 10.0, 0.0);
    assert_eq!(head.yaw, YAW_LIMIT);
    turn_head(&mut head, -20.0, 0.0);
    assert_eq!(head.yaw, -YAW_LIMIT);
    // Pitch is not clamped by turnHead itself (aimCamera clamps it against base pitch).
    turn_head(&mut head, 0.0, 5.0);
    assert_eq!(head.pitch, 5.0);
}

#[test]
fn aim_straight_ahead_is_zero_rotation() {
    // Looking straight down -z: both base angles vanish.
    let mut head = Head::default();
    let (_, rotation) = aim_camera([0.0, 4.0, 18.0], [0.0, 4.0, 0.0], &mut head);
    assert!(rotation[0].abs() < 1e-12, "pitch {}" , rotation[0]);
    assert!(rotation[1].abs() < 1e-12, "yaw {}", rotation[1]);
}

#[test]
fn aim_pitch_clamps_against_base() {
    // Target below the eye: base pitch negative; the head can still look up only to 89°.
    let mut head = Head { yaw: 0.0, pitch: 10.0 };
    let (_, rotation) = aim_camera([0.0, 4.0, 18.0], [0.0, 0.0, 0.0], &mut head);
    let base_pitch = (0.0 - 4.0_f64).atan2((18.0_f64).hypot(0.0));
    assert!(head.pitch <= PITCH_LIMIT - base_pitch + 1e-12);
    assert_eq!(rotation[0], base_pitch + head.pitch);
}

#[test]
fn director_stays_in_seat_while_singing() {
    assert_eq!(choose_director_shot(DirectorShot::Tour, LyricPhase::Singing, 30.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Seat);
    assert_eq!(choose_director_shot(DirectorShot::Seat, LyricPhase::Intro, 30.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Seat);
    // A long gap from the seat goes touring; a short one stays.
    assert_eq!(choose_director_shot(DirectorShot::Seat, LyricPhase::Interlude, 11.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Tour);
    assert_eq!(choose_director_shot(DirectorShot::Seat, LyricPhase::Interlude, 9.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Seat);
    // On tour, only the lead-in brings the seat back (no flicker between thresholds).
    assert_eq!(choose_director_shot(DirectorShot::Tour, LyricPhase::Interlude, 3.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Tour);
    assert_eq!(choose_director_shot(DirectorShot::Tour, LyricPhase::Interlude, 2.0, DEFAULT_DIRECTOR_TIMING), DirectorShot::Seat);
}

#[test]
fn path_walks_round_and_round() {
    let points = vec![
        PathPoint { position: [0.0, 0.0, 0.0], look_at: [0.0, 0.0, -1.0], seconds: 2.0 },
        PathPoint { position: [2.0, 0.0, 0.0], look_at: [0.0, 0.0, -1.0], seconds: 2.0 },
    ];
    let (at_start, _) = path_at(&points, 0.0).expect("path");
    assert_eq!(at_start, [0.0, 0.0, 0.0]);
    let (at_end, _) = path_at(&points, 1.999).expect("path");
    assert!((at_end[0] - 2.0).abs() < 0.01, "x {}", at_end[0]);
    // Wraps: t = 4.0 is t = 0.
    let (wrapped, _) = path_at(&points, 4.0).expect("path");
    assert_eq!(wrapped, [0.0, 0.0, 0.0]);
}
