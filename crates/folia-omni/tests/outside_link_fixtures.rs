use folia_omni::{open_outside_link_with, open_ponder_action_url_with, opens_through_desktop_app};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn browser(events: Arc<Mutex<Vec<Value>>>) -> impl FnOnce(&str, &str, &str) {
    move |url, target, features| {
        events.lock().unwrap().push(json!(["open", url, target, features]));
    }
}

#[tokio::test]
async fn outside_link_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/outside-link-fixture.json")).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = events.clone();
    let desktop = move |url: String| {
        let captured = captured.clone();
        async move {
            captured.lock().unwrap().push(json!(["electron", url]));
            Ok::<_, String>(())
        }
    };
    assert!(opens_through_desktop_app(true));
    open_outside_link_with("https://a", Some(desktop), browser(events.clone())).await.unwrap();
    assert_eq!(json!([true, serde_json::to_value(events.lock().unwrap().clone()).unwrap()]), fixture["desktop"]);

    events.lock().unwrap().clear();
    let no_desktop: Option<fn(String) -> std::future::Ready<Result<(), String>>> = None;
    assert!(!opens_through_desktop_app(false));
    open_outside_link_with("https://b", no_desktop, browser(events.clone())).await.unwrap();
    assert_eq!(json!([false, serde_json::to_value(events.lock().unwrap().clone()).unwrap()]), fixture["web"]);
}

#[tokio::test]
async fn ponder_action_url_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/ponder-action-url-fixture.json")).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let captured = events.clone();
    let desktop = move |url: String| {
        let captured = captured.clone();
        async move {
            captured.lock().unwrap().push(json!(["electron", url]));
            Ok::<_, String>(())
        }
    };
    let no_log = |_error: String| panic!("unexpected failure");
    open_ponder_action_url_with("https://a", Some(desktop), browser(events.clone()), no_log).await;

    let captured = events.clone();
    let desktop = move |_url: String| {
        let _captured = captured.clone();
        async move { Err::<(), _>("denied".to_owned()) }
    };
    let log_events = events.clone();
    let logger = move |error: String| {
        log_events.lock().unwrap().push(json!([
            "error",
            "[ponder] Failed to open action url:",
            format!("Error: {error}")
        ]));
    };
    open_ponder_action_url_with("https://bad", Some(desktop), browser(events.clone()), logger).await;
    assert_eq!(serde_json::to_value(events.lock().unwrap().clone()).unwrap(), fixture);
}
