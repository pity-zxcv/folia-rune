use folia_core::{playback_route_summary, web_audio_signal};
use serde_json::Value;

#[test]
fn hifi_route_helpers_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/hifiroute-fixture.json")).unwrap();
    for row in fixture["web"].as_array().unwrap() {
        let input = &row["input"];
        assert_eq!(
            web_audio_signal(input["source"].as_str(), input.get("representation").filter(|value| !value.is_null())),
            row["out"],
            "web"
        );
    }
    for row in fixture["summary"].as_array().unwrap() {
        let input = &row["input"];
        let verdict = input.get("hifi").filter(|value| !value.is_null()).and_then(|path| path.get("verdict")).and_then(Value::as_str);
        let got = playback_route_summary(verdict, input["web"]["transcode"].as_str().unwrap());
        assert_eq!(got.map(Value::from).unwrap_or(Value::Null), row["out"], "summary");
    }
}
