use folia_omni::{
    AccountMoments, AccountMomentsDeps, LikedCountCall, MomentAccount, MomentAccountLookup, MomentLog, MomentNow,
    ReadLikedWholeCall,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

#[derive(Clone, Copy, PartialEq)]
enum CountMode {
    Undefined,
    Null,
    Number,
    Deferred,
    Error,
}

struct State {
    events: Vec<String>,
    account: Option<MomentAccount>,
    now: f64,
    count_mode: CountMode,
    count_value: f64,
    count_sender: Option<oneshot::Sender<Result<Option<f64>, String>>>,
    whole_mode: &'static str,
}

impl Default for State {
    fn default() -> Self {
        Self {
            events: vec![],
            account: None,
            now: 10000.0,
            count_mode: CountMode::Number,
            count_value: 0.0,
            count_sender: None,
            whole_mode: "alike",
        }
    }
}

impl State {
    fn reset(&mut self) {
        let now = self.now + 6000.0;
        *self = Self { now, ..Self::default() };
    }
}

fn account(user_id: i64, liked_held: f64) -> MomentAccount {
    MomentAccount { user_id: json!(user_id), liked_held }
}

fn make_moments(state: Arc<Mutex<State>>) -> AccountMoments {
    let account_lookup: Arc<MomentAccountLookup> = {
        let state = state.clone();
        Arc::new(move |_provider| state.lock().unwrap().account.clone())
    };
    let liked_count: Arc<LikedCountCall> = {
        let state = state.clone();
        Arc::new(move |_provider, user_id| {
            let mut state = state.lock().unwrap();
            state.events.push(format!("count:ask:{}", user_id.as_i64().unwrap()));
            match state.count_mode {
                CountMode::Undefined => None,
                CountMode::Deferred => {
                    let (tx, rx) = oneshot::channel();
                    state.count_sender = Some(tx);
                    Some(Box::pin(async move { rx.await.unwrap_or_else(|_| Err("dropped".into())) }))
                }
                CountMode::Error => Some(Box::pin(async move { Err("count failed".to_owned()) })),
                CountMode::Null => Some(Box::pin(async move { Ok(None) })),
                CountMode::Number => {
                    let value = state.count_value;
                    Some(Box::pin(async move { Ok(Some(value)) }))
                }
            }
        })
    };
    let read_whole: Arc<ReadLikedWholeCall> = {
        let state = state.clone();
        Arc::new(move |_provider, user_id, counted_empty| {
            let mode = state.lock().unwrap().whole_mode;
            state.lock().unwrap().events.push(format!("whole:read:{}:{counted_empty}", user_id.as_i64().unwrap()));
            Box::pin(async move { if mode == "error" { Err("whole failed".to_owned()) } else { Ok(mode == "alike") } })
        })
    };
    let now: Arc<MomentNow> = {
        let state = state.clone();
        Arc::new(move || state.lock().unwrap().now)
    };
    let log: Arc<MomentLog> = {
        let state = state.clone();
        Arc::new(move |kind, message| state.lock().unwrap().events.push(format!("{kind}:{message}")))
    };
    AccountMoments::new(AccountMomentsDeps {
        account: account_lookup,
        liked_count,
        read_liked_whole: read_whole,
        now,
        log,
    })
}

fn events(state: &Arc<Mutex<State>>) -> Value {
    json!(state.lock().unwrap().events)
}

fn account_json(user_id: i64, liked_held: f64) -> Option<MomentAccount> {
    Some(account(user_id, liked_held))
}

#[tokio::test]
async fn account_moments_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/account-moments-fixture.json")).unwrap();
    let state = Arc::new(Mutex::new(State::default()));
    let mut output = json!({});
    macro_rules! fresh {
        () => {{
            state.lock().unwrap().reset();
            make_moments(state.clone())
        }};
    }

    let moments = fresh!();
    moments.moment("window-returned", "fixture").await;
    output["noAccount"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 3.0);
    state.lock().unwrap().count_mode = CountMode::Undefined;
    moments.moment("window-returned", "fixture").await;
    output["noAdapterCount"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 3.0);
    state.lock().unwrap().count_mode = CountMode::Null;
    moments.moment("window-returned", "fixture").await;
    output["nullCount"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 3.0);
    state.lock().unwrap().count_value = 3.0;
    moments.moment("window-returned", "fixture").await;
    output["equalCount"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 3.0);
    state.lock().unwrap().count_value = 0.0;
    moments.moment("window-returned", "fixture").await;
    output["countedEmpty"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_value = 7.0;
    moments.moment("window-returned", "fixture").await;
    output["changedRead"] = events(&state);
    state.lock().unwrap().account = account_json(42, 6.0);
    state.lock().unwrap().count_value = 8.0;
    state.lock().unwrap().now += 6000.0;
    state.lock().unwrap().events.push("--after-like-in-folia".into());
    moments.moment("home-entered", "fixture").await;
    output["aheadAfterFoliaLike"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_value = 7.0;
    state.lock().unwrap().whole_mode = "different";
    moments.moment("window-returned", "fixture").await;
    output["notAlikeFirst"] = events(&state);
    state.lock().unwrap().now += 6000.0;
    moments.moment("home-entered", "fixture").await;
    output["notAlikeSecond"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_mode = CountMode::Error;
    moments.moment("window-returned", "fixture").await;
    output["countFailure"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_value = 7.0;
    state.lock().unwrap().whole_mode = "error";
    moments.moment("window-returned", "fixture").await;
    output["wholeFailure"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_mode = CountMode::Deferred;
    let first = moments.moment("window-returned", "fixture");
    tokio::pin!(first);
    assert!(tokio::time::timeout(Duration::from_millis(5), &mut first).await.is_err());
    moments.moment("home-entered", "fixture").await;
    output["underwaySecond"] = events(&state);
    state.lock().unwrap().account = None;
    state.lock().unwrap().count_sender.take().unwrap().send(Ok(Some(8.0))).unwrap();
    first.await;
    output["accountLeft"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_mode = CountMode::Deferred;
    let switched = moments.moment("window-returned", "fixture");
    tokio::pin!(switched);
    assert!(tokio::time::timeout(Duration::from_millis(5), &mut switched).await.is_err());
    state.lock().unwrap().account = account_json(43, 5.0);
    state.lock().unwrap().count_sender.take().unwrap().send(Ok(Some(8.0))).unwrap();
    switched.await;
    output["userSwitched"] = events(&state);

    let moments = fresh!();
    state.lock().unwrap().account = account_json(42, 5.0);
    state.lock().unwrap().count_value = 5.0;
    moments.moment("window-returned", "fixture").await;
    output["intervalFirst"] = events(&state);
    state.lock().unwrap().now += 4999.0;
    state.lock().unwrap().count_value = 6.0;
    moments.moment("home-entered", "fixture").await;
    output["insideInterval"] = events(&state);
    state.lock().unwrap().now += 1.0;
    moments.moment("home-entered", "fixture").await;
    output["atInterval"] = events(&state);

    assert_eq!(output, fixture);
}
