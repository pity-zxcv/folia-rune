use folia_ui_rune::player_panel::*;

#[test]
fn session_starts_only_when_slide_enabled() {
    assert!(SlideDragSession::down(true, 100.0, 200.0).is_some());
    assert!(SlideDragSession::down(false, 100.0, 200.0).is_none());
}

#[test]
fn feedback_follows_raw_delta_before_trigger() {
    let mut session = SlideDragSession::down(true, 100.0, 100.0).unwrap();
    assert_eq!(session.pointer_move(90.0, 100.0), SlideDragOutcome::None);
    assert_eq!(session.feedback_delta_x, -10.0);
    // The clamp applies to the rendering, not the session's raw delta.
    assert_eq!(panel_slide_feedback(session.feedback_delta_x).drag_x, -10.0);
}

#[test]
fn trigger_latches_once_and_resets_feedback() {
    let mut session = SlideDragSession::down(true, 100.0, 100.0).unwrap();
    // Past the 36px trigger, dominantly horizontal.
    assert_eq!(session.pointer_move(60.0, 105.0), SlideDragOutcome::OpenCommandPalette);
    assert!(session.triggered);
    assert_eq!(session.feedback_delta_x, 0.0, "trigger resets feedback for the fly-out");
    // Further moves are inert — the palette opens exactly once.
    assert_eq!(session.pointer_move(20.0, 100.0), SlideDragOutcome::None);
}

#[test]
fn vertical_dominant_drag_never_triggers() {
    let mut session = SlideDragSession::down(true, 100.0, 100.0).unwrap();
    // dx = -40 past the trigger, but dy = 40 dominant: |40| > |40|*1.2 false.
    assert_eq!(session.pointer_move(60.0, 140.0), SlideDragOutcome::None);
    assert!(!session.triggered);
}

#[test]
fn suppress_click_consumed_exactly_once() {
    let mut suppress = true;
    assert!(!panel_slide_click_allowed(&mut suppress), "triggered click is swallowed");
    assert!(panel_slide_click_allowed(&mut suppress), "the next click toggles normally");
    // Never-set latch allows clicks.
    let mut clean = false;
    assert!(panel_slide_click_allowed(&mut clean));
}
