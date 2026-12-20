use folia_ui_rune::ponder_relative_rect::relative_rect_style;
use serde_json::{Value, json};

#[test]
fn relative_rect_style_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/relative-rect-fixture.json")).expect("fixture");
    let inputs = vec![
        json!({}),
        json!({"left":0.04,"right":0.04,"top":0.21,"height":0.09}),
        json!({"right":0.06,"bottom":0.062,"width":0.032,"square":true}),
        json!({"left":0.1,"width":0.4,"aspect":2}),
        json!({"top":0.1,"height":0.2,"aspect":3}),
        json!({"bottom":0.1,"height":0.2,"square":false}),
    ];
    let actual: Vec<_> = inputs.iter().map(relative_rect_style).collect();
    assert_eq!(json!(actual), fixture);
}
