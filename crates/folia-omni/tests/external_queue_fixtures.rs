use folia_omni::external_queue_successors;
use serde_json::{Value, json};

fn song(id: &str, provider_id: &str) -> Value {
    json!({"id":id,"name":id,"sourceRef":{"kind":"online","providerId":provider_id,"mediaId":id}})
}

#[test]
fn external_queue_successors_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/external-queue-fixture.json")).unwrap();
    let current = song("current", "target");
    let first = song("first", "target");
    let second = song("second", "target");
    let unplayable = song("unplayable", "target");
    let other = song("other", "other");
    let local = json!({"id":"local","name":"local","isLocal":true,"localRef":{"songId":"local"}});
    let duplicate_first = song("first", "target");
    let queue = vec![
        current.clone(),
        unplayable.clone(),
        first.clone(),
        other.clone(),
        second.clone(),
        local.clone(),
        duplicate_first.clone(),
    ];
    let playable = |song: &Value| song.get("id").and_then(Value::as_str) != Some("unplayable");
    let yes = |_: &Value| true;
    let actual = json!({
        "off": external_queue_successors(&current, &queue, "off", false, playable),
        "all": external_queue_successors(&current, &queue, "all", false, playable),
        "one": external_queue_successors(&current, &queue, "one", false, playable),
        "fm": external_queue_successors(&current, &queue, "all", true, playable),
        "defaultPlayable": external_queue_successors(&current, &queue, "off", false, yes),
        "currentMissing": external_queue_successors(&song("missing", "target"), &queue, "off", false, playable),
        "localCurrent": external_queue_successors(&local, &queue, "off", false, playable),
        "duplicateStop": external_queue_successors(&first, &[first.clone(), song("first", "target"), song("after", "target")], "off", false, playable),
        "endOff": external_queue_successors(&duplicate_first, &queue, "off", false, playable),
    });
    assert_eq!(actual, fixture);
}
