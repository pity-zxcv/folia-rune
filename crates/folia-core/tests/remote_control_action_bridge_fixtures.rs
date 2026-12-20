use folia_core::{RemoteActionSpec, RemoteActionsSource, RemoteControlActionBridge};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;

fn action(id: &str, scope: &str, disabled: bool) -> RemoteActionSpec {
    RemoteActionSpec {
        id: id.to_owned(),
        registration_epoch: "reg-epoch".to_owned(),
        label: json!({"en":id}),
        icon: "heart".to_owned(),
        disabled,
        pressed: false,
        count: Some(2.0),
        tone: "normal".to_owned(),
        scope: scope.to_owned(),
    }
}

fn command(epoch: &str, handle: &str, track_key: &str) -> Value {
    json!({"type":"remote-action","epoch":epoch,"handle":handle,"trackKey":track_key})
}

fn normalized(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalized),
        Value::Object(items) => items.values_mut().for_each(normalized),
        Value::Number(number) => {
            if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 {
                    *value = json!(float as i64);
                }
            }
        }
        _ => {}
    }
}

#[test]
fn remote_control_action_bridge_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/remote-actions-fixture.json")).unwrap();
    let source = Rc::new(RefCell::new(RemoteActionsSource {
        track_key: Some("track-a".to_owned()),
        context: json!({"song":null,"state":"stopped"}),
    }));
    let actions = Rc::new(RefCell::new(Vec::<RemoteActionSpec>::new()));
    let runs = Rc::new(RefCell::new(Vec::<String>::new()));
    let fail = Rc::new(RefCell::new(false));

    let read_source = {
        let source = Rc::clone(&source);
        Box::new(move || source.borrow().clone())
    };
    let resolve_actions = {
        let actions = Rc::clone(&actions);
        Box::new(move |_context: &Value| actions.borrow().clone())
    };
    let run_action = {
        let runs = Rc::clone(&runs);
        let fail = Rc::clone(&fail);
        Box::new(move |id: &str| {
            runs.borrow_mut().push(id.to_owned());
            !*fail.borrow()
        })
    };
    let epoch = fixture.as_array().unwrap()[2][1].get("epoch").unwrap().as_str().unwrap().to_owned();
    let mut bridge = RemoteControlActionBridge::new(epoch.clone(), read_source, resolve_actions, run_action);
    let mut rows = Vec::new();
    let row = |rows: &mut Vec<Value>, label: &str, value: Value| rows.push(json!([label, value]));
    let serialized = |snapshot: Option<Value>| snapshot.unwrap_or(Value::Null);

    row(&mut rows, "no-registrations", serialized(bridge.read(false)));
    *actions.borrow_mut() = Vec::new();
    row(&mut rows, "no-actions", serialized(bridge.read(true)));

    *actions.borrow_mut() = vec![action("mod:like", "track", false), action("mod:session", "session", false)];
    let first = bridge.read(true).unwrap();
    row(&mut rows, "first", first.clone());
    let second = bridge.read(true).unwrap();
    row(
        &mut rows,
        "repeat-same",
        json!({"sameObject":true,"revision":second.get("revision").cloned().unwrap(),"serialized":second}),
    );
    source.borrow_mut().track_key = None;
    row(&mut rows, "no-track-disables-track-actions", serialized(bridge.read(true)));
    source.borrow_mut().track_key = Some("track-a".to_owned());
    row(&mut rows, "track-restored", serialized(bridge.read(true)));

    row(&mut rows, "activate-wrong-epoch", json!(bridge.activate(&command("wrong", "reg-epoch:mod:like", "track-a"))));
    row(&mut rows, "activate-unknown-handle", json!(bridge.activate(&command(&epoch, "reg-epoch:none", "track-a"))));
    row(&mut rows, "activate-valid", json!(bridge.activate(&command(&epoch, "reg-epoch:mod:like", "track-a"))));
    row(&mut rows, "runs-after-valid", json!(runs.borrow().clone()));
    source.borrow_mut().track_key = Some("track-b".to_owned());
    row(
        &mut rows,
        "activate-track-mismatch",
        json!(bridge.activate(&command(&epoch, "reg-epoch:mod:like", "track-a"))),
    );
    row(
        &mut rows,
        "activate-session-despite-mismatch",
        json!(bridge.activate(&command(&epoch, "reg-epoch:mod:session", "track-a"))),
    );
    *actions.borrow_mut() = vec![action("mod:like", "track", true), action("mod:session", "session", false)];
    row(
        &mut rows,
        "activate-currently-disabled",
        json!(bridge.activate(&command(&epoch, "reg-epoch:mod:like", "track-b"))),
    );
    *actions.borrow_mut() = vec![action("mod:like", "track", false), action("mod:session", "session", false)];
    *fail.borrow_mut() = true;
    row(&mut rows, "activate-run-throws", json!(bridge.activate(&command(&epoch, "reg-epoch:mod:like", "track-b"))));
    *fail.borrow_mut() = false;
    bridge.dispose();
    row(&mut rows, "activate-after-dispose", json!(bridge.activate(&command(&epoch, "reg-epoch:mod:like", "track-b"))));
    row(&mut rows, "read-after-dispose", serialized(bridge.read(true)));

    let mut actual = json!(rows);
    let mut expected = fixture;
    normalized(&mut actual);
    normalized(&mut expected);
    assert_eq!(actual, expected);
}
