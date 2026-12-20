use folia_mods::{FoliumPageStorage, FoliumPageStore, MemoryPageStorage, folium_page_store_key, forget_old_page_keys};
use serde_json::{json, Value};

#[test]
fn source_page_store_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/source-pagestore-fixture.json")).expect("fixture");
    assert_eq!(json!([folium_page_store_key("ytm","account"),folium_page_store_key("netease","cookie"),folium_page_store_key("x","a.b-c_1")]), fixture["keys"]);

    let mut storage = MemoryPageStorage::default();
    storage.write("folia_ytm_account", "oldytm");
    storage.write("netease_cookie", "oldcookie");
    storage.write("netease_anonymous_cookie", "oldanon");
    let moved_ytm = {
        let store = FoliumPageStore::create(&mut storage, "ytm");
        let value = store.get("account").expect("get");
        let keys = store.keys();
        drop(store);
        json!({"value":value,"old":storage.read("folia_ytm_account"),"keys":keys})
    };
    assert_eq!(moved_ytm, fixture["movedYtm"]);
    let moved_netease = {
        let store = FoliumPageStore::create(&mut storage, "netease");
        let cookie = store.get("cookie").expect("get");
        let anon = store.get("anonymous_cookie").expect("get");
        let keys = store.keys();
        drop(store);
        json!({"cookie":cookie,"anon":anon,"oldCookie":storage.read("netease_cookie"),"keys":keys})
    };
    assert_eq!(moved_netease, fixture["movedNetease"]);

    let mut store = FoliumPageStore::create(&mut storage, "demo");
    store.set("abc", Some("v")).expect("set");
    store.set("a.b-c_1", Some("w")).expect("set");
    let abc = store.get("abc").expect("get");
    let keys = store.keys();
    let backing = store.backing_read("online_provider:demo:abc");
    let after_set = json!({"abc":abc,"keys":keys,"storage":backing});
    assert_eq!(after_set, fixture["afterSet"]);
    store.set("abc", None).expect("remove");
    let after_remove = json!({"abc":store.get("abc").expect("get"),"keys":store.keys()});
    assert_eq!(after_remove, fixture["afterRemove"]);

    let errors = vec![
        store.set("", Some("v")).expect_err("empty"),
        store.set("-bad", Some("v")).expect_err("bad"),
        store.set(&"x".repeat(129), Some("v")).expect_err("long"),
        store.set_dynamic(&json!(1), &json!("v")).err().unwrap_or_default(),
    ];
    for (error, expected) in errors.iter().zip(fixture["errors"].as_array().expect("errors")) {
        assert_eq!(json!({"error":error}), *expected);
    }
    assert_eq!(json!({"error":store.set_value("abc",&json!(2)).expect_err("value")}), fixture["valueError"]);

    storage.write("folia_ytm_account", "left");
    storage.write("netease_cookie", "left");
    let forget = json!({"count":forget_old_page_keys(&mut storage,"ytm")+forget_old_page_keys(&mut storage,"netease"),"ytm":storage.read("folia_ytm_account"),"netease":storage.read("netease_cookie"),"none":forget_old_page_keys(&mut storage,"demo")});
    assert_eq!(forget, fixture["forget"]);
}
