use folia_core::{PonderAnchorSource, PonderRect, refresh_ponder_dom_rect_snapshot};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn r(n: f64) -> PonderRect {
    PonderRect { left: n, top: n + 1.0, width: n + 2.0, height: n + 3.0, radius: None }
}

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
fn dom_snapshot_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/dom-snapshot-fixture.json")).unwrap();
    let scene1: BTreeMap<String, PonderAnchorSource> = serde_json::from_value(json!({
        "one":{"kind":"dom","selector":"#a"},
        "two":{"kind":"dom","selector":"#b"},
        "syn":{"kind":"synthetic","rect":{"left":0,"top":0,"width":0,"height":0}}
    }))
    .unwrap();
    let scene2: BTreeMap<String, PonderAnchorSource> = serde_json::from_value(json!({
        "again":{"kind":"dom","selector":"#a"},
        "missing":{"kind":"dom","selector":"#c"}
    }))
    .unwrap();
    let mut previous = BTreeMap::new();
    previous.insert("#old".to_owned(), r(50.0));
    previous.insert("#c".to_owned(), r(60.0));
    previous.insert("#a".to_owned(), r(1.0));
    let before = previous.clone();
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let result = refresh_ponder_dom_rect_snapshot(
        &[scene1, scene2],
        {
            let calls = calls.clone();
            move |selector| {
                calls.lock().unwrap().push(selector.to_owned());
                match selector {
                    "#a" => Some(r(10.0)),
                    "#b" => Some(r(20.0)),
                    _ => None,
                }
            }
        },
        &previous,
    );
    assert_eq!(normalized(&serde_json::to_value(result).unwrap()), normalized(&fixture["result"]));
    assert_eq!(serde_json::to_value(calls.lock().unwrap().clone()).unwrap(), fixture["calls"]);
    assert_eq!(normalized(&serde_json::to_value(&previous).unwrap()), normalized(&fixture["previousAfter"]));
    assert_eq!(previous, before);
}
