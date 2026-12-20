use folia_ui_rune::bravais_camera::{camera_tween_position, camera_tween_worthwhile};

#[test]
fn tween_endpoints_and_completion() {
    // t=0 sits on the start; at/after duration the flight is done (None).
    let at_zero = camera_tween_position((0.0, 0.0), (100.0, 50.0), 0.0, 0.42).unwrap();
    assert!((at_zero.0).abs() < 1e-6 && (at_zero.1).abs() < 1e-6);
    assert!(camera_tween_position((0.0, 0.0), (100.0, 50.0), 0.42, 0.42).is_none());
    assert!(camera_tween_position((0.0, 0.0), (100.0, 50.0), 1.0, 0.42).is_none());
}

#[test]
fn tween_ease_out_shape() {
    // [0.22, 1, 0.36, 1] is a strong ease-out: halfway through the time the
    // position has covered well over half the distance.
    let mid = camera_tween_position((0.0, 0.0), (100.0, 0.0), 0.21, 0.42).unwrap();
    assert!(mid.0 > 70.0 && mid.0 < 100.0, "mid {}", mid.0);
    // Monotonic in time.
    let a = camera_tween_position((0.0, 0.0), (100.0, 0.0), 0.10, 0.42).unwrap();
    let b = camera_tween_position((0.0, 0.0), (100.0, 0.0), 0.30, 0.42).unwrap();
    assert!(a.0 < mid.0 && mid.0 < b.0);
}

#[test]
fn tween_zero_duration_is_done() {
    assert!(camera_tween_position((0.0, 0.0), (100.0, 0.0), 0.0, 0.0).is_none());
}

#[test]
fn worthwhile_threshold() {
    assert!(!camera_tween_worthwhile((0.0, 0.0), (0.4, 0.4)));
    assert!(camera_tween_worthwhile((0.0, 0.0), (0.5, 0.0)));
    assert!(camera_tween_worthwhile((0.0, 0.0), (0.0, 0.6)));
}
