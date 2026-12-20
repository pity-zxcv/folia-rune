use folia_omni::{
    SOURCE_REGISTER_WAIT_MS, SourceReadiness, is_source_enabled, is_source_matching_only, source_registered_with,
    source_switched_off,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

async fn tick() {
    tokio::time::sleep(Duration::from_millis(2)).await;
}

fn controlled() -> (
    tokio::sync::oneshot::Sender<()>,
    impl std::future::Future<Output = Result<(), tokio::sync::oneshot::error::RecvError>>,
) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    (tx, async move { rx.await })
}

type Callback = Arc<dyn Fn() + Send + Sync>;

#[tokio::test]
async fn source_readiness_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-readiness-fixture.json")).unwrap();
    assert_eq!(json!({"sourceRegisterWaitMs":SOURCE_REGISTER_WAIT_MS}), fixture["constants"]);
    let readiness = SourceReadiness::default();
    assert_eq!(readiness.sources_settled_now(), fixture["initial"].as_bool().unwrap());
    let heard = Arc::new(Mutex::new(Vec::<bool>::new()));
    let heard_listener = {
        let heard = heard.clone();
        let readiness = readiness.clone();
        Box::new(move || heard.lock().push(readiness.sources_settled_now())) as Box<dyn FnMut() + Send>
    };
    let token = readiness.subscribe_sources_settled(heard_listener);

    let (first_tx, first_future) = controlled();
    readiness.set_builtin_sources_settled(first_future);
    let first_wait = {
        let readiness = readiness.clone();
        tokio::spawn(async move {
            readiness.builtin_sources_settled().await;
            "first"
        })
    };
    let after_set = readiness.sources_settled_now();
    first_tx.send(()).unwrap();
    tick().await;
    let after_first = json!({"now":readiness.sources_settled_now(),"wait":first_wait.await.unwrap()});

    let (old_tx, old_future) = controlled();
    let (new_tx, new_future) = controlled();
    readiness.set_builtin_sources_settled(old_future);
    readiness.set_builtin_sources_settled(new_future);
    let replaced_wait = {
        let readiness = readiness.clone();
        tokio::spawn(async move {
            readiness.builtin_sources_settled().await;
            "replacement"
        })
    };
    old_tx.send(()).unwrap();
    tick().await;
    let after_old = readiness.sources_settled_now();
    new_tx.send(()).unwrap();
    tick().await;
    let after_new = json!({"now":readiness.sources_settled_now(),"wait":replaced_wait.await.unwrap()});

    let (add_a_tx, add_a_future) = controlled();
    let (add_b_tx, add_b_future) = controlled();
    readiness.add_sources_settled_wait(add_a_future);
    readiness.add_sources_settled_wait(add_b_future);
    let added_wait = {
        let readiness = readiness.clone();
        tokio::spawn(async move {
            readiness.builtin_sources_settled().await;
            "added"
        })
    };
    let after_adds = readiness.sources_settled_now();
    add_a_tx.send(()).unwrap();
    tick().await;
    let after_one_add = readiness.sources_settled_now();
    add_b_tx.send(()).unwrap();
    tick().await;
    let after_both = json!({"now":readiness.sources_settled_now(),"wait":added_wait.await.unwrap()});

    let (reject_tx, reject_future) = controlled();
    readiness.add_sources_settled_wait(reject_future);
    let rejected_wait = {
        let readiness = readiness.clone();
        tokio::spawn(async move {
            readiness.builtin_sources_settled().await;
            "rejected"
        })
    };
    drop(reject_tx);
    tick().await;
    let after_reject = json!({"now":readiness.sources_settled_now(),"wait":rejected_wait.await.unwrap()});
    readiness.unsubscribe_sources_settled(token);

    let waits = json!({
        "afterSet":after_set,
        "afterFirstResolve":after_first,
        "afterOldResolve":after_old,
        "afterNewResolve":after_new,
        "afterAdds":after_adds,
        "afterOneAdd":after_one_add,
        "afterBothAdds":after_both,
        "afterReject":after_reject,
        "heard":json!(heard.lock().clone()),
    });
    assert_eq!(waits, fixture["waits"]);

    let registered = Arc::new(AtomicBool::new(false));
    let state_disabled = Arc::new(AtomicBool::new(false));
    let done = {
        let registered = registered.clone();
        let state_disabled = state_disabled.clone();
        Arc::new(move || registered.load(Ordering::SeqCst) || state_disabled.load(Ordering::SeqCst))
            as Arc<dyn Fn() -> bool + Send + Sync>
    };
    assert!(!is_source_enabled(registered.load(Ordering::SeqCst), "enabled"));
    assert!(source_switched_off("disabled"));
    assert!(!is_source_matching_only(registered.load(Ordering::SeqCst), "matching"));
    assert_eq!(
        json!({
            "enabledPredicateBefore": is_source_enabled(false, "enabled"),
            "switchedOff": source_switched_off("disabled"),
            "matchingBefore": is_source_matching_only(false, "matching"),
            "enabledPredicateAfter": is_source_enabled(true, "enabled"),
            "matchingAfter": is_source_matching_only(false, "matching"),
        }),
        fixture["registration"]
    );

    let callbacks = Arc::new(Mutex::new(Vec::<Callback>::new()));
    let subscribe = |callbacks: Arc<Mutex<Vec<Callback>>>| {
        Arc::new(move |callback: Callback| {
            callbacks.lock().push(callback);
            Box::new(|| {}) as Box<dyn FnOnce() + Send>
        }) as Arc<dyn Fn(Callback) -> Box<dyn FnOnce() + Send> + Send + Sync>
    };
    let registry_subscribe = subscribe(callbacks.clone());
    let state_subscribe = subscribe(callbacks.clone());
    let waiting = tokio::spawn({
        let done = done.clone();
        async move { source_registered_with(100, done, &*registry_subscribe, &*state_subscribe).await }
    });
    tick().await;
    registered.store(true, Ordering::SeqCst);
    for callback in callbacks.lock().clone() {
        callback();
    }
    waiting.await.unwrap();

    let timeout_done = Arc::new(|| false) as Arc<dyn Fn() -> bool + Send + Sync>;
    let empty_subscribe = Arc::new(|_: Callback| Box::new(|| {}) as Box<dyn FnOnce() + Send>)
        as Arc<dyn Fn(Callback) -> Box<dyn FnOnce() + Send> + Send + Sync>;
    source_registered_with(5, timeout_done, &*empty_subscribe, &*empty_subscribe).await;
}
