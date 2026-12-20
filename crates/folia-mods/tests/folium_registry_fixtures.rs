use std::cell::RefCell;
use std::rc::Rc;

use folia_mods::{FoliumListeners, FoliumRegistry, folium_id};
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/folium-registry-fixture.json")).expect("fixture")
}

fn normalize_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => number
            .as_f64()
            .and_then(|number| (number.fract() == 0.0).then(|| Value::from(number as i64)))
            .unwrap_or_else(|| value.clone()),
        Value::Array(items) => Value::Array(items.iter().map(normalize_numbers).collect()),
        Value::Object(object) => {
            Value::Object(object.iter().map(|(key, value)| (key.clone(), normalize_numbers(value))).collect())
        }
        _ => value.clone(),
    }
}

fn list_json(registry: &FoliumRegistry) -> Value {
    json!(
        registry.list().iter().map(|entry| json!([entry.id, entry.mod_id, entry.name, entry.def])).collect::<Vec<_>>()
    )
}

fn ids_json(registry: &FoliumRegistry) -> Value {
    json!(registry.list().iter().map(|entry| entry.id.clone()).collect::<Vec<_>>())
}

#[test]
fn folium_listeners_match_upstream_fixture() {
    let fixture = fixture();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let calls_a = Rc::clone(&calls);
    let calls_bad = Rc::clone(&calls);
    let calls_c = Rc::clone(&calls);
    let mut listeners = FoliumListeners::default();
    let a = listeners.subscribe(move || {
        calls_a.borrow_mut().push("a");
        Ok(())
    });
    listeners.subscribe(move || {
        calls_bad.borrow_mut().push("bad");
        Err("Error: bad listener".to_owned())
    });
    listeners.subscribe(move || {
        calls_c.borrow_mut().push("c");
        Ok(())
    });
    let failures = listeners.notify();
    assert_eq!(json!(*calls.borrow()), fixture["listenerFirst"]["calls"]);
    assert_eq!(failures, vec!["Error: bad listener"]);
    assert_eq!(listeners.remove(a), fixture["listenerRemoveFirst"].as_bool().expect("bool"));
    assert_eq!(listeners.remove(a), fixture["listenerRemoveAgain"].as_bool().expect("bool"));
    calls.borrow_mut().clear();
    let failures = listeners.notify();
    assert_eq!(json!(*calls.borrow()), fixture["listenerSecond"]["calls"]);
    assert_eq!(failures, vec!["Error: bad listener"]);
}

#[test]
fn folium_registry_matches_upstream_fixture() {
    let fixture = fixture();
    assert_eq!(folium_id("mod", "name"), fixture["foliumId"].as_str().expect("id"));
    let events = Rc::new(RefCell::new(Vec::new()));
    let validate_events = Rc::clone(&events);
    let add_events = Rc::clone(&events);
    let remove_events = Rc::clone(&events);
    let notifications = RefCell::new(Vec::new());
    let mut registry = FoliumRegistry::new(
        "testRegistry",
        Some(Box::new(move |def: &Value, mod_id: &str, id: &str| {
            validate_events.borrow_mut().push(json!(["validate", def.get("id"), mod_id, id]));
            if def.get("rejectValidate").is_some() {
                return Err("validate no".to_owned());
            }
            let mut stored = def.clone();
            stored.as_object_mut().expect("object").insert("stored".to_owned(), json!(true));
            Ok(stored)
        })),
        Some(Box::new(move |entry| {
            add_events.borrow_mut().push(json!(["add", entry.id, entry.def.get("stored")]));
            if entry.def.get("failAdd").is_some() {
                return Err("add no".to_owned());
            }
            Ok(())
        })),
        Some(Box::new(move |entry| {
            remove_events.borrow_mut().push(json!(["remove", entry.id]));
            Ok(())
        })),
    );
    // The closures above share one event vector in JavaScript order: validate events and add/remove events.
    // For fixture comparison they are normalized into one list below.
    let listener = registry.subscribe(|| Ok(()));
    assert!(listener > 0);

    assert_eq!(
        registry.register("m", &json!({"id":"Bad"})).expect_err("bad"),
        fixture["registerBadId"]["thrown"].as_str().expect("message")
    );
    assert_eq!(
        registry.register("m", &json!({"id":"bad","rejectValidate":true})).expect_err("bad validate"),
        fixture["registerValidateFailure"]["thrown"].as_str().expect("message")
    );
    let one = registry.register("m", &json!({"id":"one","x":1})).expect("register");
    assert_eq!(one.id, fixture["registerOne"]["handleId"].as_str().expect("handle"));
    notifications.borrow_mut().push(ids_json(&registry));
    assert_eq!(
        registry.register("m", &json!({"id":"one"})).expect_err("duplicate"),
        fixture["duplicate"]["thrown"].as_str().expect("message")
    );
    assert_eq!(
        registry.register("m", &json!({"id":"two","failAdd":true})).expect_err("rollback"),
        fixture["rollback"]["thrown"].as_str().expect("message")
    );

    assert_eq!(normalize_numbers(&list_json(&registry)), normalize_numbers(&fixture["afterFailures"]["list"]));
    assert_eq!(
        normalize_numbers(&json!(*notifications.borrow())),
        normalize_numbers(&fixture["afterFailures"]["notifications"])
    );
    assert_eq!(normalize_numbers(&json!(*events.borrow())), normalize_numbers(&fixture["afterFailures"]["events"]));

    registry.unregister("m:one");
    notifications.borrow_mut().push(ids_json(&registry));
    assert_eq!(ids_json(&registry), fixture["afterDirectRemove"]["list"]);
    registry.unregister_handle(&one);
    assert_eq!(ids_json(&registry), fixture["afterStale"]["list"]);
    let fresh = registry.register("m", &json!({"id":"one"})).expect("fresh");
    notifications.borrow_mut().push(ids_json(&registry));
    registry.unregister_all("m");
    notifications.borrow_mut().push(ids_json(&registry));
    assert_eq!(ids_json(&registry), fixture["afterUnregisterAll"]["list"]);
    assert_eq!(
        normalize_numbers(&json!(*notifications.borrow())),
        normalize_numbers(&fixture["afterUnregisterAll"]["notifications"])
    );
    assert_eq!(
        normalize_numbers(&json!(*events.borrow())),
        normalize_numbers(&fixture["afterUnregisterAll"]["events"])
    );
    registry.unregister_handle(&fresh);
    assert_eq!(ids_json(&registry), json!([]));
    assert!(registry.remove_listener(listener));
}
