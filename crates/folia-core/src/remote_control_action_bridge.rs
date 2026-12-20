//! Mod-owned remote-action ticket bridge (`services/remoteControlActions.ts`).

use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct RemoteActionsSource {
    pub track_key: Option<String>,
    pub context: Value,
}

#[derive(Clone, Debug)]
pub struct RemoteActionSpec {
    pub id: String,
    pub registration_epoch: String,
    pub label: Value,
    pub icon: String,
    pub disabled: bool,
    pub pressed: bool,
    pub count: Option<f64>,
    pub tone: String,
    pub scope: String,
}

#[derive(Clone, Debug)]
struct ActionTicket {
    id: String,
    registration_epoch: String,
}

type ReadSource = dyn Fn() -> RemoteActionsSource;
type ResolveActions = dyn Fn(&Value) -> Vec<RemoteActionSpec>;
type RunAction = dyn Fn(&str) -> bool;

pub struct RemoteControlActionBridge {
    epoch: String,
    tickets: HashMap<String, ActionTicket>,
    revision: u64,
    serialized: String,
    snapshot: Option<Value>,
    disposed: bool,
    read_source: Box<ReadSource>,
    resolve_actions: Box<ResolveActions>,
    run_action: Box<RunAction>,
}

fn action_descriptor(action: &RemoteActionSpec, track_key: Option<&str>) -> Value {
    let mut descriptor = serde_json::Map::new();
    descriptor.insert("id".to_owned(), json!(action.id));
    descriptor.insert("handle".to_owned(), json!(format!("{}:{}", action.registration_epoch, action.id)));
    descriptor.insert("label".to_owned(), action.label.clone());
    descriptor.insert("icon".to_owned(), json!(action.icon));
    descriptor
        .insert("disabled".to_owned(), json!(action.disabled || (action.scope != "session" && track_key.is_none())));
    descriptor.insert("pressed".to_owned(), json!(action.pressed));
    if let Some(count) = action.count {
        descriptor.insert("count".to_owned(), json!(count));
    }
    descriptor.insert("tone".to_owned(), json!(action.tone));
    descriptor.into()
}

impl RemoteControlActionBridge {
    pub fn new(
        epoch: impl Into<String>,
        read_source: Box<ReadSource>,
        resolve_actions: Box<ResolveActions>,
        run_action: Box<RunAction>,
    ) -> Self {
        Self {
            epoch: epoch.into(),
            tickets: HashMap::new(),
            revision: 0,
            serialized: String::new(),
            snapshot: None,
            disposed: false,
            read_source,
            resolve_actions,
            run_action,
        }
    }

    fn clear(&mut self) {
        self.tickets.clear();
        self.serialized.clear();
        self.snapshot = None;
    }

    /// `registry_has_entries` is the host registry emptiness fact. Resolved actions are re-read on
    /// every presentation call, exactly as upstream.
    pub fn read(&mut self, registry_has_entries: bool) -> Option<Value> {
        if self.disposed || !registry_has_entries {
            self.clear();
            return None;
        }
        let source = (self.read_source)();
        let actions = (self.resolve_actions)(&source.context);
        if actions.is_empty() {
            self.clear();
            return None;
        }
        self.tickets.clear();
        let items: Vec<Value> = actions
            .iter()
            .map(|action| {
                let handle = format!("{}:{}", action.registration_epoch, action.id);
                self.tickets.insert(
                    handle,
                    ActionTicket { id: action.id.clone(), registration_epoch: action.registration_epoch.clone() },
                );
                action_descriptor(action, source.track_key.as_deref())
            })
            .collect();
        let next_serialized = json!([source.track_key, items]).to_string();
        if next_serialized != self.serialized {
            self.serialized = next_serialized;
            self.revision += 1;
            let items: Vec<Value> =
                actions.iter().map(|action| action_descriptor(action, source.track_key.as_deref())).collect();
            self.snapshot = Some(json!({
                "epoch": self.epoch,
                "revision": self.revision,
                "trackKey": source.track_key,
                "items": items,
            }));
        }
        self.snapshot.clone()
    }

    /// Synchronous host adaptation of the async upstream activation. The host callback returns
    /// false for a rejected/thrown action. Resolution is deliberately re-read at execution time.
    pub fn activate(&mut self, command: &Value) -> bool {
        if self.disposed
            || command.get("type").and_then(Value::as_str) != Some("remote-action")
            || command.get("epoch").and_then(Value::as_str) != Some(self.epoch.as_str())
        {
            return false;
        }
        let Some(handle) = command.get("handle").and_then(Value::as_str) else {
            return false;
        };
        let Some(ticket) = self.tickets.get(handle).cloned() else {
            return false;
        };
        let source = (self.read_source)();
        let Some(action) = (self.resolve_actions)(&source.context)
            .into_iter()
            .find(|item| item.id == ticket.id && item.registration_epoch == ticket.registration_epoch)
        else {
            return false;
        };
        if action.disabled {
            return false;
        }
        if action.scope != "session"
            && (source.track_key.is_none()
                || source.track_key.as_deref() != command.get("trackKey").and_then(Value::as_str))
        {
            return false;
        }
        (self.run_action)(&action.id)
    }

    pub fn dispose(&mut self) {
        self.disposed = true;
        self.clear();
    }
}
