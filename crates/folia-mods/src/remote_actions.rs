use crate::folium_icons::has_folium_icon;
use crate::folium_registry::folium_id;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;
use std::{cell::RefCell, rc::Rc};

pub const MAX_REMOTE_ACTION_RESULT_LENGTH: usize = 128;

pub type RemoteActionsFn = Rc<RefCell<dyn FnMut(&Value) -> Result<Vec<FoliumRemoteActionInput>, String>>>;
pub type RemoteActionRunFn = Rc<RefCell<dyn FnMut() -> Result<(), String>>>;

#[derive(Clone)]
pub struct FoliumRemoteActionInput {
    pub data: Value,
    pub run: RemoteActionRunFn,
}

struct RemoteActionsOwner {
    token: u64,
    id: String,
    mod_id: String,
    order: f64,
    epoch: String,
    actions: RemoteActionsFn,
}

pub struct ResolvedRemoteAction {
    pub data: Value,
    owner_id: String,
    owner_token: u64,
    disabled: bool,
    run: RemoteActionRunFn,
}

#[derive(Default)]
pub struct FoliumRemoteActions {
    owners: Vec<RemoteActionsOwner>,
    next_token: u64,
    listeners: Vec<(u64, Box<dyn FnMut()>)>,
    next_listener: u64,
}

fn action_id_valid(id: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").expect("regex")).is_match(id)
}

fn normalize_action(input: FoliumRemoteActionInput, owner: &RemoteActionsOwner) -> Result<ResolvedRemoteAction, String> {
    let action = input.data;
    let Some(id) = action.get("id").and_then(Value::as_str).filter(|id| action_id_valid(id)) else {
        return Err("remote.actions: invalid action id".to_owned());
    };
    let valid_label = action.get("label").and_then(Value::as_object).is_some_and(|label| {
        label.values().all(|value| value.is_string()) && label.values().filter_map(Value::as_str).any(|value| !value.trim().is_empty())
    });
    if !valid_label { return Err("remote.actions: label must contain localized text".to_owned()); }
    let Some(icon) = action.get("icon").and_then(Value::as_str).filter(|icon| has_folium_icon(icon)) else {
        return Err("remote.actions: invalid Lucide icon".to_owned());
    };
    for field in ["disabled", "pressed"] {
        if action.get(field).is_some_and(|value| !value.is_boolean()) {
            return Err(format!("remote.actions: {field} must be boolean"));
        }
    }
    if let Some(count) = action.get("count") {
        if count.as_f64().is_none_or(|count| !count.is_finite() || count < 0.0) {
            return Err("remote.actions: count must be nonnegative and finite".to_owned());
        }
    }
    if action.get("tone").is_some_and(|tone| tone != "normal" && tone != "alert") {
        return Err("remote.actions: invalid tone".to_owned());
    }
    if action.get("scope").is_some_and(|scope| scope != "track" && scope != "session") {
        return Err("remote.actions: invalid scope".to_owned());
    }
    let disabled = action.get("disabled").and_then(Value::as_bool).unwrap_or(false);
    let mut data = Map::new();
    data.insert("id".into(), json!(folium_id(&owner.id, id)));
    data.insert("epoch".into(), json!(owner.epoch));
    data.insert("label".into(), action.get("label").cloned().unwrap_or(Value::Null));
    data.insert("icon".into(), json!(icon));
    data.insert("disabled".into(), json!(disabled));
    data.insert("pressed".into(), json!(action.get("pressed").and_then(Value::as_bool).unwrap_or(false)));
    if let Some(count) = action.get("count") { data.insert("count".into(), count.clone()); }
    data.insert("tone".into(), json!(action.get("tone").and_then(Value::as_str).unwrap_or("normal")));
    data.insert("scope".into(), json!(action.get("scope").and_then(Value::as_str).unwrap_or("track")));
    Ok(ResolvedRemoteAction { data: Value::Object(data), owner_id: owner.id.clone(), owner_token: owner.token, disabled, run: input.run })
}

