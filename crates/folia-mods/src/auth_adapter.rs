use crate::source_adapter_kit::{source_adapter_collections, source_list, source_text_value};
use crate::source_dtos::to_host_user;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::OnceLock;

fn utf16_slice(text: &str, end: usize) -> String {
    String::from_utf16_lossy(&text.encode_utf16().take(end).collect::<Vec<u16>>())
}
fn object(value: &Value) -> Option<&Map<String, Value>> { value.as_object() }
fn text(value: Option<&Value>) -> String { value.map(source_text_value).unwrap_or_default() }
fn truth_member(value: &Map<String, Value>, key: &str) -> bool { value.get(key) == Some(&Value::Bool(true)) }

pub fn folium_login_picture(mod_id: &str, icon: &Value) -> String {
    let Some(icon) = icon.as_str().filter(|icon| !icon.is_empty()) else { return String::new() };
    static URL: OnceLock<Regex> = OnceLock::new();
    if URL.get_or_init(|| Regex::new(r"^(?:https:|data:image/|folia-mod:)").expect("regex")).is_match(icon) { return icon.to_owned() }
    let path = icon.strip_prefix("./").unwrap_or(icon).strip_prefix('/').unwrap_or_else(|| icon.strip_prefix("./").unwrap_or(icon));
    static PATH: OnceLock<Regex> = OnceLock::new();
    if PATH.get_or_init(|| Regex::new(r"^[\w./-]+$").expect("regex")).is_match(path) && !path.contains("..") {
        format!("folia-mod://{mod_id}/{path}")
    } else { String::new() }
}

fn key_or_empty(value: Option<&Value>, field: &str, key: &mut impl FnMut(&Value, &str) -> Option<String>) -> String {
    value.and_then(|value| key(value, field)).unwrap_or_default()
}
fn insert_optional_key(out: &mut Map<String, Value>, name: &str, source: &Map<String, Value>, source_name: &str, field: &str, key: &mut impl FnMut(&Value, &str) -> Option<String>) {
    if let Some(value) = source.get(source_name) {
        if let Some(value) = key(value, field) { out.insert(name.to_owned(), json!(value)); }
    }
}

