use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::{cell::RefCell, rc::Rc, sync::OnceLock};

pub fn folium_rpc_name_matches(name: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$").expect("regex")).is_match(name)
}

type RpcListener = Rc<RefCell<Box<dyn FnMut(&Value)>>>;

#[derive(Default)]
pub struct FoliumRpcRouter {
    listeners: HashMap<(String, String), Vec<(u64, RpcListener)>>,
    next_id: u64,
    listener_count: usize,
    bridge_active: bool,
}

impl FoliumRpcRouter {
    /// Adds a listener. Each registration gets its own wrapper identity, as upstream does.
    /// The returned id's removal is idempotent; `bridge_active` tracks first/last listener transitions.
    pub fn add_listener(&mut self, mod_id: &str, name: &str, listener: impl FnMut(&Value) + 'static) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.listeners.entry((mod_id.to_owned(), name.to_owned())).or_default().push((id, Rc::new(RefCell::new(Box::new(listener)))));
        self.listener_count += 1;
        if self.listener_count == 1 { self.bridge_active = true; }
        id
    }

    pub fn remove_listener(&mut self, id: u64) -> bool {
        let mut removed = false;
        let keys: Vec<(String, String)> = self.listeners.keys().cloned().collect();
        for key in keys {
            if let Some(list) = self.listeners.get_mut(&key) {
                if let Some(index) = list.iter().position(|(existing, _)| *existing == id) {
                    list.remove(index);
                    removed = true;
                }
                if list.is_empty() { self.listeners.remove(&key); }
            }
            if removed { break; }
        }
        if removed {
            self.listener_count = self.listener_count.saturating_sub(1);
            if self.listener_count == 0 { self.bridge_active = false; }
        }
        removed
    }

    pub fn has_listeners(&self, mod_id: &str, name: Option<&str>) -> bool {
        match name {
            Some(name) => self.listeners.get(&(mod_id.to_owned(), name.to_owned())).is_some_and(|list| !list.is_empty()),
            None => self.listeners.keys().any(|(mod_, _)| mod_ == mod_id),
        }
    }

    pub fn bridge_active(&self) -> bool { self.bridge_active }
    pub fn listener_count(&self) -> usize { self.listener_count }

    /// Delivers one bridge message. Every listener receives its own parsed payload; removals made by
    /// earlier listeners are honored for later ones and additions wait for the next message.
    pub fn deliver(&mut self, message: &Value) -> Vec<String> {
        let Some(mod_id) = message.get("modId").and_then(Value::as_str) else { return Vec::new() };
        let Some(name) = message.get("name").and_then(Value::as_str) else { return Vec::new() };
        let Some(json) = message.get("json").and_then(Value::as_str) else { return Vec::new() };
        let key = (mod_id.to_owned(), name.to_owned());
        let snapshot: Vec<(u64, RpcListener)> = self.listeners.get(&key).cloned().unwrap_or_default();
        let mut warnings = Vec::new();
        for (id, listener) in snapshot {
            let still_registered = self.listeners.get(&key).is_some_and(|list| list.iter().any(|(existing, _)| *existing == id));
            if !still_registered { continue; }
            match serde_json::from_str::<Value>(json) {
                Ok(payload) => (listener.borrow_mut())(&payload),
                Err(error) => {
                    warnings.push(format!("[Folium:{mod_id}] rpc message {name} could not be read: {error}"));
                    return warnings;
                }
            }
        }
        warnings
    }
}
