use folia_omni::ExploreFeedMemory;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn sections(titles: &[&str]) -> Vec<Value> {
    titles.iter().map(|title| json!({"title":title,"items":[]})).collect()
}

fn collection_item(id: &str) -> Value {
    json!({"kind":"collection","collection":{"providerId":"p","type":"playlist","id":id}})
}

fn song_item(id: &str) -> Value {
    json!({"kind":"song","song":{"id":id}})
}

fn visible_ids(items: Vec<Value>) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            if item.get("kind").and_then(Value::as_str) == Some("collection") {
                item.pointer("/collection/id").and_then(Value::as_str).unwrap().to_owned()
            } else {
                item.pointer("/song/id").and_then(Value::as_str).unwrap().to_owned()
            }
        })
        .collect()
}

#[test]
fn explore_feed_memory_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/explore-memory-fixture.json")).unwrap();
    let stored = Arc::new(Mutex::new(HashMap::from([(
        "folia_explore_memory".to_owned(),
        "{\"orders\":{\"good\":[[\"old\",100],[\"bad\"]],\"invalid\":\"no\"},\"takenOut\":{\"good\":1000,\"bad\":\"x\",\"future\":2000}}".to_owned(),
    )])));
    let writes = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let read_storage = {
        let stored = stored.clone();
        Arc::new(move |key: &str, fallback: &str| {
            stored.lock().unwrap().get(key).cloned().unwrap_or_else(|| fallback.to_owned())
        })
    };
    let write_storage = {
        let stored = stored.clone();
        let writes = writes.clone();
        Arc::new(move |key: &str, value: &str| {
            writes.lock().unwrap().push((key.to_owned(), value.to_owned()));
            stored.lock().unwrap().insert(key.to_owned(), value.to_owned());
        })
    };
    let mut memory = ExploreFeedMemory::new(read_storage, write_storage);
    memory.reset();
    let first = memory.in_kept_order("good", sections(&["new", "old", "new"]), 1000);
    let first_order: Vec<Value> = first.iter().map(|section| section.get("title").cloned().unwrap()).collect();
    let write_after_first = writes.lock().unwrap().last().cloned();
    let second = memory.in_kept_order("good", sections(&["new"]), 2000);
    let second_order: Vec<Value> = second.iter().map(|section| section.get("title").cloned().unwrap()).collect();
    let write_after_second = writes.lock().unwrap().last().cloned();

    memory.reset();
    let many_titles: Vec<String> = (0..202).map(|index| format!("h{index}")).collect();
    let many_sections: Vec<Value> = many_titles.iter().map(|title| json!({"title":title,"items":[]})).collect();
    let many_result = memory.in_kept_order("many", many_sections, 3000);
    let many_result_titles: Vec<String> =
        many_result.iter().map(|section| section.get("title").and_then(Value::as_str).unwrap().to_owned()).collect();
    let many = json!({
        "length": many_result_titles.len(),
        "first": many_result_titles.first(),
        "last": many_result_titles.last(),
        "hasH0": many_result_titles.iter().any(|title| title == "h0"),
        "hasH1": many_result_titles.iter().any(|title| title == "h1"),
        "hasH2": many_result_titles.iter().any(|title| title == "h2"),
        "hasH201": many_result_titles.iter().any(|title| title == "h201"),
    });

    memory.reset();
    let initially_visible = visible_ids(memory.without_taken_out(
        vec![collection_item("good"), collection_item("future"), collection_item("missing"), song_item("good")],
        10_000,
    ));
    memory.note_collection_saved(&json!({"providerId":"p","type":"playlist","id":"taken"}), false, 10_000);
    let taken_visible = memory.without_taken_out(vec![collection_item("taken")], 10_000).len();
    let taken_write = writes.lock().unwrap().last().cloned();
    memory.note_collection_saved(&json!({"providerId":"p","type":"playlist","id":"taken"}), true, 10_000);
    let saved_visible = memory.without_taken_out(vec![collection_item("taken")], 10_000).len();
    let saved_write = writes.lock().unwrap().last().cloned();

    memory.reset();
    memory.note_collection_saved(&json!({"providerId":"p","type":"playlist","id":"expire"}), false, 10_000);
    let expired_at = 10_000 + 7 * 24 * 60 * 60 * 1000 + 1;
    let expired_visible = memory.without_taken_out(vec![collection_item("expire")], expired_at).len();
    memory.note_collection_saved(&json!({"providerId":"p","type":"playlist","id":"cleanup"}), false, expired_at);
    let cleanup_write = writes.lock().unwrap().last().cloned();
    let output = json!({
        "firstOrder": first_order,
        "writeAfterFirst": write_after_first,
        "secondOrder": second_order,
        "writeAfterSecond": write_after_second,
        "many": many,
        "initiallyVisible": initially_visible,
        "takenVisible": taken_visible,
        "takenWrite": taken_write,
        "savedVisible": saved_visible,
        "savedWrite": saved_write,
        "expiredVisible": expired_visible,
        "cleanupWrite": cleanup_write,
        "writesCount": writes.lock().unwrap().len(),
    });
    assert_eq!(output, fixture);
}
