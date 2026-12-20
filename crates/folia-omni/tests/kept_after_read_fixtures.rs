use folia_omni::kept_after_read;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/kept-after-read-fixture.json")).unwrap()
}

fn read(extra: Value) -> Value {
    let mut row = json!({"userId":"u1","beganAt":10_000,"order":1});
    for (key, value) in extra.as_object().unwrap() {
        row[key] = value.clone();
    }
    row
}

fn ids(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn call(
    read: Value,
    answer_ids: Value,
    whole: bool,
    not_kept: Value,
    held: Value,
    user: Option<Value>,
    newest_applied: f64,
    touched: impl FnMut(&str, f64) -> bool,
) -> Value {
    kept_after_read(
        &read,
        &ids(&answer_ids),
        whole,
        &ids(&not_kept),
        &ids(&held),
        user.as_ref(),
        newest_applied,
        touched,
    )
}

#[test]
fn kept_after_read_matches_upstream_fixture() {
    let fixture = fixture();
    let no_touch = |_: &str, _: f64| false;
    let cases = json!({
        "refusedStale": call(read(json!({})), json!([]), true, json!([]), json!([]), Some(json!("u1")), 2.0, no_touch),
        "refusedSignedOut": call(read(json!({})), json!([]), true, json!([]), json!([]), None, 0.0, no_touch),
        "refusedUndefinedUser": call(read(json!({})), json!([]), true, json!([]), json!([]), None, 0.0, no_touch),
        "refusedDifferentUser": call(read(json!({})), json!([]), true, json!([]), json!([]), Some(json!("u2")), 0.0, no_touch),
        "numericSameUser": call(read(json!({"userId":42})), json!([]), true, json!([]), json!([]), Some(json!("42")), 0.0, no_touch),
        "refusedEmptyWhole": call(read(json!({})), json!([]), true, json!([]), json!(["a"]), Some(json!("u1")), 0.0, no_touch),
        "emptyWholeCountedEmpty": call(read(json!({"countedEmpty":true})), json!([]), true, json!([]), json!(["a"]), Some(json!("u1")), 0.0, no_touch),
        "wholePlain": call(
            read(json!({})),
            json!([1,"2",2,"x"]),
            true,
            json!([]),
            json!(["old",2,2,"2"]),
            Some(json!("u1")),
            0.0,
            no_touch,
        ),
        "wholePressed": call(
            read(json!({})),
            json!(["readPressed","heldPlain","readPlain"]),
            true,
            json!([]),
            json!(["heldPressed","heldPlain"]),
            Some(json!("u1")),
            0.0,
            |key,time| key.ends_with("Pressed") && time == 5_000.0,
        ),
        "partialKeepsHeld": call(
            read(json!({})),
            json!(["new","old"]),
            false,
            json!(["drop","pressedDrop","absent"]),
            json!(["old","drop","pressedDrop"]),
            Some(json!("u1")),
            0.0,
            |key,_| key == "pressedDrop",
        ),
        "partialDuplicateIds": call(
            read(json!({})),
            json!([1,"1",3]),
            false,
            json!([]),
            json!([1,"1",2]),
            Some(json!("u1")),
            0.0,
            no_touch,
        ),
    });
    assert_eq!(cases, fixture);
}