impl FoliumRemoteActions {
    /// Registers one action group. `actions` is an injected host function; its presence is therefore type-level,
    /// while `order` validation matches upstream exactly.
    pub fn register(&mut self, mod_id: &str, def: &Value, actions: RemoteActionsFn) -> Result<u64, String> {
        self.register_with_actions_presence(mod_id, def, true, actions)
    }

    pub fn register_with_actions_presence(&mut self, mod_id: &str, def: &Value, actions_present: bool, actions: RemoteActionsFn) -> Result<u64, String> {
        let Some(name) = def.get("id").and_then(Value::as_str).filter(|id| action_id_valid(id)) else {
            return Err("[Folium] remote.actions.register: id must match /^[a-z0-9][a-z0-9-]*$/".to_owned());
        };
        if self.owners.iter().any(|owner| owner.id == folium_id(mod_id, name)) {
            return Err(format!("[Folium] remote.actions.register: duplicate id \"{}\"", folium_id(mod_id, name)));
        }
        if !actions_present { return Err("remote.actions: actions must be a function".to_owned()); }
        if def.get("order").is_some_and(|order| order.as_f64().is_none_or(|order| !order.is_finite())) {
            return Err("remote.actions: order must be finite".to_owned());
        }
        self.next_token += 1;
        let token = self.next_token;
        self.owners.push(RemoteActionsOwner {
            token,
            id: folium_id(mod_id, name),
            mod_id: mod_id.to_owned(),
            order: def.get("order").and_then(Value::as_f64).unwrap_or(0.0),
            epoch: format!("folium-remote-epoch-{token}"),
            actions,
        });
        self.notify();
        Ok(token)
    }

    pub fn unregister(&mut self, mod_id: &str, name: &str, token: u64) -> bool {
        let id = folium_id(mod_id, name);
        let Some(index) = self.owners.iter().position(|owner| owner.id == id && owner.token == token) else { return false };
        self.owners.remove(index);
        self.notify();
        true
    }

    fn notify(&mut self) {
        for (_, listener) in &mut self.listeners { listener(); }
    }

    pub fn subscribe(&mut self, listener: impl FnMut() + 'static) -> u64 {
        self.next_listener += 1;
        let token = self.next_listener;
        self.listeners.push((token, Box::new(listener)));
        token
    }
    pub fn unsubscribe(&mut self, token: u64) { self.listeners.retain(|(id, _)| *id != token); }

    pub fn invalidate(&mut self, token: u64) {
        if self.owners.iter().any(|owner| owner.token == token) { self.notify(); }
    }

    /// Resolves every still-active owner independently. Malformed groups are reported in `errors` and do not hide others.
    pub fn resolve(&mut self, context: &Value) -> (Vec<ResolvedRemoteAction>, Vec<String>) {
        let mut indices: Vec<usize> = (0..self.owners.len()).collect();
        indices.sort_by(|left, right| self.owners[*left].order.total_cmp(&self.owners[*right].order));
        let mut resolved = Vec::new();
        let mut errors = Vec::new();
        for index in indices {
            let owner = &self.owners[index];
            let result = (owner.actions.borrow_mut())(context).map_err(|error| format!("remote.actions: {error}")).and_then(|actions| {
                if actions.len() > MAX_REMOTE_ACTION_RESULT_LENGTH { return Err("remote.actions: expected a bounded array of actions".to_owned()); }
                let mut ids = std::collections::HashSet::new();
                let mut group = Vec::new();
                for action in actions {
                    let normalized = normalize_action(action, owner)?;
                    let id = normalized.data.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
                    if !ids.insert(id) { return Err("remote.actions: duplicate action id".to_owned()); }
                    group.push(normalized);
                }
                Ok(group)
            });
            match result {
                Ok(group) => resolved.extend(group),
                Err(error) => errors.push(format!("{} {error}", owner.id)),
            }
        }
        (resolved, errors)
    }

    pub fn run_action(&self, action: &ResolvedRemoteAction) -> Result<(), String> {
        if !self.owners.iter().any(|owner| owner.id == action.owner_id && owner.token == action.owner_token) {
            return Err("remote.actions: registration is no longer active".to_owned());
        }
        if action.disabled { return Err("remote.actions: action is disabled".to_owned()); }
        (action.run.borrow_mut())()
    }
}
