use folia_core::{VisualizerModeStepper, VisualizerStepAction};
use serde_json::{Value, json};

#[test]
fn visualizer_mode_stepper_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/visualizer-stepper-fixture.json")).unwrap();
    let modes = ["classic", "cadenza", "fume", "__random__"].into_iter().map(str::to_owned).collect::<Vec<_>>();
    let mut stepper = VisualizerModeStepper::default();
    let mut mode = "classic".to_owned();
    let mut random = false;
    let mut calls: Vec<Value> = Vec::new();
    let mut statuses: Vec<Value> = Vec::new();
    let mut rows = Vec::new();
    let mut row = |label: &str, calls: &[Value], statuses: &[Value], mode: &str, random: bool| {
        rows.push(json!([label, calls, statuses, mode, random]));
    };
    row("mounted", &calls, &statuses, &mode, random);
    let mut act = |direction: i32,
                   stepper: &mut VisualizerModeStepper,
                   mode: &mut String,
                   random: &mut bool,
                   calls: &mut Vec<Value>| {
        if let Some(action) = stepper.step(direction, &modes, mode, *random) {
            match action {
                VisualizerStepAction::SelectMode(target) => {
                    calls.push(json!(["set-mode", target, {"notify":false}]));
                    *mode = target;
                    *random = false;
                }
                VisualizerStepAction::EnableRandom => {
                    calls.push(json!(["toggle-random", true, {"notify":false}]));
                    *random = true;
                }
            }
        }
    };
    act(1, &mut stepper, &mut mode, &mut random, &mut calls);
    row("step-forward", &calls, &statuses, &mode, random);
    act(-1, &mut stepper, &mut mode, &mut random, &mut calls);
    row("step-back-quick", &calls, &statuses, &mode, random);
    if let Some(status) = stepper.advance(730.0, &mode, random, |mode| format!("label:{mode}")) {
        statuses.push(status);
    }
    row("after-notify", &calls, &statuses, &mode, random);
    act(-1, &mut stepper, &mut mode, &mut random, &mut calls);
    row("step-to-random", &calls, &statuses, &mode, random);
    if let Some(status) = stepper.advance(730.0, &mode, random, |mode| format!("label:{mode}")) {
        statuses.push(status);
    }
    row("after-random-notify", &calls, &statuses, &mode, random);
    act(1, &mut stepper, &mut mode, &mut random, &mut calls);
    row("step-out-of-random", &calls, &statuses, &mode, random);
    if let Some(status) = stepper.advance(730.0, &mode, random, |mode| format!("label:{mode}")) {
        statuses.push(status);
    }
    row("final-notify", &calls, &statuses, &mode, random);
    assert_eq!(json!(rows), fixture);
}
