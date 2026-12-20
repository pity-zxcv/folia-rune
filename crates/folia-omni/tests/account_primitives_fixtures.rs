use folia_omni::{
    ANSWER_LIMIT_MS, AnsweredWithinError, CHECK_INTERVAL_MS, LikedReadDecision, answered_within, decide_liked_read,
};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/account-primitives-fixture.json")).unwrap()
}

fn shape<T, E: ToString>(result: Result<T, AnsweredWithinError<E>>, convert: impl FnOnce(T) -> Value) -> Value {
    match result {
        Ok(value) => json!({"state":"resolved","value":convert(value)}),
        Err(AnsweredWithinError::Timeout(error)) => json!({"state":"rejected","message":error.message()}),
        Err(AnsweredWithinError::Inner(error)) => json!({"state":"rejected","message":error.to_string()}),
    }
}

#[test]
fn liked_read_decisions_match_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(CHECK_INTERVAL_MS, fixture["constants"]["CHECK_INTERVAL_MS"].as_f64().unwrap());
    assert_eq!(ANSWER_LIMIT_MS, fixture["constants"]["ANSWER_LIMIT_MS"].as_u64().unwrap());
    let decision = |signed_in, under_way, since, count| decide_liked_read(signed_in, under_way, since, count).as_str();
    let cases = json!({
        "signedOut": decision(false,false,None,None),
        "noCountUnderWay": decision(true,true,None,None),
        "noCountRecent": decision(true,false,Some(CHECK_INTERVAL_MS-1.0),None),
        "noCountAtInterval": decision(true,false,Some(CHECK_INTERVAL_MS),None),
        "noCountNever": decision(true,false,None,None),
        "countNull": decision(true,false,None,Some((2.0,None))),
        "countSame": decision(true,false,None,Some((2.0,Some(2.0)))),
        "countDifferent": decision(true,false,None,Some((2.0,Some(3.0)))),
        "countDifferentSignedOut": decision(false,false,None,Some((2.0,Some(3.0)))),
        "countZeroVsHeld": decision(true,false,None,Some((1.0,Some(0.0)))),
    });
    assert_eq!(cases, fixture["decisions"]);
    assert_eq!(LikedReadDecision::ReadWhole.as_str(), "read whole");
}

#[tokio::test]
async fn answered_within_matches_upstream_fixture() {
    let fixture = fixture();
    let success = answered_within(async { Ok::<_, String>("ok") }, 0).await;
    assert_eq!(shape(success, |value| json!(value)), fixture["answeredWithin"]["immediateSuccess"]);
    let failure = answered_within(async { Err::<(), _>("inner failed".to_owned()) }, 0).await;
    assert_eq!(shape(failure, |_| Value::Null), fixture["answeredWithin"]["immediateFailure"]);
    let timed_out = answered_within(std::future::pending::<Result<(), String>>(), 1).await;
    assert_eq!(shape(timed_out, |_| Value::Null), fixture["answeredWithin"]["timedOut"]);
}
