use folia_core::DebouncedFocusSync;
use serde_json::{Value, json};

fn ints(value: &Value) -> Value {
    match value {
        Value::Number(number) if number.as_f64().is_some_and(|n| n.fract() == 0.0) => json!(number.as_f64().unwrap() as i64),
        Value::Array(items) => Value::Array(items.iter().map(ints).collect()),
        Value::Object(items) => Value::Object(items.iter().map(|(k, v)| (k.clone(), ints(v))).collect()),
        value => value.clone(),
    }
}

#[test]
fn debounced_focus_sync_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/debounced-focus-fixture.json")).unwrap();
    let mut model = DebouncedFocusSync::new(1.0);
    let mut calls = Vec::new();
    let mut rows = Vec::new();
    let mut row = |label: &str, model: &DebouncedFocusSync, calls: &[f64]| {
        rows.push(json!([label, model.local_value(), calls]));
    };
    row("initial", &model, &calls);
    model.sync_prop(2.0);
    row("prop-2", &model, &calls);
    model.set_local(5.0, 40.0);
    row("set-5", &model, &calls);
    calls.extend(model.advance(25.0));
    row("before-deadline", &model, &calls);
    calls.extend(model.advance(25.0));
    row("after-deadline", &model, &calls);
    model.set_local(6.0, 40.0);
    model.set_local(7.0, 40.0);
    row("rapid-6-7", &model, &calls);
    calls.extend(model.advance(50.0));
    row("rapid-expired", &model, &calls);
    model.sync_prop(9.0);
    row("external-9-cancels-match", &model, &calls);
    calls.extend(model.advance(50.0));
    row("after-external", &model, &calls);
    assert_eq!(ints(&json!(rows)), ints(&fixture));
}
