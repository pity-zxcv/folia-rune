use crate::folium_params::resolve_folium_label;
use crate::folium_registry::FoliumRegistryEntry;
use serde_json::{Value, json};

pub const FOLIUM_COMMAND_PREFIX: &str = "folium:";

fn object_values_in_order(value: Option<&Value>) -> Vec<Value> {
    value.and_then(Value::as_object).map(|object| object.values().cloned().collect()).unwrap_or_default()
}

/// The serializable command-palette projection of one registered Folium command. The icon object,
/// dynamic surface module and command execution closure are host UI/async boundaries.
pub fn build_folium_palette_command(entry: &FoliumRegistryEntry, language: &str) -> Value {
    let def = entry.def.get("def").cloned().unwrap_or(Value::Null);
    let params_len = entry.def.get("params").and_then(Value::as_array).map_or(0, Vec::len);
    let labels: Vec<String> = object_values_in_order(def.get("label"))
        .into_iter()
        .filter_map(|value| value.as_str().filter(|text| !text.is_empty()).map(str::to_owned))
        .collect();
    let mut keywords: Vec<Value> = labels.into_iter().map(Value::String).collect();
    keywords.extend(def.get("keywords").and_then(Value::as_array).cloned().unwrap_or_default());
    keywords.push(json!(entry.name));
    keywords.push(json!(entry.mod_id));
    json!({
        "id":format!("{FOLIUM_COMMAND_PREFIX}{}",entry.id),
        "group":"panel",
        "title":resolve_folium_label(def.get("label"),language,&entry.name),
        "description":resolve_folium_label(def.get("description"),language,&entry.mod_id),
        "textSource":"runtime",
        "keywords":keywords,
        "requiresInput":params_len>0,
        "hasSurface":params_len>0,
        "execType":"function",
    })
}

pub fn folium_palette_command_available(command: &Value, mod_system_enabled: Option<bool>) -> bool {
    let _ = command;
    mod_system_enabled.unwrap_or(true)
}

/// Mirror one registry snapshot into palette DTOs, in registration order. Installation/subscription and
/// removal from the live host palette are host boundaries.
pub fn sync_folium_palette_commands(entries: &[FoliumRegistryEntry], language: &str) -> Vec<Value> {
    entries.iter().map(|entry| build_folium_palette_command(entry, language)).collect()
}
