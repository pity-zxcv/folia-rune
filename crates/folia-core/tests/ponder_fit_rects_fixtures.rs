use folia_core::{PonderRect, PonderStageChrome, PonderViewport, fit_rects_to_stage};
use serde_json::Value;
use std::collections::BTreeMap;

fn rects(value: &Value) -> BTreeMap<String, PonderRect> {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, rect)| (name.clone(), serde_json::from_value(rect.clone()).unwrap()))
        .collect()
}

fn num(value: &Value, key: &str) -> f64 {
    value[key].as_f64().unwrap()
}

fn assert_rect_value(actual: &BTreeMap<String, PonderRect>, expected: &Value, name: &str) {
    let expected = expected.as_object().unwrap();
    assert_eq!(actual.len(), expected.len(), "{name} len");
    for (key, expected_rect) in expected {
        let actual_rect = &actual[key];
        for field in ["left", "top", "width", "height"] {
            let actual_value = match field {
                "left" => actual_rect.left,
                "top" => actual_rect.top,
                "width" => actual_rect.width,
                _ => actual_rect.height,
            };
            assert!((actual_value - expected_rect[field].as_f64().unwrap()).abs() < 1e-9, "{name}.{key}.{field}");
        }
        assert_eq!(
            actual_rect.radius.as_deref(),
            expected_rect.get("radius").and_then(Value::as_str),
            "{name}.{key}.radius"
        );
    }
}

#[test]
fn fit_rects_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/fit-rects-fixture.json")).unwrap();
    for (name, case) in fixture.as_object().unwrap() {
        let input = &case["input"];
        let actual = fit_rects_to_stage(
            &rects(&input["rects"]),
            PonderViewport { width: num(&input["viewport"], "width"), height: num(&input["viewport"], "height") },
            PonderStageChrome {
                top: num(&input["chrome"], "top"),
                bottom: num(&input["chrome"], "bottom"),
                left: input["chrome"].get("left").and_then(Value::as_f64),
                right: input["chrome"].get("right").and_then(Value::as_f64),
            },
            input.get("gap").and_then(Value::as_f64),
        );
        assert_rect_value(&actual, &case["result"], name);
    }
}
