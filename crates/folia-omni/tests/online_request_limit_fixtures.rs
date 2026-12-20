use std::sync::{Arc, Mutex};

use folia_omni::{OnlineRequestLimitError, OnlineRequestTimeout, with_online_request_limit};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/online-request-limit-fixture.json")).unwrap()
}

fn shape<T, E: ToString>(result: Result<T, OnlineRequestLimitError<E>>, convert: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => json!({"state":"resolved","value":convert(value)}),
        Err(OnlineRequestLimitError::Timeout(error)) => {
            json!({"state":"rejected","name":OnlineRequestTimeout::NAME,"message":error.message()})
        }
        Err(OnlineRequestLimitError::Inner(error)) => {
            json!({"state":"rejected","name":"Error","message":error.to_string()})
        }
    }
}

#[tokio::test]
async fn online_request_limit_matches_upstream_fixture() {
    let fixture = fixture();

    let success = with_online_request_limit(|_| async { Ok::<_, String>("ok") }, 0).await;
    assert_eq!(shape(success, |value| json!(value)), fixture["immediateSuccess"]);

    let failure = with_online_request_limit(|_| async { Err::<(), _>("inner failed".to_owned()) }, 0).await;
    assert_eq!(shape(failure, |_| Value::Null), fixture["immediateFailure"]);

    let seen_signal = Arc::new(Mutex::new(None));
    let store_signal = seen_signal.clone();
    let timed_out = with_online_request_limit(
        move |signal| {
            *store_signal.lock().unwrap() = Some(signal);
            async { std::future::pending::<Result<(), String>>().await }
        },
        1,
    )
    .await;
    let shaped = shape(timed_out, |_| Value::Null);
    assert_eq!(
        shaped,
        json!({"state":"rejected","name":"OnlineRequestTimeout","message":"The request was not answered in 0.001 s"})
    );
    let signal_aborted = seen_signal.lock().unwrap().as_ref().unwrap().aborted();
    let mut expected = fixture["timedOut"].clone();
    assert_eq!(signal_aborted, expected["signalAborted"].as_bool().unwrap());
    expected.as_object_mut().unwrap().remove("signalAborted");
    assert_eq!(shaped, expected);

    let sync_equivalent = with_online_request_limit(|_| async { Err::<(), _>("sync throw".to_owned()) }, 100).await;
    assert_eq!(shape(sync_equivalent, |_| Value::Null), fixture["thrownSync"]);
    assert_eq!(
        json!({"name":OnlineRequestTimeout::NAME,"message":OnlineRequestTimeout { limit_ms: 2500 }.message()}),
        fixture["timeoutProbe"]
    );
}
