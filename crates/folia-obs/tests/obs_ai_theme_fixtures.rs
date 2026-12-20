use folia_obs::ObsAiThemeController;
use serde_json::{Value, json};

fn theme(name: &str) -> Value {
    json!({"light":{"name":name},"dark":{"name":name}})
}

fn theme_or_null(controller: &ObsAiThemeController) -> Value {
    controller.theme().cloned().unwrap_or(Value::Null)
}

#[test]
fn obs_ai_theme_controller_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/obs-ai-theme-fixture.json")).unwrap();
    let mut controller = ObsAiThemeController::default();
    let mut calls = Vec::new();
    let mut rows = Vec::new();
    let mut row = |label: &str, controller: &ObsAiThemeController, calls: &[Value]| {
        rows.push(json!([label, theme_or_null(controller), calls]));
    };
    let mut apply = |controller: &mut ObsAiThemeController, key: &str, title: Option<&str>, lyrics: &str| {
        controller.apply_effect(true, true, key, title, lyrics);
    };
    let mut advance = |controller: &mut ObsAiThemeController, ms: f64, calls: &mut Vec<Value>| {
        if let Some(request) = controller.advance(ms) {
            calls.push(json!([request.lyrics_text, {"songTitle":request.song_title.unwrap()}, {"endpoint":"ai"}]));
        }
    };

    apply(&mut controller, "", None, "");
    row("no-track", &controller, &calls);
    apply(&mut controller, "A artist", Some("A"), "");
    row("track-a-no-lyrics", &controller, &calls);
    apply(&mut controller, "A artist", Some("A"), "la");
    row("lyrics-a-pending", &controller, &calls);
    advance(&mut controller, 1080.0, &mut calls);
    row("lyrics-a-requested", &controller, &calls);
    controller.resolve(1, theme("theme-a"));
    row("theme-a-complete", &controller, &calls);
    apply(&mut controller, "A artist", Some("A"), "la tweaked");
    row("completed-tweak-ignored", &controller, &calls);
    advance(&mut controller, 1080.0, &mut calls);
    row("completed-tweak-expired", &controller, &calls);
    apply(&mut controller, "B artist", Some("B"), "la tweaked");
    row("track-b-stale-lyrics", &controller, &calls);
    advance(&mut controller, 1080.0, &mut calls);
    row("stale-expired-no-request", &controller, &calls);
    apply(&mut controller, "B artist", Some("B"), "lb one");
    row("lyrics-b-one", &controller, &calls);
    advance(&mut controller, 500.0, &mut calls);
    apply(&mut controller, "B artist", Some("B"), "lb two");
    row("lyrics-b-two-redebounced", &controller, &calls);
    advance(&mut controller, 700.0, &mut calls);
    row("before-second-deadline", &controller, &calls);
    advance(&mut controller, 420.0, &mut calls);
    row("second-requested", &controller, &calls);
    controller.resolve(3, theme("stale-cancelled"));
    row("theme-b-complete", &controller, &calls);
    assert_eq!(json!(rows), fixture);
}
