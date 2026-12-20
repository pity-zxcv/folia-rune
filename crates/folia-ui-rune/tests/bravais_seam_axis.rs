//! The axis-switch machine scenarios from useBravaisSeam's choreography.

use folia_ui_rune::bravais::{column_anchor, row_anchor};
use folia_ui_rune::bravais_seam_axis::*;

fn ctx(target_axis: Option<char>, current_axis: Option<char>, open: f64, width: f64) -> SeamAxisContext {
    SeamAxisContext {
        target_axis,
        current_axis,
        open_width: open,
        target_width: width,
        target_is_poster: false,
    }
}

#[test]
fn differing_axis_with_open_seam_starts_switch() {
    let mut machine = SeamAxisMachine::default();
    let action = machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    assert_eq!(action, SeamAxisAction::AnimateWidth { from: 300.0, to: 0.0, then_finish: true });
    assert_eq!(machine.switch.as_ref().unwrap().phase, AxisSwitchPhase::Closing);
    assert_eq!(machine.switch.as_ref().unwrap().anchor, Some(row_anchor(Some(100.0))));
}

#[test]
fn same_axis_or_closed_seam_applies_directly() {
    let mut machine = SeamAxisMachine::default();
    // Same axis: no switch.
    let action = machine.set_anchor(column_anchor(Some(50.0)), &ctx(Some('x'), Some('x'), 300.0, 300.0));
    assert_eq!(action, SeamAxisAction::ApplyAnchor(column_anchor(Some(50.0))));
    assert!(machine.switch.is_none());
    // Different axis but the seam is closed: no switch either.
    let action = machine.set_anchor(row_anchor(Some(50.0)), &ctx(Some('y'), Some('x'), 0.0, 300.0));
    assert_eq!(action, SeamAxisAction::ApplyAnchor(row_anchor(Some(50.0))));
}

#[test]
fn anchor_during_closing_is_recorded() {
    let mut machine = SeamAxisMachine::default();
    machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    let action = machine.set_anchor(row_anchor(Some(200.0)), &ctx(Some('y'), Some('x'), 150.0, 300.0));
    assert_eq!(action, SeamAxisAction::Nothing);
    assert_eq!(machine.switch.as_ref().unwrap().anchor, Some(row_anchor(Some(200.0))));
}

#[test]
fn target_revert_cancels_and_reopens() {
    let mut machine = SeamAxisMachine::default();
    machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    // Target reverted to x while closing.
    let action = machine.set_anchor(column_anchor(Some(60.0)), &ctx(Some('x'), Some('x'), 150.0, 300.0));
    assert_eq!(action, SeamAxisAction::CancelSwitch { anchor: column_anchor(Some(60.0)), from: 150.0, to: 300.0 });
    assert!(machine.switch.is_none());
}

#[test]
fn finish_with_reused_anchor_unchanged_width() {
    let mut machine = SeamAxisMachine::default();
    machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    // Width unchanged (300), poster unchanged: reuse as planned.
    let action = machine.finish_axis_switch(&ctx(Some('y'), Some('x'), 0.0, 300.0));
    assert_eq!(action, SeamAxisAction::OpenOnNewAxis(Some(row_anchor(Some(100.0)))));
    assert!(machine.switch.is_none());
}

#[test]
fn finish_with_changed_width_replans() {
    let mut machine = SeamAxisMachine::default();
    machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    // Width changed to 420 mid-switch: the pending anchor was planned for 300.
    let action = machine.finish_axis_switch(&ctx(Some('y'), Some('x'), 0.0, 420.0));
    assert_eq!(action, SeamAxisAction::ReplanForWidth { anchor: row_anchor(Some(100.0)) });
}

#[test]
fn finish_without_anchor_waits_when_awaited() {
    let mut machine = SeamAxisMachine::default();
    machine.request_await_anchor();
    machine.begin_axis_switch(None, &ctx(Some('y'), Some('x'), 300.0, 300.0));
    machine.request_await_anchor();
    let action = machine.finish_axis_switch(&ctx(Some('y'), Some('x'), 0.0, 300.0));
    assert_eq!(action, SeamAxisAction::Nothing);
    assert_eq!(machine.switch.as_ref().unwrap().phase, AxisSwitchPhase::Waiting);
    // The orchestration's anchor arrives: open on it.
    let action = machine.set_anchor(row_anchor(Some(240.0)), &ctx(Some('y'), Some('x'), 0.0, 300.0));
    assert_eq!(action, SeamAxisAction::OpenOnNewAxis(Some(row_anchor(Some(240.0)))));
    assert!(machine.switch.is_none());
}

#[test]
fn finish_without_anchor_plans_fresh_when_not_awaited() {
    let mut machine = SeamAxisMachine::default();
    machine.begin_axis_switch(None, &ctx(Some('y'), Some('x'), 300.0, 300.0));
    let action = machine.finish_axis_switch(&ctx(Some('y'), Some('x'), 0.0, 300.0));
    // No pending anchor, no await: the host plans a fresh opening (None).
    assert_eq!(action, SeamAxisAction::OpenOnNewAxis(None));
}

#[test]
fn folded_mid_switch_adopts_without_reopening() {
    let mut machine = SeamAxisMachine::default();
    machine.set_anchor(row_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 300.0, 300.0));
    // Folded (target axis None) before the close landed.
    let action = machine.finish_axis_switch(&ctx(None, Some('x'), 0.0, 0.0));
    assert_eq!(action, SeamAxisAction::OpenOnNewAxis(Some(row_anchor(Some(100.0)))));
}

#[test]
fn waiting_with_folded_target_applies_without_opening() {
    let mut machine = SeamAxisMachine::default();
    machine.switch = Some(AxisSwitch {
        anchor: None,
        plan_width: 300.0,
        poster: false,
        phase: AxisSwitchPhase::Waiting,
    });
    let action = machine.set_anchor(row_anchor(Some(100.0)), &ctx(None, Some('x'), 0.0, 0.0));
    assert_eq!(action, SeamAxisAction::ApplyAnchor(row_anchor(Some(100.0))));
    assert!(machine.switch.is_none());
}

#[test]
fn waiting_ignores_mismatched_axis() {
    let mut machine = SeamAxisMachine::default();
    machine.switch = Some(AxisSwitch {
        anchor: None,
        plan_width: 300.0,
        poster: false,
        phase: AxisSwitchPhase::Waiting,
    });
    let action = machine.set_anchor(column_anchor(Some(100.0)), &ctx(Some('y'), Some('x'), 0.0, 300.0));
    assert_eq!(action, SeamAxisAction::Nothing);
    assert!(machine.switch.is_some());
}

#[test]
fn no_new_tween_mid_switch() {
    let mut machine = SeamAxisMachine::default();
    assert!(machine.tweens_width());
    machine.begin_axis_switch(None, &ctx(Some('y'), Some('x'), 300.0, 300.0));
    assert!(!machine.tweens_width());
}

#[test]
fn anchor_on_screen_inside_viewport() {
    assert!(anchor_on_screen(10.0, 1000.0));
    assert!(!anchor_on_screen(0.0, 1000.0));
    assert!(!anchor_on_screen(1000.0, 1000.0));
    assert!(!anchor_on_screen(-5.0, 1000.0));
}
