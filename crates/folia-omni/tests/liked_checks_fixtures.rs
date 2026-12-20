use folia_omni::{LIKED_CHECK_SLICE, LikedChecks, LikedChecksDeps, SongInPlay};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

fn song(provider_id: &str, media_id: &str) -> SongInPlay {
    SongInPlay { provider_id: provider_id.to_owned(), media_id: json!(media_id) }
}

async fn tick() {
    tokio::time::sleep(Duration::from_millis(5)).await;
}

#[tokio::test]
async fn liked_checks_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/liked-checks-fixture.json")).unwrap();
    assert_eq!(json!({"slice":LIKED_CHECK_SLICE}), fixture["constants"]);
    let events = Arc::new(Mutex::new(Vec::<Value>::new()));
    let pending = Arc::new(Mutex::new(Vec::<tokio::sync::oneshot::Sender<Result<Value, Value>>>::new()));
    let user = Arc::new(Mutex::new(json!("u1")));
    let read_serial = Arc::new(Mutex::new(0u64));

    let asker_lookup = {
        let events = events.clone();
        let pending = pending.clone();
        Arc::new(move |provider_id: &str| {
            if provider_id == "none" {
                return None;
            }
            let provider_id = provider_id.to_owned();
            let events = events.clone();
            let pending = pending.clone();
            Some(Arc::new(move |ids: Vec<Value>| {
                events.lock().push(json!({"event":"ask","providerId":provider_id,"ids":ids}));
                let (tx, rx) = tokio::sync::oneshot::channel();
                pending.lock().push(tx);
                Box::pin(async move { rx.await.unwrap_or(Err(json!("dropped"))) })
                    as std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>>
            })
                as Arc<
                    dyn Fn(
                            Vec<Value>,
                        )
                            -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>>
                        + Send
                        + Sync,
                >)
        })
            as Arc<
                dyn Fn(
                        &str,
                    ) -> Option<
                        Arc<
                            dyn Fn(
                                    Vec<Value>,
                                )
                                    -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, Value>> + Send>>
                                + Send
                                + Sync,
                        >,
                    > + Send
                    + Sync,
            >
    };
    let signed_in = {
        let user = user.clone();
        Arc::new(move |_: &str| user.lock().clone()) as Arc<dyn Fn(&str) -> Value + Send + Sync>
    };
    let begin = {
        let events = events.clone();
        let read_serial = read_serial.clone();
        Arc::new(move |provider_id: &str, user_id: &Value| {
            let mut serial = read_serial.lock();
            *serial += 1;
            let read = format!("read{}", *serial);
            events.lock().push(json!({"event":"begin","providerId":provider_id,"userId":user_id,"read":read}));
            json!(read)
        }) as Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>
    };
    let apply = {
        let events = events.clone();
        Arc::new(move |read: Value, liked: Vec<Value>, not_liked: Vec<Value>| {
            events.lock().push(json!({"event":"apply","read":read,"liked":liked,"notLiked":not_liked}));
        }) as Arc<dyn Fn(Value, Vec<Value>, Vec<Value>) + Send + Sync>
    };
    let checks = Arc::new(LikedChecks::new(LikedChecksDeps {
        signed_in,
        asker: asker_lookup,
        begin_liked_read: begin,
        apply_liked_check: apply,
    }));
    let resolve_next = |value: Value| {
        pending.lock().remove(0).send(Ok(value)).unwrap();
    };
    let reject_next = || {
        pending.lock().remove(0).send(Err(json!("q failed"))).unwrap();
    };
    let event_count = |events: &Arc<Mutex<Vec<Value>>>| events.lock().len();
    let mut output = json!({"constants":{"slice":LIKED_CHECK_SLICE}});

    checks.liked_read("p", json!("u1"), false);
    checks.songs_in_play(vec![song("p", "a"), song("p", "b"), song("p", "a"), song("other", "x")]);
    tick().await;
    output["afterFirstAsk"] = json!(event_count(&events));
    resolve_next(json!({"a":true,"b":false}));
    tick().await;
    checks.songs_in_play(vec![song("p", "a"), song("p", "b")]);
    tick().await;
    output["afterRepeat"] = json!(event_count(&events));

    checks.liked_read("p", json!("u1"), true);
    checks.songs_in_play(vec![song("p", "a")]);
    tick().await;
    output["afterWhole"] = json!(event_count(&events));

    checks.liked_read("p", json!("u1"), false);
    tick().await;
    output["afterNewPartial"] = json!(event_count(&events));
    resolve_next(json!({"a":true}));
    tick().await;

    checks.songs_in_play(vec![song("p", "c")]);
    tick().await;
    output["afterC"] = json!(event_count(&events));
    checks.liked_read("p", json!("u1"), false);
    tick().await;
    output["afterReplacementRead"] = json!(event_count(&events));
    resolve_next(json!({"c":false}));
    tick().await;
    output["afterDroppedAnswer"] = json!(event_count(&events));
    resolve_next(json!({"c":true}));
    tick().await;
    output["afterReplacementAnswer"] = json!(event_count(&events));

    *user.lock() = json!("u2");
    checks.liked_read("p", json!("u1"), false);
    checks.songs_in_play(vec![song("p", "d")]);
    tick().await;
    output["afterUserMismatch"] = json!(event_count(&events));
    *user.lock() = json!("u1");

    checks.liked_read("q", json!("u1"), false);
    checks.songs_in_play(vec![song("q", "x")]);
    tick().await;
    output["beforeFailure"] = json!(event_count(&events));
    reject_next();
    tick().await;
    output["afterFailure"] = json!(event_count(&events));
    checks.songs_in_play(vec![song("q", "y")]);
    tick().await;
    output["afterFailureRepeat"] = json!(event_count(&events));

    let many: Vec<SongInPlay> = (0..55).map(|index| song("many", &format!("m{index}"))).collect();
    checks.liked_read("many", json!("u1"), false);
    checks.songs_in_play(many.clone());
    tick().await;
    output["beforeSliceResolve"] = json!(event_count(&events));
    let first_states = json!(
        many[..50]
            .iter()
            .map(|song| (song.media_id.as_str().unwrap().to_owned(), Value::Bool(true)))
            .collect::<serde_json::Map<String, Value>>()
    );
    resolve_next(first_states);
    tick().await;
    output["afterSliceFirst"] = json!(event_count(&events));
    let second_states = json!(
        many[50..]
            .iter()
            .map(|song| (song.media_id.as_str().unwrap().to_owned(), Value::Bool(false)))
            .collect::<serde_json::Map<String, Value>>()
    );
    resolve_next(second_states);
    tick().await;
    output["finalEventCount"] = json!(event_count(&events));

    output["events"] = json!(events.lock().clone());
    assert_eq!(output, fixture);
}
