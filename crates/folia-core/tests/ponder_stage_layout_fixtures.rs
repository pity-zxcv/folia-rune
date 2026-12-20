use folia_core::{PonderViewport, ponder_stage_screen};
use serde_json::Value;

#[test]
fn ponder_stage_layout_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-stage-fixture.json")).unwrap();
    for case in fixture.as_array().unwrap() {
        let actual = ponder_stage_screen(
            PonderViewport {
                width: case["viewport"]["width"].as_f64().unwrap(),
                height: case["viewport"]["height"].as_f64().unwrap(),
            },
            case["gutter"].as_f64(),
        );
        for key in ["left", "top", "width", "height"] {
            let expected = case["result"][key].as_f64().unwrap();
            let actual = match key {
                "left" => actual.left,
                "top" => actual.top,
                "width" => actual.width,
                _ => actual.height,
            };
            assert!((actual - expected).abs() < 1e-9, "{key}");
        }
    }
}
