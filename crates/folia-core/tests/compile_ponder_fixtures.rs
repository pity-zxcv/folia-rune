use folia_core::{PonderCompileStep, compile_ponder_scene};
use serde_json::{Value, json};

fn normalized(value: &Value) -> Value {
    match value {
        Value::Number(number) => Value::Number(serde_json::Number::from_f64(number.as_f64().unwrap()).unwrap()),
        Value::Array(items) => Value::Array(items.iter().map(normalized).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalized(value))).collect())
        }
        _ => value.clone(),
    }
}

#[test]
fn compile_ponder_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/compile-ponder-fixture.json")).unwrap();
    let steps: Vec<PonderCompileStep> = serde_json::from_value(json!([
        {"kind":"caption","id":"c1","durationMs":1000,"keyframe":true},
        {"kind":"cursor","id":"move","durationMs":500},
        {"kind":"caption","id":"parallel","durationMs":900,"withPrevious":true,"keyframe":true},
        {"kind":"pause","id":"p1"},
        {"kind":"pause","id":"p2","dwellMs":120},
        {"kind":"highlight","id":"h","durationMs":300,"keyframe":true}
    ]))
    .unwrap();
    assert_eq!(
        normalized(&serde_json::to_value(compile_ponder_scene(&steps)).unwrap()),
        normalized(&fixture["compiled"])
    );
    assert_eq!(normalized(&serde_json::to_value(compile_ponder_scene(&[])).unwrap()), normalized(&fixture["empty"]));
}
