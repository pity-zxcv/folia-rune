use folia_core::{
    PonderAnchorSource, PonderRect, PonderViewport, anchor_point_to_px, relative_rect_to_px, resolve_ponder_anchors,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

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

fn anchors() -> BTreeMap<String, PonderAnchorSource> {
    serde_json::from_value(json!({
        "domOk": {"kind":"dom","selector":"#ok"},
        "domFallback": {"kind":"dom","selector":"#missing","fallback":{"left":0.5,"top":0.25,"width":0.2,"height":0.1,"aspect":0.5,"anchorX":"center","anchorY":"center"}},
        "domMissing": {"kind":"dom","selector":"#none"},
        "syn": {"kind":"synthetic","radius":"8px","rect":{"left":0.1,"top":0.2,"width":0.3,"height":0.2,"anchorX":"right","anchorY":"bottom"}},
        "rel": {"kind":"relative","from":"domOk","rect":{"left":0.1,"top":0.2,"width":0.5,"height":0.4}},
        "square": {"kind":"relative","from":"domOk","rect":{"right":0.1,"bottom":0.2,"width":0.25,"square":true}},
        "expanded": {"kind":"derived","from":"rel","expand":{"left":5,"right":7,"top":3,"bottom":4}},
        "pointed": {"kind":"derived","from":"rel","at":{"anchor":"rel","x":0.25,"y":0.75,"offset":{"x":10,"y":-5}},"size":{"width":40,"height":20}},
        "chain": {"kind":"derived","from":"expanded","expand":{"left":-1,"right":-1}}
    }))
    .unwrap()
}

fn dom_rect() -> PonderRect {
    PonderRect { left: 100.0, top: 120.0, width: 400.0, height: 200.0, radius: Some("3px".into()) }
}

#[test]
fn resolve_anchors_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/resolve-anchors-fixture.json")).unwrap();
    let viewport = PonderViewport { width: 1000.0, height: 800.0 };
    let read = |selector: &str| (selector == "#ok").then(dom_rect);
    let resolved = resolve_ponder_anchors(&anchors(), read, viewport).unwrap();
    assert_eq!(normalized(&serde_json::to_value(&resolved).unwrap()), normalized(&fixture["resolved"]));
    let point = serde_json::from_value::<folia_core::PonderAnchorPoint>(
        json!({"anchor":"rel","x":0.25,"y":0.75,"offset":{"x":10,"y":-5}}),
    )
    .unwrap();
    let point = anchor_point_to_px(&point, &resolved).unwrap();
    assert_eq!(normalized(&json!({"x":point.0,"y":point.1})), normalized(&fixture["point"]));
    assert!(anchor_point_to_px(&serde_json::from_value(json!({"anchor":"none"})).unwrap(), &resolved).is_none());

    for row in fixture["relatives"].as_array().unwrap() {
        let rect = match row[0].as_str().unwrap() {
            "explicit" => json!({"left":0.1,"top":0.2,"width":0.5,"height":0.4}),
            "square" => json!({"right":0.1,"bottom":0.2,"width":0.25,"square":true}),
            _ => json!({"left":0.2,"top":0.1,"aspect":2}),
        };
        let actual = relative_rect_to_px(&dom_rect(), &serde_json::from_value(rect).unwrap());
        assert_eq!(normalized(&serde_json::to_value(actual).unwrap()), normalized(&row[1]));
    }

    let cycle_anchors: BTreeMap<String, PonderAnchorSource> = serde_json::from_value(json!({
        "a":{"kind":"derived","from":"b"},
        "b":{"kind":"derived","from":"a"}
    }))
    .unwrap();
    let error = resolve_ponder_anchors(&cycle_anchors, |_| None, viewport).unwrap_err();
    assert_eq!(error, fixture["cycle"].as_str().unwrap());
}
