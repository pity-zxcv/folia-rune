use folia_mods::{FoliumRpcRouter, folium_rpc_name_matches};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};

#[test]
fn folium_rpc_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/folium-rpc-fixture.json")).expect("fixture");
    for row in fixture["pattern"].as_array().expect("pattern") {
        assert_eq!(folium_rpc_name_matches(row[0].as_str().expect("name")), row[1]);
    }
    let events = Rc::new(RefCell::new(Vec::<Value>::new()));
    let mut router = FoliumRpcRouter::default();
    let first = router.add_listener("m","n",{let events=events.clone();move |payload| events.borrow_mut().push(json!(["one",payload]))});
    router.add_listener("m","n",{let events=events.clone();move |payload| {
        let mut changed=payload.clone();changed["x"]=json!(9);events.borrow_mut().push(json!(["two",changed]));
    }});
    router.add_listener("m","other",{let events=events.clone();move |payload| events.borrow_mut().push(json!(["other",payload]))});
    assert!(router.bridge_active());
    assert_eq!(router.deliver(&json!({"modId":"m","name":"n","json":"{\"x\":1,\"a\":{\"b\":2}}"})), Vec::<String>::new());
    assert_eq!(json!(events.borrow().clone()), fixture["events"]);
    assert_eq!(json!([router.has_listeners("m",None),router.has_listeners("m",Some("n")),router.has_listeners("m",Some("missing")),router.has_listeners("x",None)]), fixture["has"]);
    assert!(router.remove_listener(first));
    assert!(!router.remove_listener(first));
    assert_eq!(json!([router.has_listeners("m",Some("n")),0]), fixture["afterRemove"]);
    events.borrow_mut().clear();
    router.deliver(&json!({"modId":"m","name":"n","json":"{\"x\":2}"}));
    assert_eq!(json!(events.borrow().clone()), fixture["afterEvents"]);
    let warnings = router.deliver(&json!({"modId":"m","name":"n","json":"bad"}));
    assert_eq!(warnings.len(), 1);
    assert_eq!(events.borrow().len(), fixture["bad"]);
    assert!(router.deliver(&json!({"modId":"m","name":"n"})).is_empty());
    assert_eq!(events.borrow().len(), fixture["invalid"]);
}
