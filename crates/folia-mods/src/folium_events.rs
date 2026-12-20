use serde_json::Value;
use std::collections::HashMap;
use std::{cell::RefCell, rc::Rc};

type Handler = Rc<RefCell<Box<dyn FnMut(&mut Value)>>>;

fn priority_rank(priority: &str) -> Option<u64> {
    match priority {
        "highest" => Some(0),
        "high" => Some(1),
        "normal" => Some(2),
        "low" => Some(3),
        "lowest" => Some(4),
        _ => None,
    }
}

#[derive(Default)]
pub struct FoliumEventBus {
    handlers: HashMap<String, Vec<(u64, String, u64, u64, Handler)>>,
    sequence: u64,
}

impl FoliumEventBus {
    /// Adds a handler in upstream priority/registration order and returns its removal token.
    /// Handler panic/error gating and timing are host boundaries; payload object identity/freezing is represented
    /// by value snapshots in this JSON port.
    pub fn add_handler(&mut self, mod_id: &str, type_: &str, priority: &str, handler: impl FnMut(&mut Value) + 'static) -> Result<u64, String> {
        let Some(rank) = priority_rank(priority) else {
            return Err(format!("events.on({type_}): unknown priority \"{priority}\""));
        };
        self.sequence += 1;
        let token = self.sequence;
        let list = self.handlers.entry(type_.to_owned()).or_default();
        list.push((token, mod_id.to_owned(), rank, self.sequence, Rc::new(RefCell::new(Box::new(handler)))));
        list.sort_by_key(|(_, _, rank, sequence, _)| (*rank, *sequence));
        Ok(token)
    }

    pub fn remove_handler(&mut self, type_: &str, token: u64) -> bool {
        let Some(list) = self.handlers.get_mut(type_) else { return false };
        let before = list.len();
        list.retain(|(known, _, _, _, _)| *known != token);
        before != list.len()
    }

    pub fn remove_mod_handlers(&mut self, mod_id: &str) {
        for list in self.handlers.values_mut() {
            list.retain(|(_, owner, _, _, _)| owner != mod_id);
        }
    }

    pub fn has_handlers(&self, type_: &str) -> bool {
        self.handlers.get(type_).is_some_and(|list| !list.is_empty())
    }

    /// Notification dispatch. Each handler receives a value snapshot; attempted mutation therefore cannot alter
    /// another handler's payload, matching the upstream shallow freeze at the value boundary.
    pub fn emit(&mut self, type_: &str, payload: &Value) {
        let Some(list) = self.handlers.get(type_) else { return };
        let handlers: Vec<Handler> = list.iter().map(|(_, _, _, _, handler)| handler.clone()).collect();
        for handler in handlers {
            let mut event = payload.clone();
            (handler.borrow_mut())(&mut event);
        }
    }

    /// Per-mod notification dispatch: payload generation is memoized by mod id in first-use order.
    pub fn emit_per_mod(&mut self, type_: &str, mut payload_for: impl FnMut(&str) -> Value) {
        let Some(list) = self.handlers.get(type_) else { return };
        let rows: Vec<(String, Handler)> = list.iter().map(|(_, owner, _, _, handler)| (owner.clone(), handler.clone())).collect();
        let mut payloads: HashMap<String, Value> = HashMap::new();
        for (mod_id, handler) in rows {
            let payload = payloads.entry(mod_id.clone()).or_insert_with(|| payload_for(&mod_id)).clone();
            let mut event = payload;
            (handler.borrow_mut())(&mut event);
        }
    }

    /// Synchronous hook dispatch: the same mutable event passes through handlers in order.
    pub fn dispatch_hook_sync(&mut self, type_: &str, event: &mut Value) {
        let Some(list) = self.handlers.get(type_) else { return };
        let handlers: Vec<Handler> = list.iter().map(|(_, _, _, _, handler)| handler.clone()).collect();
        for handler in handlers {
            (handler.borrow_mut())(event);
        }
    }
}
