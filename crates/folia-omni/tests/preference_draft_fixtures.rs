use folia_omni::{changes_of, draft_of, ratio_side, snap_ratio};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/preference-draft-fixture.json")).expect("fixture")
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| {
                (number.fract() == 0.0 && number >= i64::MIN as f64 && number <= i64::MAX as f64)
                    .then(|| Value::from(number as i64))
            })
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

fn items() -> Vec<Value> {
    vec![
        json!({"key":"mood","kind":"choice","value":"a","defaultValue":"a","options":[{"value":"a"},{"value":"b"}]}),
        json!({"key":"familiar","kind":"ratio","value":50,"defaultValue":50,"min":0,"max":100,"snapWithin":3}),
        json!({"key":"new","kind":"ratio","value":50,"defaultValue":50,"min":0,"max":100}),
    ]
}

#[test]
fn preference_draft_matches_upstream_fixture() {
    let fixture = fixture();
    let items = items();
    assert_eq!(json!({"draft":draft_of(&items,false),"defaults":draft_of(&items,true)}), fixture[0][1]);
    let snap = vec![
        snap_ratio(&items[1], -10.0),
        snap_ratio(&items[1], 0.0),
        snap_ratio(&items[1], 47.0),
        snap_ratio(&items[1], 52.9),
        snap_ratio(&items[1], 53.1),
        snap_ratio(&items[1], 110.0),
        snap_ratio(&items[2], 52.9),
    ];
    assert_eq!(normalize_numbers(&json!(snap)), fixture[1][1]);
    let changes = vec![
        changes_of(&items, &json!({})),
        changes_of(&items, &json!({"mood":"a","familiar":50,"new":50})),
        changes_of(&items, &json!({"mood":"b","familiar":60,"new":0})),
        changes_of(&items, &json!({"mood":"bad","familiar":-1,"new":101})),
        changes_of(&items, &json!({"mood":"b","unknown":"x"})),
        changes_of(&items, &json!({"mood":1,"familiar":"x"})),
    ];
    assert_eq!(json!(changes), fixture[2][1]);
    assert_eq!(
        vec![ratio_side(&items[1], 49.9), ratio_side(&items[1], 50.0), ratio_side(&items[1], 50.1)],
        fixture[3][1].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>()
    );
}
