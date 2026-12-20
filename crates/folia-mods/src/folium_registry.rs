use serde_json::Value;
use std::collections::BTreeMap;

pub type ListenerResult = Result<(), String>;
type Listener = Box<dyn FnMut() -> ListenerResult>;

/// The shared listener set behind Folium registries and contexts.
#[derive(Default)]
pub struct FoliumListeners {
    next_id: u64,
    listeners: BTreeMap<u64, Listener>,
}

impl FoliumListeners {
    pub fn subscribe(&mut self, listener: impl FnMut() -> ListenerResult + 'static) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.listeners.insert(id, Box::new(listener));
        id
    }

    /// What the JS remover answers: whether the listener was still there.
    pub fn remove(&mut self, id: u64) -> bool {
        self.listeners.remove(&id).is_some()
    }

    /// Notify all listeners in insertion order; one failure does not stop the rest.
    /// Returned strings are the host-side warning details upstream logs.
    pub fn notify(&mut self) -> Vec<String> {
        let mut failures = Vec::new();
        for listener in self.listeners.values_mut() {
            if let Err(error) = listener() {
                failures.push(error);
            }
        }
        failures
    }
}

pub fn folium_id(mod_id: &str, name: &str) -> String {
    format!("{mod_id}:{name}")
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().next().is_some_and(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit())
        && name.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoliumRegistryEntry {
    pub id: String,
    pub mod_id: String,
    pub name: String,
    pub def: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoliumRegistryHandle {
    pub id: String,
    token: u64,
}

type Validate = Box<dyn FnMut(&Value, &str, &str) -> Result<Value, String>>;
type EntryHook = Box<dyn FnMut(&FoliumRegistryEntry) -> Result<(), String>>;

pub struct FoliumRegistry {
    pub name: String,
    entries: Vec<(u64, FoliumRegistryEntry)>,
    next_token: u64,
    validate: Option<Validate>,
    on_add: Option<EntryHook>,
    on_remove: Option<EntryHook>,
    listeners: FoliumListeners,
}

impl FoliumRegistry {
    pub fn new(
        name: &str,
        validate: Option<Validate>,
        on_add: Option<EntryHook>,
        on_remove: Option<EntryHook>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            entries: Vec::new(),
            next_token: 0,
            validate,
            on_add,
            on_remove,
            listeners: FoliumListeners::default(),
        }
    }

    fn error_prefix(&self) -> String {
        format!("[Folium] {}.register", self.name)
    }

    pub fn register(&mut self, mod_id: &str, def: &Value) -> Result<FoliumRegistryHandle, String> {
        let valid = def.is_object() && def.get("id").and_then(Value::as_str).is_some_and(valid_name);
        if !valid {
            return Err(format!("{}: id must match /^[a-z0-9][a-z0-9-]*$/", self.error_prefix()));
        }
        let name = def.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
        let id = folium_id(mod_id, &name);
        if self.entries.iter().any(|(_, entry)| entry.id == id) {
            return Err(format!("{}: duplicate id \"{id}\"", self.error_prefix()));
        }
        let stored = match self.validate.as_mut() {
            Some(validate) => validate(def, mod_id, &id)?,
            None => def.clone(),
        };
        self.next_token += 1;
        let token = self.next_token;
        let entry = FoliumRegistryEntry { id: id.clone(), mod_id: mod_id.to_owned(), name, def: stored };
        self.entries.push((token, entry.clone()));
        if let Some(on_add) = self.on_add.as_mut() {
            if let Err(error) = on_add(&entry) {
                self.entries.retain(|(existing_token, _)| *existing_token != token);
                return Err(error);
            }
        }
        self.listeners.notify();
        Ok(FoliumRegistryHandle { id, token })
    }

    pub fn unregister(&mut self, id: &str) {
        let Some(index) = self.entries.iter().position(|(_, entry)| entry.id == id) else { return };
        let (_, entry) = self.entries.remove(index);
        if let Some(on_remove) = self.on_remove.as_mut() {
            let _ = on_remove(&entry);
        }
        self.listeners.notify();
    }

    /// Handle removal is ownership-checked: a stale handle cannot remove a newer registration.
    pub fn unregister_handle(&mut self, handle: &FoliumRegistryHandle) {
        if self.entries.iter().any(|(token, entry)| *token == handle.token && entry.id == handle.id) {
            self.unregister(&handle.id);
        }
    }

    pub fn unregister_all(&mut self, mod_id: &str) {
        let ids: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.mod_id == mod_id)
            .map(|(_, entry)| entry.id.clone())
            .collect();
        for id in ids {
            self.unregister(&id);
        }
    }

    pub fn get(&self, id: &str) -> Option<&FoliumRegistryEntry> {
        self.entries.iter().find(|(_, entry)| entry.id == id).map(|(_, entry)| entry)
    }

    pub fn list(&self) -> Vec<&FoliumRegistryEntry> {
        self.entries.iter().map(|(_, entry)| entry).collect()
    }

    pub fn subscribe(&mut self, listener: impl FnMut() -> ListenerResult + 'static) -> u64 {
        self.listeners.subscribe(listener)
    }

    pub fn remove_listener(&mut self, id: u64) -> bool {
        self.listeners.remove(id)
    }
}
