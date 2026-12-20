use folia_omni::lyric_fallback_platform_status;
use serde_json::{Value, json};

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

#[test]
fn lyric_fallback_status_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/lyric-fallback-status-fixture.json")).unwrap();
    let cases = [
        (true, true, vec![Some("fallback")], None),
        (false, false, vec![Some("source")], None),
        (false, false, vec![Some("fallback")], None),
        (false, false, vec![], None),
        (true, false, vec![Some("fallback"), Some("source")], None),
        (true, false, vec![None, None], Some(123.0)),
        (true, false, vec![Some("source"), Some("source")], Some(123.0)),
        (true, false, vec![None, Some("source")], Some(123.0)),
        (true, false, vec![None, None], None),
        (true, false, vec![], None),
        (true, false, vec![None, Some("source")], None),
    ];
    let actual = cases
        .iter()
        .map(|(carried, off, routes, paused)| lyric_fallback_platform_status(*carried, *off, routes, *paused))
        .collect::<Vec<_>>();
    assert_eq!(normalize_numbers(&json!(actual)), fixture);
}
