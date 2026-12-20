use folia_ui_rune::morph_flight::{flight_edge_stays, sample_keyframes};

#[test]
fn keyframe_endpoints_and_midpoint() {
    let keys = vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)];
    assert_eq!(sample_keyframes(&keys, 0.0), 0.0);
    assert_eq!(sample_keyframes(&keys, 0.5), 1.0);
    assert_eq!(sample_keyframes(&keys, 1.0), 0.0);
    assert!((sample_keyframes(&keys, 0.25) - 0.5).abs() < 1e-6);
    assert_eq!(sample_keyframes(&keys, -1.0), 0.0);
    assert_eq!(sample_keyframes(&keys, 2.0), 0.0);
}

#[test]
fn edge_stays_keys_are_monotonic_in_time() {
    let keys = flight_edge_stays();
    assert!(keys.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(keys[0].0, 0.0);
    assert_eq!(keys[keys.len() - 1].0, 1.0);
}
