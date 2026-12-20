use folia_omni::{
    get_provider_account_snapshot_cache_key, get_provider_cache_key, get_provider_cache_with_legacy_migration,
    get_provider_session_key, make_provider_account_snapshot, normalize_provider_account_snapshot,
    read_provider_session_value, remove_provider_session_value, write_provider_session_value,
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[tokio::test]
async fn provider_storage_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/provider-storage-fixture.json")).unwrap();
    let keys = json!({
        "cache": get_provider_cache_key("netease", "thing"),
        "session": get_provider_session_key("netease", "token"),
        "snapshot": get_provider_account_snapshot_cache_key("qq"),
    });
    assert_eq!(keys, fixture["keys"]);

    let db = Rc::new(RefCell::new(HashMap::<String, Value>::new()));
    let log = Rc::new(RefCell::new(Vec::<Value>::new()));
    let reader = |db: Rc<RefCell<HashMap<String, Value>>>, log: Rc<RefCell<Vec<Value>>>| {
        move |key: &str| {
            let key = key.to_owned();
            let db = db.clone();
            let log = log.clone();
            async move {
                log.borrow_mut().push(json!(["read", key]));
                db.borrow().get(&key).cloned()
            }
        }
    };
    let writer = |db: Rc<RefCell<HashMap<String, Value>>>, log: Rc<RefCell<Vec<Value>>>| {
        move |key: &str, value: &Value| {
            let key = key.to_owned();
            let value = value.clone();
            let db = db.clone();
            let log = log.clone();
            async move {
                log.borrow_mut().push(json!(["write", key, value]));
                db.borrow_mut().insert(key, value);
            }
        }
    };

    db.borrow_mut().insert("online_provider_netease_thing".into(), json!({"current":1}));
    let current = get_provider_cache_with_legacy_migration(
        "netease",
        "thing",
        &["legacy-a"],
        reader(db.clone(), log.clone()),
        writer(db.clone(), log.clone()),
    )
    .await;
    assert_eq!(json!({"cacheCurrent": current}), json!({"cacheCurrent": fixture["cacheCurrent"]}));

    db.borrow_mut().insert("legacy-one".into(), json!({"migrated":true}));
    db.borrow_mut().insert("legacy-two".into(), json!({"ignored":true}));
    log.borrow_mut().clear();
    let legacy = get_provider_cache_with_legacy_migration(
        "qq",
        "thing",
        &["legacy-null", "legacy-one", "legacy-two"],
        reader(db.clone(), log.clone()),
        writer(db.clone(), log.clone()),
    )
    .await;
    assert_eq!(legacy, Some(fixture["cacheLegacy"].clone()));
    assert_eq!(json!(log.borrow().clone()), fixture["cacheDbLog"]);
    log.borrow_mut().clear();
    let missing = get_provider_cache_with_legacy_migration(
        "kugou",
        "thing",
        &["legacy-missing"],
        reader(db.clone(), log.clone()),
        writer(db.clone(), log.clone()),
    )
    .await;
    assert_eq!(json!(missing), fixture["cacheMissing"]);
    assert_eq!(json!(log.borrow().clone()), fixture["cacheMissingLog"]);

    let local = Rc::new(RefCell::new(HashMap::<String, String>::new()));
    let read = |local: Rc<RefCell<HashMap<String, String>>>| move |key: &str| local.borrow().get(key).cloned();
    let write = |local: Rc<RefCell<HashMap<String, String>>>| {
        move |key: &str, value: &str| {
            local.borrow_mut().insert(key.to_owned(), value.to_owned());
        }
    };
    assert_eq!(
        json!(read_provider_session_value(
            "netease",
            "token",
            &["legacy-token"],
            read(local.clone()),
            write(local.clone())
        )),
        fixture["sessionInitial"]
    );
    write_provider_session_value("netease", "token", "abc", write(local.clone()));
    assert_eq!(
        json!(read_provider_session_value(
            "netease",
            "token",
            &["legacy-token"],
            read(local.clone()),
            write(local.clone())
        )),
        fixture["sessionWritten"]
    );
    local.borrow_mut().clear();
    local.borrow_mut().insert("legacy-token".into(), "legacy-value".into());
    assert_eq!(
        json!(read_provider_session_value(
            "netease",
            "token",
            &["legacy-token"],
            read(local.clone()),
            write(local.clone())
        )),
        fixture["sessionLegacy"]
    );
    assert_eq!(json!(local.borrow().get("online_provider:netease:token").cloned()), fixture["sessionAfterLegacy"]);
    remove_provider_session_value("netease", "token", &["legacy-token"], |key| {
        local.borrow_mut().remove(key);
    });
    assert_eq!(
        json!([
            local.borrow().get("online_provider:netease:token").cloned(),
            local.borrow().get("legacy-token").cloned()
        ]),
        fixture["sessionRemoved"]
    );

    for value in [
        json!(null),
        json!({"version":2,"user":{}}),
        json!({"version":1}),
        json!({"version":1,"user":{},"collections":null,"likedSongIds":[]}),
        json!({"version":1,"user":{},"collections":[],"likedSongIds":null}),
    ] {
        assert_eq!(normalize_provider_account_snapshot(&value), None);
    }
    let valid = json!({
        "version": 1, "savedAt": 2, "user": {"id":"u"}, "collections": [{"id":"c"}],
        "likedSongFileIds": ["old"], "likedSongIds": ["ok", "", 0, 1.5, null, "x"],
    });
    assert_eq!(normalize_provider_account_snapshot(&valid).unwrap(), fixture["validSnapshot"]);
    let saved = make_provider_account_snapshot(
        &json!({"user":{"id":"u"},"collections":[],"likedSongIds":["one"]}),
        123456789u64,
    );
    assert_eq!(saved, fixture["savedSnapshot"]);
}
