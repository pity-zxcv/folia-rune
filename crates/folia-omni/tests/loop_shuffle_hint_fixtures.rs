use folia_omni::{LoopPressStreak, advance_loop_press_streak};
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
fn loop_streak_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/loop-streak-fixture.json")).unwrap();
    let mut streak = LoopPressStreak { count: 0, last_at: f64::NEG_INFINITY };
    let sequence: Vec<Value> = [1000.0, 1200.0, 2600.0, 2700.0, 2800.0, 5000.0, 5100.0, 6500.0, 6600.0, 6700.0, 6701.0]
        .into_iter()
        .map(|now| {
            let result = advance_loop_press_streak(streak, now);
            streak = result.streak;
            json!({"now":now,"streak":result.streak,"triggered":result.triggered})
        })
        .collect();
    assert_eq!(normalized(&json!(sequence)), normalized(&fixture["sequence"]));
    assert_eq!(
        normalized(
            &serde_json::to_value(advance_loop_press_streak(LoopPressStreak { count: 1, last_at: 1000.0 }, 2500.0))
                .unwrap()
        ),
        normalized(&fixture["exactGap"])
    );
    assert_eq!(
        normalized(
            &serde_json::to_value(advance_loop_press_streak(LoopPressStreak { count: 1, last_at: 1000.0 }, 2501.0))
                .unwrap()
        ),
        normalized(&fixture["overGap"])
    );
}
