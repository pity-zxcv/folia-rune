use folia_omni::{listening_rank_collection, listening_rank_page, with_listen_count};
use serde_json::{Value, json};

fn canonical_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(values) => Value::Array(values.iter().map(canonical_numbers).collect()),
        Value::Object(object) => object.iter().map(|(key, value)| (key.clone(), canonical_numbers(value))).collect(),
        value => value.clone(),
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/listening-rank-fixture.json")).unwrap()
}

#[test]
fn listening_rank_collections_match_upstream_fixture() {
    let fixture = fixture();
    let user = json!({"id":"u-1","name":"User One","avatarUrl":"avatar://u1"});
    let no_avatar = json!({"id":42,"name":"No Avatar"});
    let covered = json!({"id":1,"album":{"coverUrl":"cover://1"}});
    let empty_cover = json!({"id":2,"album":{"coverUrl":""}});
    let plain = json!({"id":3,"name":"Plain"});
    let collections = json!({
        "weekCover": listening_rank_collection("netease", &user, "week", &[plain.clone(), covered]),
        "allFallbackAvatar": listening_rank_collection("qq", &user, "all", std::slice::from_ref(&plain)),
        "emptyCoverFallsBack": listening_rank_collection("qq", &user, "all", &[empty_cover]),
        "noCoverNoAvatar": listening_rank_collection("netease", &no_avatar, "week", std::slice::from_ref(&plain)),
        "emptySongs": listening_rank_collection("netease", &user, "week", &[]),
    });
    assert_eq!(canonical_numbers(&collections), canonical_numbers(&fixture["collections"]));
}

#[test]
fn listening_rank_counts_and_pages_match_upstream_fixture() {
    let fixture = fixture();
    let song = json!({"id":9,"name":"Song","listenCount":4});
    let counts = [
        json!(5),
        json!("7.8"),
        json!("bad"),
        json!(-1),
        json!(0),
        Value::Null,
        Value::Null,
        json!(""),
        json!(true),
        Value::Null,
        Value::Null,
        json!(" 9 "),
    ];
    let listen_counts: Vec<Value> = counts.iter().map(|count| with_listen_count(&song, count)).collect();
    assert_eq!(canonical_numbers(&json!(listen_counts)), canonical_numbers(&fixture["listenCounts"]));

    let songs = vec![json!(1), json!(2), json!(3), json!(4), json!(5)];
    let pages = vec![
        listening_rank_page(&songs, 2, 0),
        listening_rank_page(&songs, 2, 2),
        listening_rank_page(&songs, 3, 4),
        listening_rank_page(&songs, 0, 0),
        listening_rank_page(&[], 2, 0),
    ];
    assert_eq!(canonical_numbers(&json!(pages)), canonical_numbers(&fixture["pages"]));
}
