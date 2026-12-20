//! Fixture tests for `loopShuffleHint.ts` streak logic, replicating the upstream vitest vectors
//! verbatim.

use folia_ponder::hints::*;

fn press_at(times: &[f64]) -> Vec<bool> {
    let mut streak = LoopPressStreak::fresh();
    times.iter().map(|&now| {
        let (next, triggered) = advance_loop_press_streak(streak, now);
        streak = next;
        triggered
    }).collect()
}

#[test]
fn the_third_rapid_press_triggers_then_counting_restarts() {
    assert_eq!(press_at(&[0.0, 300.0, 600.0, 900.0, 1200.0, 1500.0]), [false, false, true, false, false, true]);
}

#[test]
fn a_gap_too_long_restarts_the_streak() {
    assert_eq!(press_at(&[0.0, 300.0, 2500.0, 2800.0, 3100.0]), [false, false, false, false, true]);
}

#[test]
fn the_gap_boundary_is_inclusive() {
    // MAX_PRESS_GAP_MS exactly still counts as a streak (<=).
    assert_eq!(press_at(&[0.0, 1500.0, 3000.0]), [false, false, true]);
}

#[test]
fn constants_are_exactly_upstream() {
    assert_eq!(MAX_PRESS_GAP_MS, 1500);
    assert_eq!(PRESSES_TO_TRIGGER, 3);
    assert_eq!(MAX_HINT_SHOWS, 2);
    assert_eq!(HINT_DURATION_MS, 8000);
    assert_eq!(HINT_COUNT_STORAGE_KEY, "folia_loop_shuffle_hint_count");
    assert_eq!(PONDER_HOLD_DURATION_MS, 400);
}
