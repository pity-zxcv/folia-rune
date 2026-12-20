use folia_mods::{FoliumRemoteActionInput, FoliumRemoteActions, ResolvedRemoteAction};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

type Actions = Rc<RefCell<dyn FnMut(&Value) -> Result<Vec<FoliumRemoteActionInput>, String>>>;
type Run = Rc<RefCell<dyn FnMut() -> Result<(), String>>>;

fn actions(rows: Vec<FoliumRemoteActionInput>) -> Actions {
    Rc::new(RefCell::new(move |_: &Value| Ok(rows.clone())))
}
fn input(data: Value, run: Run) -> FoliumRemoteActionInput {
    FoliumRemoteActionInput { data, run }
}
fn noop() -> Run {
    Rc::new(RefCell::new(|| Ok(())))
}
fn slim(rows: &[ResolvedRemoteAction]) -> Value {
    json!(rows.iter().map(|action| {
        let mut out = serde_json::Map::new();
        for key in ["id", "label", "icon", "disabled", "pressed", "count", "tone", "scope"] {
            if let Some(value) = action.data.get(key) { out.insert(key.into(), value.clone()); }
        }
        out.insert("epochType".into(), json!("string"));
        out.insert("runType".into(), json!("function"));
        Value::Object(out)
    }).collect::<Vec<_>>())
}

#[test]
fn remote_actions_match_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/remote-actions-fixture.json")).expect("fixture");
    let mut registry = FoliumRemoteActions::default();
    let mut registration_errors = Vec::new();
    registration_errors.push(registry.register_with_actions_presence("m", &json!({"id":"bad","actions":null}), false, actions(vec![])).unwrap_err());
    registration_errors.push(registry.register_with_actions_presence("m", &json!({"id":"bad2","order":null}), true, actions(vec![])).unwrap_err());
    // JSON cannot express NaN; null exercises the same non-finite rejection at the host value boundary.
    assert_eq!(json!(registration_errors), fixture["registrationErrors"]);

    let calls = Rc::new(RefCell::new(Vec::<String>::new()));
    let go_run: Run = { let calls = calls.clone(); Rc::new(RefCell::new(move || { calls.borrow_mut().push("ran".into()); Ok(()) })) };
    let valid = input(json!({"id":"go","label":{"en":"Go","zh-CN":"去"},"icon":"play"}), go_run);
    let full = input(json!({"id":"full","label":{"en":"Full"},"icon":"music","disabled":true,"pressed":true,"count":2.5,"tone":"alert","scope":"session"}), noop());
    let token_a = registry.register("m", &json!({"id":"a","order":2}), actions(vec![valid, full])).unwrap();
    let first = input(json!({"id":"first","label":{"en":"First"},"icon":"play"}), noop());
    registry.register("m", &json!({"id":"b","order":1}), actions(vec![first])).unwrap();
    registry.register("m", &json!({"id":"bad-array","order":0}), Rc::new(RefCell::new(|_: &Value| Err("expected a bounded array of actions".to_owned())))).unwrap();
    let bad = input(json!({"id":"BAD","label":{"en":"Bad"},"icon":"play"}), noop());
    registry.register("m", &json!({"id":"bad-action","order":0}), actions(vec![bad])).unwrap();
    let x1 = input(json!({"id":"x","label":{"en":"X"},"icon":"play"}), noop());
    let x2 = input(json!({"id":"x","label":{"en":"X2"},"icon":"play"}), noop());
    registry.register("m", &json!({"id":"dupe","order":0}), actions(vec![x1, x2])).unwrap();

    let (resolved, errors) = registry.resolve(&json!({}));
    assert_eq!(errors.len(), 3);
    assert_eq!(slim(&resolved), fixture["resolved"]);
    let epochs: std::collections::HashSet<_> = resolved.iter().map(|action| action.data["epoch"].as_str().unwrap()).collect();
    assert_eq!(json!(epochs.len()), fixture["uniqueEpochs"]);
    let go_index = resolved.iter().position(|action| action.data["id"].as_str().unwrap().ends_with(":go")).unwrap();
    let full_index = resolved.iter().position(|action| action.data["id"].as_str().unwrap().ends_with(":full")).unwrap();
    assert_eq!(json!(resolved[go_index].data["epoch"] == resolved[full_index].data["epoch"]), fixture["sameGroupEpoch"]);
    registry.run_action(&resolved[go_index]).unwrap();
    assert_eq!(json!(calls.borrow().clone()), fixture["calls"]);
    let mut run_errors = vec![registry.run_action(&resolved[full_index]).unwrap_err()];

    let invalidations = Rc::new(RefCell::new(0usize));
    let subscription = { let invalidations = invalidations.clone(); registry.subscribe(move || *invalidations.borrow_mut() += 1) };
    registry.invalidate(token_a);
    assert_eq!(json!(*invalidations.borrow()), fixture["invalidations"]);
    registry.unsubscribe(subscription);

    assert!(registry.unregister("m", "a", token_a));
    let (after, _) = registry.resolve(&json!({}));
    assert_eq!(slim(&after), fixture["afterUnregister"]);
    run_errors.push(registry.run_action(&resolved[go_index]).unwrap_err());
    assert_eq!(json!(run_errors), fixture["runErrors"]);
}
