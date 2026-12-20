//! Fixture tests for the Ponder motion vocabulary and timeline seek decision, replicating
//! `ponderMotion.ts` and `ponderTimelineSeek.ts` semantics. The upstream seek test's substance
//! (what a backwards jump renders) is anime.js engine behavior and cannot port without a tween
//! engine; the portable contract is the rewind decision itself, plus the vectors the test's
//! cases imply: every backwards jump rewinds, forwards never does.

use folia_ponder::motion::*;

#[test]
fn motion_vocabulary_is_exactly_upstream() {
    assert_eq!(ponder_motion::QUICK, 120);
    assert_eq!(ponder_motion::BASE, 200);
    assert_eq!(ponder_motion::ENTER, 280);
    assert_eq!(ponder_motion::MOVE, 420);
    assert_eq!(ponder_ease::ARRIVE, [0.22, 1.0, 0.36, 1.0]);
    assert_eq!(ponder_ease::TRAVEL, [0.65, 0.0, 0.35, 1.0]);
    assert_eq!(PONDER_RISE_PX, 6.0);
}

#[test]
fn reduced_motion_shortens_fades_and_makes_travel_instant() {
    // Verbatim `ponderMs`: calm keeps quick for fades, move becomes 0.
    assert_eq!(ponder_ms(PonderDuration::Move, true), 0);
    assert_eq!(ponder_ms(PonderDuration::Quick, true), 120);
    assert_eq!(ponder_ms(PonderDuration::Base, true), 120);
    assert_eq!(ponder_ms(PonderDuration::Enter, true), 120);
    // Without calm everything is its own time.
    assert_eq!(ponder_ms(PonderDuration::Move, false), 420);
    assert_eq!(ponder_ms(PonderDuration::Enter, false), 280);
}

#[test]
fn motion_tokens_read_as_css_variables() {
    let tokens = ponder_motion_tokens(false);
    assert_eq!(tokens.dur_quick, "120ms");
    assert_eq!(tokens.dur_move, "420ms");
    assert_eq!(tokens.ease_arrive, "cubic-bezier(0.22, 1, 0.36, 1)");
    assert_eq!(tokens.ease_travel, "cubic-bezier(0.65, 0, 0.35, 1)");
    assert_eq!(tokens.rise, "6px");
    let calm = ponder_motion_tokens(true);
    assert_eq!(calm.dur_move, "0ms");
    assert_eq!(calm.ease_arrive, "linear");
    assert_eq!(calm.rise, "0px");
}

#[test]
fn transitions_are_seconds_with_linear_ease_when_calm() {
    let normal = ponder_transition(PonderDuration::Enter, false, PonderEase::Arrive);
    assert_eq!(normal.duration, 0.28);
    assert_eq!(normal.ease, PonderTransitionEase::Bezier([0.22, 1.0, 0.36, 1.0]));
    let calm = ponder_transition(PonderDuration::Enter, true, PonderEase::Arrive);
    assert_eq!(calm.duration, 0.12);
    assert_eq!(calm.ease, PonderTransitionEase::Linear);
}

#[test]
fn swap_motion_leaves_upward_then_rises() {
    let swap = ponder_swap_motion(false);
    assert_eq!(swap.enter_y, 6.0);
    assert_eq!(swap.exit_y, -4.0);
    assert_eq!(swap.enter.duration, 0.28);
    assert_eq!(swap.exit.duration, 0.12);
    let calm = ponder_swap_motion(true);
    assert_eq!(calm.enter_y, 0.0);
    assert_eq!(calm.exit_y, 0.0);
}

#[test]
fn layer_motion_arrives_in_enter_time_and_leaves_in_base_time() {
    let (enter, leave, panel) = ponder_layer_motion(false);
    assert_eq!(enter.duration, 0.28);
    assert_eq!(leave.duration, 0.2);
    // Full motion: the panel rises and settles (overlayEntranceMotion verbatim).
    assert_eq!(panel.initial_y, 18.0);
    assert_eq!(panel.initial_scale, 0.985);
    assert_eq!(panel.exit_y, 12.0);
    assert_eq!(panel.exit_scale, 0.99);
    let (_, _, calm_panel) = ponder_layer_motion(true);
    // Reduced motion degenerates to a pure fade.
    assert_eq!(calm_panel.initial_y, 0.0);
    assert_eq!(calm_panel.initial_scale, 1.0);
    assert_eq!(calm_panel.exit_y, 0.0);
}

#[test]
fn backwards_seeks_rewind_forwards_never_do() {
    // The vectors of the upstream seek test's cases: every jump backwards (frame on B back into
    // caption 1, chapter end back into caption 3, …) requires the zero-rewind; playing forwards
    // and same-time seeks never do.
    for (from_ms, to_ms) in [
        (3000.0, 1000.0),
        (5000.0, 3000.0),
        (7000.0, 3000.0),
        (7000.0, 2000.0),
        (8000.0, 1000.0),
        (8000.0, 4600.0),
        (7000.0, 0.0),
    ] {
        assert!(seek_requires_rewind(from_ms, to_ms), "{from_ms} -> {to_ms} must rewind");
    }
    for (from_ms, to_ms) in [(1000.0, 3000.0), (0.0, 7000.0), (4600.0, 4600.0)] {
        assert!(!seek_requires_rewind(from_ms, to_ms), "{from_ms} -> {to_ms} must not rewind");
    }
}
