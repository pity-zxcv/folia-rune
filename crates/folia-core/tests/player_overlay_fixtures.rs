use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/player-overlay-fixture.json")).unwrap()
}

#[test]
fn player_overlay_geometry_matches_upstream_fixture() {
    let fixture = fixture();
    let bounds = json!({"left": 10, "top": 20, "width": 100, "height": 80});
    let rects = [
        json!({"left": 20, "top": 30, "width": 20, "height": 10}),
        json!({"left": 0, "top": 0, "width": 30, "height": 40}),
        json!({"left": 200, "top": 0, "width": 10, "height": 10}),
        json!({"left": 110, "top": 20, "width": 10, "height": 10}),
        json!({"left": null, "top": 20, "width": 10, "height": 10}),
        json!({"left": 5, "top": 90, "width": 20, "height": 20}),
    ];
    for (row, rect) in fixture["clips"].as_array().unwrap().iter().zip(rects.iter()) {
        let actual = folia_core::clip_player_layout_rect(rect, &bounds).unwrap_or(Value::Null);
        assert_eq!(actual, row["output"], "clip {}", row["name"]);
    }

    let obstacles = vec![
        json!({"key":"zeta","role":"control","kind":"button","rect":{"left":15,"top":25,"width":10,"height":5}}),
        json!({"key":"alpha","role":"panel","kind":"sheet","rect":{"left":80,"top":70,"width":50,"height":40}}),
        json!({"key":"zeta","role":"control","kind":"button","rect":{"left":5,"top":20,"width":10,"height":5}}),
        json!({"key":"outside","role":"panel","kind":"sheet","rect":{"left":200,"top":0,"width":5,"height":5}}),
    ];
    let insets = json!({"top":12.5,"right":200,"bottom":-5,"left":null});
    let frozen = folia_core::freeze_player_layout(&bounds, &obstacles, Some(&insets));
    assert_eq!(frozen, fixture["frozen"]);
    assert!(folia_core::same_player_layout(Some(&frozen), Some(&fixture["frozen"])));
    assert_eq!(folia_core::same_player_layout(Some(&frozen), Some(&fixture["frozen"])), fixture["same"].as_bool().unwrap());

    let mut changed = fixture["frozen"].clone();
    changed["insets"]["top"] = json!(fixture["frozen"]["insets"]["top"].as_f64().unwrap() + 1.0);
    assert_eq!(folia_core::same_player_layout(Some(&frozen), Some(&changed)), fixture["differentInset"].as_bool().unwrap());
    let mut reversed = fixture["frozen"].clone();
    reversed["obstacles"].as_array_mut().unwrap().reverse();
    assert_eq!(folia_core::same_player_layout(Some(&frozen), Some(&reversed)), fixture["differentOrder"].as_bool().unwrap());
    assert!(folia_core::same_player_layout(None, None));
    assert!(!folia_core::same_player_layout(Some(&frozen), None));
}