pub fn project_folium_login_methods(mod_id: &str, value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Vec<Value> {
    let mut out = Vec::new();
    for item in source_list(value) {
        let Some(method) = object(&item) else { continue };
        let mut row = Map::new();
        row.insert("id".into(), json!(text(method.get("id"))));
        row.insert("labelKey".into(), json!(key_or_empty(method.get("label"), "loginMethod.label", &mut key)));
        row.insert("iconKey".into(), json!(folium_login_picture(mod_id, method.get("icon").unwrap_or(&Value::Null))));
        insert_optional_key(&mut row, "noteKey", method, "note", "loginMethod.note", &mut key);
        if truth_member(method, "preferred") { row.insert("preferred".into(), json!(true)); }
        out.push(Value::Object(row));
    }
    out
}

/// Snapshot projection of the upstream live login-text getter object; live getter behavior is a host boundary.
pub fn project_folium_login_texts(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Value {
    let texts = value.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    out.insert("title".into(), json!(key_or_empty(texts.get("title"), "loginTexts.title", &mut key)));
    out.insert("note".into(), json!(key_or_empty(texts.get("note"), "loginTexts.note", &mut key)));
    if let Some(notes) = texts.get("caseNotes").and_then(Value::as_object) {
        let mut projected = Map::new();
        for (name, note) in notes {
            if let Some(note) = key(note, "loginTexts.caseNotes") { projected.insert(name.clone(), json!(note)); }
        }
        if !projected.is_empty() { out.insert("caseNotes".into(), Value::Object(projected)); }
    }
    Value::Object(out)
}

pub fn project_folium_login_form(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Value {
    let form = value.as_object().cloned().unwrap_or_default();
    let mut fields = Vec::new();
    for item in form.get("fields").map(source_list).unwrap_or_default() {
        let Some(field) = object(&item) else { continue };
        let kind = text(field.get("type"));
        if !matches!(kind.as_str(), "text" | "password" | "url") { continue }
        let mut row = Map::new();
        row.insert("key".into(), json!(text(field.get("key"))));
        row.insert("type".into(), json!(kind));
        insert_optional_key(&mut row, "labelKey", field, "label", "loginForm.label", &mut key);
        insert_optional_key(&mut row, "placeholderKey", field, "placeholder", "loginForm.placeholder", &mut key);
        if truth_member(field, "required") { row.insert("required".into(), json!(true)); }
        fields.push(Value::Object(row));
    }
    let mut out = Map::new();
    out.insert("fields".into(), Value::Array(fields));
    insert_optional_key(&mut out, "submitLabelKey", &form, "submitLabel", "loginForm.submitLabel", &mut key);
    insert_optional_key(&mut out, "noteKey", &form, "note", "loginForm.note", &mut key);
    if let Some(errors) = form.get("errors").and_then(Value::as_object) {
        let mut projected = Map::new();
        for (code, error) in errors { projected.insert(code.clone(), json!(key(error, "loginForm.errors").unwrap_or_default())); }
        out.insert("errorKeys".into(), Value::Object(projected));
    }
    Value::Object(out)
}

pub fn project_folium_setup(value: &Value, mut key: impl FnMut(&Value, &str) -> Option<String>) -> Option<Value> {
    let view = object(value)?;
    let mut steps = Vec::new();
    for item in view.get("steps").map(source_list).unwrap_or_default() {
        let Some(step) = object(&item) else { continue };
        let mut row = Map::new();
        row.insert("id".into(), json!(text(step.get("id"))));
        row.insert("titleKey".into(), json!(key_or_empty(step.get("title"), "setup.step.title", &mut key)));
        insert_optional_key(&mut row, "noteKey", step, "note", "setup.step.note", &mut key);
        let state = text(step.get("state"));
        row.insert("state".into(), json!(if matches!(state.as_str(), "done" | "todo" | "warn" | "error") { state } else { "todo".into() }));
        if let Some(detail) = step.get("detail").and_then(Value::as_str) { row.insert("detail".into(), json!(detail)); }
        if let Some(secret) = step.get("secret").and_then(Value::as_object) {
            row.insert("secret".into(), json!({"labelKey":key_or_empty(secret.get("label"),"setup.step.secret",&mut key),"saved":secret.get("saved")==Some(&Value::Bool(true))}));
        }
        if step.get("actions").is_some_and(Value::is_array) {
            let mut actions = Vec::new();
            for action_value in step.get("actions").map(source_list).unwrap_or_default() {
                let Some(action) = object(&action_value) else { continue };
                let kind = text(action.get("kind"));
                if !matches!(kind.as_str(), "link" | "run" | "pick-file" | "submit-secret") { continue }
                let mut row = Map::new();
                row.insert("id".into(), json!(text(action.get("id"))));
                row.insert("labelKey".into(), json!(key_or_empty(action.get("label"), "setup.action.label", &mut key)));
                row.insert("kind".into(), json!(kind));
                if truth_member(action, "primary") { row.insert("primary".into(), json!(true)); }
                actions.push(Value::Object(row));
            }
            row.insert("actions".into(), Value::Array(actions));
        }
        steps.push(Value::Object(row));
    }
    let mut out = Map::new();
    out.insert("titleKey".into(), json!(key_or_empty(view.get("title"), "setup.title", &mut key)));
    insert_optional_key(&mut out, "noteKey", view, "note", "setup.note", &mut key);
    out.insert("steps".into(), Value::Array(steps));
    out.insert("complete".into(), json!(truth_member(view, "complete")));
    if let Some(message) = view.get("message").and_then(Value::as_object) {
        let tone = text(message.get("tone"));
        if matches!(tone.as_str(), "ok" | "warn" | "error") {
            out.insert("message".into(), json!({"key":key_or_empty(message.get("text"),"setup.message",&mut key),"tone":tone}));
        }
    }
    Some(Value::Object(out))
}

fn one_line(text: &str) -> String { text.split('\n').map(str::trim).collect::<Vec<_>>().join(" / ") }

pub fn project_folium_login_diagnostics(value: &Value) -> Vec<Value> {
    source_list(value).into_iter().take(64).map(|item| {
        let line = item.as_object().cloned().unwrap_or_default();
        let label = utf16_slice(&text(line.get("label")), 64);
        let rendered = match line.get("value") {
            Some(Value::String(value)) => one_line(&utf16_slice(value, 512)),
            Some(Value::Number(value)) => value.to_string(),
            Some(Value::Bool(value)) => value.to_string(),
            _ => "-".into(),
        };
        json!({"text":format!("{label}: {rendered}")})
    }).collect()
}

pub fn project_folium_old_kept_account(provider_id: &str, value: &Value) -> Option<Value> {
    let answer = object(value)?;
    let user = answer.get("user").and_then(Value::as_object)?;
    Some(json!({
        "user":to_host_user(&Value::Object(user.clone())),
        "collections":source_adapter_collections(provider_id,answer.get("collections").unwrap_or(&Value::Null)),
        "likedSongIds":source_list(answer.get("likedSongIds").unwrap_or(&Value::Null)).iter().map(source_text_value).collect::<Vec<_>>(),
    }))
}
