use folia_core::{PonderHoverGateInput, PonderHoverOutput, PonderHoverProbe};
use serde_json::{Value, json};
use std::collections::HashSet;

struct Harness {
    probe: PonderHoverProbe,
    hovered: Option<String>,
    x: Vec<f64>,
    y: Vec<f64>,
    log: Vec<Value>,
    seen: HashSet<String>,
}

impl Harness {
    fn new() -> Self {
        Self {
            probe: PonderHoverProbe::default(),
            hovered: None,
            x: Vec::new(),
            y: Vec::new(),
            log: Vec::new(),
            seen: HashSet::new(),
        }
    }

    fn consume(&mut self, outputs: Vec<PonderHoverOutput>) {
        for output in outputs {
            match output {
                PonderHoverOutput::WriteHovered(id) => {
                    self.hovered = id.clone();
                    self.log.push(json!(["hovered", id]));
                }
                PonderHoverOutput::PumpPointer { x, y } => {
                    self.x.push(x);
                    self.y.push(y);
                }
                PonderHoverOutput::StartPumping | PonderHoverOutput::StopPumping => {}
            }
        }
    }

    fn reset(&mut self) {
        let _ = self.probe.blur();
        self.hovered = None;
        self.x.clear();
        self.y.clear();
        self.log.clear();
    }

    fn over(&mut self, target: Option<&str>, available: bool, x: f64, y: f64) {
        let outputs = self.probe.pointer_over(
            target,
            available,
            PonderHoverGateInput {
                visibility: "unseen",
                seen_ids: &self.seen,
                has_blocking_window: false,
                is_inside_blocking_window: false,
            },
            x,
            y,
        );
        self.consume(outputs);
    }

    fn advance(&mut self, ms: f64, available: bool) {
        let outputs = self.probe.advance(ms, available);
        self.consume(outputs);
    }

    fn row(&self, rows: &mut Vec<Value>, label: &str) {
        rows.push(json!([label, self.hovered.clone().map_or(Value::Null, Value::String), self.x, self.y, self.log,]));
    }
}

fn normalize_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_numbers),
        Value::Object(items) => items.values_mut().for_each(normalize_numbers),
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && float >= i64::MIN as f64 && float <= i64::MAX as f64 {
                    *value = Value::Number((float as i64).into());
                }
            }
        }
        _ => {}
    }
}

#[test]
fn ponder_hover_probe_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-hover-fixture.json")).unwrap();
    let mut harness = Harness::new();
    let mut rows = Vec::new();

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    harness.row(&mut rows, "one-over-pending");
    harness.advance(599.0, true);
    harness.row(&mut rows, "one-before-600");
    harness.advance(1.0, true);
    harness.row(&mut rows, "one-after-600");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    harness.advance(550.0, true);
    harness.over(Some("one"), true, 10.0, 20.0);
    harness.advance(50.0, true);
    harness.row(&mut rows, "same-target-no-restart");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    harness.advance(300.0, true);
    harness.over(Some("two"), true, 30.0, 40.0);
    harness.advance(599.0, true);
    harness.row(&mut rows, "other-target-before-600");
    harness.advance(1.0, true);
    harness.row(&mut rows, "other-target-after-600");

    harness.reset();
    harness.over(Some("one"), false, 10.0, 20.0);
    harness.advance(700.0, false);
    harness.row(&mut rows, "unavailable-never-hover");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    harness.advance(300.0, true);
    harness.advance(400.0, false);
    harness.row(&mut rows, "became-unavailable-before-fire");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    let outputs = harness.probe.pointer_out(Some("one"));
    harness.consume(outputs);
    harness.advance(600.0, true);
    harness.row(&mut rows, "out-within-same-target");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    let outputs = harness.probe.pointer_out(Some("two"));
    harness.consume(outputs);
    harness.advance(600.0, true);
    harness.row(&mut rows, "out-to-other-target");

    harness.reset();
    harness.over(Some("one"), true, 10.0, 20.0);
    let outputs = harness.probe.blur();
    harness.consume(outputs);
    harness.advance(600.0, true);
    harness.row(&mut rows, "blur-cancels");

    harness.reset();
    harness.over(None, true, 10.0, 20.0);
    harness.advance(700.0, true);
    harness.row(&mut rows, "no-target");

    let mut actual = json!(rows);
    let mut expected = fixture;
    normalize_numbers(&mut actual);
    normalize_numbers(&mut expected);
    assert_eq!(actual, expected);
}
