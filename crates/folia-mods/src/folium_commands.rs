use crate::folium_params::{merge_folium_param_values, sanitize_folium_params};
use crate::folium_registry::{FoliumRegistry, FoliumRegistryEntry};
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn validate_folium_command(
    def: &Value,
    _mod_id: &str,
    id: &str,
    run_is_function: bool,
    mut warn: impl FnMut(String),
) -> Result<Value, String> {
    if !run_is_function {
        return Err("commands.register: run must be a function".to_owned());
    }
    let params = sanitize_folium_params(def.get("params").unwrap_or(&Value::Null), false, |_, _| {});
    let wants_shortcut = def.get("globalShortcut") == Some(&Value::Bool(true));
    if wants_shortcut && !params.is_empty() {
        warn(format!("[Folium] commands.register: {id} has params, so globalShortcut is ignored"));
    }
    Ok(json!({"def":def,"params":params,"globalShortcut":wants_shortcut && params.is_empty()}))
}

/// Builds the registry once the host supplies how a function-valued `run` is recognized and how warnings are surfaced.
pub fn create_folium_commands_registry_with(has_run: fn(&Value) -> bool, warn: fn(String)) -> FoliumRegistry {
    FoliumRegistry::new(
        "commands",
        Some(Box::new(move |def, mod_id, id| validate_folium_command(def, mod_id, id, has_run(def), warn))),
        None,
        None,
    )
}

fn utf16_slice(text: &str, end: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().take(end).collect::<Vec<u16>>())
}

pub fn summarize_folium_command_result(result: &Value) -> Value {
    let payload = result.as_object();
    let warnings = payload
        .and_then(|payload| payload.get("warnings"))
        .and_then(Value::as_array)
        .map(|items| items.iter().filter(|item| item.is_string()).cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    let summary = if result.is_null() {
        Value::Null
    } else if result.is_string() {
        result.clone()
    } else if let Some(value) = payload.and_then(|payload| payload.get("outputPath")).and_then(Value::as_str) {
        json!(value)
    } else if let Some(value) = payload.and_then(|payload| payload.get("message")).and_then(Value::as_str) {
        json!(value)
    } else {
        json!(utf16_slice(&serde_json::to_string(result).unwrap_or_default(), 240))
    };
    json!({"summary":summary,"warnings":warnings})
}

#[derive(Clone, Debug, PartialEq)]
pub struct FoliumCommandRunState {
    pub running: bool,
    pub last_error: Option<String>,
    pub last_result: Option<Value>,
}

#[derive(Default)]
pub struct FoliumCommandStateStore {
    pub by_id: HashMap<String, FoliumCommandRunState>,
}

impl FoliumCommandStateStore {
    fn set(&mut self, id: &str, state: FoliumCommandRunState) {
        self.by_id.insert(id.to_owned(), state);
    }
}

/// Synchronous host execution of the command runner. Promise scheduling/time limits are the async host boundary;
/// validation, value merging, state transitions and error normalization are exact.
pub fn run_folium_command(
    entry: &FoliumRegistryEntry,
    values: &Value,
    store: &mut FoliumCommandStateStore,
    mut run: impl FnMut(&Value) -> Result<Value, String>,
) -> Value {
    store.set(&entry.id, FoliumCommandRunState { running: true, last_error: None, last_result: None });
    let schema = entry.def.get("def").and_then(|def| def.get("params")).cloned().unwrap_or(Value::Null);
    let params: Vec<Value> = entry.def.get("params").and_then(Value::as_array).cloned().unwrap_or_default();
    let merged = merge_folium_param_values(&params, Some(values));
    let _ = schema;
    match run(&json!({"values":merged})) {
        Ok(result) => {
            let summarized = summarize_folium_command_result(&result);
            store.set(&entry.id, FoliumCommandRunState { running: false, last_error: None, last_result: Some(summarized) });
            json!({"ok":true,"result":result})
        }
        Err(error) => {
            store.set(&entry.id, FoliumCommandRunState { running: false, last_error: Some(error.clone()), last_result: None });
            json!({"ok":false,"error":error})
        }
    }
}
