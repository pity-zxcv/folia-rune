//! The stand-in/hero turn angles — upstream standInHandover.ts exactly: the stand-in rotates
//! `y 0deg → y 90deg` over TURN_AWAY_MS=140 on cubic-bezier(0.4, 0, 1, 1), the hero
//! `y -90deg → y 0deg` over TURN_IN_MS=260 on cubic-bezier(0.22, 1, 0.36, 1), both in 1200px
//! perspective boxes. The carrier overlay never rotates upstream — it dissolves on opacity alone.
#![allow(clippy::unwrap_used)]

use folia_ui_rune::morph::{MORPH_TURN_PERSPECTIVE_PX, turn_away_angle, turn_in_angle};

#[test]
fn turn_away_endpoints_and_direction() {
    assert_eq!(turn_away_angle(0.0), 0.0, "the stand-in starts face-on");
    let end = turn_away_angle(1.0);
    assert!((end - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "edge-on at the end: {end}");
    assert!(turn_away_angle(0.5) > 0.0 && turn_away_angle(0.5) < end, "monotonic positive turn away");
}

#[test]
fn turn_away_easing_is_upstream_bezier() {
    // cubic-bezier(0.4, 0, 1, 1) at x=0.5 evaluates y to 0.3248 — strong ease-in: well behind
    // linear (0.5) at half-time. The bounds pin the shape against regression to linear.
    let half = turn_away_angle(0.5) / std::f32::consts::FRAC_PI_2;
    assert!(half > 0.2 && half < 0.45, "ease-in: behind linear at half-time (0.3248 upstream): {half}");
}

#[test]
fn turn_in_endpoints_and_direction() {
    let start = turn_in_angle(0.0);
    assert!((start + std::f32::consts::FRAC_PI_2).abs() < 1e-4, "the hero starts edge-on at -90deg: {start}");
    assert_eq!(turn_in_angle(1.0), 0.0, "face-on at the end");
    assert!(turn_in_angle(0.5) < 0.0 && turn_in_angle(0.5) > start, "monotonic turn in");
}

#[test]
fn turn_in_easing_is_upstream_bezier() {
    // cubic-bezier(0.22, 1, 0.36, 1) at x=0.5 evaluates y to 0.9614 — strong ease-out: nearly
    // face-on by half-time, where linear would still be at -45deg (ratio 0.5).
    let half = turn_in_angle(0.5) / -std::f32::consts::FRAC_PI_2;
    assert!(half < 0.2, "ease-out: nearly face-on by half-time (0.0386 upstream): {half}");
}

#[test]
fn perspective_is_upstream_1200px_box() {
    assert_eq!(MORPH_TURN_PERSPECTIVE_PX, 1200.0, "GridView card boxes: perspective 1200px");
}
