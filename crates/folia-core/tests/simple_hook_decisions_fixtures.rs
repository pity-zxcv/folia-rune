use folia_core::{update_indicator_visible, window_buttons_at_top_left};
use serde_json::{Value, json};

#[test]
fn simple_hook_decisions_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/simple-hooks-fixture.json")).unwrap();
    let window_rows = fixture["windowButtons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let (electron, side, lights) = match row[0].as_str().unwrap() {
                "no-electron" => (false, "left", true),
                "electron-left" => (true, "left", false),
                "electron-native-lights" => (true, "right", true),
                _ => (true, "right", false),
            };
            json!([row[0].clone(), window_buttons_at_top_left(true, electron, side, lights)])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(window_rows), fixture["windowButtons"]);

    let statuses = json!({
        "available-unseen": {"updateCheckEnabled":true,"availableVersion":"1.2.3","updateSeen":false},
        "seen": {"updateCheckEnabled":true,"availableVersion":"1.2.3","updateSeen":true},
        "check-off": {"updateCheckEnabled":false,"availableVersion":"1.2.3","updateSeen":false},
        "none": {"updateCheckEnabled":true,"availableVersion":null,"updateSeen":false}
    });
    let update_rows = fixture["updateIndicator"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let label = row[0].as_str().unwrap();
            json!([label, update_indicator_visible(Some(&statuses[label]))])
        })
        .collect::<Vec<_>>();
    assert_eq!(json!(update_rows), fixture["updateIndicator"]);
}
