use folia_ui_rune::unfold_motion::*;
use folia_ui_rune::{KIT_MOVE, KIT_UNFOLD};

#[test]
fn tween_reduced_motion_lands_immediately() {
    let tween = Tween::new(0.0, 100.0, 5.0, KIT_UNFOLD, true);
    assert_eq!(tween.value(5.0), 100.0);
    assert!(tween.is_complete(5.0));
}

#[test]
fn tween_eases_from_from_to_to() {
    let tween = Tween::new(0.0, 100.0, 0.0, KIT_UNFOLD, false);
    assert_eq!(tween.value(0.0), 0.0);
    let midway = tween.value(KIT_UNFOLD / 2.0);
    // The out-bezier leaves fast: halfway in time, well past halfway in value.
    assert!(midway > 50.0, "out-eased midway {midway} should pass half");
    assert!(midway < 100.0);
    assert_eq!(tween.value(KIT_UNFOLD), 100.0);
    // After the end it stays on the target.
    assert_eq!(tween.value(KIT_UNFOLD * 3.0), 100.0);
}

#[test]
fn retarget_continues_from_the_current_value() {
    let tween = Tween::new(0.0, 100.0, 0.0, KIT_UNFOLD, false);
    let now = KIT_UNFOLD / 2.0;
    let current = tween.value(now);
    let next = tween.retarget(300.0, now, KIT_UNFOLD, false);
    // No jump at the retarget instant.
    assert!((next.value(now) - current).abs() < 1e-9);
    assert!((next.value(now + KIT_UNFOLD + 1e-9) - 300.0).abs() < 1e-6);
}

#[test]
fn surface_enters_from_away_and_completes_open() {
    let mut motion = UnfoldMotion::enter(420.0, 0.0, false);
    assert_eq!(motion.phase, UnfoldPhase::Entering);
    let first = motion.frame(0.0);
    assert_eq!(first.opacity, 0.0);
    assert!((first.scale - PANEL_AWAY_SCALE).abs() < 1e-9);
    assert_eq!(first.body_height, 420.0);
    motion.tick(KIT_UNFOLD);
    assert_eq!(motion.phase, UnfoldPhase::Open);
    let open = motion.frame(KIT_UNFOLD);
    assert_eq!(open.opacity, 1.0);
    assert_eq!(open.scale, 1.0);
    assert!(!open.gone);
}

#[test]
fn measurement_retargets_height_without_restarting_envelope() {
    let mut motion = UnfoldMotion::enter(420.0, 0.0, false);
    motion.measure(500.0, 0.1, false);
    assert_eq!(motion.height.to, 500.0);
    // Same measurement again is a no-op.
    let before = motion.height;
    motion.measure(500.0, 0.2, false);
    assert_eq!(motion.height, before);
    // The height tween completes at the new measurement.
    assert_eq!(motion.frame(0.1 + KIT_UNFOLD).body_height, 500.0);
}

#[test]
fn exit_runs_with_the_shorter_move_duration_then_gone() {
    let mut motion = UnfoldMotion::enter(420.0, 0.0, false);
    motion.tick(KIT_UNFOLD);
    motion.exit(1.0, false);
    assert_eq!(motion.phase, UnfoldPhase::Exiting);
    assert_eq!(motion.envelope.duration_s, KIT_MOVE);
    motion.tick(1.0 + KIT_MOVE + 1e-9);
    assert_eq!(motion.phase, UnfoldPhase::Closed);
    assert!(motion.frame(1.0 + KIT_MOVE + 1e-9).gone);
    // Mid-exit the envelope is partway back toward `away`.
    let mid = motion.frame(1.0 + KIT_MOVE / 2.0);
    assert!(mid.opacity < 1.0 && mid.opacity > 0.0);
}

#[test]
fn reduced_motion_open_close_is_instant() {
    let mut motion = UnfoldMotion::enter(420.0, 0.0, true);
    motion.tick(0.0);
    assert_eq!(motion.phase, UnfoldPhase::Open);
    motion.exit(1.0, true);
    motion.tick(1.0);
    assert_eq!(motion.phase, UnfoldPhase::Closed);
}
