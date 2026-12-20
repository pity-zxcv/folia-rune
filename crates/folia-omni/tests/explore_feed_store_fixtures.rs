use folia_omni::{
    BoxFuture, ExploreFeedDeps, ExploreFeedError, ExploreFeedMemory, ExploreFeedStore, SharedExploreMemory,
    explore_page_key,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn item(id: &str) -> Value {
    json!({"kind":"collection","collection":{"providerId":"p","type":"playlist","id":id,"name":id}})
}

fn section(id: &str, title: &str, ids: &[&str], more_cursor: Option<&str>) -> Value {
    let mut value = json!({"id":id,"title":title,"items":ids.iter().map(|id| item(id)).collect::<Vec<_>>()});
    if let Some(cursor) = more_cursor {
        value["moreCursor"] = json!(cursor);
    }
    value
}

fn answers() -> Arc<Mutex<HashMap<String, Vec<Value>>>> {
    Arc::new(Mutex::new(HashMap::new()))
}

fn pop_answer(answers: &Arc<Mutex<HashMap<String, Vec<Value>>>>, key: &str) -> Result<Value, ExploreFeedError> {
    let Some(answer) = answers
        .lock()
        .unwrap()
        .get_mut(key)
        .and_then(|answers| if answers.is_empty() { None } else { Some(answers.remove(0)) })
    else {
        return Err(ExploreFeedError::Message(format!("no feed answer for {key}")));
    };
    if let Some(error) = answer.get("error").and_then(Value::as_str) {
        return Err(ExploreFeedError::Message(error.to_owned()));
    }
    Ok(answer)
}

fn state(store: &ExploreFeedStore) -> Value {
    serde_json::to_value(store.state()).unwrap()
}

#[tokio::test]
async fn explore_feed_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/explore-feed-store-fixture.json")).unwrap();
    let stored = Arc::new(Mutex::new(HashMap::<String, String>::new()));
    let read_storage = {
        let stored = stored.clone();
        Arc::new(move |key: &str, fallback: &str| {
            stored.lock().unwrap().get(key).cloned().unwrap_or_else(|| fallback.to_owned())
        })
    };
    let write_storage = {
        let stored = stored.clone();
        Arc::new(move |key: &str, value: &str| {
            stored.lock().unwrap().insert(key.to_owned(), value.to_owned());
        })
    };
    let memory = Arc::new(Mutex::new(ExploreFeedMemory::new(read_storage, write_storage)));
    let feed_answers = answers();
    let section_answers = answers();
    let feed_calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let section_calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let get_feed: Arc<
        dyn Fn(Option<String>, Vec<Value>) -> BoxFuture<'static, Result<Value, ExploreFeedError>> + Send + Sync,
    > = {
        let answers = feed_answers.clone();
        let calls = feed_calls.clone();
        Arc::new(move |cursor: Option<String>, listened: Vec<Value>| {
            let answers = answers.clone();
            let calls = calls.clone();
            Box::pin(async move {
                calls.lock().unwrap().push(json!([cursor.clone(), listened.len()]));
                let key = cursor.unwrap_or_else(|| "<first>".to_owned());
                pop_answer(&answers, &key)
            })
        })
    };
    let get_section: Arc<dyn Fn(String) -> BoxFuture<'static, Result<Value, ExploreFeedError>> + Send + Sync> = {
        let answers = section_answers.clone();
        let calls = section_calls.clone();
        Arc::new(move |cursor: String| {
            let answers = answers.clone();
            let calls = calls.clone();
            Box::pin(async move {
                calls.lock().unwrap().push(cursor.clone());
                pop_answer(&answers, &cursor).map_err(|error| match error {
                    ExploreFeedError::Message(message) if message.starts_with("no feed answer") => {
                        ExploreFeedError::Message(message.replace("no feed answer", "no section answer"))
                    }
                    other => other,
                })
            })
        })
    };
    let deps = ExploreFeedDeps {
        memory: Arc::new(SharedExploreMemory(memory)),
        get_explore_feed: get_feed,
        get_explore_section_items: get_section,
        now: Arc::new(|| 10_000),
        log: Arc::new(|_| {}),
        warn: Arc::new(|_| {}),
    };
    let store = ExploreFeedStore::new(deps);
    let key = explore_page_key("p", "u", "en");
    feed_answers.lock().unwrap().insert("<first>".to_owned(), vec![json!({"sections":[],"nextCursor":"empty1"})]);
    feed_answers.lock().unwrap().insert("empty1".to_owned(), vec![json!({"sections":[],"nextCursor":"empty2"})]);
    feed_answers.lock().unwrap().insert(
        "empty2".to_owned(),
        vec![json!({"sections":[section("s1","First",&["i1","i2"],Some("sec1")),section("s2","Second",&["x1"],None)],"nextCursor":"page2"})],
    );
    store.load(&key, vec![json!({"id":"listened"})]).await;
    let mut output = json!({
        "key": key,
        "initial": state(&store),
        "feedCallsAfterInitial": feed_calls.lock().unwrap().clone(),
    });

    feed_answers.lock().unwrap().insert(
        "page2".to_owned(),
        vec![json!({"sections":[
            section("s1","First",&["other"],Some("duplicate-id")),
            section("copy","First",&["copyitem"],Some("duplicate-title")),
            section("s3","Third",&["t1"],Some("sec3")),
        ],"nextCursor":"page3"})],
    );
    store.load_more().await;
    output["afterLoadMore"] = state(&store);

    section_answers.lock().unwrap().insert("sec1".to_owned(), vec![json!({"items":[item("i3")],"moreCursor":"sec1b"})]);
    store.load_more_of("s1").await;
    output["afterLoadMoreOf"] = state(&store);

    section_answers
        .lock()
        .unwrap()
        .insert("sec1b".to_owned(), vec![json!({"items":[item("i4"),item("i5")],"moreCursor":"sec1b"})]);
    store.load(&key, Vec::new()).await;
    output["afterRefresh"] = state(&store);
    output["sectionCalls"] = json!(section_calls.lock().unwrap().clone());

    store.note_saved(&json!({"providerId":"p","type":"playlist","id":"i5"}), false);
    output["afterNoteSaved"] = state(&store);
    store.clear();
    output["afterClear"] = state(&store);
    assert_eq!(output, fixture);
}
