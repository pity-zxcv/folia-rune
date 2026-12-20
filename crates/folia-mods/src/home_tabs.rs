use serde_json::Value;

use crate::{FoliumRegistry, FoliumRegistryHandle};

/// Validate and copy one home-tab definition. `mount_is_function` is the host's function boundary.
pub fn validate_home_tab_def(def: &Value, mount_is_function: bool) -> Result<Value, String> {
    if !mount_is_function {
        return Err("homeTabs.register: mount must be a function".to_owned());
    }
    let valid_label = def
        .get("label")
        .and_then(Value::as_object)
        .filter(|label| !label.is_empty() && label.values().all(|value| value.is_string()))
        .is_some();
    if !valid_label {
        return Err("homeTabs.register: label must contain localized text".to_owned());
    }
    if def.get("order").is_some_and(|order| order.as_f64().is_none_or(|value| !value.is_finite())) {
        return Err("homeTabs.register: order must be finite".to_owned());
    }
    Ok(def.clone())
}

/// The owned-home-tab registry plus its separate active selection.
pub struct FoliumHomeTabs {
    pub registry: FoliumRegistry,
    active_id: Option<String>,
}

impl Default for FoliumHomeTabs {
    fn default() -> Self {
        Self::new()
    }
}

impl FoliumHomeTabs {
    pub fn new() -> Self {
        Self { registry: FoliumRegistry::new("homeTabs", None, None, None), active_id: None }
    }

    pub fn register(
        &mut self,
        mod_id: &str,
        def: &Value,
        mount_is_function: bool,
    ) -> Result<FoliumRegistryHandle, String> {
        validate_home_tab_def(def, mount_is_function)?;
        self.registry.register(mod_id, def)
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.registry.get(id).is_none() {
            return false;
        }
        self.active_id = Some(id.to_owned());
        true
    }

    pub fn close(&mut self) {
        self.active_id = None;
    }

    pub fn active_id(&self) -> Option<&str> {
        self.active_id.as_deref()
    }

    pub fn unregister(&mut self, id: &str) {
        self.registry.unregister(id);
        if self.active_id.as_deref() == Some(id) {
            self.close();
        }
    }

    pub fn unregister_handle(&mut self, handle: &FoliumRegistryHandle) {
        let id = handle.id.clone();
        self.registry.unregister_handle(handle);
        if self.active_id.as_deref() == Some(id.as_str()) && self.registry.get(&id).is_none() {
            self.close();
        }
    }

    pub fn unregister_all(&mut self, mod_id: &str) {
        self.registry.unregister_all(mod_id);
        if self.active_id.as_deref().is_some_and(|id| self.registry.get(id).is_none()) {
            self.close();
        }
    }
}
