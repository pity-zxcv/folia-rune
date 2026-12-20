use folia_core::{PonderSessionKeyEffect, effective_key_code, ponder_session_key_decision, ponder_step_scene_index};
use serde_json::{Value, json};

#[derive(Clone)]
struct PonderSessionState {
    scene_index: Option<usize>,
    paused: bool,
}

fn session_json(scene_index: Option<usize>) -> Value {
    match scene_index {
        Some(index) => json!({"targetId":"t","sceneIndex":index}),
        None => Value::Null,
    }
}

fn apply(
    label: &str,
    key: &str,
    code: &str,
    ctrl: bool,
    controls: bool,
    active: bool,
    state: &mut PonderSessionState,
    rows: &mut Vec<Value>,
) {
    let logical = effective_key_code(code, key);
    let decision = if active {
        ponder_session_key_decision(&logical, ctrl, false, false, controls)
    } else {
        ponder_session_key_decision(&logical, true, false, false, controls)
    };
    let mut log = Vec::new();
    if active && decision.notify_any_key {
        log.push(json!(["any"]));
    }
    if active {
        match decision.effect {
            PonderSessionKeyEffect::ClosePonder => {
                state.scene_index = None;
                state.paused = false;
                log.push(json!(["close"]));
            }
            PonderSessionKeyEffect::SeekPrevKeyframe => {
                log.push(json!(["seekPrev"]));
                state.paused = true;
                log.push(json!(["paused", true]));
            }
            PonderSessionKeyEffect::SeekNextKeyframe => {
                log.push(json!(["seekNext"]));
                state.paused = true;
                log.push(json!(["paused", true]));
            }
            PonderSessionKeyEffect::StepScene(direction) => {
                if let Some(index) = state.scene_index.and_then(|index| ponder_step_scene_index(index, direction, 3)) {
                    state.scene_index = Some(index);
                    state.paused = false;
                    log.push(json!(["step", direction, index]));
                }
            }
            PonderSessionKeyEffect::TogglePaused => {
                let next = !state.paused;
                log.push(json!(["toggleReturns", next]));
                state.paused = next;
                log.push(json!(["paused", next]));
            }
            PonderSessionKeyEffect::SwallowOnly | PonderSessionKeyEffect::Ignored => {}
        }
    }
    let event = if active {
        json!({"prevented":decision.prevent_default,"stopped":decision.stop_immediate_propagation})
    } else {
        json!({"prevented":false,"stopped":false})
    };
    rows.push(json!([label, event, log, session_json(state.scene_index), state.paused]));
    state.scene_index = Some(1);
    state.paused = false;
}

#[test]
fn ponder_session_keys_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-keys-fixture.json")).unwrap();
    let mut state = PonderSessionState { scene_index: Some(1), paused: false };
    let mut rows = Vec::new();
    apply("ctrl-escape-ignored", "Escape", "Escape", true, true, true, &mut state, &mut rows);
    apply("tab-ignored", "Tab", "Tab", false, true, true, &mut state, &mut rows);
    apply("escape", "Escape", "Escape", false, true, true, &mut state, &mut rows);
    apply("arrow-left", "ArrowLeft", "ArrowLeft", false, true, true, &mut state, &mut rows);
    apply("arrow-right", "ArrowRight", "ArrowRight", false, true, true, &mut state, &mut rows);
    apply("bracket-left", "[", "BracketLeft", false, true, true, &mut state, &mut rows);
    apply("bracket-right", "]", "BracketRight", false, true, true, &mut state, &mut rows);
    apply("space", " ", "Space", false, true, true, &mut state, &mut rows);
    apply("unknown-s", "s", "KeyS", false, true, true, &mut state, &mut rows);
    apply("injected-s", "s", "", false, true, true, &mut state, &mut rows);
    apply("arrow-left-no-controls", "ArrowLeft", "ArrowLeft", false, false, true, &mut state, &mut rows);
    apply("space-no-controls", " ", "Space", false, false, true, &mut state, &mut rows);
    apply("inactive-escape", "Escape", "Escape", false, true, false, &mut state, &mut rows);
    assert_eq!(json!(rows), fixture);
}
