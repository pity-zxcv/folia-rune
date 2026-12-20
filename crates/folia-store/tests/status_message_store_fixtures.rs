use folia_store::{STATUS_LOADING_DELAY_MS, StatusMessage, StatusMessageStore};
use serde_json::Value;

fn message(kind: &str, text: &str) -> StatusMessage {
    StatusMessage::new(kind, text)
}

fn snap(store: &StatusMessageStore) -> Value {
    serde_json::to_value(store.snapshot()).unwrap()
}

#[test]
fn status_message_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/status-message-store-fixture.json")).unwrap();
    let mut store = StatusMessageStore::default();
    assert_eq!(snap(&store), fixture["initial"]);

    store.set_message(Some(message("info", "alpha")));
    assert_eq!(snap(&store), fixture["afterAlpha"]);
    store.set_message(Some(message("info", "alpha")));
    assert_eq!(snap(&store), fixture["afterRepeatedAlpha"]);
    let mut beta = message("success", "beta");
    beta.channel = Some("play-mode".to_owned());
    store.set_message(Some(beta));
    assert_eq!(snap(&store), fixture["afterBeta"]);
    store.set_message(Some(message("info", "alpha-two")));
    assert_eq!(snap(&store), fixture["afterAlphaTwo"]);
    let mut gamma = message("error", "gamma");
    gamma.channel = Some("play-mode".to_owned());
    store.set_message(Some(gamma));
    assert_eq!(snap(&store), fixture["afterGamma"]);
    let mut loading = message("info", "manual-loading");
    loading.activity = Some("loading".to_owned());
    store.set_message(Some(loading));
    assert_eq!(snap(&store), fixture["afterManualLoading"]);
    let manual_id = store.snapshot().entries.last().unwrap().message.activity_id.unwrap();
    store.update_activity(manual_id, |shown| {
        let mut next = shown.clone();
        next.activity = Some("success".to_owned());
        next.text = "manual-done".to_owned();
        next.duration_ms = Some(850);
        Some(next)
    });
    assert_eq!(snap(&store), fixture["afterActivityUpdate"]);
    store.update_channel("song-theme", |current| {
        Some(message("info", if current.is_some() { "should-not-use" } else { "theme-created" }))
    });
    assert_eq!(snap(&store), fixture["afterChannelCreate"]);
    store.update_channel("song-theme", |_| None);
    assert_eq!(snap(&store), fixture["afterChannelDrop"]);
    let dismiss_key = store.snapshot().entries[0].key.clone();
    store.dismiss_toast(&dismiss_key);
    assert_eq!(snap(&store), fixture["afterDismiss"]);
    for index in 0..7 {
        store.set_message(Some(message("info", &format!("cap-{index}"))));
    }
    assert_eq!(snap(&store), fixture["afterCap"]);

    store.reset();
    let quick = store.begin_status_loading("quick", "playback-load");
    store.advance_time(STATUS_LOADING_DELAY_MS - 1);
    store.complete_status_loading(Some(&quick), "quick-done");
    store.advance_time(STATUS_LOADING_DELAY_MS + 10);
    assert_eq!(snap(&store), fixture["quickLoader"]);

    store.reset();
    let retry = store.begin_status_loading("loading", "playback-load");
    store.revise_status_loading(Some(&retry), |shown| {
        let mut next = shown.clone();
        next.text = "retrying".to_owned();
        next
    });
    assert_eq!(snap(&store), fixture["revisedLoader"]);
    store.complete_status_loading(Some(&retry), "retry-done");
    assert_eq!(snap(&store), fixture["completedLoader"]);

    store.reset();
    let failing = store.begin_status_loading("failing", "playback-load");
    store.advance_time(STATUS_LOADING_DELAY_MS);
    assert_eq!(snap(&store), fixture["shownFailureLoader"]);
    store.fail_status_loading(Some(&failing), "failed-text");
    assert_eq!(snap(&store), fixture["failedLoader"]);
}
