use folia_omni::{QueueAddInsertBehavior, apply_queue_add_behavior, queue_for_playing_now};
use serde_json::{Value, json};

fn plain(id: i64) -> Value {
    json!({"id": id, "name": format!("song-{id}")})
}

fn behavior_json(result: folia_omni::QueueAddBehaviorResult) -> Value {
    json!({
        "nextQueue": result.next_queue,
        "affectedSongs": result.affected_songs,
        "changed": result.changed,
    })
}

fn apply(queue: Vec<Value>, songs: Vec<Value>, current: Option<Value>, behavior: QueueAddInsertBehavior) -> Value {
    behavior_json(apply_queue_add_behavior(&queue, &songs, current.as_ref(), behavior))
}

#[test]
fn queue_add_behavior_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/queue-add-behavior-fixture.json")).unwrap();

    let result = apply(vec![plain(1), plain(2)], vec![plain(3), plain(4)], Some(plain(1)), QueueAddInsertBehavior::Append);
    assert_eq!(result, fixture["appendNew"]);

    let result = apply(
        vec![plain(1), plain(2), plain(3)],
        vec![plain(2), plain(1), plain(4), plain(4)],
        Some(plain(1)),
        QueueAddInsertBehavior::Append,
    );
    assert_eq!(result, fixture["appendReordersExistingAndSkipsCurrent"]);

    let result = apply(
        vec![plain(1), plain(2), plain(3)],
        vec![plain(4), plain(5)],
        Some(plain(2)),
        QueueAddInsertBehavior::Next,
    );
    assert_eq!(result, fixture["nextAfterCurrent"]);

    let result = apply(vec![plain(1), plain(2)], vec![plain(3)], Some(plain(9)), QueueAddInsertBehavior::Next);
    assert_eq!(result, fixture["nextWithoutAnchor"]);

    let result = apply(vec![plain(1)], vec![plain(1)], Some(plain(1)), QueueAddInsertBehavior::Append);
    assert_eq!(result, fixture["emptyTargets"]);

    let local = |id: &str| json!({"id": id, "name": format!("song-{id}"), "isLocal": true, "localRef": {"songId": 7}});
    let stage = json!({"id":"s1","name":"song-s1","isStage":true});
    let navidrome = json!({"id":"n1","name":"song-n1","sourceRef":{"kind":"navidrome","mediaId":"nav-1"}});
    let result = apply(vec![local("l1"), stage], vec![local("l2"), navidrome], None, QueueAddInsertBehavior::Append);
    assert_eq!(result, fixture["sources"]);

    let result = queue_for_playing_now(&[plain(1), plain(2)], &plain(2), Some(&plain(1)), QueueAddInsertBehavior::Append);
    assert_eq!(json!(result), fixture["playNowExisting"]);

    let result = queue_for_playing_now(&[], &plain(2), Some(&plain(1)), QueueAddInsertBehavior::Append);
    assert_eq!(json!(result), fixture["playNowEmptyWithCurrentAppend"]);

    let result = queue_for_playing_now(&[], &plain(2), None, QueueAddInsertBehavior::Next);
    assert_eq!(json!(result), fixture["playNowEmptyNext"]);
}
